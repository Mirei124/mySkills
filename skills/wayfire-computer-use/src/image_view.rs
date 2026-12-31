//! Crop and downsample an observation while retaining its output-pixel mapping.
use crate::{
    action::{Action, Region},
    element,
    toplevel::{FocusTarget, Geometry},
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::borrow::Cow;

#[derive(Debug, Clone, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ViewRequest {
    pub region: Option<Region>,
    pub window: Option<FocusTarget>,
    pub max_width: Option<u32>,
    pub max_height: Option<u32>,
}

impl ViewRequest {
    pub(crate) fn validate(&self) -> Result<()> {
        ensure!(
            self.region.is_none() || self.window.is_none(),
            "VIEW_CROP_AMBIGUOUS"
        );
        ensure!(
            self.max_width != Some(0) && self.max_height != Some(0),
            "INVALID_VIEW_SIZE"
        );
        if let Some(region) = self.region {
            region.validate(u32::MAX, u32::MAX)?;
        }
        if let Some(window) = &self.window {
            ensure!(
                window.id > 0 && window.pid != Some(0),
                "INVALID_TOPLEVEL_TARGET"
            );
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Transform {
    source: (u32, u32),
    region: Region,
    image: (u32, u32),
}

#[derive(Clone)]
pub(crate) struct BoundView {
    pub transform: Transform,
    window: Option<(FocusTarget, Geometry)>,
}

impl BoundView {
    pub async fn resolve(
        request: &ViewRequest,
        pid: libc::pid_t,
        output: &str,
        source: (u32, u32),
    ) -> Result<Self> {
        let (region, window) = if let Some(target) = &request.window {
            let view = element::find_window(pid, target, output).await?;
            ensure!(!view.minimized, "TOPLEVEL_MINIMIZED");
            let geometry = view.geometry.context("TOPLEVEL_GEOMETRY_UNAVAILABLE")?;
            let region = visible_region(&geometry, source)?;
            (
                region,
                Some((
                    FocusTarget {
                        id: view.id,
                        pid: view.pid,
                    },
                    geometry,
                )),
            )
        } else {
            (
                request.region.unwrap_or(Region {
                    x: 0,
                    y: 0,
                    width: source.0,
                    height: source.1,
                }),
                None,
            )
        };
        region.validate(source.0, source.1)?;
        let bounds = (
            request.max_width.unwrap_or(region.width).min(region.width),
            request
                .max_height
                .unwrap_or(region.height)
                .min(region.height),
        );
        let proportional_height = proportional(bounds.0, region.height, region.width);
        let image = if proportional_height <= bounds.1 {
            (bounds.0, proportional_height)
        } else {
            (
                proportional(bounds.1, region.width, region.height),
                bounds.1,
            )
        };
        Ok(Self {
            transform: Transform {
                source,
                region,
                image,
            },
            window,
        })
    }

    pub async fn verify(&self, pid: libc::pid_t, output: &str) -> Result<()> {
        if let Some((identity, geometry)) = &self.window {
            let current = element::find_window(pid, identity, output)
                .await
                .context("IMAGE_VIEW_WINDOW_CHANGED")?;
            ensure!(
                !current.minimized
                    && current.pid == identity.pid
                    && current.geometry.as_ref() == Some(geometry),
                "IMAGE_VIEW_WINDOW_CHANGED"
            );
        }
        Ok(())
    }

    pub fn metadata(&self) -> Value {
        let transform = self.transform;
        json!({
            "original_width": transform.source.0, "original_height": transform.source.1,
            "crop": transform.region,
            "scale_x": f64::from(transform.image.0) / f64::from(transform.region.width),
            "scale_y": f64::from(transform.image.1) / f64::from(transform.region.height),
            "window": self.window.as_ref().map(|(identity, _)| identity),
        })
    }
}

fn proportional(value: u32, numerator: u32, denominator: u32) -> u32 {
    ((u64::from(value) * u64::from(numerator)) / u64::from(denominator)).max(1) as u32
}

fn visible_region(geometry: &Geometry, source: (u32, u32)) -> Result<Region> {
    let [x, y, width, height] = [geometry.x, geometry.y, geometry.width, geometry.height];
    ensure!(
        [x, y, width, height]
            .iter()
            .all(|value| value.is_finite() && value.fract() == 0.0)
            && width > 0.0
            && height > 0.0,
        "TOPLEVEL_GEOMETRY_UNAVAILABLE"
    );
    let left = x.clamp(0.0, f64::from(source.0)) as u32;
    let top = y.clamp(0.0, f64::from(source.1)) as u32;
    let right = (x + width).clamp(0.0, f64::from(source.0)) as u32;
    let bottom = (y + height).clamp(0.0, f64::from(source.1)) as u32;
    Ok(Region {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    })
}

fn sample(index: u32, source: u32, image: u32) -> u32 {
    // Floor((index + 1/2) * source / image) without an overflowing double product.
    ((u64::from(index) * u64::from(source) + u64::from(source / 2)) / u64::from(image)) as u32
}

impl Transform {
    pub fn dimensions(self) -> (u32, u32) {
        self.image
    }

    pub fn source_point(self, x: u32, y: u32) -> (u32, u32) {
        (
            self.region.x + sample(x, self.region.width, self.image.0),
            self.region.y + sample(y, self.region.height, self.image.1),
        )
    }

    pub fn map_action(self, mut action: Action) -> Result<Action> {
        let map = |x: &mut i64, y: &mut i64| -> Result<()> {
            ensure!(
                (0..i64::from(self.image.0)).contains(x)
                    && (0..i64::from(self.image.1)).contains(y),
                "COORDINATE_OUT_OF_BOUNDS"
            );
            let (output_x, output_y) = self.source_point(*x as u32, *y as u32);
            *x = i64::from(output_x);
            *y = i64::from(output_y);
            Ok(())
        };
        match &mut action {
            Action::Move { x, y, .. }
            | Action::Click { x, y, .. }
            | Action::DoubleClick { x, y, .. }
            | Action::Scroll { x, y, .. } => map(x, y)?,
            Action::Drag { path, .. } => {
                for point in path {
                    map(&mut point.x, &mut point.y)?;
                }
            }
            _ => {}
        }
        Ok(action)
    }

    pub fn map_region(self, region: Region) -> Result<Region> {
        region.validate(self.image.0, self.image.1)?;
        let start = |pixel: u32, source: u32, image: u32| {
            (u64::from(pixel) * u64::from(source) / u64::from(image)) as u32
        };
        let end = |pixel: u32, source: u32, image: u32| {
            ((u64::from(pixel) * u64::from(source)).div_ceil(u64::from(image))) as u32
        };
        let left = start(region.x, self.region.width, self.image.0);
        let top = start(region.y, self.region.height, self.image.1);
        let right = end(region.x + region.width, self.region.width, self.image.0);
        let bottom = end(region.y + region.height, self.region.height, self.image.1);
        Ok(Region {
            x: self.region.x + left,
            y: self.region.y + top,
            width: right - left,
            height: bottom - top,
        })
    }

    pub fn pixels<'a>(self, source: (u32, u32), pixels: &'a [u8]) -> Result<Cow<'a, [u8]>> {
        ensure!(source == self.source, "LAYOUT_CHANGED");
        let (width, height) = self.image;
        if self.region.x == 0 && self.region.y == 0 && self.image == self.source {
            return Ok(Cow::Borrowed(pixels));
        }
        let mut image = Vec::with_capacity(width as usize * height as usize * 3);
        let stride = source.0 as usize * 3;
        for y in 0..height {
            let y = self.region.y + sample(y, self.region.height, height);
            let start = y as usize * stride + self.region.x as usize * 3;
            if width == self.region.width {
                image.extend_from_slice(&pixels[start..start + width as usize * 3]);
                continue;
            }
            for x in 0..width {
                let offset = start + sample(x, self.region.width, width) as usize * 3;
                image.extend_from_slice(&pixels[offset..offset + 3]);
            }
        }
        Ok(Cow::Owned(image))
    }
}
