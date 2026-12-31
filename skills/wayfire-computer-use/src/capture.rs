use crate::action::Region;
use anyhow::{Context, Result, bail, ensure};
use pipewire::{self as pw, properties::properties, spa};
use std::{
    fs::OpenOptions,
    io::{BufReader, BufWriter},
    os::{fd::OwnedFd, unix::fs::OpenOptionsExt},
    path::Path,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Clone)]
struct Frame {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    received: Instant,
    pts: Option<i64>,
}
#[derive(Default)]
struct Shared {
    frame: Option<Arc<Frame>>,
    error: Option<String>,
    stability: Option<Stability>,
}

#[derive(Default)]
struct FrameQueue {
    state: Mutex<Shared>,
    changed: Condvar,
}

impl FrameQueue {
    fn fail(&self, code: String) {
        self.state.lock().unwrap().error = Some(code);
        self.changed.notify_all();
    }
}

pub(crate) struct FrameRule {
    pub frames: u8,
    pub region: Option<Region>,
    pub change: Option<PixelReference>,
}

impl FrameRule {
    pub fn stable(frames: u8, region: Option<Region>) -> Self {
        Self {
            frames,
            region,
            change: None,
        }
    }
}

pub(crate) struct PixelReference {
    source: (u32, u32),
    view: Option<crate::image_view::Transform>,
    region: Region,
    pixels: Vec<u8>,
}

impl PixelReference {
    pub fn read(
        path: &Path,
        region: Region,
        source: (u32, u32),
        view: Option<crate::image_view::Transform>,
    ) -> Result<Self> {
        let dimensions = view.map_or(source, |view| view.dimensions());
        region.validate(dimensions.0, dimensions.1)?;
        let decoder = png::Decoder::new(BufReader::new(
            std::fs::File::open(path).context("OBSERVATION_IMAGE_UNAVAILABLE")?,
        ));
        let mut reader = decoder.read_info()?;
        let info = reader.info();
        ensure!(
            (info.width, info.height) == dimensions
                && info.color_type == png::ColorType::Rgb
                && info.bit_depth == png::BitDepth::Eight,
            "OBSERVATION_IMAGE_UNAVAILABLE"
        );
        let mut decoded = vec![
            0;
            reader
                .output_buffer_size()
                .context("OBSERVATION_IMAGE_UNAVAILABLE")?
        ];
        reader.next_frame(&mut decoded)?;
        let mut pixels = Vec::with_capacity(region.width as usize * region.height as usize * 3);
        for y in region.y..region.y + region.height {
            let start = (y as usize * dimensions.0 as usize + region.x as usize) * 3;
            pixels.extend_from_slice(&decoded[start..start + region.width as usize * 3]);
        }
        Ok(Self {
            source,
            view,
            region,
            pixels,
        })
    }

    fn differs(&self, frame: &Frame) -> Option<bool> {
        if self.source != (frame.width, frame.height) {
            return None;
        }
        let mut expected = self.pixels.chunks_exact(3);
        for y in self.region.y..self.region.y + self.region.height {
            for x in self.region.x..self.region.x + self.region.width {
                let (x, y) = self.view.map_or((x, y), |view| view.source_point(x, y));
                let offset = (y as usize * frame.width as usize + x as usize) * 3;
                if expected.next()? != &frame.pixels[offset..offset + 3] {
                    return Some(true);
                }
            }
        }
        Some(false)
    }
}

struct Stability {
    started: Instant,
    after: i64,
    required: u8,
    count: u8,
    matched: Option<Arc<Frame>>,
    missing_timestamp: bool,
    region: Option<Region>,
    last_region_frame: Option<Arc<Frame>>,
    invalid_region: bool,
    change: Option<PixelReference>,
}

