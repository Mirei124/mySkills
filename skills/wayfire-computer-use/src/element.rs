//! Observation-bound AT-SPI targets, resolved again before pointer input.
use crate::{
    action::{Action, Button},
    toplevel::{self, FocusTarget, Toplevel},
    ui,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{collections::HashMap, time::Duration};

const MAX_CONTROLS: usize = 128;

#[derive(Clone)]
pub(crate) struct Element {
    window: FocusTarget,
    geometry: Value,
    base_geometry: Value,
    role: String,
    name: String,
    object: Value,
    bounds: Value,
}

async fn views(pid: libc::pid_t) -> Result<Vec<Toplevel>> {
    tokio::time::timeout(Duration::from_secs(3), toplevel::mapped_views(Some(pid)))
        .await
        .context("WAYFIRE_IPC_TIMEOUT")?
}

pub(crate) async fn find_window(
    pid: libc::pid_t,
    target: &FocusTarget,
    output: &str,
) -> Result<Toplevel> {
    let view = views(pid)
        .await?
        .into_iter()
        .find(|view| view.id == target.id)
        .context("TOPLEVEL_NOT_FOUND")?;
    ensure!(
        target.pid.is_none_or(|pid| view.pid == Some(pid)),
        "TOPLEVEL_IDENTITY_CHANGED"
    );
    ensure!(
        view.output_name.as_deref() == Some(output),
        "TOPLEVEL_OUTPUT_MISMATCH"
    );
    Ok(view)
}

fn ready(row: &Value) -> bool {
    row["has_action"] == true
        && row["on_output"] == true
        && row["in_window"] == true
        && row["center"].is_object()
        && ui::has_states(row, &["Enabled", "Sensitive", "Showing", "Visible"])
}

pub(crate) async fn observe(
    pid: libc::pid_t,
    window: Toplevel,
    output: &str,
) -> Result<(Value, HashMap<String, Element>)> {
    ensure!(!window.minimized, "TOPLEVEL_MINIMIZED");
    let identity = FocusTarget {
        id: window.id,
        pid: window.pid,
    };
    let mut result = ui::element_query(pid, &identity, output, None).await?;
    let current = &result["window"];
    let geometry = json!(window.geometry);
    let base_geometry = json!(window.base_geometry);
    ensure!(
        current["geometry"] == geometry && current["base_geometry"] == base_geometry,
        "UI_WINDOW_CHANGED"
    );
    let rows = result["nodes"]
        .as_array_mut()
        .context("ATSPI_TREE_UNAVAILABLE")?;
    let truncated = rows.len() > MAX_CONTROLS;
    rows.truncate(MAX_CONTROLS);
    let mut references = HashMap::new();
    for row in rows {
        let role = row["role"].as_str().unwrap_or_default().to_owned();
        let name = row["name"].as_str().unwrap_or_default().to_owned();
        if !name.is_empty() && ready(row) {
            let id = crate::session::token("e-")?;
            references.insert(
                id.clone(),
                Element {
                    window: identity.clone(),
                    geometry: geometry.clone(),
                    base_geometry: base_geometry.clone(),
                    role,
                    name,
                    object: row["object"].clone(),
                    bounds: row["bounds"].clone(),
                },
            );
            row["element_ref"] = json!(id);
        }
        if let Some(row) = row.as_object_mut() {
            row.remove("object");
            row.remove("has_action");
            row.remove("on_output");
            row.remove("in_window");
        }
    }
    result["controls_truncated"] = json!(truncated);
    Ok((result, references))
}

impl Element {
    pub(crate) async fn resolve(
        &self,
        pid: libc::pid_t,
        output: &str,
    ) -> Result<(Action, FocusTarget)> {
        let result = ui::element_query(
            pid,
            &self.window,
            output,
            Some((self.role.clone(), self.name.clone())),
        )
        .await?;
        ensure!(
            result["window"]["geometry"] == self.geometry
                && result["window"]["base_geometry"] == self.base_geometry,
            "ELEMENT_MOVED"
        );
        let matches = result["nodes"]
            .as_array()
            .context("ATSPI_TREE_UNAVAILABLE")?;
        ensure!(
            matches
                .iter()
                .filter(|row| ui::has_states(row, &["Showing", "Visible"]))
                .count()
                <= 1,
            "ELEMENT_AMBIGUOUS"
        );
        ensure!(!matches.is_empty(), "ELEMENT_DISAPPEARED");
        let row = matches
            .iter()
            .find(|row| row["object"] == self.object)
            .context("ELEMENT_REPLACED")?;
        ensure!(
            ui::has_states(row, &["Showing", "Visible"]),
            "ELEMENT_UNAVAILABLE"
        );
        ensure!(row["bounds"] == self.bounds, "ELEMENT_MOVED");
        ensure!(
            row["center"].is_object() && row["on_output"] == true,
            "ELEMENT_OFF_OUTPUT"
        );
        ensure!(ready(row), "ELEMENT_UNAVAILABLE");
        let x = row["center"]["x"].as_i64().context("ELEMENT_OFF_OUTPUT")?;
        let y = row["center"]["y"].as_i64().context("ELEMENT_OFF_OUTPUT")?;

        ensure!(
            toplevel::focused_target(pid, output).await? == self.window,
            "ELEMENT_WINDOW_NOT_FOCUSED"
        );
        for view in views(pid).await? {
            if view.id != self.window.id
                && !view.minimized
                && view.output_name.as_deref() == Some(output)
            {
                ensure!(
                    !view.geometry.is_some_and(|geometry| {
                        let (x, y) = (x as f64, y as f64);
                        x >= geometry.x
                            && x < geometry.x + geometry.width
                            && y >= geometry.y
                            && y < geometry.y + geometry.height
                    }),
                    "ELEMENT_POSSIBLY_OCCLUDED"
                );
            }
        }
        Ok((
            Action::Click {
                x,
                y,
                button: Button::Left,
                keys: None,
            },
            self.window.clone(),
        ))
    }
}
