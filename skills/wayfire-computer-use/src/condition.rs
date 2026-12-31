//! Read-only conditions scoped to a compositor window or pinned image region.
use crate::{
    action::Region,
    element,
    toplevel::{self, FocusTarget},
    ui,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Control {
    window: FocusTarget,
    role: String,
    name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Condition {
    WindowClosed { window: FocusTarget },
    ControlDisappeared { control: Control },
    TextVisible { window: FocusTarget, text: String },
    Selected { control: Control },
    ValueChanged { control: Control },
    RegionChanged { region: Region },
}

impl Condition {
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::RegionChanged { region } => region.validate(u32::MAX, u32::MAX),
            Self::WindowClosed { window } => validate_window(window),
            Self::TextVisible { window, text } => {
                validate_window(window)?;
                ensure!((1..=4096).contains(&text.len()), "INVALID_CONDITION_TEXT");
                Ok(())
            }
            Self::ControlDisappeared { control }
            | Self::Selected { control }
            | Self::ValueChanged { control } => {
                validate_window(&control.window)?;
                ensure!(
                    !control.role.is_empty() && !control.name.is_empty(),
                    "INVALID_CONDITION_CONTROL"
                );
                Ok(())
            }
        }
    }

    pub async fn wait(&self, pid: libc::pid_t, output: &str) -> Result<()> {
        let target = match self {
            Self::RegionChanged { .. } => bail!("PIXEL_CONDITION_REQUIRES_CAPTURE"),
            Self::WindowClosed { window } | Self::TextVisible { window, .. } => window,
            Self::ControlDisappeared { control }
            | Self::Selected { control }
            | Self::ValueChanged { control } => &control.window,
        };
        let initial = element::find_window(pid, target, output).await?;
        let identity = FocusTarget {
            id: initial.id,
            pid: initial.pid,
        };
        let mut baseline: Option<(Value, f64)> = None;
        let mut observed = false;
        loop {
            let matched = match self {
                Self::WindowClosed { .. } => {
                    let current = toplevel::mapped_views(Some(pid))
                        .await?
                        .into_iter()
                        .find(|view| view.id == identity.id);
                    ensure!(
                        current.as_ref().is_none_or(|view| view.pid == identity.pid
                            && view.output_name.as_deref() == Some(output)),
                        "UI_WINDOW_CHANGED"
                    );
                    current.is_none()
                }
                Self::TextVisible { text, .. } => {
                    let result =
                        ui::condition_query(pid, &identity, output, None, true, false).await?;
                    controls(&result)?.iter().any(|row| {
                        ui::has_states(row, &["Showing", "Visible"])
                            && (row["name"].as_str().is_some_and(|name| name.contains(text))
                                || row["text"]
                                    .as_str()
                                    .is_some_and(|value| value.contains(text)))
                    })
                }
                Self::ControlDisappeared { control }
                | Self::Selected { control }
                | Self::ValueChanged { control } => {
                    let value_condition = matches!(self, Self::ValueChanged { .. });
                    let filter = Some((control.role.clone(), control.name.clone()));
                    let result =
                        ui::condition_query(pid, &identity, output, filter, false, value_condition)
                            .await?;
                    let mut matches = controls(&result)?
                        .iter()
                        .filter(|row| ui::has_states(row, &["Showing", "Visible"]));
                    let first = matches.next();
                    ensure!(matches.next().is_none(), "UI_CONTROL_AMBIGUOUS");
                    match self {
                        Self::ControlDisappeared { .. } => {
                            if !observed {
                                ensure!(first.is_some(), "UI_CONTROL_NOT_FOUND");
                                observed = true;
                            }
                            first.is_none()
                        }
                        Self::Selected { .. } => {
                            first.is_some_and(|row| ui::has_states(row, &["Selected"]))
                        }
                        Self::ValueChanged { .. } => {
                            let row = first.context("UI_CONTROL_NOT_FOUND")?;
                            let value = row["value"]
                                .as_f64()
                                .context("UI_CONTROL_VALUE_UNAVAILABLE")?;
                            if let Some((object, previous)) = &baseline {
                                ensure!(*object == row["object"], "UI_CONTROL_CHANGED");
                                *previous != value
                            } else {
                                baseline = Some((row["object"].clone(), value));
                                false
                            }
                        }
                        _ => unreachable!(),
                    }
                }
                Self::RegionChanged { .. } => unreachable!(),
            };
            if matched {
                return Ok(());
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
}

fn validate_window(window: &FocusTarget) -> Result<()> {
    ensure!(
        window.id > 0 && window.pid != Some(0),
        "INVALID_TOPLEVEL_TARGET"
    );
    Ok(())
}

fn controls(value: &Value) -> Result<&Vec<Value>> {
    value["nodes"].as_array().context("ATSPI_TREE_UNAVAILABLE")
}