impl Stability {
    fn record(&mut self, frame: &Arc<Frame>, previous: Option<&Frame>) {
        if self.matched.is_some() || frame.received < self.started {
            return;
        }
        let Some(pts) = frame.pts else {
            self.missing_timestamp = true;
            return;
        };
        if pts < self.after {
            self.count = 0;
            return;
        }
        if let Some(reference) = &self.change {
            match reference.differs(frame) {
                Some(true) => self.matched = Some(frame.clone()),
                Some(false) => {}
                None => self.invalid_region = true,
            }
            return;
        }
        if let Some(region) = self.region {
            if region.validate(frame.width, frame.height).is_err() {
                self.invalid_region = true;
                return;
            }
            let last = self.last_region_frame.as_deref();
            if last.is_some_and(|last| last.pts >= Some(pts)) {
                return;
            }
            self.count = if last.is_some_and(|last| region_identical(region, last, frame)) {
                self.count + 1
            } else {
                1
            };
            self.last_region_frame = Some(frame.clone());
            if self.count == self.required {
                self.matched = Some(frame.clone());
            }
            return;
        }
        let identical = previous.is_some_and(|p| {
            p.width == frame.width && p.height == frame.height && p.pixels == frame.pixels
        });
        if !identical {
            self.count = 0;
        }
        if previous.is_some_and(|p| p.pts == Some(pts)) {
            return;
        }
        self.count += 1;
        if self.count == self.required {
            self.matched = Some(frame.clone());
        }
    }
}
fn region_identical(region: Region, first: &Frame, second: &Frame) -> bool {
    if (first.width, first.height) != (second.width, second.height) {
        return false;
    }
    let stride = first.width as usize * 3;
    let left = region.x as usize * 3;
    let right = left + region.width as usize * 3;
    (region.y..region.y + region.height).all(|row| {
        let start = row as usize * stride;
        first.pixels[start + left..start + right] == second.pixels[start + left..start + right]
    })
}

pub struct Capture {
    shared: Arc<FrameQueue>,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
    output_gate: Mutex<()>,
    paused: AtomicBool,
}
struct Data {
    streaming: bool,
    format: spa::param::video::VideoInfoRaw,
    shared: Arc<FrameQueue>,
}
pub fn monotonic_ns() -> i64 {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: a writable timespec is provided for a constant valid clock ID.
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time) } != 0 {
        return -1;
    }
    time.tv_sec
        .saturating_mul(1_000_000_000)
        .saturating_add(time.tv_nsec)
}
impl Capture {
    pub fn new(fd: OwnedFd, node: u32) -> Self {
        let shared = Arc::new(FrameQueue::default());
        let stop = Arc::new(AtomicBool::new(false));
        let worker_shared = shared.clone();
        let worker_stop = stop.clone();
        let thread = thread::spawn(move || {
            if let Err(error) = run(fd, node, worker_shared.clone(), worker_stop) {
                worker_shared.fail(error.to_string());
            }
        });
        Self {
            shared,
            stop,
            thread: Some(thread),
            output_gate: Mutex::new(()),
            paused: AtomicBool::new(false),
        }
    }
    pub fn permanent_error(&self) -> Option<String> {
        self.shared.state.lock().unwrap().error.clone()
    }

    pub fn check(&self) -> Result<()> {
        ensure!(!self.stop.load(Ordering::Acquire), "CAPTURE_ENDED");
        if let Some(error) = self.permanent_error() {
            bail!("{error}");
        }
        Ok(())
    }
    pub fn cancel(&self) {
        let _state = self.shared.state.lock().unwrap();
        self.stop.store(true, Ordering::Release);
        self.shared.changed.notify_all();
    }
    pub fn set_paused(&self, paused: bool) {
        let _state = self.shared.state.lock().unwrap();
        self.paused.store(paused, Ordering::Release);
        self.shared.changed.notify_all();
    }

    fn check_wait(&self) -> Result<()> {
        ensure!(!self.stop.load(Ordering::Acquire), "ACTION_CANCELLED");
        ensure!(!self.paused.load(Ordering::Acquire), "ACTION_PAUSED");
        Ok(())
    }

    pub fn synchronize(&self) {
        drop(self.output_gate.lock().unwrap());
    }
    pub fn observe(&self, path: &Path, after: i64) -> Result<(u32, u32)> {
        self.observe_stable(path, after, 1)
    }
    pub fn observe_stable(&self, path: &Path, after: i64, required: u8) -> Result<(u32, u32)> {
        self.observe_until(path, after, FrameRule::stable(required, None), None, None)
            .map(|(width, height, _)| (width, height))
    }

