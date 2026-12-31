use clap::{Parser, Subcommand};
use serde_json::json;
use std::io::Read;
mod action;
mod capture;
mod condition;
mod desktop;
mod diagnostics;
mod element;
mod execute;
mod image_view;
mod overlay;
mod portal;
mod probe;
mod scope;
mod session;
mod toplevel;
mod ui;
mod worker;

#[derive(Parser)]
#[command(about = "Wayfire desktop computer use")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}
#[derive(Subcommand)]
enum Command {
    Start {
        #[arg(long)]
        output: Option<String>,
        #[arg(long = "auto-select-output", alias = "auto-select-single-output")]
        auto_select_single_output: bool,
        /// Seconds of inactivity before the owner stops.
        #[arg(long, visible_alias = "idle-timeout-secs", default_value_t = 300, value_parser = clap::value_parser!(u64).range(1..=3600))]
        idle_timeout: u64,
        /// Maximum number of retained screenshots for this owner.
        #[arg(long, value_parser = clap::value_parser!(u16).range(1..=1000))]
        image_retention: Option<u16>,
        /// Pause after physical or unverified input reported by the optional Wayfire plugin.
        #[arg(long)]
        pause_on_physical_input: bool,
        /// Show a non-interactive status and guidance layer on the selected output.
        #[arg(long)]
        overlay: bool,
        /// Observe and guide without creating input devices.
        #[arg(long)]
        guidance_only: bool,
        /// Allow input and focus only for mapped windows with this exact app ID. Repeat to add an app.
        #[arg(long)]
        allow_app_id: Vec<String>,
        /// Allow input and focus for a mapped window by ID or ID:PID. Repeat to add a window.
        #[arg(long, value_parser = scope::parse_window)]
        allow_window: Vec<toplevel::FocusTarget>,
    },
    #[command(hide = true)]
    Serve {
        #[arg(long)]
        output: Option<String>,
        #[arg(long = "auto-select-output", alias = "auto-select-single-output")]
        auto_select_single_output: bool,
        /// Seconds of inactivity before the owner stops.
        #[arg(long, visible_alias = "idle-timeout-secs", default_value_t = 300, value_parser = clap::value_parser!(u64).range(1..=3600))]
        idle_timeout: u64,
        /// Maximum number of retained screenshots for this owner.
        #[arg(long, value_parser = clap::value_parser!(u16).range(1..=1000))]
        image_retention: Option<u16>,
        /// Pause after physical or unverified input reported by the optional Wayfire plugin.
        #[arg(long)]
        pause_on_physical_input: bool,
        /// Show a non-interactive status and guidance layer on the selected output.
        #[arg(long)]
        overlay: bool,
        /// Observe and guide without creating input devices.
        #[arg(long)]
        guidance_only: bool,
        /// Allow input and focus only for mapped windows with this exact app ID. Repeat to add an app.
        #[arg(long)]
        allow_app_id: Vec<String>,
        /// Allow input and focus for a mapped window by ID or ID:PID. Repeat to add a window.
        #[arg(long, value_parser = scope::parse_window)]
        allow_window: Vec<toplevel::FocusTarget>,
    },
    Act {
        #[arg(long)]
        latest: bool,
    },
    Stop,
    Pause {
        #[arg(long)]
        session_id: Option<String>,
    },
    Resume {
        #[arg(long)]
        session_id: Option<String>,
    },
    Status,
    Capabilities,
    #[command(name = "release_all", alias = "release-all")]
    ReleaseAll,
    #[command(hide = true)]
    Worker {
        #[arg(long)]
        output: String,
    },
    Validate,
    /// Estimate native typing time and validate a possible clipboard payload without sending input.
    TextPreflight,
    Doctor,
    /// List application windows or request focus through Wayfire IPC.
    Toplevel {
        #[command(subcommand)]
        command: ToplevelCommand,
    },
    /// Inspect a mapped window through AT-SPI without sending input.
    Ui {
        #[command(subcommand)]
        command: UiCommand,
    },
    ProbeCapture {
        #[arg(long)]
        output: Option<String>,
        #[arg(long)]
        path: std::path::PathBuf,
        #[arg(long)]
        auto_select: bool,
    },
}
#[derive(Subcommand)]
enum ToplevelCommand {
    /// List mapped application toplevels without changing focus.
    List {
        #[arg(long)]
        session_id: Option<String>,
    },
    /// Wait for a mapped application window, optionally requiring focus.
    Wait {
        #[arg(
            long,
            required_unless_present = "title_regex",
            conflicts_with = "title_regex"
        )]
        app_id: Option<String>,
        #[arg(long)]
        title_regex: Option<regex::Regex>,
        #[arg(long,value_parser=["focused","mapped"],conflicts_with="focused")]
        state: Option<String>,
        #[arg(long)]
        focused: bool,
        #[arg(long, visible_alias="timeout-secs", default_value_t=10,value_parser=clap::value_parser!(u64).range(1..=120))]
        timeout: u64,
        #[arg(long)]
        session_id: Option<String>,
    },
    /// Request focus for one listed window and verify the resulting focus.
    Focus {
        #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
        id: u64,
        /// Require the window to still belong to this PID.
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
        pid: Option<u32>,
        /// Require an active matching session and return a fresh screenshot.
        #[arg(long)]
        session_id: Option<String>,
    },
}
#[derive(Subcommand)]
enum UiCommand {
    /// Wait for one exact-name accessible button and return a fresh screenshot.
    Wait {
        #[arg(long, value_parser = clap::value_parser!(u64).range(1..))]
        window_id: u64,
        #[arg(long, value_parser = clap::value_parser!(u32).range(1..))]
        pid: Option<u32>,
        #[arg(long)]
        name: String,
        #[arg(long, value_enum, default_value = "enabled")]
        state: ui::ButtonState,
        #[arg(long, default_value_t = 10_000, value_parser = clap::value_parser!(u64).range(1..=30_000))]
        timeout_ms: u64,
        #[arg(long)]
        session_id: Option<String>,
    },
    Tree {
        #[arg(long)]
        window_id: u64,
    },
    /// Find exact accessible names in the specified or focused window.
    Find {
        #[arg(long)]
        role: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        window_id: Option<u64>,
    },
}
#[tokio::main]
async fn main() {
    let command = Cli::parse().command;
    let selector_click_may_have_executed = matches!(
        &command,
        Command::ProbeCapture {
            auto_select: true,
            ..
        } | Command::Start {
            auto_select_single_output: true,
            ..
        }
    );
    let result = match command {
        Command::Start {
            output,
            auto_select_single_output,
            idle_timeout,
            image_retention,
            pause_on_physical_input,
            overlay,
            guidance_only,
            allow_app_id,
            allow_window,
        } => {
            session::start(
                output,
                auto_select_single_output,
                idle_timeout,
                image_retention,
                pause_on_physical_input,
                session::DisplayOptions {
                    overlay,
                    guidance_only,
                },
                scope::ScopeSpec {
                    app_ids: allow_app_id,
                    windows: allow_window,
                },
            )
            .await
        }
        Command::Serve {
            output,
            auto_select_single_output,
            idle_timeout,
            image_retention,
            pause_on_physical_input,
            overlay,
            guidance_only,
            allow_app_id,
            allow_window,
        } => {
            if let Err(error) = session::serve(
                output,
                auto_select_single_output,
                idle_timeout,
                image_retention,
                pause_on_physical_input,
                session::DisplayOptions {
                    overlay,
                    guidance_only,
                },
                scope::ScopeSpec {
                    app_ids: allow_app_id,
                    windows: allow_window,
                },
            )
            .await
            {
                eprintln!("{error:#}");
                std::process::exit(1);
            }
            return;
        }
        Command::Act { latest: true } => match stdin_json() {
            Ok(action) => session::act_latest(action).await,
            Err(error) => Err(error),
        },
        Command::Act { latest: false } => {
            let mut input = String::new();
            match std::io::stdin().read_to_string(&mut input) {
                Ok(_) => match serde_json::from_str(&input) {
                    Ok(value) => session::send(value).await,
                    Err(error) => Err(error.into()),
                },
                Err(error) => Err(error.into()),
            }
        }
        Command::Stop => session::send(json!({"command":"stop"})).await,
        Command::Pause { session_id } => session_management("pause", session_id).await,
        Command::Resume { session_id } => session_management("resume", session_id).await,
        Command::Status => session::send(json!({"command":"status"})).await,
        Command::Capabilities => session::send(json!({"command":"capabilities"})).await,
        Command::ReleaseAll => session::send(json!({"command":"release_all"})).await,
        Command::Worker { output } => {
            if let Err(error) = tokio::task::spawn_blocking(move || worker::run(&output))
                .await
                .unwrap()
            {
                eprintln!("{error:#}");
                std::process::exit(1);
            }
            return;
        }
        Command::ProbeCapture {
            output,
            path,
            auto_select,
        } => probe::capture(output, path, auto_select).await,
        Command::Ui { command } => {
            match command {
                UiCommand::Wait {
                    window_id,
                    pid,
                    name,
                    state,
                    timeout_ms,
                    session_id,
                } => async {
                    let session_id = match session_id {
                        Some(id) => json!(id),
                        None => {
                            session::send(json!({"command":"status"})).await?["session_id"].clone()
                        }
                    };
                    session::send(json!({"command":"wait_button","session_id":session_id,"target":{
                    "window_id":window_id,"pid":pid,"name":name,"state":match state {
                        ui::ButtonState::Present => "present", ui::ButtonState::Enabled => "enabled"
                    },"timeout_ms":timeout_ms
                }})).await
                }
                .await,
                UiCommand::Tree { window_id } => ui::inspect(Some(window_id), None).await,
                UiCommand::Find {
                    role,
                    name,
                    window_id,
                } => ui::inspect(window_id, Some((role, name))).await,
            }
        }
        Command::Doctor => diagnostics::doctor().await,
        Command::Toplevel { command } => match command {
            ToplevelCommand::Wait {
                app_id,
                title_regex,
                state,
                focused,
                timeout,
                session_id,
            } => {
                let target = toplevel::WindowWait {
                    app_id,
                    title_regex: title_regex.map(|regex| regex.as_str().to_owned()),
                    focused: focused || state.as_deref() == Some("focused"),
                    timeout,
                };
                match session_id {
                    Some(id) => {
                        session::send(
                            json!({"command":"wait_toplevel","session_id":id,"target":target}),
                        )
                        .await
                    }
                    None => toplevel::wait(&target, None).await,
                }
            }
            ToplevelCommand::List { session_id } => match session_id {
                Some(id) => {
                    session::send(json!({"command":"list_toplevels","session_id":id})).await
                }
                None => toplevel::list(None).await,
            },
            ToplevelCommand::Focus {
                id,
                pid,
                session_id,
            } => session::focus_toplevel(toplevel::FocusTarget { id, pid }, session_id).await,
        },
        Command::TextPreflight => stdin_json().and_then(|value| {
            #[derive(serde::Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Request {
                text: String,
            }
            let request: Request = serde_json::from_value(value)?;
            Ok(execute::text_preflight(&request.text))
        }),
        Command::Validate => stdin_json()
            .and_then(|value| serde_json::from_value::<action::Action>(value).map_err(Into::into))
            .and_then(|action| {
                action.validate()?;
                Ok(json!({"status":"valid","action":action}))
            }),
    };
    match result {
        Ok(mut value) => {
            add_recovery(&mut value);
            println!("{value}");
            if value["status"] == "error" {
                std::process::exit(1);
            }
        }
        Err(error) => {
            let code = error.to_string();
            let mut response = json!({"status":"error","code":code,"action_executed":false,"selector_click_may_have_executed":selector_click_may_have_executed,"retryable":false});
            add_recovery(&mut response);
            println!("{response}");
            std::process::exit(1);
        }
    }
}

