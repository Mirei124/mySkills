//! Private desktop owner, supervised same-binary input worker and JSON transport.
use crate::{
    action::Action,
    capture::{self, Capture, monotonic_ns},
    desktop::{Compositor, Desktop, Output},
    overlay::{DisplayState, Overlay},
    portal::Portal,
    probe,
    scope::{Scope, ScopeSpec},
};
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{File, OpenOptions},
    io::{Read, Write},
    os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    },
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex as StdMutex,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{UnixListener, UnixStream},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::{Mutex, watch},
};

const LIMIT: u64 = 131_072;
pub(crate) fn token(prefix: &str) -> Result<String> {
    let mut bytes = [0u8; 16];
    File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(format!(
        "{prefix}{}",
        bytes.iter().map(|v| format!("{v:02x}")).collect::<String>()
    ))
}
pub fn runtime() -> Result<PathBuf> {
    let base = PathBuf::from(std::env::var("XDG_RUNTIME_DIR").context("RUNTIME_UNAVAILABLE")?);
    ensure!(base.is_absolute(), "UNSAFE_RUNTIME_DIRECTORY");
    let display = std::env::var("WAYLAND_DISPLAY").context("WAYLAND_UNAVAILABLE")?;
    let hash = format!("{:x}", Sha256::digest(display.as_bytes()));
    let root = base.join(format!("wf-computer-{}", &hash[..16]));
    match std::fs::create_dir(&root) {
        Ok(()) => std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700))?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    let metadata = std::fs::symlink_metadata(&root)?;
    // SAFETY: getuid has no arguments or preconditions.
    ensure!(
        metadata.is_dir()
            && metadata.uid() == unsafe { libc::getuid() }
            && metadata.mode() & 0o077 == 0,
        "UNSAFE_RUNTIME_DIRECTORY"
    );
    Ok(root)
}
pub(crate) struct Lock(File);
impl Lock {
    pub(crate) fn for_compositor(compositor: &Compositor) -> Result<Self> {
        // Use the server's actual socket directory, not the caller's display
        // spelling or XDG_RUNTIME_DIR. Aliases must share the same lock.
        let root = compositor
            .socket_directory
            .join(format!("wf-computer-compositor-{}", compositor.pid));
        match std::fs::create_dir(&root) {
            Ok(()) => std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700))?,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        let metadata = std::fs::symlink_metadata(&root)?;
        // SAFETY: getuid has no arguments or preconditions.
        ensure!(
            metadata.is_dir()
                && metadata.uid() == unsafe { libc::getuid() }
                && metadata.mode() & 0o077 == 0,
            "UNSAFE_RUNTIME_DIRECTORY"
        );
        Self::acquire(&root)
    }
    pub(crate) fn acquire(root: &Path) -> Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(root.join("lock"))?;
        // SAFETY: flock is called on a live owned file descriptor.
        ensure!(
            unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0,
            "SESSION_BUSY"
        );
        Ok(Self(file))
    }
}
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = unsafe { libc::flock(self.0.as_raw_fd(), libc::LOCK_UN) };
    }
}
fn publish(path: &Path, value: &Value) -> Result<()> {
    let temp = path.with_file_name(token("publish-")?);
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)?;
        file.write_all(&serde_json::to_vec(value)?)?;
        file.sync_all()?;
        std::fs::rename(&temp, path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}