    pub fn observe_until(
        &self,
        path: &Path,
        after: i64,
        rule: FrameRule,
        view: Option<crate::image_view::Transform>,
        deadline: Option<Instant>,
    ) -> Result<(u32, u32, (Duration, Duration))> {
        ensure!(after >= 0, "CLOCK_UNAVAILABLE");
        let started = Instant::now();
        let wait_for_condition = rule.frames > 1 || rule.change.is_some();
        if wait_for_condition {
            let mut shared = self.shared.state.lock().unwrap();
            ensure!(shared.stability.is_none(), "STABILITY_WAIT_IN_PROGRESS");
            shared.stability = Some(Stability {
                started,
                after,
                required: rule.frames,
                count: 0,
                matched: None,
                missing_timestamp: false,
                region: rule.region,
                last_region_frame: None,
                invalid_region: false,
                change: rule.change,
            });
        }
        let frame = self.wait_frame(started, after, wait_for_condition, deadline);
        if wait_for_condition {
            self.shared.state.lock().unwrap().stability = None;
        }
        let frame = frame?;
        let waited = started.elapsed();
        let _gate = self.output_gate.lock().unwrap();
        self.check_wait()?;
        ensure!(
            deadline.is_none_or(|deadline| Instant::now() < deadline),
            "UI_WAIT_TIMEOUT"
        );
        let encoding = Instant::now();
        let dimensions = (frame.width, frame.height);
        if let Some(view) = view {
            let (width, height) = view.dimensions();
            let pixels = view.pixels(dimensions, &frame.pixels)?;
            write_png(path, width, height, &pixels)?;
        } else {
            write_png(path, frame.width, frame.height, &frame.pixels)?;
        }
        let encoded = encoding.elapsed();
        ensure!(
            deadline.is_none_or(|deadline| Instant::now() < deadline),
            "UI_WAIT_TIMEOUT"
        );
        Ok((frame.width, frame.height, (waited, encoded)))
    }