async fn session_management(
    command: &str,
    session_id: Option<String>,
) -> anyhow::Result<serde_json::Value> {
    let request = match session_id {
        Some(id) => json!({"command":command,"session_id":id}),
        None => json!({"command":command}),
    };
    session::send(request).await
}

fn add_recovery(result: &mut serde_json::Value) {
    let Some(code) = result["code"].as_str() else {
        return;
    };
    if matches!(
        code,
        "STALE_OBSERVATION"
            | "LAYOUT_CHANGED"
            | "SESSION_UNAVAILABLE"
            | "SESSION_RESPONSE_TIMEOUT"
            | "ACTION_TIMEOUT"
            | "INPUT_RESPONSE_TIMEOUT"
            | "CAPTURE_TIMEOUT"
            | "CAPTURE_ENDED"
            | "CAPTURE_UNAVAILABLE"
            | "PORTAL_SERVICE_LOST"
    ) || code.starts_with("PIPEWIRE_STREAM_ERROR")
        || result["capture_error"].is_string()
        || matches!(
            result["stop_reason"].as_str(),
            Some("capture ended" | "portal session or service lost" | "idle timeout")
        )
    {
        result["recovery"] = json!([
            ["stop"],
            ["start", "--output", "<output>"],
            ["toplevel", "list"],
            ["toplevel", "focus", "--id", "<window-id>"],
            ["act", "--latest"]
        ]);
        result["recovery_screenshot_action"] = json!({"type":"screenshot"});
    }
}