async fn read_line<R: tokio::io::AsyncBufRead + Unpin>(reader: &mut R) -> Result<Value> {
    let mut bytes = vec![];
    reader.take(LIMIT + 1).read_until(b'\n', &mut bytes).await?;
    ensure!(!bytes.is_empty(), "CONNECTION_CLOSED");
    ensure!(
        bytes.len() as u64 <= LIMIT && bytes.last() == Some(&b'\n'),
        "REQUEST_TOO_LARGE"
    );
    serde_json::from_slice(&bytes).context("INVALID_JSON")
}
async fn write_line<W: tokio::io::AsyncWrite + Unpin>(writer: &mut W, value: &Value) -> Result<()> {
    let mut bytes = serde_json::to_vec(value)?;
    bytes.push(b'\n');
    writer.write_all(&bytes).await?;
    writer.flush().await?;
    Ok(())
}
struct Worker {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}
impl Worker {
    async fn open(output: &str) -> Result<(Self, Value)> {
        let mut command = Command::new(std::env::current_exe()?);
        configure_child_lifetime(&mut command, false);
        let mut child = command
            .args(["worker", "--output", output])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let input = child.stdin.take().context("INPUT_START_FAILED")?;
        let output = BufReader::new(child.stdout.take().context("INPUT_START_FAILED")?);
        let mut worker = Self {
            child,
            input,
            output,
        };
        let ready = tokio::time::timeout(Duration::from_secs(5), read_line(&mut worker.output))
            .await
            .context("INPUT_START_TIMEOUT")??;
        ensure!(ready["status"] == "ready", "INPUT_START_FAILED");
        Ok((worker, ready))
    }
    async fn exchange(&mut self, value: Value) -> Result<Value> {
        write_line(&mut self.input, &value).await?;
        tokio::time::timeout(Duration::from_secs(32), read_line(&mut self.output))
            .await
            .context("INPUT_RESPONSE_TIMEOUT")?
    }
    async fn call(&mut self, value: Value) -> Result<Value> {
        let response = self.exchange(value).await?;
        ensure!(
            response["status"] != "error",
            "{}",
            response["code"].as_str().unwrap_or("INPUT_FAILED")
        );
        Ok(response)
    }
    async fn close(&mut self) -> Result<()> {
        if self.child.try_wait()?.is_some() {
            return Ok(());
        }
        write_line(&mut self.input, &json!({"command":"stop"})).await?;
        match tokio::time::timeout(Duration::from_secs(3), self.child.wait()).await {
            Ok(status) => {
                ensure!(status?.success(), "INPUT_EXIT_FAILED");
                Ok(())
            }
            Err(_) => {
                self.child.kill().await?;
                self.child.wait().await?;
                bail!("INPUT_FORCE_TERMINATED")
            }
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    #[serde(default)]
    command: Option<String>,
    request_id: String,
    session_id: String,
    #[serde(default)]
    observation_id: Option<String>,
    action: Action,
    #[serde(default)]
    target: Option<crate::toplevel::FocusTarget>,
}
#[derive(Default, Clone, Copy)]
pub(crate) struct DisplayOptions {
    pub overlay: bool,
    pub guidance_only: bool,
}

struct Engine {
    root: PathBuf,
    id: String,
    portal: Option<Portal>,
    capture: Option<Arc<Capture>>,
    worker: Option<Worker>,
    output: Option<Output>,
    layout: Value,
    observation: Option<String>,
    observation_target: Option<crate::toplevel::FocusTarget>,
    elements: HashMap<String, crate::element::Element>,
    image_view: Option<crate::image_view::BoundView>,
    width: u32,
    height: u32,
    paths: Vec<PathBuf>,
    image_retention: Option<u16>,
    display: DisplayOptions,
    overlay: Option<Overlay>,
    scope_spec: ScopeSpec,
    scope: Option<Scope>,
    cache: HashMap<String, (Value, Value)>,
    started: bool,
    bootstrap: bool,
    clipboard_supported: bool,
}
impl Engine {
    fn new(root: PathBuf) -> Result<Self> {
        Ok(Self {
            root,
            id: token("s-")?,
            portal: None,
            capture: None,
            worker: None,
            output: None,
            layout: Value::Null,
            observation: None,
            observation_target: None,
            elements: HashMap::new(),
            image_view: None,
            width: 0,
            height: 0,
            paths: vec![],
            image_retention: None,
            display: DisplayOptions::default(),
            overlay: None,
            scope_spec: ScopeSpec::default(),
            scope: None,
            cache: HashMap::new(),
            started: false,
            bootstrap: false,
            clipboard_supported: false,
        })
    }
    async fn observe(
        &mut self,
        frames: u8,
        region: Option<crate::action::Region>,
        compositor_pid: libc::pid_t,
        deadline: Option<Instant>,
    ) -> Result<Value> {
        self.observe_frame(
            capture::FrameRule::stable(frames, region),
            compositor_pid,
            deadline,
            None,
        )
        .await
    }

    async fn observe_frame(
        &mut self,
        rule: capture::FrameRule,
        compositor_pid: libc::pid_t,
        deadline: Option<Instant>,
        view: Option<crate::image_view::BoundView>,
    ) -> Result<Value> {
        let output = self
            .output
            .as_ref()
            .context("OUTPUT_UNAVAILABLE")?
            .name
            .clone();
        let sample = || async {
            let check = crate::toplevel::focused_target(compositor_pid, &output);
            match deadline {
                Some(deadline) => tokio::time::timeout_at(deadline.into(), check)
                    .await
                    .ok()?
                    .ok(),
                None => check.await.ok(),
            }
        };
        let before = sample().await;
        let id = token("o-")?;
        let path = self.root.join(format!("{id}.png"));
        let saved = path.clone();
        let capture = self
            .capture
            .as_ref()
            .context("CAPTURE_UNAVAILABLE")?
            .clone();
        let after = monotonic_ns();
        self.paths.push(path.clone());
        let transform = view.as_ref().map(|view| view.transform);
        let (width, height, timing) = tokio::task::spawn_blocking(move || {
            capture.observe_until(&saved, after, rule, transform, deadline)
        })
        .await??;
        if self.width != 0 && (width, height) != (self.width, self.height) {
            self.observation = None;
            bail!("LAYOUT_CHANGED");
        }
        let after = if before.is_some() {
            sample().await
        } else {
            None
        };
        ensure!(
            deadline.is_none_or(|deadline| Instant::now() < deadline),
            "UI_WAIT_TIMEOUT"
        );
        self.observation_target = before.filter(|target| Some(target) == after.as_ref());
        self.width = width;
        self.height = height;
        self.observation = Some(id.clone());
        self.elements.clear();
        self.image_view = view;
        let (width, height) = transform.map_or((width, height), |transform| transform.dimensions());
        let mut response = json!({"status":"ok","session_id":self.id,"observation_id":id,"screenshot_path":path,"width":width,"height":height,"output":output,"focused_target":self.observation_target,"layout_version":format!("{:x}",Sha256::digest(serde_json::to_vec(&self.layout)?)),"timestamp":std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_secs_f64()});
        if let Some(view) = &self.image_view {
            response["image_view"] = view.metadata();
        }
        if std::env::var_os("WAYFIRE_OBSERVATION_TIMINGS").is_some() {
            response["timing_ms"] = json!({
                "fresh_frame": timing.0.as_secs_f64() * 1000.0,
                "png_write": timing.1.as_secs_f64() * 1000.0,
            });
        }
        Ok(response)
    }
    fn prune_images(&mut self) -> Result<()> {
        let Some(retention) = self.image_retention else {
            return Ok(());
        };
        // Keep the currently published PNG even when a later tentative capture
        // failed verification and the owner restored the previous observation.
        let current = self
            .observation
            .as_ref()
            .map(|id| self.root.join(format!("{id}.png")));
        let mut index = 0;
        while index < self.paths.len() {
            if self.paths[index]
                .try_exists()
                .context("IMAGE_RETENTION_CLEANUP_FAILED")?
            {
                index += 1;
            } else {
                self.paths.remove(index);
            }
        }
        while self.paths.len() > usize::from(retention) {
            let index = usize::from(current.as_ref() == self.paths.first());
            match std::fs::remove_file(&self.paths[index]) {
                Ok(()) => {}
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(error).context("IMAGE_RETENTION_CLEANUP_FAILED"),
            }
            self.paths.remove(index);
        }
        Ok(())
    }

    fn retain_result(&mut self, result: &mut Value) {
        if let Err(error) = self.prune_images() {
            result["image_retention_error"] = json!(format!("{error:#}"));
        }
    }

    fn display_state(&self) -> DisplayState {
        if self.display.guidance_only {
            DisplayState::Guidance
        } else {
            DisplayState::Active
        }
    }

    fn render_overlay(
        &mut self,
        state: DisplayState,
        region: Option<crate::action::Region>,
    ) -> Result<()> {
        if let Some(overlay) = &mut self.overlay {
            tokio::task::block_in_place(|| overlay.render(state, region))?;
        }
        Ok(())
    }

    async fn prepare(
        &mut self,
        shared: &Arc<Shared>,
        name: Option<String>,
        auto_select: bool,
    ) -> Result<Value> {
        let guidance_only = self.display.guidance_only;
        let (selected, layout, clipboard_supported) = tokio::task::spawn_blocking(move || {
            let desktop = Desktop::connect()?;
            let (_, output) = desktop.select(name.as_deref())?;
            if !guidance_only {
                validate_mapping(
                    &desktop.state.outputs,
                    &output,
                    desktop
                        .state
                        .globals
                        .get("zwlr_virtual_pointer_manager_v1")
                        .copied()
                        .unwrap_or(0),
                )?;
            }
            Ok::<_, anyhow::Error>((
                output,
                serde_json::to_value(desktop.state.outputs)?,
                desktop
                    .state
                    .globals
                    .contains_key("zwlr_data_control_manager_v1"),
            ))
        })
        .await??;
        ensure!(
            selected.scale == 1 && selected.transform == 0,
            "UNSUPPORTED_OUTPUT_TRANSFORM_OR_SCALE"
        );
        if !self.scope_spec.is_empty() {
            self.scope = Some(
                Scope::bind(
                    self.scope_spec.clone(),
                    shared.compositor_pid,
                    &selected.name,
                )
                .await?,
            );
        }
        self.output = Some(selected.clone());
        self.layout = layout;
        self.clipboard_supported = clipboard_supported && !guidance_only;
        self.portal = Some(Portal::open_with_loss(shared.portal_loss.clone()).await?);
        let stream = if auto_select {
            let baseline = probe::selectors();
            probe::notify(
                "Computer Use is preparing desktop control",
                "Selecting the explicitly chosen display with one authorized click. Please avoid desktop input.",
            )
            .await?;
            self.started = true;
            self.bootstrap = true;
            tokio::try_join!(
                self.portal.as_ref().unwrap().stream(&selected),
                probe::choose_once(
                    selected.name.clone(),
                    baseline,
                    Some(shared.cancel_requested.clone())
                )
            )?
            .0
        } else {
            self.portal.as_ref().unwrap().stream(&selected).await?
        };
        if !guidance_only {
            let (worker, ready) = Worker::open(&selected.name).await?;
            ensure!(ready["layout"] == self.layout, "LAYOUT_CHANGED");
            shared.worker_pid.store(
                worker.child.id().context("INPUT_START_FAILED")?,
                Ordering::Release,
            );
            self.worker = Some(worker);
        }
        if self.display.overlay {
            let state = self.display_state();
            self.overlay =
                Some(tokio::task::spawn_blocking(move || Overlay::open(&selected, state)).await??);
        }
        if !self.started {
            if guidance_only {
                probe::notify("Computer Use guidance has started", "The session is observing the selected output without mouse or keyboard control.").await?;
            } else {
                probe::notify("Computer Use is controlling the desktop", "Mouse and keyboard control is active. Please avoid interacting until the end notification.").await?;
            }
            self.started = true;
        }
        let capture = Arc::new(Capture::new(stream.0, stream.1));
        *shared.capture.lock().unwrap() = Some(Arc::downgrade(&capture));
        self.capture = Some(capture);
        let mut first = self.observe(1, None, shared.compositor_pid, None).await?;
        first["status"] = json!("ready");
        first["selector_click_may_have_executed"] = json!(self.bootstrap);
        Ok(first)
    }
    async fn cleanup(&mut self) -> Vec<String> {
        let mut errors = vec![];
        drop(self.overlay.take());
        if let Some(mut worker) = self.worker.take()
            && let Err(error) = worker.close().await
        {
            errors.push(format!("{error:#}"));
        }
        if let Some(capture) = self.capture.take() {
            capture.cancel();
            capture.synchronize();
            drop(capture);
        }
        if let Some(portal) = self.portal.take()
            && let Err(error) = portal.close().await
        {
            errors.push(format!("{error:#}"));
        }
        for path in self.paths.drain(..) {
            if let Err(error) = std::fs::remove_file(path)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                errors.push("SCREENSHOT_CLEANUP_FAILED".into());
            }
        }
        errors
    }
}
struct Shared {
    compositor_pid: libc::pid_t,
    engine: Mutex<Engine>,
    serial: Mutex<()>,
    snapshot: StdMutex<Value>,
    last: StdMutex<Instant>,
    stop: watch::Sender<bool>,
    paused: watch::Sender<bool>,
    finished: watch::Sender<Option<Value>>,
    reason: StdMutex<&'static str>,
    worker_pid: AtomicU32,
    capture: StdMutex<Option<std::sync::Weak<Capture>>>,
    cancel_requested: Arc<std::sync::atomic::AtomicBool>,
    portal_loss: watch::Sender<bool>,
    pause_on_physical_input: bool,
    input_activity_start: StdMutex<Option<crate::toplevel::InputActivity>>,
}
impl Shared {
    fn cancel(&self) {
        self.cancel_with_reason("normal");
    }
    fn cancel_with_reason(&self, reason: &'static str) {
        if *self.stop.borrow() {
            return;
        }
        *self.reason.lock().unwrap() = reason;
        self.snapshot.lock().unwrap()["status"] = json!("stopping");
        self.cancel_requested.store(true, Ordering::Release);
        self.stop.send_replace(true);
        let pid = self.worker_pid.load(Ordering::Acquire);
        if pid != 0 {
            let _ = unsafe { libc::kill(pid as i32, libc::SIGUSR1) };
        }
        if let Some(capture) = self
            .capture
            .lock()
            .unwrap()
            .as_ref()
            .and_then(|capture| capture.upgrade())
        {
            capture.cancel();
        }
    }
    fn change_pause(&self, snapshot: &mut Value, pause: bool) {
        let status = if pause { "pausing" } else { "resuming" };
        snapshot["status"] = json!(status);
        snapshot["observation_id"] = Value::Null;
        if let Some(capture) = self
            .capture
            .lock()
            .unwrap()
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
        {
            capture.set_paused(pause);
        }
        if pause {
            self.paused.send_replace(true);
            self.cancel_requested.store(true, Ordering::Release);
            let pid = self.worker_pid.load(Ordering::Acquire);
            if pid != 0 {
                let _ = unsafe { libc::kill(pid as i32, libc::SIGUSR2) };
            }
        }
    }