    fn wait_frame(
        &self,
        started: Instant,
        after: i64,
        stable: bool,
        deadline: Option<Instant>,
    ) -> Result<Arc<Frame>> {
        let end = deadline.unwrap_or(started + Duration::from_secs(8));
        let timeout_code = if deadline.is_some() {
            "UI_WAIT_TIMEOUT"
        } else {
            "CAPTURE_TIMEOUT"
        };
        let mut state = self.shared.state.lock().unwrap();
        loop {
            self.check_wait()?;
            ensure!(Instant::now() < end, "{timeout_code}");
            if let Some(error) = &state.error {
                bail!("{error}");
            }
            if stable {
                let run = state.stability.as_ref().context("STABILITY_WAIT_ENDED")?;
                ensure!(!run.invalid_region, "LAYOUT_CHANGED");
                ensure!(!run.missing_timestamp, "FRAME_TIMESTAMP_UNAVAILABLE");
                if let Some(frame) = &run.matched {
                    return Ok(frame.clone());
                }
            } else if let Some(frame) = &state.frame
                && frame.received >= started
                && frame.pts.context("FRAME_TIMESTAMP_UNAVAILABLE")? >= after
            {
                return Ok(frame.clone());
            }
            (state, _) = self
                .shared
                .changed
                .wait_timeout(state, end.saturating_duration_since(Instant::now()))
                .unwrap();
        }
    }
}
impl Drop for Capture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
fn write_png(path: &Path, width: u32, height: u32, pixels: &[u8]) -> Result<()> {
    let file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(pixels)?;
    writer.finish()?;
    Ok(())
}
fn run(fd: OwnedFd, node: u32, shared: Arc<FrameQueue>, stop: Arc<AtomicBool>) -> Result<()> {
    pw::init();
    let mainloop = pw::main_loop::MainLoopRc::new(None)?;
    let context = pw::context::ContextRc::new(&mainloop, None)?;
    let core = context.connect_fd_rc(fd, None)?;
    let stream = pw::stream::StreamBox::new(
        &core,
        "wayfire-computer-use",
        properties! {*pw::keys::MEDIA_TYPE=>"Video",*pw::keys::MEDIA_CATEGORY=>"Capture",*pw::keys::MEDIA_ROLE=>"Screen"},
    )?;
    let data = Data {
        streaming: false,
        format: Default::default(),
        shared: shared.clone(),
    };
    let _listener = stream
        .add_local_listener_with_user_data(data)
        .state_changed(|_, data, _, new| {
            if matches!(new, pw::stream::StreamState::Streaming) {
                data.streaming = true;
            }
            if matches!(new, pw::stream::StreamState::Unconnected) && data.streaming {
                data.shared.fail("CAPTURE_ENDED".into());
            }
            if let pw::stream::StreamState::Error(detail) = new {
                let detail: String = detail
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(512)
                    .collect();
                data.shared.fail(format!("PIPEWIRE_STREAM_ERROR: {detail}"));
            }
        })
        .param_changed(|stream, data, id, param| {
            if id == spa::param::ParamType::Format.as_raw()
                && let Some(param) = param
            {
                if data.format.parse(param).is_err() {
                    data.shared.fail("UNSUPPORTED_FRAME_FORMAT".into());
                    return;
                }
                if let Err(error) = request_header(stream) {
                    data.shared.fail(error.to_string());
                }
            }
        })
        .process(|stream, data| {
            // SAFETY: the raw buffer comes from this stream and is returned to
            // it exactly once below. No pointers are retained after returning it.
            let raw = unsafe { stream.dequeue_raw_buffer() };
            if raw.is_null() {
                return;
            }
            let result = unsafe { copy_frame(raw, &data.format) };
            unsafe { stream.queue_raw_buffer(raw) };
            match result {
                Ok(frame) => {
                    let frame = Arc::new(frame);
                    let mut state = data.shared.state.lock().unwrap();
                    let previous = state.frame.replace(frame.clone());
                    if let Some(run) = &mut state.stability {
                        run.record(&frame, previous.as_deref());
                    }
                    data.shared.changed.notify_all();
                }
                Err(error) => data.shared.fail(error.to_string()),
            }
        })
        .register()?;
    let object = spa::pod::object!(
        spa::utils::SpaTypes::ObjectParamFormat,
        spa::param::ParamType::EnumFormat,
        spa::pod::property!(
            spa::param::format::FormatProperties::MediaType,
            Id,
            spa::param::format::MediaType::Video
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::MediaSubtype,
            Id,
            spa::param::format::MediaSubtype::Raw
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::VideoFormat,
            Choice,
            Enum,
            Id,
            spa::param::video::VideoFormat::BGRx,
            spa::param::video::VideoFormat::BGRx,
            spa::param::video::VideoFormat::BGRA,
            spa::param::video::VideoFormat::RGBx,
            spa::param::video::VideoFormat::RGBA
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::VideoSize,
            Choice,
            Range,
            Rectangle,
            spa::utils::Rectangle {
                width: 1920,
                height: 1080
            },
            spa::utils::Rectangle {
                width: 1,
                height: 1
            },
            spa::utils::Rectangle {
                width: 16384,
                height: 16384
            }
        ),
        spa::pod::property!(
            spa::param::format::FormatProperties::VideoFramerate,
            Choice,
            Range,
            Fraction,
            spa::utils::Fraction { num: 30, denom: 1 },
            spa::utils::Fraction { num: 0, denom: 1 },
            spa::utils::Fraction { num: 240, denom: 1 }
        )
    );
    let bytes = spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &spa::pod::Value::Object(object),
    )?
    .0
    .into_inner();
    let mut params = [spa::pod::Pod::from_bytes(&bytes).context("PIPEWIRE_FORMAT_FAILED")?];
    stream.connect(
        spa::utils::Direction::Input,
        Some(node),
        pw::stream::StreamFlags::AUTOCONNECT | pw::stream::StreamFlags::MAP_BUFFERS,
        &mut params,
    )?;
    while !stop.load(Ordering::Acquire) {
        mainloop.loop_().iterate(Duration::from_millis(50));
    }
    stream.disconnect()?;
    Ok(())
}
unsafe fn copy_frame(
    raw: *mut pw::sys::pw_buffer,
    format: &spa::param::video::VideoInfoRaw,
) -> Result<Frame> {
    // SAFETY: caller owns a currently dequeued stream buffer. Each foreign
    // pointer/count and mapped-byte range is checked before dereferencing.
    let buffer = unsafe { (*raw).buffer };
    ensure!(!buffer.is_null(), "EMPTY_FRAME");
    let buffer = unsafe { &*buffer };
    ensure!(
        buffer.n_datas == 1 && !buffer.datas.is_null(),
        "UNSUPPORTED_FRAME_PLANES"
    );
    let data = unsafe { &*buffer.datas };
    ensure!(
        !data.data.is_null() && !data.chunk.is_null(),
        "UNMAPPED_FRAME"
    );
    let chunk = unsafe { &*data.chunk };
    let (width, height) = (format.size().width, format.size().height);
    ensure!(
        matches!(
            format.format(),
            spa::param::video::VideoFormat::BGRx
                | spa::param::video::VideoFormat::BGRA
                | spa::param::video::VideoFormat::RGBx
                | spa::param::video::VideoFormat::RGBA
        ) && width > 0
            && height > 0,
        "UNSUPPORTED_FRAME_FORMAT"
    );
    let row = usize::try_from(width)?
        .checked_mul(4)
        .context("FRAME_TOO_LARGE")?;
    let stride = usize::try_from(chunk.stride).context("UNSUPPORTED_FRAME_STRIDE")?;
    let length = stride
        .checked_mul(height as usize - 1)
        .and_then(|v| v.checked_add(row))
        .context("FRAME_TOO_LARGE")?;
    let offset = chunk.offset as usize;
    ensure!(
        stride >= row
            && length <= chunk.size as usize
            && offset
                .checked_add(length)
                .is_some_and(|n| n <= data.maxsize as usize),
        "INVALID_FRAME_RANGE"
    );
    let bytes = unsafe { std::slice::from_raw_parts(data.data.cast::<u8>().add(offset), length) };
    let mut pixels = Vec::with_capacity(width as usize * height as usize * 3);
    for y in 0..height as usize {
        for pixel in bytes[y * stride..y * stride + row].chunks_exact(4) {
            if matches!(
                format.format(),
                spa::param::video::VideoFormat::BGRx | spa::param::video::VideoFormat::BGRA
            ) {
                pixels.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
            } else {
                pixels.extend_from_slice(&pixel[..3]);
            }
        }
    }
    let mut pts = None;
    if buffer.n_metas > 0 && !buffer.metas.is_null() {
        let metas = unsafe { std::slice::from_raw_parts(buffer.metas, buffer.n_metas as usize) };
        for meta in metas {
            if meta.type_ == spa::sys::SPA_META_Header
                && meta.size as usize >= std::mem::size_of::<spa::sys::spa_meta_header>()
                && !meta.data.is_null()
            {
                pts = Some(
                    unsafe {
                        std::ptr::read_unaligned(meta.data.cast::<spa::sys::spa_meta_header>())
                    }
                    .pts,
                );
            }
        }
    }
    Ok(Frame {
        width,
        height,
        pixels,
        received: Instant::now(),
        pts,
    })
}