fn stdin_json() -> anyhow::Result<serde_json::Value> {
    let mut text = String::new();
    std::io::stdin().take(131_073).read_to_string(&mut text)?;
    anyhow::ensure!(text.len() <= 131_072, "REQUEST_TOO_LARGE");
    Ok(serde_json::from_str(&text)?)
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    #[test]
    fn permanent_capture_errors_preserve_the_cause_and_order_the_recovery_steps() {
        for mut result in [
            json!({"code":"CAPTURE_ENDED"}),
            json!({"code":"PIPEWIRE_STREAM_ERROR: disconnected"}),
            json!({"code":"INVALID_FRAME_RANGE","capture_error":"INVALID_FRAME_RANGE"}),
            json!({"code":"ACTION_CANCELLED","capture_error":"UNSUPPORTED_FRAME_FORMAT"}),
        ] {
            let original = result.clone();
            add_recovery(&mut result);
            assert_eq!(result["code"], original["code"]);
            assert_eq!(result["capture_error"], original["capture_error"]);
            assert_eq!(
                result["recovery"],
                json!([
                    ["stop"],
                    ["start", "--output", "<output>"],
                    ["toplevel", "list"],
                    ["toplevel", "focus", "--id", "<window-id>"],
                    ["act", "--latest"]
                ])
            );
            assert_eq!(
                result["recovery_screenshot_action"],
                json!({"type":"screenshot"})
            );
        }
        let mut user_cancel = json!({"code":"ACTION_CANCELLED"});
        add_recovery(&mut user_cancel);
        assert!(user_cancel.get("recovery").is_none());
    }
}