    async fn pause(&self, reason: &'static str) -> Result<Value> {
        {
            let mut snapshot = self.snapshot.lock().unwrap();
            ensure!(
                matches!(
                    snapshot["status"].as_str(),
                    Some("active" | "pausing" | "paused" | "resuming")
                ),
                "SESSION_NOT_ACTIVE"
            );
            if snapshot["status"] == "paused" {
                return Ok(
                    json!({"status":"paused","session_id":snapshot["session_id"],"observation_id":null}),
                );
            }
            self.change_pause(&mut snapshot, true);
            snapshot["pause_reason"] = json!(reason);
        }
        let _serial = self.serial.lock().await;
        ensure!(!*self.stop.borrow(), "SESSION_STOPPING");
        let mut engine = self.engine.lock().await;
        self.invalidate_observation(&mut engine);
        let pid = self.worker_pid.load(Ordering::Acquire);
        if pid != 0 {
            let _ = unsafe { libc::kill(pid as i32, libc::SIGUSR2) };
        }
        if let Some(worker) = engine.worker.as_mut() {
            worker.call(json!({"command":"release_all"})).await?;
        }
        ensure!(!*self.stop.borrow(), "SESSION_STOPPING");
        let overlay_result = engine.render_overlay(DisplayState::Paused, None);
        let mut snapshot = self.snapshot.lock().unwrap();
        ensure!(
            snapshot["status"] == "pausing" || snapshot["status"] == "paused",
            "SESSION_STOPPING"
        );
        snapshot["status"] = json!("paused");
        let mut paused = json!({"status":"paused","session_id":engine.id,"observation_id":null});
        if let Err(error) = overlay_result {
            paused["overlay_error"] = json!(format!("{error:#}"));
        }
        Ok(paused)
    }

    async fn resume(&self) -> Result<Value> {
        let _serial = self.serial.lock().await;
        ensure!(!*self.stop.borrow(), "SESSION_STOPPING");
        let mut engine = self.engine.lock().await;
        {
            let mut snapshot = self.snapshot.lock().unwrap();
            ensure!(snapshot["status"] == "paused", "SESSION_NOT_PAUSED");
            self.change_pause(&mut snapshot, false);
        }
        let result = async {
            self.check_observation_context(&mut engine).await?;
            if self.pause_on_physical_input {
                crate::toplevel::input_activity(self.compositor_pid)
                    .await
                    .context("INPUT_ACTIVITY_UNAVAILABLE")?;
            }
            engine.prune_images()?;
            let display_state = engine.display_state();
            engine.render_overlay(display_state, None)?;
            let mut image = engine.observe(1, None, self.compositor_pid, None).await?;
            self.check_observation_context(&mut engine).await?;
            if let Some(worker) = engine.worker.as_mut() {
                worker.call(json!({"command":"resume"})).await?;
            }
            let mut snapshot = self.snapshot.lock().unwrap();
            ensure!(snapshot["status"] == "resuming", "ACTION_CANCELLED");
            snapshot["status"] = json!("active");
            snapshot["pause_reason"] = Value::Null;
            snapshot["observation_id"] = json!(engine.observation);
            self.cancel_requested.store(false, Ordering::Release);
            self.paused.send_replace(false);
            engine.retain_result(&mut image);
            Ok(image)
        }
        .await;
        if result.is_err() {
            self.invalidate_observation(&mut engine);
            let _ = engine.prune_images();
            let _ = engine.render_overlay(DisplayState::Paused, None);
            let mut snapshot = self.snapshot.lock().unwrap();
            if snapshot["status"] == "resuming" {
                self.change_pause(&mut snapshot, true);
                snapshot["status"] = json!("paused");
            }
        }
        result
    }

    async fn watch_physical_input(&self) {
        let mut previous = self.input_activity_start.lock().unwrap().take();
        let mut timer = tokio::time::interval(Duration::from_millis(50));
        loop {
            timer.tick().await;
            let reading = crate::toplevel::input_activity(self.compositor_pid).await;
            let reason = {
                let mut snapshot = self.snapshot.lock().unwrap();
                snapshot["input_activity_available"] = json!(reading.is_ok());
                if !matches!(snapshot["status"].as_str(), Some("active" | "resuming")) {
                    if let Ok(sample) = reading {
                        previous = Some(sample);
                    }
                    continue;
                }
                match reading {
                    Ok(sample) => {
                        let reason = previous
                            .map_or(Some("input detector restarted"), |previous| {
                                sample.interruption(previous)
                            });
                        previous = Some(sample);
                        reason
                    }
                    Err(_) => {
                        previous = None;
                        Some("input detector unavailable")
                    }
                }
            };
            if let Some(reason) = reason
                && let Err(error) = self.pause(reason).await
            {
                eprintln!("INPUT_ACTIVITY_PAUSE_FAILED: {error:#}");
            }
        }
    }

    fn invalidate_observation(&self, engine: &mut Engine) {
        engine.observation = None;
        engine.observation_target = None;
        engine.elements.clear();
        engine.image_view = None;
        self.snapshot.lock().unwrap()["observation_id"] = Value::Null;
    }

    async fn check_observation_context(&self, engine: &mut Engine) -> Result<()> {
        ensure!(!*self.stop.borrow(), "ACTION_CANCELLED");
        ensure!(
            crate::diagnostics::locked_hint().await != Some(true),
            "SESSION_LOCKED"
        );
        ensure!(!*self.portal_loss.borrow(), "PORTAL_SERVICE_LOST");
        engine
            .capture
            .as_ref()
            .context("CAPTURE_UNAVAILABLE")?
            .check()?;
        // A deadline can interrupt this read without leaving an unread reply in
        // the input worker's command stream.
        let layout = tokio::task::spawn_blocking(|| -> Result<Value> {
            Ok(serde_json::to_value(Desktop::connect()?.state.outputs)?)
        })
        .await??;
        if layout != engine.layout {
            self.invalidate_observation(engine);
            bail!("LAYOUT_CHANGED");
        }
        Ok(())
    }

    async fn wait_condition(
        &self,
        engine: &mut Engine,
        condition: &crate::condition::Condition,
        deadline: Instant,
        output: &str,
    ) -> Result<Value> {
        use crate::condition::Condition;
        let source_view = engine.image_view.clone();
        let mut pause = self.paused.subscribe();
        let rule = tokio::select! {
            biased;
            _ = pause.wait_for(|paused| *paused) => bail!("ACTION_PAUSED"),
            result = tokio::time::timeout_at(deadline.into(), async {
                if let Condition::RegionChanged { region } = condition {
                    if let Some(view) = &source_view
                        && let Err(error) = view.verify(self.compositor_pid, output).await
                    {
                        self.invalidate_observation(engine);
                        return Err(error);
                    }
                    let id = engine.observation.as_ref().context("STALE_OBSERVATION")?;
                    let path = engine.root.join(format!("{id}.png"));
                    let region = *region;
                    let source = (engine.width, engine.height);
                    let transform = source_view.as_ref().map(|view| view.transform);
                    let baseline = tokio::task::spawn_blocking(move || {
                        capture::PixelReference::read(&path, region, source, transform)
                    }).await??;
                    Ok(capture::FrameRule { frames: 1, region: None, change: Some(baseline) })
                } else {
                    condition.wait(self.compositor_pid, output).await?;
                    Ok(capture::FrameRule::stable(1, None))
                }
            }) => result.map_err(|_| anyhow::anyhow!("CONDITION_WAIT_TIMEOUT"))??,
        };
        let captured = engine
            .observe_frame(rule, self.compositor_pid, Some(deadline), None)
            .await;
        let mut frame = match captured {
            Ok(frame) => frame,
            Err(error) => {
                if error.to_string() == "LAYOUT_CHANGED" {
                    self.invalidate_observation(engine);
                }
                if error.to_string() == "UI_WAIT_TIMEOUT" {
                    bail!("CONDITION_WAIT_TIMEOUT");
                }
                return Err(error);
            }
        };
        let checked = tokio::time::timeout_at(deadline.into(), async {
            self.check_observation_context(engine).await?;
            if matches!(condition, Condition::RegionChanged { .. })
                && let Some(view) = &source_view
            {
                view.verify(self.compositor_pid, output).await?;
            }
            Ok::<_, anyhow::Error>(())
        })
        .await
        .map_err(|_| anyhow::anyhow!("CONDITION_WAIT_TIMEOUT"))
        .and_then(|result| result);
        if let Err(error) = checked {
            self.invalidate_observation(engine);
            return Err(error);
        }
        frame["condition"] = json!(condition);
        frame["sends_input"] = json!(false);
        Ok(frame)
    }

