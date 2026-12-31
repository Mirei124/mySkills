//! Optional, input-transparent layer-shell status and target overlay.
use crate::{
    action::Region,
    desktop::{Desktop, Output, State},
};
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    io::Write,
    os::fd::{AsFd, FromRawFd},
    sync::{Arc, Mutex},
};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    protocol::{wl_buffer, wl_compositor, wl_region, wl_shm, wl_shm_pool, wl_surface},
};
use wayland_protocols_wlr::layer_shell::v1::client::{zwlr_layer_shell_v1, zwlr_layer_surface_v1};

delegate_noop!(State: ignore wl_buffer::WlBuffer);
delegate_noop!(State: ignore wl_compositor::WlCompositor);
delegate_noop!(State: ignore wl_region::WlRegion);
delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
delegate_noop!(State: ignore wl_surface::WlSurface);
delegate_noop!(State: ignore zwlr_layer_shell_v1::ZwlrLayerShellV1);

#[derive(Default)]
struct SurfaceConfig {
    dimensions: Option<(u32, u32)>,
    closed: bool,
}

impl Dispatch<zwlr_layer_surface_v1::ZwlrLayerSurfaceV1, Arc<Mutex<SurfaceConfig>>> for State {
    fn event(
        _: &mut Self,
        surface: &zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        config: &Arc<Mutex<SurfaceConfig>>,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let mut config = config.lock().unwrap();
        match event {
            zwlr_layer_surface_v1::Event::Configure {
                serial,
                width,
                height,
            } => {
                surface.ack_configure(serial);
                config.dimensions = Some((width, height));
            }
            zwlr_layer_surface_v1::Event::Closed => config.closed = true,
            _ => {}
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum DisplayState {
    Active,
    Paused,
    Guidance,
}

impl DisplayState {
    fn style(self) -> (&'static str, u32) {
        match self {
            Self::Active => ("ACTIVE", 0xff157f65),
            Self::Paused => ("PAUSED", 0xff995410),
            Self::Guidance => ("GUIDE", 0xff1268a5),
        }
    }
}

pub(crate) struct Overlay {
    desktop: Desktop,
    shm: wl_shm::WlShm,
    surface: wl_surface::WlSurface,
    layer: zwlr_layer_surface_v1::ZwlrLayerSurfaceV1,
    config: Arc<Mutex<SurfaceConfig>>,
    output_size: (u32, u32),
    buffer: Option<wl_buffer::WlBuffer>,
}

impl Overlay {
    pub fn open(output: &Output, display: DisplayState) -> Result<Self> {
        let mut desktop = Desktop::connect()?;
        let (id, selected) = desktop.select(Some(&output.name))?;
        ensure!(selected == *output, "LAYOUT_CHANGED");
        let compositor = desktop
            .global::<wl_compositor::WlCompositor>(4)
            .context("OVERLAY_COMPOSITOR_UNAVAILABLE")?;
        let shm = desktop
            .global::<wl_shm::WlShm>(1)
            .context("OVERLAY_SHM_UNAVAILABLE")?;
        let shell = desktop
            .global::<zwlr_layer_shell_v1::ZwlrLayerShellV1>(1)
            .context("LAYER_SHELL_UNAVAILABLE")?;
        let queue = desktop.queue.handle();
        let surface = compositor.create_surface(&queue, ());
        let pass_through = compositor.create_region(&queue, ());
        surface.set_input_region(Some(&pass_through));
        pass_through.destroy();
        let config = Arc::<Mutex<SurfaceConfig>>::default();
        let layer = shell.get_layer_surface(
            &surface,
            desktop.handles.get(&id),
            zwlr_layer_shell_v1::Layer::Overlay,
            "wayfire-computer-use-guidance".into(),
            &queue,
            config.clone(),
        );
        use zwlr_layer_surface_v1::{Anchor, KeyboardInteractivity};
        layer.set_anchor(Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right);
        layer.set_size(0, 0);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        surface.commit();
        desktop.refresh().context("OVERLAY_CONFIGURE_FAILED")?;
        let (width, height) = selected.size;
        ensure!(width > 0 && height > 0, "OVERLAY_SIZE_UNSUPPORTED");
        let mut overlay = Self {
            desktop,
            shm,
            surface,
            layer,
            config,
            output_size: (width as u32, height as u32),
            buffer: None,
        };
        overlay.render(display, None)?;
        Ok(overlay)
    }

    pub fn render(&mut self, display: DisplayState, target: Option<Region>) -> Result<()> {
        let (width, height) = self.output_size;
        {
            let config = self.config.lock().unwrap();
            ensure!(
                !config.closed && config.dimensions == Some((width, height)),
                "OVERLAY_LAYOUT_CHANGED"
            );
        }
        if let Some(target) = target {
            target.validate(width, height)?;
        }
        let length = u64::from(width) * u64::from(height) * 4;
        ensure!(length <= i32::MAX as u64, "OVERLAY_SIZE_UNSUPPORTED");
        let mut pixels = vec![0u32; length as usize / 4];
        let (label, color) = display.style();
        let mut put = |x: u32, y: u32, pixel: u32| {
            if x < width && y < height {
                pixels[(y as usize * width as usize) + x as usize] = pixel;
            }
        };
        let badge_width = 20 + 12 * label.len() as u32;
        for y in 12..44 {
            for x in 12..12 + badge_width {
                put(x, y, color);
            }
        }
        for (index, letter) in label.bytes().enumerate() {
            for (line, row) in glyph(letter).into_iter().enumerate() {
                for bit in 0..5 {
                    if row & (1 << (4 - bit)) != 0 {
                        for dy in 0..2 {
                            for dx in 0..2 {
                                put(
                                    22 + 12 * index as u32 + 2 * bit + dx,
                                    20 + 2 * line as u32 + dy,
                                    0xffffffff,
                                );
                            }
                        }
                    }
                }
            }
        }
        if let Some(region) = target {
            let end_x = region.x + region.width;
            let end_y = region.y + region.height;
            for y in region.y..end_y {
                for x in [
                    region.x,
                    (region.x + 1).min(end_x - 1),
                    end_x - 1,
                    end_x.saturating_sub(2).max(region.x),
                ] {
                    put(x, y, 0xffffdb50);
                }
            }
            for x in region.x..end_x {
                for y in [
                    region.y,
                    (region.y + 1).min(end_y - 1),
                    end_y - 1,
                    end_y.saturating_sub(2).max(region.y),
                ] {
                    put(x, y, 0xffffdb50);
                }
            }
        }
        // SAFETY: memfd_create owns a new anonymous descriptor. Its bytes are
        // immutable after commit and each frame uses separate backing memory.
        let fd = unsafe { libc::memfd_create(c"wayfire-guidance".as_ptr(), libc::MFD_CLOEXEC) };
        ensure!(fd >= 0, "OVERLAY_BUFFER_UNAVAILABLE");
        let mut file = unsafe { File::from_raw_fd(fd) };
        let bytes =
            unsafe { std::slice::from_raw_parts(pixels.as_ptr().cast::<u8>(), length as usize) };
        file.write_all(bytes)
            .context("OVERLAY_BUFFER_WRITE_FAILED")?;
        let queue = self.desktop.queue.handle();
        let pool = self
            .shm
            .create_pool(file.as_fd(), length as i32, &queue, ());
        let buffer = pool.create_buffer(
            0,
            width as i32,
            height as i32,
            (width * 4) as i32,
            wl_shm::Format::Argb8888,
            &queue,
            (),
        );
        pool.destroy();
        self.surface.attach(Some(&buffer), 0, 0);
        self.surface
            .damage_buffer(0, 0, width as i32, height as i32);
        self.surface.commit();
        if let Some(previous) = self.buffer.replace(buffer) {
            previous.destroy();
        }
        self.desktop.refresh().context("OVERLAY_UPDATE_FAILED")?;
        ensure!(!self.config.lock().unwrap().closed, "OVERLAY_CLOSED");
        Ok(())
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        if let Some(buffer) = self.buffer.take() {
            buffer.destroy();
        }
        self.layer.destroy();
        self.surface.destroy();
        let _ = self.desktop.connection.flush();
    }
}

fn glyph(letter: u8) -> [u8; 7] {
    match letter {
        b'A' => [14, 17, 17, 31, 17, 17, 17],
        b'C' => [14, 17, 16, 16, 16, 17, 14],
        b'D' => [30, 17, 17, 17, 17, 17, 30],
        b'E' => [31, 16, 16, 30, 16, 16, 31],
        b'G' => [14, 17, 16, 23, 17, 17, 15],
        b'I' => [31, 4, 4, 4, 4, 4, 31],
        b'P' => [30, 17, 17, 30, 16, 16, 16],
        b'S' => [15, 16, 16, 14, 1, 1, 30],
        b'T' => [31, 4, 4, 4, 4, 4, 4],
        b'U' => [17, 17, 17, 17, 17, 17, 14],
        b'V' => [17, 17, 17, 17, 17, 10, 4],
        _ => [0; 7],
    }
}