fn request_header(stream: &pw::stream::Stream) -> Result<()> {
    let metadata = spa::pod::Object {
        type_: spa::sys::SPA_TYPE_OBJECT_ParamMeta,
        id: spa::sys::SPA_PARAM_Meta,
        properties: vec![
            spa::pod::Property::new(
                spa::sys::SPA_PARAM_META_type,
                spa::pod::Value::Id(spa::utils::Id(spa::sys::SPA_META_Header)),
            ),
            spa::pod::Property::new(
                spa::sys::SPA_PARAM_META_size,
                spa::pod::Value::Int(std::mem::size_of::<spa::sys::spa_meta_header>() as i32),
            ),
        ],
    };
    let bytes = spa::pod::serialize::PodSerializer::serialize(
        std::io::Cursor::new(Vec::new()),
        &spa::pod::Value::Object(metadata),
    )?
    .0
    .into_inner();
    stream.update_params(&mut [
        spa::pod::Pod::from_bytes(&bytes).context("PIPEWIRE_METADATA_FAILED")?
    ])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stability_observes_intermediate_changes_and_ignores_duplicate_timestamps() {
        let started = Instant::now();
        let mut run = Stability {
            started,
            after: 10,
            required: 3,
            count: 0,
            matched: None,
            missing_timestamp: false,
            region: None,
            last_region_frame: None,
            invalid_region: false,
            change: None,
        };
        let mut last = None;
        for (pts, pixel, expected) in [
            (9, 0, 0),
            (10, 0, 1),
            (11, 0, 2),
            (12, 1, 1),
            (13, 0, 1),
            (13, 0, 1),
            (14, 0, 2),
            (15, 0, 3),
        ] {
            let frame = Arc::new(Frame {
                received: started,
                pts: Some(pts),
                pixels: vec![pixel; 3],
                width: 1,
                height: 1,
            });
            run.record(&frame, last.as_deref());
            assert_eq!(run.count, expected);
            assert_eq!(run.matched.is_some(), expected == 3);
            last = Some(frame);
        }
    }
    #[test]
    fn regional_stability_ignores_outside_motion_and_duplicate_samples() {
        let started = Instant::now();
        let mut run = Stability {
            started,
            after: 10,
            required: 3,
            count: 0,
            matched: None,
            missing_timestamp: false,
            region: Some(Region {
                x: 1,
                y: 0,
                width: 1,
                height: 1,
            }),
            last_region_frame: None,
            invalid_region: false,
            change: None,
        };
        for (pts, outside, inside, expected) in [
            (9, 0, 0, 0),
            (10, 1, 0, 1),
            (11, 2, 0, 2),
            (11, 3, 3, 2),
            (12, 4, 4, 1),
            (13, 5, 4, 2),
            (14, 6, 4, 3),
        ] {
            let frame = Arc::new(Frame {
                received: started,
                pts: Some(pts),
                pixels: [outside; 3].into_iter().chain([inside; 3]).collect(),
                width: 2,
                height: 1,
            });
            run.record(&frame, None);
            assert_eq!(run.count, expected);
            assert_eq!(run.matched.is_some(), expected == 3);
        }
    }

    #[test]
    fn png_round_trip_preserves_rgb() {
        let path = std::env::temp_dir().join(format!(
            "wf-rgb-{}-{}.png",
            std::process::id(),
            monotonic_ns()
        ));
        write_png(&path, 1, 1, &[12, 34, 56]).unwrap();
        let decoder =
            png::Decoder::new(std::io::BufReader::new(std::fs::File::open(&path).unwrap()));
        let mut reader = decoder.read_info().unwrap();
        let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut bytes).unwrap();
        assert_eq!((info.width, info.height), (1, 1));
        assert_eq!(&bytes[..info.buffer_size()], &[12, 34, 56]);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn cancelled_capture_never_creates_an_output() {
        let capture = Capture {
            shared: Arc::new(FrameQueue::default()),
            stop: Arc::new(AtomicBool::new(false)),
            thread: None,
            output_gate: Mutex::new(()),
            paused: AtomicBool::new(false),
        };
        let path = std::env::temp_dir().join(format!(
            "wf-cancel-{}-{}.png",
            std::process::id(),
            monotonic_ns()
        ));
        capture.cancel();
        assert_eq!(capture.check().unwrap_err().to_string(), "CAPTURE_ENDED");
        assert_eq!(
            capture
                .observe(&path, monotonic_ns())
                .unwrap_err()
                .to_string(),
            "ACTION_CANCELLED"
        );
        assert!(!path.exists());
    }
    #[test]
    fn packed_frame_honors_offset_stride_and_header() {
        let mut pixels = vec![99u8; 4];
        pixels.extend_from_slice(&[30, 20, 10, 255, 60, 50, 40, 255]);
        let mut chunk = spa::sys::spa_chunk {
            offset: 4,
            size: 8,
            stride: 8,
            flags: 0,
        };
        let mut data = spa::sys::spa_data {
            type_: spa::sys::SPA_DATA_MemPtr,
            flags: 0,
            fd: -1,
            mapoffset: 0,
            maxsize: pixels.len() as u32,
            data: pixels.as_mut_ptr().cast(),
            chunk: &mut chunk,
        };
        let mut header = spa::sys::spa_meta_header {
            flags: 0,
            offset: 0,
            pts: 123456,
            dts_offset: 0,
            seq: 1,
        };
        let mut meta = spa::sys::spa_meta {
            type_: spa::sys::SPA_META_Header,
            size: std::mem::size_of_val(&header) as u32,
            data: std::ptr::from_mut(&mut header).cast(),
        };
        let mut buffer = spa::sys::spa_buffer {
            n_metas: 1,
            n_datas: 1,
            metas: &mut meta,
            datas: &mut data,
        };
        // SAFETY: this C POD has only integer and raw-pointer fields; all zero
        // values are representable, and the buffer pointer is set before use.
        let mut raw: pw::sys::pw_buffer = unsafe { std::mem::zeroed() };
        raw.buffer = &mut buffer;
        let mut format = spa::param::video::VideoInfoRaw::default();
        format.set_format(spa::param::video::VideoFormat::BGRx);
        format.set_size(spa::utils::Rectangle {
            width: 2,
            height: 1,
        });
        let frame = unsafe { copy_frame(&mut raw, &format) }.unwrap();
        assert_eq!(frame.pixels, vec![10, 20, 30, 40, 50, 60]);
        assert_eq!(frame.pts, Some(123456));
        chunk.size = 7;
        assert_eq!(chunk.size, 7);
        assert!(unsafe { copy_frame(&mut raw, &format) }.is_err());
    }
}