    async fn request(self: &Arc<Self>, request: Value) -> Result<Value> {
        ensure!(request.is_object(), "INVALID_REQUEST");
        if matches!(
            request.get("command").and_then(Value::as_str),
            Some("stop" | "status" | "capabilities" | "release_all")
        ) {
            if matches!(request["command"].as_str(), Some("stop" | "release_all"))
                && request.get("session_id").is_some()
            {
                ensure!(request.as_object().unwrap().len() == 2, "INVALID_FIELDS");
                ensure!(
                    request["session_id"].is_string()
                        && request["session_id"] == self.snapshot.lock().unwrap()["session_id"],
                    "UNKNOWN_SESSION"
                );
            } else {
                ensure!(request.as_object().unwrap().len() == 1, "INVALID_FIELDS");
            }
        }
        match request.get("command").and_then(Value::as_str) {
            Some("stop") => {
                self.cancel();
                let mut done = self.finished.subscribe();
                loop {
                    if let Some(value) = done.borrow().clone() {
                        return Ok(value);
                    }
                    done.changed().await?;
                }
            }
            Some("status") | Some("capabilities") => {
                return Ok(self.snapshot.lock().unwrap().clone());
            }
            _ => {}
        }
        if matches!(request["command"].as_str(), Some("pause" | "resume")) {
            let scoped = request.get("session_id").is_some();
            ensure!(
                request.as_object().unwrap().len() == if scoped { 2 } else { 1 },
                "INVALID_FIELDS"
            );
            ensure!(
                !scoped || request["session_id"] == self.snapshot.lock().unwrap()["session_id"],
                "UNKNOWN_SESSION"
            );
            return if request["command"] == "pause" {
                self.pause("user requested").await
            } else {
                self.resume().await
            };
        }
        if matches!(
            request["command"].as_str(),
            Some("list_toplevels" | "wait_toplevel")
        ) {
            {
                let snapshot = self.snapshot.lock().unwrap();
                ensure!(
                    request["session_id"] == snapshot["session_id"],
                    "UNKNOWN_SESSION"
                );
                ensure!(
                    matches!(snapshot["status"].as_str(), Some("active" | "paused")),
                    "SESSION_NOT_ACTIVE"
                );
            }
            let mut stop = self.stop.subscribe();
            let expected_pid = Some(self.compositor_pid);
            return tokio::select! {
                biased;
                _ = stop.wait_for(|stopping| *stopping) => Err(anyhow::anyhow!("ACTION_CANCELLED")),
                result = async {
                    if request["command"] == "list_toplevels" {
                        ensure!(request.as_object().unwrap().len() == 2, "INVALID_FIELDS");
                        crate::toplevel::list(expected_pid).await
                    } else {
                        ensure!(request.as_object().unwrap().len() == 3, "INVALID_FIELDS");
                        let target: crate::toplevel::WindowWait =
                            serde_json::from_value(request["target"].clone()).context("INVALID_TOPLEVEL_WAIT")?;
                        crate::toplevel::wait(&target, expected_pid).await
                    }
                } => result,
            };
        }
        let releasing = request["command"] == "release_all";
        ensure!(releasing || !*self.paused.borrow(), "SESSION_PAUSED");
        let button_wait = if request["command"] == "wait_button" {
            ensure!(request.as_object().unwrap().len() == 3, "INVALID_FIELDS");
            let target: crate::ui::ButtonWait =
                serde_json::from_value(request["target"].clone()).context("INVALID_BUTTON_WAIT")?;
            ensure!(
                target.window_id > 0
                    && !target.name.is_empty()
                    && target.pid != Some(0)
                    && (1..=30_000).contains(&target.timeout_ms),
                "INVALID_BUTTON_WAIT"
            );
            let deadline = Instant::now() + Duration::from_millis(target.timeout_ms);
            Some((target, deadline))
        } else {
            None
        };
        let _serial = if let Some((_, deadline)) = &button_wait {
            let mut stop = self.stop.subscribe();
            tokio::select! {
                biased;
                _ = stop.wait_for(|stopping| *stopping) => bail!("ACTION_CANCELLED"),
                result = tokio::time::timeout_at((*deadline).into(), self.serial.lock()) => result.map_err(|_| anyhow::anyhow!("UI_WAIT_TIMEOUT"))?,
            }
        } else {
            self.serial.lock().await
        };
        ensure!(!*self.stop.borrow(), "SESSION_STOPPING");
        ensure!(releasing || !*self.paused.borrow(), "SESSION_PAUSED");
        {
            let snapshot = self.snapshot.lock().unwrap();
            ensure!(
                snapshot["status"] == "active"
                    || (releasing
                        && matches!(snapshot["status"].as_str(), Some("pausing" | "paused"))),
                "SESSION_PREPARING"
            );
        }
        *self.last.lock().unwrap() = Instant::now();
        let mut engine = self.engine.lock().await;
        if let Some((target, deadline)) = button_wait {
            ensure!(request["session_id"] == engine.id, "UNKNOWN_SESSION");
            engine.prune_images()?;
            let output = engine
                .output
                .as_ref()
                .context("OUTPUT_UNAVAILABLE")?
                .name
                .clone();
            let mut stop = self.stop.subscribe();
            let mut paused = self.paused.subscribe();
            let (control, identity) = tokio::select! {
                biased;
                _ = stop.wait_for(|stopping| *stopping) => bail!("ACTION_CANCELLED"),
                _ = paused.wait_for(|paused| *paused) => bail!("ACTION_PAUSED"),
                result = tokio::time::timeout_at(deadline.into(), async {
                    self.check_observation_context(&mut engine).await?;
                    crate::ui::wait(&target, self.compositor_pid, &output).await
                }) => result.map_err(|_| anyhow::anyhow!("UI_WAIT_TIMEOUT"))??,
            };
            let old_id = engine.observation.clone();
            let old_target = engine.observation_target.clone();
            let old_elements = engine.elements.clone();
            let old_view = engine.image_view.clone();
            let mut captured = engine
                .observe(1, None, self.compositor_pid, Some(deadline))
                .await;
            if captured.is_ok() {
                let verified = tokio::select! {
                    biased;
                    _ = stop.wait_for(|stopping| *stopping) => Err(anyhow::anyhow!("ACTION_CANCELLED")),
                    _ = paused.wait_for(|paused| *paused) => Err(anyhow::anyhow!("ACTION_PAUSED")),
                    result = tokio::time::timeout_at(deadline.into(), async {
                        self.check_observation_context(&mut engine).await?;
                        crate::ui::verify_window(&identity, &output, self.compositor_pid).await
                    }) => result.map_err(|_| anyhow::anyhow!("UI_WAIT_TIMEOUT")).and_then(|result| result),
                };
                if let Err(error) = verified {
                    captured = Err(error);
                }
            }
            if let Err(error) = &captured {
                if error.to_string() == "LAYOUT_CHANGED" || *self.paused.borrow() {
                    self.invalidate_observation(&mut engine);
                } else {
                    engine.observation = old_id;
                    engine.observation_target = old_target;
                    engine.elements = old_elements;
                    engine.image_view = old_view;
                }
            }
            self.snapshot.lock().unwrap()["observation_id"] = json!(engine.observation);
            if captured.is_err() {
                engine.prune_images()?;
            }
            let mut response = captured?;
            response["control"] = control;
            response["window_id"] = json!(identity.id);
            response["sends_input"] = json!(false);
            engine.retain_result(&mut response);
            return Ok(response);
        }
        if request["command"] == "focus_toplevel" {
            ensure!(!engine.display.guidance_only, "GUIDANCE_ONLY");
            let scoped = request.get("session_id").is_some();
            ensure!(
                request.as_object().unwrap().len() == if scoped { 3 } else { 2 },
                "INVALID_FIELDS"
            );
            ensure!(
                !scoped || request["session_id"] == engine.id,
                "UNKNOWN_SESSION"
            );
            ensure!(
                crate::diagnostics::locked_hint().await != Some(true),
                "SESSION_LOCKED"
            );
            let mut target: crate::toplevel::FocusTarget =
                serde_json::from_value(request["target"].clone())
                    .context("INVALID_TOPLEVEL_TARGET")?;
            ensure!(!*self.portal_loss.borrow(), "PORTAL_SERVICE_LOST");
            engine
                .capture
                .as_ref()
                .context("CAPTURE_UNAVAILABLE")?
                .check()?;
            let output = engine
                .output
                .as_ref()
                .context("OUTPUT_UNAVAILABLE")?
                .name
                .clone();
            let scope_target = if let Some(scope) = &engine.scope {
                let scoped = scope.check(self.compositor_pid, &target, &output).await?;
                target = scoped.window.clone();
                Some(scoped)
            } else {
                None
            };
            engine.prune_images()?;
            let mut response = crate::toplevel::focus(
                &target,
                Some(&output),
                Some(&self.cancel_requested),
                self.compositor_pid,
            )
            .await;
            let sent = response["focus_request_may_have_executed"] == true;
            if sent || !scoped {
                self.invalidate_observation(&mut engine);
            }
            response["session_id"] = json!(engine.id);
            response["observation_id"] = json!(engine.observation);
            if scoped && response["status"] == "focused" {
                let captured = async {
                    self.check_observation_context(&mut engine).await?;
                    let image = engine.observe(1, None, self.compositor_pid, None).await?;
                    self.check_observation_context(&mut engine).await?;
                    if let Some(scope_target) = &scope_target {
                        scope_target.keyboard(self.compositor_pid).await?;
                    }
                    let confirmed = engine.observation_target.as_ref().is_some_and(|focus| {
                        focus.id == target.id && json!(focus.pid) == response["toplevel"]["pid"]
                    });
                    ensure!(confirmed, "TOPLEVEL_FOCUS_CHANGED");
                    Ok::<_, anyhow::Error>(image)
                }
                .await;
                match captured {
                    Ok(mut observation) => {
                        self.snapshot.lock().unwrap()["observation_id"] = json!(engine.observation);
                        observation["status"] = json!("focused");
                        for field in [
                            "backend",
                            "sends_input",
                            "focus_confirmed",
                            "focus_request_may_have_executed",
                            "toplevel",
                        ] {
                            observation[field] = response[field].clone();
                        }
                        engine.retain_result(&mut observation);
                        return Ok(observation);
                    }
                    Err(error) => {
                        self.invalidate_observation(&mut engine);
                        response["status"] = json!("error");
                        response["code"] = json!(format!("{error:#}"));
                        response["retryable"] = json!(false);
                    }
                }
            }
            engine.retain_result(&mut response);
            return Ok(response);
        }
        if request.get("command").and_then(Value::as_str) == Some("release_all") {
            engine
                .worker
                .as_mut()
                .context("INPUT_UNAVAILABLE")?
                .call(json!({"command":"release_all"}))
                .await?;
            return Ok(json!({"status":"released"}));
        }
        let envelope: Envelope =
            serde_json::from_value(request.clone()).context("INVALID_ENVELOPE")?;
        ensure!(
            envelope.command.as_deref().is_none_or(|v| v == "act"),
            "UNSUPPORTED_COMMAND"
        );
        ensure!(
            (1..=128).contains(&envelope.request_id.chars().count()),
            "INVALID_REQUEST_ID"
        );
        if let Some((original, response)) = engine.cache.get(&envelope.request_id) {
            ensure!(*original == request, "REQUEST_ID_CONFLICT");
            if engine.image_retention.is_some()
                && let Some(path) = response["screenshot_path"].as_str()
                && !Path::new(path)
                    .try_exists()
                    .context("OBSERVATION_IMAGE_UNAVAILABLE")?
            {
                return Ok(json!({"status":"error","code":"REPLAY_IMAGE_EXPIRED",
                    "action_executed":response["action_executed"],"request_id":envelope.request_id,
                    "retryable":false}));
            }
            return Ok(response.clone());
        }
        ensure!(engine.cache.len() < 1000, "SESSION_REQUEST_LIMIT");
        ensure!(envelope.session_id == engine.id, "UNKNOWN_SESSION");
        envelope.action.validate()?;
        ensure!(
            !engine.display.guidance_only || !envelope.action.sends_input(),
            "GUIDANCE_ONLY"
        );
        engine.prune_images()?;
        ensure!(
            envelope.target.is_none()
                || matches!(
                    &envelope.action,
                    Action::Keypress { .. } | Action::Type { .. } | Action::KeySequence { .. }
                ),
            "FOCUS_GUARD_REQUIRES_KEYBOARD_ACTION"
        );
        ensure!(
            crate::diagnostics::locked_hint().await != Some(true),
            "SESSION_LOCKED"
        );
        let sequence = matches!(envelope.action, Action::KeySequence { .. });
        ensure!(
            !sequence || envelope.target.is_some(),
            "SEQUENCE_TARGET_REQUIRED"
        );
        let steps_completed = std::sync::atomic::AtomicUsize::new(usize::MAX);
        let executed = std::sync::atomic::AtomicBool::new(false);
        let mut stop = self.stop.subscribe();
        let result = tokio::select! {
            biased;
            _=stop.changed()=>Err(anyhow::anyhow!("ACTION_CANCELLED")),
            value=async{
                ensure!(envelope.observation_id==engine.observation,"STALE_OBSERVATION");
                if engine.observation.is_none(){ensure!(matches!(&envelope.action, Action::Screenshot{} | Action::ObserveWindow{..} | Action::ObserveView{..} | Action::Guide{region:None}),"STALE_OBSERVATION");}
                ensure!(!*self.portal_loss.borrow(), "PORTAL_SERVICE_LOST");
                engine.capture.as_ref().context("CAPTURE_UNAVAILABLE")?.check()?;
                if let Some(worker) = engine.worker.as_mut() {
                    let layout = worker.call(json!({"command":"layout"})).await?;
                    if layout["layout"] != engine.layout {
                        self.invalidate_observation(&mut engine);
                        bail!("LAYOUT_CHANGED");
                    }
                } else {
                    self.check_observation_context(&mut engine).await?;
                }
                if let Some(target) = &envelope.target
                    && !engine.observation_target.as_ref().is_some_and(|observed| {
                        observed.id == target.id && target.pid.is_none_or(|pid| observed.pid == Some(pid))
                    })
                {
                    engine.observation = None;
                    bail!("FOCUS_GUARD_OBSERVATION_MISMATCH");
                }
                let output = engine.output.as_ref().context("OUTPUT_UNAVAILABLE")?.name.clone();
                if (engine.display.guidance_only || engine.scope.is_some())
                    && let Action::Wait { duration_ms } = envelope.action
                {
                    let mut pause = self.paused.subscribe();
                    tokio::select! {
                        biased;
                        _ = pause.wait_for(|paused| *paused) => bail!("ACTION_PAUSED"),
                        _ = tokio::time::sleep(Duration::from_millis(duration_ms)) => {},
                    }
                    return engine.observe(1, None, self.compositor_pid, None).await;
                }
                if let Action::Guide { region } = envelope.action {
                    ensure!(engine.overlay.is_some(), "OVERLAY_NOT_ENABLED");
                    let region = match (region, &engine.image_view) {
                        (Some(region), Some(view)) => {
                            if let Err(error) = view.verify(self.compositor_pid, &output).await {
                                self.invalidate_observation(&mut engine);
                                return Err(error);
                            }
                            Some(view.transform.map_region(region)?)
                        }
                        (Some(region), None) => {
                            region.validate(engine.width, engine.height)?;
                            Some(region)
                        }
                        (None, _) => None,
                    };
                    let state = if region.is_some() { DisplayState::Guidance } else { engine.display_state() };
                    engine.render_overlay(state, region)?;
                    let mut image = engine.observe(1, None, self.compositor_pid, None).await?;
                    image["guide"] = json!(region);
                    image["sends_input"] = json!(false);
                    return Ok(image);
                }
                if let Action::WaitFor { condition, timeout_ms } = &envelope.action {
                    let deadline = Instant::now() + Duration::from_millis(*timeout_ms);
                    return self.wait_condition(&mut engine, condition, deadline, &output).await;
                }
                if let Action::ObserveView { view } = &envelope.action {
                    let view = crate::image_view::BoundView::resolve(view, self.compositor_pid, &output, (engine.width, engine.height)).await?;
                    let result = async {
                        let image = engine.observe_frame(capture::FrameRule::stable(1, None), self.compositor_pid, None, Some(view.clone())).await?;
                        self.check_observation_context(&mut engine).await?;
                        view.verify(self.compositor_pid, &output).await?;
                        Ok::<_, anyhow::Error>(image)
                    }.await;
                    if result.is_err() {
                        self.invalidate_observation(&mut engine);
                    }
                    return result;
                }
                if let Action::ObserveWindow { window } = &envelope.action {
                    let window = crate::element::find_window(self.compositor_pid, window, &output).await?;
                    let mut image = engine.observe(1, None, self.compositor_pid, None).await?;
                    let controls = async {
                        let controls = crate::element::observe(self.compositor_pid, window, &output).await?;
                        self.check_observation_context(&mut engine).await?;
                        Ok::<_, anyhow::Error>(controls)
                    }.await;
                    let (controls, elements) = match controls {
                        Ok(controls) => controls,
                        Err(error) => {
                            self.invalidate_observation(&mut engine);
                            return Err(error);
                        }
                    };
                    engine.elements = elements;
                    image["window"] = controls["window"].clone();
                    image["window_focused"] = json!(image["focused_target"]["id"] == controls["window"]["id"]);
                    image["controls"] = controls["nodes"].clone();
                    image["controls_truncated"] = controls["controls_truncated"].clone();
                    return Ok(image);
                }
                if !matches!(&envelope.action, Action::Screenshot{} | Action::WaitStable{..}){
                    let (action, mut guard) = match &envelope.action {
                        Action::ClickElement { element_ref } => {
                            let reference = engine.elements.get(element_ref).context("STALE_ELEMENT_REFERENCE")?;
                            let (action, target) = reference.resolve(self.compositor_pid, &output).await?;
                            self.check_observation_context(&mut engine).await?;
                            (action, Some(target))
                        }
                        action => {
                            let guard = if envelope.target.is_some() {engine.observation_target.clone()} else {None};
                            let mut action = action.clone();
                            if action.has_points() && let Some(view) = &engine.image_view {
                                if let Err(error) = view.verify(self.compositor_pid, &output).await {
                                    self.invalidate_observation(&mut engine);
                                    return Err(error);
                                }
                                action = view.transform.map_action(action)?;
                            }
                            (action, guard)
                        }
                    };
                    let scope_target = if let Some(scope) = &engine.scope {
                        let scoped = if action.has_points() {
                            let selected = engine.output.as_ref().context("OUTPUT_UNAVAILABLE")?;
                            let scoped = scope.pointer(self.compositor_pid, &action, selected).await?;
                            ensure!(guard.as_ref().is_none_or(|guard| *guard == scoped.window), "SCOPE_POINTER_TARGET_UNVERIFIED");
                            if guard.is_some() || action.keys().is_some_and(|keys| !keys.is_empty()) {
                                scoped.keyboard(self.compositor_pid).await?;
                                guard = Some(scoped.window.clone());
                            }
                            scoped
                        } else {
                            let observed = engine.observation_target.as_ref().context("SCOPE_KEYBOARD_TARGET_UNVERIFIED")?;
                            let scoped = scope.check(self.compositor_pid, observed, &output).await?;
                            scoped.keyboard(self.compositor_pid).await?;
                            guard = Some(scoped.window.clone());
                            scoped
                        };
                        Some(scoped)
                    } else {
                        None
                    };
                    executed.store(true,Ordering::Release);
                    let (width,height)=(engine.width,engine.height);
                    let reply=engine.worker.as_mut().unwrap().exchange(json!({"command":"execute","action":action,"width":width,"height":height,"target":guard,"scope_target":scope_target})).await?;
                    if sequence && let Some(completed) = reply["steps_completed"].as_u64() {
                        steps_completed.store(completed as usize, Ordering::Release);
                        executed.store(reply["action_executed"].as_bool().unwrap_or(true), Ordering::Release);
                    }
                    if reply["status"]=="error" {
                        let code=reply["code"].as_str().unwrap_or("INPUT_FAILED");
                        if guard.is_some() || scope_target.is_some() {
                            executed.store(reply["action_executed"].as_bool().unwrap_or(true),Ordering::Release);
                            if code.starts_with("FOCUS_GUARD") || code.starts_with("SCOPE_") {
                                self.invalidate_observation(&mut engine);
                            }
                        }
                        bail!("{code}");
                    }
                }
                let (frames, mut region) = match envelope.action {
                    Action::WaitStable { frames, region } => (frames, region),
                    _ => (1, None),
                };
                let source_view = engine.image_view.clone();
                if let Some(rectangle) = region {
                    if let Some(view) = &source_view {
                        if let Err(error) = view.verify(self.compositor_pid, &output).await {
                            self.invalidate_observation(&mut engine);
                            return Err(error);
                        }
                        region = Some(view.transform.map_region(rectangle)?);
                    } else {
                        rectangle.validate(engine.width, engine.height)?;
                    }
                }
                let result = engine.observe(frames, region, self.compositor_pid, None).await;
                if region.is_some() {
                    self.check_observation_context(&mut engine).await?;
                    if let Some(view) = &source_view
                        && let Err(error) = view.verify(self.compositor_pid, &output).await
                    {
                        self.invalidate_observation(&mut engine);
                        return Err(error);
                    }
                    if result.as_ref().is_err_and(|error| error.to_string() == "LAYOUT_CHANGED") {
                        self.invalidate_observation(&mut engine);
                    }
                }
                result
            }=>value,
        };
        let result = if *self.paused.borrow() && !*self.stop.borrow() {
            self.invalidate_observation(&mut engine);
            Err(anyhow::anyhow!("ACTION_PAUSED"))
        } else {
            result
        };
        let executed = executed.load(Ordering::Acquire);
        let mut response = match result {
            Ok(value) => value,
            Err(error) => {
                if executed
                    || matches!(
                        error.to_string().as_str(),
                        "SCOPE_INPUT_TARGET_CHANGED"
                            | "SCOPE_KEYBOARD_TARGET_UNVERIFIED"
                            | "SCOPE_INPUT_TARGET_UNAVAILABLE"
                    )
                {
                    self.invalidate_observation(&mut engine);
                }
                let mut response =
                    json!({"status":"error","code":format!("{error:#}"),"retryable":false});
                if *stop.borrow() {
                    response["stop_reason"] = json!(*self.reason.lock().unwrap());
                }
                if let Some(cause) = engine
                    .capture
                    .as_ref()
                    .and_then(|capture| capture.permanent_error())
                {
                    response["capture_error"] = json!(cause);
                }
                response
            }
        };
        response["request_id"] = json!(envelope.request_id);
        response["action_executed"] = json!(executed);
        if sequence {
            let completed = steps_completed.load(Ordering::Acquire);
            response["steps_completed"] = json!((completed != usize::MAX).then_some(completed));
        }
        engine.retain_result(&mut response);
        engine
            .cache
            .insert(envelope.request_id, (request, response.clone()));
        self.snapshot.lock().unwrap()["observation_id"] = json!(engine.observation);
        Ok(response)
    }
}
fn status(engine: &Engine, idle_timeout: u64) -> Value {
    let actions: &[&str] = if engine.display.guidance_only {
        &[
            "screenshot",
            "observe_view",
            "observe_window",
            "guide",
            "wait",
            "wait_for",
            "wait_stable",
        ]
    } else {
        &[
            "screenshot",
            "observe_view",
            "observe_window",
            "guide",
            "wait",
            "wait_for",
            "wait_stable",
            "move",
            "click_element",
            "click",
            "double_click",
            "drag",
            "scroll",
            "keypress",
            "key_sequence",
            "type",
        ]
    };
    json!({"status":"active","owner_pid":std::process::id(),"idle_timeout_secs":idle_timeout,"output":engine.output.as_ref().map(|o|&o.name),"session_id":engine.id,"observation_id":engine.observation,"image_retention":engine.image_retention,"overlay":engine.display.overlay,"guidance_only":engine.display.guidance_only,"scope":engine.scope_spec,"capabilities":{"actions":actions,"focus_guard":!engine.display.guidance_only,"multi_output_selection":true,"clipboard":engine.clipboard_supported,"clipboard_requirements":["zwlr_data_control_manager_v1"],"runtime":"Rust","unicode":"BMP text with experimental settling delays; non-BMP rejected before input"}})
}
async fn client(shared: Arc<Shared>, socket: UnixStream) {
    let (reader, mut writer) = socket.into_split();
    let mut reader = BufReader::new(reader);
    let result = match tokio::time::timeout(Duration::from_secs(5), read_line(&mut reader)).await {
        Ok(Ok(request)) => shared.request(request).await,
        Ok(Err(error)) => Err(error),
        Err(_) => Err(anyhow::anyhow!("REQUEST_TIMEOUT")),
    };
    let response=result.unwrap_or_else(|error|json!({"status":"error","code":format!("{error:#}"),"retryable":false,"action_executed":false}));
    let _ = tokio::time::timeout(Duration::from_secs(2), write_line(&mut writer, &response)).await;
    let _ = writer.shutdown().await;
}
fn spawn_client(clients: &mut tokio::task::JoinSet<()>, shared: Arc<Shared>, socket: UnixStream) {
    // Drain ready completions in a batch before admitting more requests. The
    // owner loop also joins completions when no new connection is arriving.
    while clients.try_join_next().is_some() {}
    clients.spawn(async move {
        client(shared, socket).await;
    });
}
fn validate_start_modes(
    auto_select: bool,
    pause_on_physical_input: bool,
    display: DisplayOptions,
    scope_spec: &ScopeSpec,
) -> Result<()> {
    ensure!(
        !display.guidance_only || !auto_select,
        "GUIDANCE_REQUIRES_MANUAL_SELECTION"
    );
    ensure!(
        !display.guidance_only || !pause_on_physical_input,
        "GUIDANCE_HAS_NO_INPUT_TO_PAUSE"
    );
    scope_spec.validate()?;
    ensure!(
        scope_spec.is_empty() || !auto_select,
        "SCOPED_SESSION_REQUIRES_MANUAL_SELECTION"
    );
    Ok(())
}

pub async fn serve(
    output: Option<String>,
    auto_select: bool,
    idle_timeout: u64,
    image_retention: Option<u16>,
    pause_on_physical_input: bool,
    display: DisplayOptions,
    scope_spec: ScopeSpec,
) -> Result<()> {
    validate_start_modes(auto_select, pause_on_physical_input, display, &scope_spec)?;
    let root = runtime()?;
    let lock = Lock::acquire(&root)?;
    let compositor = Compositor::connect()?;
    let compositor_lock = Lock::for_compositor(&compositor)?;
    for name in ["ready.json", "stopped.json", "socket"] {
        let _ = std::fs::remove_file(root.join(name));
    }
    for entry in std::fs::read_dir(&root)?.flatten() {
        let name = entry.file_name();
        if name.to_string_lossy().starts_with("o-")
            && entry.path().extension().is_some_and(|v| v == "png")
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    let listener = UnixListener::bind(root.join("socket"))?;
    std::fs::set_permissions(root.join("socket"), std::fs::Permissions::from_mode(0o600))?;
    let (stop, _) = watch::channel(false);
    let (finished, _) = watch::channel(None);
    let mut engine = Engine::new(root.clone())?;
    engine.image_retention = image_retention;
    engine.display = display;
    engine.scope_spec = scope_spec;
    let shared = Arc::new(Shared {
        compositor_pid: compositor.pid,
        snapshot: StdMutex::new(json!({"status":"preparing","session_id":engine.id})),
        engine: Mutex::new(engine),
        serial: Mutex::new(()),
        last: StdMutex::new(Instant::now()),
        stop,
        finished,
        reason: StdMutex::new("normal"),
        worker_pid: AtomicU32::new(0),
        capture: StdMutex::new(None),
        paused: watch::channel(false).0,
        cancel_requested: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        portal_loss: watch::channel(false).0,
        pause_on_physical_input,
        input_activity_start: StdMutex::new(None),
    });
    let mut portal_loss = shared.portal_loss.subscribe();
    let monitor = async {
        loop {
            let hint = crate::diagnostics::locked_hint().await;
            shared.snapshot.lock().unwrap()["locked_hint"] = json!(hint);
            if hint == Some(true) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
    };
    tokio::pin!(monitor);
    let lock_signal = crate::diagnostics::lock_notification();
    tokio::pin!(lock_signal);
    let mut watching_lock = true;
    let preparing_shared = shared.clone();
    let mut preparing = tokio::spawn(async move {
        let mut engine = preparing_shared.engine.lock().await;
        ensure!(
            crate::diagnostics::locked_hint().await != Some(true),
            "SESSION_LOCKED"
        );
        if pause_on_physical_input {
            let baseline = crate::toplevel::input_activity(preparing_shared.compositor_pid)
                .await
                .context("INPUT_ACTIVITY_UNAVAILABLE")?;
            *preparing_shared.input_activity_start.lock().unwrap() = Some(baseline);
        }
        engine.prepare(&preparing_shared, output, auto_select).await
    });
    let physical_input = shared.watch_physical_input();
    tokio::pin!(physical_input);
    let mut prepared = false;
    let mut receiver = shared.stop.subscribe();
    let mut signals = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    let mut capture_tick = tokio::time::interval(Duration::from_millis(100));
    let mut clients = tokio::task::JoinSet::new();
    let serving:Result<()>=async {
    loop{
        tokio::select!{
            biased;
            result=&mut lock_signal,if prepared && watching_lock=>{
                if result.is_ok(){shared.cancel_with_reason("session locked");break;}
                watching_lock=false;
            },
            _=&mut monitor,if prepared=>{shared.cancel_with_reason("session locked");break;},
            _=&mut physical_input,if prepared && pause_on_physical_input=>{},
            _=portal_loss.changed()=>{shared.cancel_with_reason("portal session or service lost");break;},
            _=receiver.changed()=>break,
            _=capture_tick.tick()=>{
                let failed=shared.capture.lock().unwrap().as_ref().and_then(|capture|capture.upgrade()).is_some_and(|capture|capture.check().is_err());
                if failed {shared.cancel_with_reason("capture ended");break;}
            },
            _=signals.recv()=>{shared.cancel_with_reason("interrupted");break;},
            _=tokio::signal::ctrl_c()=>{shared.cancel_with_reason("interrupted");break;},
            result=&mut preparing,if !prepared=>{
                prepared=true;
                match result{
                    Ok(Ok(mut first))=>{clear_parent_death_guard()?;*shared.last.lock().unwrap()=Instant::now();first["owner_pid"]=json!(std::process::id());first["image_retention"]=json!(image_retention);first["overlay"]=json!(display.overlay);first["guidance_only"]=json!(display.guidance_only);first["pause_on_physical_input"]=json!(pause_on_physical_input);let engine=shared.engine.lock().await;first["scope"]=json!(engine.scope_spec);let mut snapshot=status(&engine,idle_timeout);snapshot["pause_on_physical_input"]=json!(pause_on_physical_input);if pause_on_physical_input{snapshot["input_activity_available"]=json!(true);}*shared.snapshot.lock().unwrap()=snapshot;publish(&root.join("ready.json"),&first)?;},
                    error=>{let engine=shared.engine.lock().await;let code=match error{Ok(Err(error))=>format!("{error:#}"),Err(error)=>format!("PREPARE_TASK_FAILED: {error}"),_=>unreachable!()};publish(&root.join("ready.json"),&json!({"status":"error","code":code,"action_executed":false,"selector_click_may_have_executed":engine.bootstrap}))?;drop(engine);shared.cancel();break;}
                }
            },
            _=clients.join_next(),if !clients.is_empty()=>{},
            socket=listener.accept()=>{let (socket,_)=socket?;spawn_client(&mut clients,shared.clone(),socket);},
            _=tick.tick()=>{
                if !prepared || shared.serial.try_lock().is_err(){*shared.last.lock().unwrap()=Instant::now();}
                if prepared && shared.last.lock().unwrap().elapsed()>Duration::from_secs(idle_timeout){shared.cancel_with_reason("idle timeout");break;}
                if let Ok(mut engine)=shared.engine.try_lock()&& let Some(worker)=engine.worker.as_mut()&& worker.child.try_wait()?.is_some(){shared.worker_pid.store(0,Ordering::Release);shared.cancel_with_reason("helper interrupted");break;}
            },
        }
    }
    Ok(())
    }.await;
    if serving.is_err() {
        shared.cancel_with_reason("owner error");
    } else {
        shared.cancel();
    }
    // Keep accepting stop/status while cleanup and its final notification are
    // pending. Closing the listener earlier leaves a gap before stopped.json.
    let finishing = async {
        if !prepared {
            preparing.abort();
            let _ = preparing.await;
        }
        let _serial = shared.serial.lock().await;
        let mut engine = shared.engine.lock().await;
        let mut errors = engine.cleanup().await;
        shared.worker_pid.store(0, Ordering::Release);
        drop(lock);
        drop(compositor_lock);
        if engine.started
            && let Err(error) = probe::notify(
                if errors.is_empty() {
                    "Computer Use has ended"
                } else {
                    "Computer Use needs attention"
                },
                if errors.is_empty() {
                    if *shared.reason.lock().unwrap() == "normal" {
                        "Desktop control has stopped."
                    } else {
                        "Task interrupted; desktop control has stopped."
                    }
                } else {
                    "Cleanup could not be verified. Check the session state."
                },
            )
            .await
        {
            errors.push(format!("END_NOTIFICATION_FAILED: {error:#}"));
        }
        let result = json!({"status":"stopped","errors":errors});
        publish(&root.join("stopped.json"), &result)?;
        shared.finished.send_replace(Some(result));
        drop(engine);
        drop(_serial);
        Ok::<(), anyhow::Error>(())
    };
    tokio::pin!(finishing);
    loop {
        tokio::select! {
            biased;
            result = &mut finishing => { result?; break; },
            _ = clients.join_next(), if !clients.is_empty() => {},
            socket = listener.accept() => {
                let (socket, _) = socket?;
                let state = shared.clone();
                spawn_client(&mut clients, state, socket);
            }
        }
    }
    drop(listener);
    let _ = std::fs::remove_file(root.join("socket"));
    let _ = tokio::time::timeout(Duration::from_secs(3), async {
        while clients.join_next().await.is_some() {}
    })
    .await;
    clients.abort_all();
    serving
}
pub async fn send(request: Value) -> Result<Value> {
    let root = runtime()?;
    let socket = match UnixStream::connect(root.join("socket")).await {
        Ok(socket) => socket,
        Err(error) => {
            if request["command"] == "stop"
                && let Ok(bytes) = std::fs::read(root.join("stopped.json"))
            {
                return Ok(serde_json::from_slice(&bytes)?);
            }
            return Err(error).context("SESSION_UNAVAILABLE");
        }
    };
    let (reader, mut writer) = socket.into_split();
    write_line(&mut writer, &request).await?;
    let timeout = if request["command"] == "wait_toplevel" {
        request["target"]["timeout"].as_u64().unwrap_or(0).min(120) + 5
    } else {
        40
    };
    tokio::time::timeout(
        Duration::from_secs(timeout),
        read_line(&mut BufReader::new(reader)),
    )
    .await
    .context("SESSION_RESPONSE_TIMEOUT")?
}
pub async fn focus_toplevel(
    target: crate::toplevel::FocusTarget,
    session_id: Option<String>,
) -> Result<Value> {
    if let Some(session_id) = session_id {
        return match send(
            json!({"command":"focus_toplevel","session_id":session_id,"target":target}),
        )
        .await
        {
            Ok(response) => Ok(response),
            Err(error) => Ok(
                json!({"status":"error","code":format!("{error:#}"),"session_id":session_id,"focus_request_may_have_executed":true,"observation_id":null,"retryable":false}),
            ),
        };
    }
    ensure!(
        crate::diagnostics::locked_hint().await != Some(true),
        "SESSION_LOCKED"
    );
    let compositor = Compositor::connect()?;
    crate::toplevel::verify_compositor(compositor.pid).await?;
    let root = runtime()?;
    if root.join("socket").exists() {
        // Never fall back after contacting an owner: its result may be uncertain.
        return send(json!({"command":"focus_toplevel","target":target})).await;
    }
    // This also rejects a preparing owner or another standalone focus operation.
    let _lock = Lock::acquire(&root)?;
    let _compositor_lock = Lock::for_compositor(&compositor)?;
    Ok(crate::toplevel::focus(&target, None, None, compositor.pid).await)
}
struct Owner {
    child: Child,
    keep: bool,
}
impl std::ops::Deref for Owner {
    type Target = Child;
    fn deref(&self) -> &Child {
        &self.child
    }
}
impl std::ops::DerefMut for Owner {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.child
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        if !self.keep
            && let Some(pid) = self.child.id()
        {
            let _ = unsafe { libc::kill(pid as i32, libc::SIGTERM) };
        }
    }
}
pub async fn act_latest(action: Value) -> Result<Value> {
    let action: Action = serde_json::from_value(action)?;
    action.validate()?;
    let status = send(json!({"command":"status"})).await?;
    ensure!(status["status"] == "active", "SESSION_NOT_ACTIVE");
    let envelope = json!({"action": action, "request_id":token("req")?, "session_id":status["session_id"], "observation_id":status["observation_id"]});
    let mut result = send(envelope.clone()).await?;
    result["resolved_envelope"] = envelope;
    Ok(result)
}

pub async fn start(
    output: Option<String>,
    auto_select: bool,
    idle_timeout: u64,
    image_retention: Option<u16>,
    pause_on_physical_input: bool,
    display: DisplayOptions,
    scope_spec: ScopeSpec,
) -> Result<Value> {
    validate_start_modes(auto_select, pause_on_physical_input, display, &scope_spec)?;
    let root = runtime()?;
    if root.join("socket").exists()
        && let Ok(status) = send(json!({"command":"status"})).await
    {
        ensure!(
            image_retention.is_none() || status["image_retention"] == json!(image_retention),
            "ACTIVE_RETENTION_MISMATCH"
        );
        ensure!(
            !pause_on_physical_input || status["pause_on_physical_input"] == true,
            "ACTIVE_INPUT_ACTIVITY_MISMATCH"
        );
        ensure!(
            !display.overlay || status["overlay"] == true,
            "ACTIVE_OVERLAY_MISMATCH"
        );
        ensure!(
            !display.guidance_only || status["guidance_only"] == true,
            "ACTIVE_GUIDANCE_MISMATCH"
        );
        ensure!(
            scope_spec.is_empty() || status["scope"] == json!(scope_spec),
            "ACTIVE_SCOPE_MISMATCH"
        );
        return Ok(status);
    }
    let _ = std::fs::remove_file(root.join("ready.json"));
    let mut command = Command::new(std::env::current_exe()?);
    command.args(["serve", "--idle-timeout", &idle_timeout.to_string()]);
    for app in &scope_spec.app_ids {
        command.arg(format!("--allow-app-id={app}"));
    }
    for window in &scope_spec.windows {
        let value = window.pid.map_or_else(
            || window.id.to_string(),
            |pid| format!("{}:{pid}", window.id),
        );
        command.args(["--allow-window", &value]);
    }
    if display.overlay {
        command.arg("--overlay");
    }
    if display.guidance_only {
        command.arg("--guidance-only");
    }
    if pause_on_physical_input {
        command.arg("--pause-on-physical-input");
    }
    if let Some(count) = image_retention {
        command.args(["--image-retention", &count.to_string()]);
    }
    if let Some(output) = output {
        command.args(["--output", &output]);
    }
    if auto_select {
        command.arg("--auto-select-output");
    }
    configure_child_lifetime(&mut command, true);
    let child = command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(false)
        .spawn()?;
    let mut owner = Owner { child, keep: false };
    let deadline = Instant::now() + Duration::from_secs(75);
    loop {
        if let Ok(bytes) = std::fs::read(root.join("ready.json")) {
            let value: Value = serde_json::from_slice(&bytes)?;
            if value["status"] == "ready" {
                owner.keep = true;
                return Ok(value);
            }
            let _ = tokio::time::timeout(Duration::from_secs(8), owner.wait()).await;
            return Ok(value);
        }
        ensure!(owner.try_wait()?.is_none(), "SESSION_START_FAILED");
        if Instant::now() >= deadline {
            if let Some(pid) = owner.id() {
                let _ = unsafe { libc::kill(pid as i32, libc::SIGTERM) };
            }
            if tokio::time::timeout(Duration::from_secs(8), owner.wait())
                .await
                .is_err()
            {
                owner.kill().await?;
                owner.wait().await?;
            }
            bail!("SESSION_START_TIMEOUT");
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_modes_refuse_unscoped_selector_input() {
        let guidance = DisplayOptions {
            guidance_only: true,
            overlay: false,
        };
        let scope = ScopeSpec {
            app_ids: vec!["example.editor".into()],
            windows: vec![],
        };
        assert_eq!(
            validate_start_modes(true, false, guidance, &ScopeSpec::default())
                .unwrap_err()
                .to_string(),
            "GUIDANCE_REQUIRES_MANUAL_SELECTION"
        );
        assert_eq!(
            validate_start_modes(true, false, DisplayOptions::default(), &scope)
                .unwrap_err()
                .to_string(),
            "SCOPED_SESSION_REQUIRES_MANUAL_SELECTION"
        );
        assert!(validate_start_modes(false, false, DisplayOptions::default(), &scope).is_ok());
    }

    fn directory() -> PathBuf {
        let path = std::env::temp_dir().join(token("wf-rust-unit-").unwrap());
        std::fs::create_dir(&path).unwrap();
        path
    }
    fn test_shared(root: &Path) -> Arc<Shared> {
        let (stop, _) = watch::channel(false);
        let (finished, _) = watch::channel(None);
        Arc::new(Shared {
            compositor_pid: std::process::id() as libc::pid_t,
            engine: Mutex::new(Engine::new(root.to_owned()).unwrap()),
            serial: Mutex::new(()),
            snapshot: StdMutex::new(json!({"status":"active"})),
            last: StdMutex::new(Instant::now()),
            stop,
            finished,
            reason: StdMutex::new("normal"),
            worker_pid: AtomicU32::new(0),
            capture: StdMutex::new(None),
            paused: watch::channel(false).0,
            cancel_requested: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            portal_loss: watch::channel(false).0,
            pause_on_physical_input: false,
            input_activity_start: StdMutex::new(None),
        })
    }
    #[tokio::test]
    async fn completed_status_connections_do_not_accumulate() {
        let root = directory();
        let shared = test_shared(&root);
        let mut clients = tokio::task::JoinSet::new();
        tokio::time::timeout(Duration::from_secs(5), async {
            for _ in 0..2_000 {
                let (mut socket, server) = UnixStream::pair().unwrap();
                spawn_client(&mut clients, shared.clone(), server);
                write_line(&mut socket, &json!({"command":"status"}))
                    .await
                    .unwrap();
                let response = read_line(&mut BufReader::new(socket)).await.unwrap();
                assert_eq!(response["status"], "active");
                tokio::task::yield_now().await;
                assert!(clients.len() <= 2, "completed requests were retained");
            }
            while clients.join_next().await.is_some() {}
        })
        .await
        .unwrap();
        assert!(!*shared.stop.borrow());
        assert!(clients.is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn exclusive_lock_releases_on_drop() {
        let root = directory();
        let first = Lock::acquire(&root).unwrap();
        assert!(Lock::acquire(&root).is_err());
        drop(first);
        assert!(Lock::acquire(&root).is_ok());
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn published_metadata_is_private_and_complete() {
        let root = directory();
        let path = root.join("ready.json");
        publish(&path, &json!({"status":"ready"})).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
        assert_eq!(
            serde_json::from_slice::<Value>(&std::fs::read(path).unwrap()).unwrap()["status"],
            "ready"
        );
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1);
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn envelope_rejects_unknown_fields() {
        let request = json!({"request_id":"r","session_id":"s","action":{"type":"screenshot"},"shell":"not permitted"});
        assert!(serde_json::from_value::<Envelope>(request).is_err());
    }
    #[tokio::test]
    async fn socket_stop_bypasses_action_lock_and_waits_for_cleanup() {
        let root = directory();
        let engine = Engine::new(root.clone()).unwrap();
        let (stop, _) = watch::channel(false);
        let (finished, _) = watch::channel(None);
        let shared = Arc::new(Shared {
            compositor_pid: std::process::id() as libc::pid_t,
            engine: Mutex::new(engine),
            serial: Mutex::new(()),
            snapshot: StdMutex::new(json!({"status":"active"})),
            last: StdMutex::new(Instant::now()),
            stop,
            finished,
            reason: StdMutex::new("normal"),
            worker_pid: AtomicU32::new(0),
            capture: StdMutex::new(None),
            paused: watch::channel(false).0,
            cancel_requested: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            portal_loss: watch::channel(false).0,
            pause_on_physical_input: false,
            input_activity_start: StdMutex::new(None),
        });
        assert!(
            shared
                .request(json!({"command":"stop","extra":true}))
                .await
                .is_err()
        );
        assert!(!*shared.stop.borrow());
        let _gate = shared.serial.lock().await;
        let listener = UnixListener::bind(root.join("test.socket")).unwrap();
        let server_state = shared.clone();
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            client(server_state, socket).await;
        });
        let mut socket = UnixStream::connect(root.join("test.socket")).await.unwrap();
        write_line(&mut socket, &json!({"command":"stop"}))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(1), async {
            while !*shared.stop.borrow() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(!server.is_finished());
        let expected = json!({"status":"stopped","errors":[]});
        shared.finished.send_replace(Some(expected.clone()));
        let result = tokio::time::timeout(
            Duration::from_secs(1),
            read_line(&mut BufReader::new(socket)),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(result, expected);
        server.await.unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }
}

fn validate_mapping(
    outputs: &std::collections::BTreeMap<u32, Output>,
    selected: &Output,
    pointer_version: u32,
) -> Result<()> {
    ensure!(
        outputs
            .values()
            .filter(|other| other.position == selected.position && other.size == selected.size)
            .count()
            == 1,
        "AMBIGUOUS_OUTPUT_GEOMETRY"
    );
    if outputs.len() > 1 {
        ensure!(pointer_version >= 2, "OUTPUT_BINDING_UNAVAILABLE");
    }
    ensure!(
        selected.scale == 1 && selected.transform == 0,
        "UNSUPPORTED_OUTPUT_TRANSFORM_OR_SCALE"
    );
    Ok(())
}
#[cfg(test)]
mod mapping_tests {
    use super::*;
    #[test]
    fn selected_output_requires_unambiguous_geometry_and_binding() {
        let first = Output {
            name: "A".into(),
            position: (0, 0),
            size: (1920, 1080),
            scale: 1,
            transform: 0,
        };
        let second = Output {
            name: "B".into(),
            position: (1920, 0),
            ..first.clone()
        };
        let mut outputs =
            std::collections::BTreeMap::from([(1, first.clone()), (2, second.clone())]);
        assert!(validate_mapping(&outputs, &second, 2).is_ok());
        assert_eq!(
            validate_mapping(&outputs, &second, 1)
                .unwrap_err()
                .to_string(),
            "OUTPUT_BINDING_UNAVAILABLE"
        );
        outputs.get_mut(&1).unwrap().position = (1920, 0);
        assert_eq!(
            validate_mapping(&outputs, &second, 2)
                .unwrap_err()
                .to_string(),
            "AMBIGUOUS_OUTPUT_GEOMETRY"
        );
        let mut only = std::collections::BTreeMap::from([(1, first)]);
        let rotated = only.get_mut(&1).unwrap();
        rotated.transform = 1;
        assert!(validate_mapping(&only, &only[&1], 2).is_err());
    }
}

/// Isolate the owner from launcher process-group cleanup. Both owner (until
/// ready) and worker are terminated by the kernel if their creating parent dies.
fn configure_child_lifetime(command: &mut Command, detach: bool) {
    let parent = std::process::id() as libc::pid_t;
    // SAFETY: this post-fork closure performs only async-signal-safe system
    // calls and constructs OS errors without allocating. No locks are used.
    unsafe {
        command.pre_exec(move || {
            if detach && libc::setsid() < 0 {
                return Err(std::io::Error::last_os_error());
            }
            if libc::prctl(
                libc::PR_SET_PDEATHSIG,
                libc::SIGTERM as libc::c_ulong,
                0 as libc::c_ulong,
                0 as libc::c_ulong,
                0 as libc::c_ulong,
            ) < 0
            {
                return Err(std::io::Error::last_os_error());
            }
            if libc::getppid() != parent {
                return Err(std::io::Error::from_raw_os_error(libc::ECANCELED));
            }
            Ok(())
        });
    }
}
fn clear_parent_death_guard() -> Result<()> {
    // serve runs on the main block_on thread which inherited the guard at exec.
    ensure!(
        unsafe {
            libc::prctl(
                libc::PR_SET_PDEATHSIG,
                0 as libc::c_ulong,
                0 as libc::c_ulong,
                0 as libc::c_ulong,
                0 as libc::c_ulong,
            )
        } == 0,
        "START_HANDOFF_FAILED"
    );
    Ok(())
}
