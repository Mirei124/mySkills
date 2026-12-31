//! Supervised input worker in the same Rust executable; no C helper required.
use crate::{
    action::Action,
    desktop::{Compositor, Desktop, Input},
    execute, toplevel,
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::json;
use std::{
    io::{BufRead, Read, Write},
    sync::atomic::{AtomicBool, Ordering},
};
static CANCEL: AtomicBool = AtomicBool::new(false);
static PAUSED: AtomicBool = AtomicBool::new(false);
extern "C" fn cancel_signal(_: libc::c_int) {
    CANCEL.store(true, Ordering::Release);
}
extern "C" fn pause_signal(_: libc::c_int) {
    PAUSED.store(true, Ordering::Release);
}
fn input_active() -> Result<()> {
    ensure!(!CANCEL.load(Ordering::Acquire), "ACTION_CANCELLED");
    ensure!(!PAUSED.load(Ordering::Acquire), "ACTION_PAUSED");
    Ok(())
}
#[derive(Deserialize)]
#[serde(tag = "command", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Execute {
        action: Action,
        width: u32,
        height: u32,
        target: Option<toplevel::FocusTarget>,
        scope_target: Option<crate::scope::ScopedTarget>,
    },
    Layout {},
    ReleaseAll {},
    Resume {},
    Stop {},
}
fn reply(value: serde_json::Value) -> Result<()> {
    let mut out = std::io::stdout().lock();
    serde_json::to_writer(&mut out, &value)?;
    out.write_all(b"\n")?;
    out.flush()?;
    Ok(())
}
pub fn run(output: &str) -> Result<()> {
    // SAFETY: the signal handler only writes a lock-free AtomicBool and has
    // the required C ABI. It performs no allocation, I/O or unwinding.
    ensure!(
        unsafe {
            libc::signal(
                libc::SIGUSR1,
                cancel_signal as *const () as libc::sighandler_t,
            )
        } != libc::SIG_ERR,
        "SIGNAL_SETUP_FAILED"
    );
    ensure!(
        unsafe {
            libc::signal(
                libc::SIGUSR2,
                pause_signal as *const () as libc::sighandler_t,
            )
        } != libc::SIG_ERR,
        "SIGNAL_SETUP_FAILED"
    );
    let desktop = Desktop::connect()?;
    let runtime = tokio::runtime::Handle::current();
    let (id, selected) = desktop.select(Some(output))?;
    let mut input = Input::new(desktop, id)?;
    reply(json!({"status":"ready","output":selected,"layout":input.desktop.state.outputs}))?;
    let stdin = std::io::stdin();
    let mut reader = stdin.lock();
    loop {
        let mut bytes = vec![];
        let count = reader
            .by_ref()
            .take(131_073)
            .read_until(b'\n', &mut bytes)?;
        if count == 0 {
            break;
        }
        ensure!(
            count <= 131_072 && bytes.last() == Some(&b'\n'),
            "REQUEST_TOO_LARGE"
        );
        let result = (|| -> Result<serde_json::Value> {
            let request: Request =
                serde_json::from_slice(&bytes).context("INVALID_WORKER_REQUEST")?;
            match request {
                Request::Stop {} => Ok(json!({"status":"stopped"})),
                Request::ReleaseAll {} => {
                    input.release()?;
                    Ok(json!({"status":"released"}))
                }
                Request::Resume {} => {
                    ensure!(!CANCEL.load(Ordering::Acquire), "ACTION_CANCELLED");
                    PAUSED.store(false, Ordering::Release);
                    Ok(json!({"status":"resumed"}))
                }
                Request::Layout {} => {
                    let current = Desktop::connect()?;
                    Ok(json!({"status":"ok","layout":current.state.outputs}))
                }
                Request::Execute {
                    action,
                    width,
                    height,
                    target,
                    scope_target,
                } => {
                    // SIGUSR1 revokes this worker for its remaining lifetime.
                    // A queued Execute must not clear an already-delivered stop.
                    let started = std::cell::Cell::new(false);
                    let compositor_pid = (target.is_some() || scope_target.is_some())
                        .then(|| {
                            Compositor::from_connection(input.desktop.connection.clone())
                                .map(|compositor| compositor.pid)
                                .context("FOCUS_GUARD_UNAVAILABLE")
                        })
                        .transpose();
                    let connected_pid = || -> Result<libc::pid_t> {
                        compositor_pid
                            .as_ref()
                            .map_err(|error| anyhow::anyhow!("{error:#}"))?
                            .context("FOCUS_GUARD_UNAVAILABLE")
                    };
                    let guard = |may_send| {
                        if let Some(target) = &target {
                            let pid = connected_pid()?;
                            if let Some(scope) = &scope_target {
                                runtime.block_on(scope.keyboard(pid))?;
                            } else {
                                let focused = runtime
                                    .block_on(toplevel::focused_target(pid, output))
                                    .context("FOCUS_GUARD_REJECTED")?;
                                ensure!(focused == *target, "FOCUS_GUARD_TARGET_MISMATCH");
                            }
                        }
                        if may_send {
                            started.set(true);
                        }
                        Ok(())
                    };
                    let pointer = |point: &crate::action::Point, at_cursor, may_send| {
                        if let Some(scope) = &scope_target {
                            runtime.block_on(scope.pointer(
                                connected_pid()?,
                                point,
                                &selected,
                                at_cursor,
                            ))?;
                        }
                        if may_send {
                            started.set(true);
                        }
                        Ok(())
                    };
                    let completed_steps = std::cell::Cell::new(0);
                    let result = execute::execute(
                        &mut input,
                        &action,
                        width,
                        height,
                        execute::Checks {
                            cancel: &input_active,
                            keyboard: &guard,
                            pointer: &pointer,
                            completed_steps: &completed_steps,
                        },
                    );
                    let mut response = match result {
                        Ok(()) => json!({"status":"ok"}),
                        Err(error) => json!({"status":"error","code":format!("{error:#}")}),
                    };
                    let sequence = matches!(action, Action::KeySequence { .. });
                    if target.is_some() || scope_target.is_some() || sequence {
                        response["action_executed"] = json!(started.get());
                    }
                    if sequence {
                        response["steps_completed"] = json!(completed_steps.get());
                    }
                    Ok(response)
                }
            }
        })();
        let stop = result.as_ref().is_ok_and(|v| v["status"] == "stopped");
        match result {
            Ok(value) => reply(value)?,
            Err(error) => reply(json!({"status":"error","code":format!("{error:#}")}))?,
        }
        if stop {
            break;
        }
    }
    input.release()?;
    Ok(())
}
