//! Read-only AT-SPI discovery, scoped to one mapped Wayfire window.
use crate::{desktop::Desktop, toplevel};
use anyhow::{Context, Result, ensure};
use atspi::{
    CoordType, Interface,
    proxy::{
        accessible::{AccessibleProxy, ObjectRefExt},
        bus::BusProxy,
        component::ComponentProxy,
        text::TextProxy,
        value::ValueProxy,
    },
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::HashSet, time::Duration};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ButtonWait {
    pub window_id: u64,
    pub name: String,
    pub pid: Option<u32>,
    pub timeout_ms: u64,
    pub state: ButtonState,
}

#[derive(Clone, Copy, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ButtonState {
    Present,
    Enabled,
}

pub(crate) async fn wait(
    target: &ButtonWait,
    compositor_pid: libc::pid_t,
    output: &str,
) -> Result<(Value, toplevel::FocusTarget)> {
    let views = toplevel::mapped_views(Some(compositor_pid)).await?;
    let view = views
        .iter()
        .find(|view| view.id == target.window_id)
        .context("UI_WINDOW_NOT_FOUND")?;
    let pid = view.pid.context("UI_WINDOW_PID_MISSING")?;
    ensure!(
        target.pid.is_none_or(|expected| expected == pid),
        "UI_WINDOW_CHANGED"
    );
    let identity = toplevel::FocusTarget {
        id: view.id,
        pid: Some(pid),
    };
    ensure!(
        view.output_name.as_deref() == Some(output),
        "TOPLEVEL_OUTPUT_MISMATCH"
    );
    loop {
        let result = query(
            Some(identity.id),
            Some(("button".into(), target.name.clone())),
            compositor_pid,
            Some((&identity, output)),
            QueryDetail::States,
        )
        .await;
        let result = match result {
            Ok(result) => result,
            Err(error) => {
                // A closing window can disappear during an AT-SPI call.
                verify_window(&identity, output, compositor_pid).await?;
                return Err(error);
            }
        };
        let nodes = result["nodes"].as_array().unwrap();
        ensure!(nodes.len() <= 1, "UI_CONTROL_AMBIGUOUS");
        if let Some(node) = nodes.first() {
            let states = node["states"].as_array().unwrap();
            if matches!(target.state, ButtonState::Present)
                || (states.iter().any(|state| state == "Enabled")
                    && states.iter().any(|state| state == "Sensitive"))
            {
                return Ok((node.clone(), identity));
            }
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

pub(crate) async fn verify_window(
    identity: &toplevel::FocusTarget,
    output: &str,
    compositor_pid: libc::pid_t,
) -> Result<()> {
    let views = toplevel::mapped_views(Some(compositor_pid)).await?;
    ensure!(
        views.iter().any(|view| {
            view.id == identity.id
                && view.pid == identity.pid
                && view.output_name.as_deref() == Some(output)
        }),
        "UI_WINDOW_CHANGED"
    );
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum QueryDetail {
    Bounds,
    States,
    Element,
    Text,
    Value,
}

pub(crate) fn has_states(row: &Value, required: &[&str]) -> bool {
    row["states"].as_array().is_some_and(|states| {
        required
            .iter()
            .all(|required| states.iter().any(|state| state == *required))
    })
}

pub async fn inspect(id: Option<u64>, filter: Option<(String, String)>) -> Result<Value> {
    let compositor = crate::desktop::Compositor::connect()?;
    tokio::time::timeout(
        Duration::from_secs(15),
        query(id, filter, compositor.pid, None, QueryDetail::Bounds),
    )
    .await
    .context("UI_QUERY_TIMEOUT")?
}

async fn query(
    id: Option<u64>,
    filter: Option<(String, String)>,
    compositor_pid: libc::pid_t,
    wait_scope: Option<(&toplevel::FocusTarget, &str)>,
    detail: QueryDetail,
) -> Result<Value> {
    let views = toplevel::mapped_views(Some(compositor_pid)).await?;
    let candidates: Vec<_> = views
        .iter()
        .filter(|v| id.map_or(v.activated, |id| v.id == id))
        .collect();
    if let Some((identity, output)) = wait_scope {
        ensure!(
            candidates.len() == 1
                && candidates[0].pid == identity.pid
                && candidates[0].output_name.as_deref() == Some(output),
            "UI_WINDOW_CHANGED"
        );
    }
    ensure!(candidates.len() == 1, "UI_WINDOW_SELECTION_REQUIRED");
    let view = candidates[0];
    let pid = view.pid.context("UI_WINDOW_PID_MISSING")?;
    ensure!(
        !view.title.is_empty()
            && views
                .iter()
                .filter(|v| v.pid == Some(pid) && v.title == view.title)
                .count()
                == 1,
        "UI_WINDOW_AMBIGUOUS"
    );

    let output_name = view.output_name.as_deref().context("UI_OUTPUT_MISSING")?;

    let session = zbus::Connection::session()
        .await
        .context("ATSPI_BUS_UNAVAILABLE")?;
    let address = BusProxy::new(&session)
        .await?
        .get_address()
        .await
        .context("ATSPI_BUS_UNAVAILABLE")?;
    let bus = zbus::connection::Builder::address(address.as_str())?
        .build()
        .await
        .context("ATSPI_BUS_UNAVAILABLE")?;
    let registry = AccessibleProxy::builder(&bus)
        .destination("org.a11y.atspi.Registry")?
        .build()
        .await?;
    let dbus = zbus::fdo::DBusProxy::new(&bus).await?;
    let mut windows = Vec::new();
    for app in registry.get_children().await? {
        let owner = app.name().context("ATSPI_APPLICATION_OWNER_MISSING")?;
        if dbus
            .get_connection_unix_process_id(owner.clone().into())
            .await?
            != pid
        {
            continue;
        }
        for window in app.as_accessible_proxy(&bus).await?.get_children().await? {
            if window.as_accessible_proxy(&bus).await?.name().await? == view.title {
                windows.push(window);
            }
        }
    }
    ensure!(!windows.is_empty(), "ATSPI_WINDOW_NOT_FOUND");
    ensure!(windows.len() == 1, "UI_WINDOW_AMBIGUOUS");
    let window = windows.remove(0);
    let mapping = if !matches!(detail, QueryDetail::Bounds | QueryDetail::Element) {
        None
    } else {
        let (_, output) = Desktop::connect()?.select(Some(output_name))?;
        ensure!(
            output.scale == 1 && output.transform == 0,
            "UNSUPPORTED_OUTPUT_TRANSFORM_OR_SCALE"
        );
        let component = ComponentProxy::builder(&bus)
            .destination(window.name().context("ATSPI_OWNER_MISSING")?.clone())?
            .path(window.path().clone())?
            .build()
            .await?;
        let (rx, ry, rw, rh) = component.get_extents(CoordType::Window).await?;
        let mut origins = std::collections::BTreeSet::new();
        for geometry in [&view.geometry, &view.base_geometry].into_iter().flatten() {
            if geometry.width == f64::from(rw)
                && geometry.height == f64::from(rh)
                && geometry.x.fract() == 0.
                && geometry.y.fract() == 0.
            {
                origins.insert((
                    geometry.x as i64 - i64::from(rx),
                    geometry.y as i64 - i64::from(ry),
                ));
            }
        }
        ensure!(origins.len() == 1, "UI_COORDINATE_MAPPING_UNVERIFIED");
        Some((origins.pop_first().unwrap(), output))
    };
    let mut pending = vec![(window, 0)];
    let mut seen = HashSet::new();
    let mut nodes = Vec::new();
    while let Some((node, depth)) = pending.pop() {
        ensure!(seen.len() < 8192, "ATSPI_TREE_LIMIT");
        if !seen.insert((
            node.name_as_str().map(str::to_owned),
            node.path().to_string(),
        )) {
            continue;
        }
        let accessible = node.as_accessible_proxy(&bus).await?;
        let role = accessible.get_role_name().await?;
        let name = accessible.name().await?;
        if filter.as_ref().is_none_or(|(r, n)| {
            n == &name
                && (r.eq_ignore_ascii_case(&role) || (r == "button" && role == "push button"))
        }) {
            let states: Vec<_> = accessible
                .get_state()
                .await?
                .iter()
                .map(|s| format!("{s:?}"))
                .collect();
            let mut row = json!({"role":role,"name":name,"states":states,"depth":depth,"bounds":null,"center":null,"desktop_center":null});
            let interfaces =
                if mapping.is_some() || matches!(detail, QueryDetail::Text | QueryDetail::Value) {
                    accessible.get_interfaces().await?
                } else {
                    Default::default()
                };
            if let Some((origin, output)) = &mapping
                && interfaces.contains(Interface::Component)
            {
                let component = ComponentProxy::builder(&bus)
                    .destination(node.name().context("ATSPI_OWNER_MISSING")?.clone())?
                    .path(node.path().clone())?
                    .build()
                    .await?;
                let (x, y, w, h) = component.get_extents(CoordType::Window).await?;
                if w > 0 && h > 0 && x != i32::MIN && y != i32::MIN {
                    let left = origin.0 + i64::from(x);
                    let top = origin.1 + i64::from(y);
                    let cx = left + i64::from(w) / 2;
                    let cy = top + i64::from(h) / 2;
                    row["bounds"] = json!({"x":left,"y":top,"width":w,"height":h});
                    if detail == QueryDetail::Element {
                        row["on_output"] = json!(
                            left >= 0
                                && top >= 0
                                && left + i64::from(w) <= i64::from(output.size.0)
                                && top + i64::from(h) <= i64::from(output.size.1)
                        );
                        row["in_window"] = json!(view.geometry.as_ref().is_some_and(|geometry| {
                            let (cx, cy) = (cx as f64, cy as f64);
                            cx >= geometry.x
                                && cx < geometry.x + geometry.width
                                && cy >= geometry.y
                                && cy < geometry.y + geometry.height
                        }));
                    }
                    if (0..i64::from(output.size.0)).contains(&cx)
                        && (0..i64::from(output.size.1)).contains(&cy)
                    {
                        row["center"] = json!({"x":cx,"y":cy});
                        row["desktop_center"] = json!({"x":cx+i64::from(output.position.0),"y":cy+i64::from(output.position.1)});
                    }
                }
            }
            if detail == QueryDetail::Element {
                row["object"] = json!([node.name_as_str(), node.path().as_str()]);
                row["has_action"] = json!(interfaces.contains(Interface::Action));
            }
            if detail == QueryDetail::Text
                && interfaces.contains(Interface::Text)
                && has_states(&row, &["Showing", "Visible"])
            {
                let text = TextProxy::builder(&bus)
                    .destination(node.name().context("ATSPI_OWNER_MISSING")?.clone())?
                    .path(node.path().clone())?
                    .build()
                    .await?;
                let count = text.character_count().await?.clamp(0, 4096);
                if count > 0 {
                    row["text"] = json!(text.get_text(0, count).await?);
                }
            }
            if detail == QueryDetail::Value && interfaces.contains(Interface::Value) {
                let value = ValueProxy::builder(&bus)
                    .destination(node.name().context("ATSPI_OWNER_MISSING")?.clone())?
                    .path(node.path().clone())?
                    .build()
                    .await?;
                row["value"] = json!(value.current_value().await?);
                row["object"] = json!([node.name_as_str(), node.path().as_str()]);
            }
            nodes.push(row);
        }
        pending.extend(
            accessible
                .get_children()
                .await?
                .into_iter()
                .rev()
                .filter(|child| !child.is_null())
                .map(|child| (child, depth + 1)),
        );
    }
    let current = toplevel::mapped_views(Some(compositor_pid)).await?;
    let same: Vec<_> = current
        .iter()
        .filter(|v| v.pid == Some(pid) && v.title == view.title)
        .collect();
    ensure!(
        same.len() == 1
            && same[0].id == view.id
            && same[0].output_name == view.output_name
            && (!matches!(detail, QueryDetail::Bounds | QueryDetail::Element)
                || (same[0].geometry == view.geometry
                    && same[0].base_geometry == view.base_geometry))
            && (id.is_some() || same[0].activated),
        "UI_WINDOW_CHANGED"
    );
    let mut result = json!({"status":"ok","window_id":view.id,"output":output_name,"nodes":nodes,"sends_input":false});
    if detail == QueryDetail::Element {
        result["window"] = json!(view);
    }
    Ok(result)
}

pub(crate) async fn element_query(
    compositor_pid: libc::pid_t,
    window: &toplevel::FocusTarget,
    output: &str,
    filter: Option<(String, String)>,
) -> Result<Value> {
    tokio::time::timeout(
        Duration::from_secs(5),
        query(
            Some(window.id),
            filter,
            compositor_pid,
            Some((window, output)),
            QueryDetail::Element,
        ),
    )
    .await
    .context("UI_QUERY_TIMEOUT")?
}

pub(crate) async fn condition_query(
    compositor_pid: libc::pid_t,
    window: &toplevel::FocusTarget,
    output: &str,
    filter: Option<(String, String)>,
    text: bool,
    value: bool,
) -> Result<Value> {
    let detail = if text {
        QueryDetail::Text
    } else if value {
        QueryDetail::Value
    } else {
        QueryDetail::States
    };
    query(
        Some(window.id),
        filter,
        compositor_pid,
        Some((window, output)),
        detail,
    )
    .await
}
