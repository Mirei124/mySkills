//! Opt-in action constraints. Capture remains bound to the whole selected output.
use crate::{
    action::{Action, Point},
    desktop::Output,
    element,
    toplevel::{self, FocusTarget, Toplevel},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct ScopeSpec {
    pub app_ids: Vec<String>,
    pub windows: Vec<FocusTarget>,
}

impl ScopeSpec {
    pub fn is_empty(&self) -> bool {
        self.app_ids.is_empty() && self.windows.is_empty()
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.app_ids.iter().all(|id| (1..=128).contains(&id.len())),
            "INVALID_SCOPE_APP_ID"
        );
        ensure!(self.app_ids.len() + self.windows.len() <= 64, "SCOPE_LIMIT");
        Ok(())
    }
}

pub(crate) fn parse_window(value: &str) -> Result<FocusTarget, String> {
    let (id, pid) = value
        .split_once(':')
        .map_or((value, None), |(id, pid)| (id, Some(pid)));
    let id = id
        .parse()
        .ok()
        .filter(|id| *id > 0)
        .ok_or("Invalid window ID")?;
    let pid = pid
        .map(|pid| {
            pid.parse()
                .ok()
                .filter(|pid| *pid > 0)
                .ok_or("Invalid window PID")
        })
        .transpose()?;
    Ok(FocusTarget { id, pid })
}

pub(crate) struct Scope {
    spec: ScopeSpec,
    windows: Vec<FocusTarget>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScopedTarget {
    pub window: FocusTarget,
    pub app_id: String,
    pub output: String,
}

impl Scope {
    pub async fn bind(spec: ScopeSpec, pid: libc::pid_t, output: &str) -> Result<Self> {
        spec.validate()?;
        toplevel::input_targets(pid, json!({"kind":"keyboard"})).await?;
        let mut windows = Vec::with_capacity(spec.windows.len());
        for target in &spec.windows {
            let view = element::find_window(pid, target, output).await?;
            windows.push(identity(&view)?);
        }
        Ok(Self { spec, windows })
    }

    pub async fn check(
        &self,
        pid: libc::pid_t,
        requested: &FocusTarget,
        output: &str,
    ) -> Result<ScopedTarget> {
        let view = element::find_window(pid, requested, output).await?;
        let window = identity(&view)?;
        ensure!(
            self.windows.contains(&window) || self.spec.app_ids.contains(&view.app_id),
            "TARGET_OUTSIDE_SCOPE"
        );
        Ok(ScopedTarget {
            window,
            app_id: view.app_id,
            output: output.into(),
        })
    }

    pub async fn pointer(
        &self,
        pid: libc::pid_t,
        action: &Action,
        output: &Output,
    ) -> Result<ScopedTarget> {
        let points = action.points();
        ensure!(!points.is_empty(), "SCOPE_POINTER_TARGET_UNVERIFIED");
        let coordinates = points
            .iter()
            .map(|point| global(point, output))
            .collect::<Result<Vec<_>>>()?;
        let hits =
            toplevel::input_targets(pid, json!({"kind":"points","points":coordinates})).await?;
        let id = hits
            .first()
            .copied()
            .flatten()
            .context("SCOPE_POINTER_TARGET_UNVERIFIED")?;
        ensure!(
            hits.len() == points.len() && hits.iter().all(|hit| *hit == Some(id)),
            "SCOPE_POINTER_TARGET_UNVERIFIED"
        );
        self.check(pid, &FocusTarget { id, pid: None }, &output.name)
            .await
    }
}

impl ScopedTarget {
    async fn verify(&self, pid: libc::pid_t, request: serde_json::Value) -> Result<()> {
        let hits = toplevel::input_targets(pid, request).await?;
        ensure!(
            hits.as_slice() == [Some(self.window.id)],
            "SCOPE_INPUT_TARGET_CHANGED"
        );
        let view = element::find_window(pid, &self.window, &self.output).await?;
        ensure!(
            view.app_id == self.app_id && !view.minimized,
            "SCOPE_INPUT_TARGET_CHANGED"
        );
        Ok(())
    }

    pub async fn keyboard(&self, pid: libc::pid_t) -> Result<()> {
        self.verify(pid, json!({"kind":"keyboard"})).await
    }

    pub async fn pointer(
        &self,
        pid: libc::pid_t,
        point: &Point,
        output: &Output,
        at_cursor: bool,
    ) -> Result<()> {
        self.verify(
            pid,
            json!({"kind":"points","points":[global(point, output)?]}),
        )
        .await?;
        if at_cursor {
            self.verify(pid, json!({"kind":"cursor"})).await?;
        }
        Ok(())
    }
}

fn identity(view: &Toplevel) -> Result<FocusTarget> {
    Ok(FocusTarget {
        id: view.id,
        pid: Some(view.pid.context("SCOPE_PID_UNAVAILABLE")?),
    })
}

fn global(point: &Point, output: &Output) -> Result<serde_json::Value> {
    ensure!(
        (0..i64::from(output.size.0)).contains(&point.x)
            && (0..i64::from(output.size.1)).contains(&point.y),
        "COORDINATE_OUT_OF_BOUNDS"
    );
    Ok(json!({
        "x":point.x + i64::from(output.position.0),
        "y":point.y + i64::from(output.position.1),
    }))
}
