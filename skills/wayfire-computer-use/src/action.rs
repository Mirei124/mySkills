use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

pub(crate) const MAX_NATIVE_TEXT: usize = 10_000;
pub(crate) const MAX_CLIPBOARD_TEXT: usize = 32_768;
pub(crate) const MAX_CLIPBOARD_BYTES: usize = 65_536;

pub(crate) fn validate_type_payload(text: &str, via_clipboard: bool) -> Result<()> {
    if via_clipboard {
        ensure!(
            text.chars().count() <= MAX_CLIPBOARD_TEXT && text.len() <= MAX_CLIPBOARD_BYTES,
            "CLIPBOARD_TEXT_TOO_LARGE"
        );
    } else {
        ensure!(text.chars().count() <= MAX_NATIVE_TEXT, "INVALID_TEXT");
        ensure!(
            text.chars().all(|c| u32::from(c) <= 0xffff),
            "UNSUPPORTED_NON_BMP_TEXT"
        );
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Region {
    pub fn validate(self, width: u32, height: u32) -> Result<()> {
        ensure!(self.width > 0 && self.height > 0, "EMPTY_REGION");
        ensure!(
            self.x
                .checked_add(self.width)
                .is_some_and(|end| end <= width)
                && self
                    .y
                    .checked_add(self.height)
                    .is_some_and(|end| end <= height),
            "REGION_OUT_OF_BOUNDS"
        );
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Point {
    pub x: i64,
    pub y: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    Left,
    Right,
    Wheel,
    Middle,
    Back,
    Forward,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum KeyboardStep {
    Keypress { keys: Vec<String> },
    Wait { duration_ms: u64 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Screenshot {},
    Guide {
        region: Option<Region>,
    },
    ObserveView {
        view: crate::image_view::ViewRequest,
    },
    ObserveWindow {
        window: crate::toplevel::FocusTarget,
    },
    ClickElement {
        element_ref: String,
    },
    WaitFor {
        condition: crate::condition::Condition,
        timeout_ms: u64,
    },
    WaitStable {
        frames: u8,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        region: Option<Region>,
    },
    Wait {
        #[serde(default = "default_wait_ms")]
        duration_ms: u64,
    },
    Move {
        x: i64,
        y: i64,
        #[serde(default)]
        keys: Option<Vec<String>>,
    },
    Click {
        x: i64,
        y: i64,
        button: Button,
        #[serde(default)]
        keys: Option<Vec<String>>,
    },
    DoubleClick {
        x: i64,
        y: i64,
        #[serde(default)]
        keys: Option<Vec<String>>,
    },
    Drag {
        path: Vec<Point>,
        #[serde(default)]
        keys: Option<Vec<String>>,
    },
    Scroll {
        x: i64,
        y: i64,
        scroll_x: i64,
        scroll_y: i64,
        #[serde(default)]
        keys: Option<Vec<String>>,
    },
    Keypress {
        keys: Vec<String>,
    },
    KeySequence {
        steps: Vec<KeyboardStep>,
    },
    Type {
        text: String,
        #[serde(default)]
        via_clipboard: bool,
        #[serde(default)]
        shift_paste: bool,
    },
}
fn default_wait_ms() -> u64 {
    250
}

impl Action {
    pub fn validate(&self) -> Result<()> {
        if let Self::KeySequence { steps } = self {
            ensure!((1..=16).contains(&steps.len()), "INVALID_SEQUENCE_LENGTH");
            let mut total_wait = 0;
            for step in steps {
                match step {
                    KeyboardStep::Keypress { keys } => {
                        crate::execute::sequence_chord(keys)?;
                    }
                    KeyboardStep::Wait { duration_ms } => {
                        ensure!(*duration_ms <= 1000, "INVALID_SEQUENCE_WAIT");
                        total_wait += duration_ms;
                    }
                }
            }
            ensure!(total_wait <= 5000, "INVALID_SEQUENCE_WAIT");
        }
        if let Self::Guide {
            region: Some(region),
        } = self
        {
            region.validate(u32::MAX, u32::MAX)?;
        }
        if let Self::ObserveView { view } = self {
            view.validate()?;
        }
        if let Self::ObserveWindow { window } = self {
            ensure!(
                window.id > 0 && window.pid != Some(0),
                "INVALID_TOPLEVEL_TARGET"
            );
        }
        if let Self::ClickElement { element_ref } = self {
            ensure!(
                (1..=128).contains(&element_ref.len()),
                "INVALID_ELEMENT_REFERENCE"
            );
        }
        if let Self::WaitFor {
            condition,
            timeout_ms,
        } = self
        {
            condition.validate()?;
            ensure!(
                (1..=30_000).contains(timeout_ms),
                "INVALID_CONDITION_TIMEOUT"
            );
        }
        if let Self::WaitStable { frames, region } = self {
            ensure!((2..=60).contains(frames), "INVALID_STABLE_FRAME_COUNT");
            if let Some(region) = region {
                region.validate(u32::MAX, u32::MAX)?;
            }
        }
        if let Self::Wait { duration_ms } = self {
            ensure!(*duration_ms <= 30_000, "INVALID_WAIT_DURATION");
        }
        if let Self::Type {
            text,
            via_clipboard,
            shift_paste,
        } = self
        {
            ensure!(!shift_paste || *via_clipboard, "INVALID_PASTE_SHORTCUT");
            validate_type_payload(text, *via_clipboard)?;
        }
        if let Self::Drag { path, .. } = self {
            ensure!((2..=1000).contains(&path.len()), "INVALID_PATH");
        }
        if let Some(keys) = self.keys() {
            ensure!(keys.iter().all(|key| !key.is_empty()), "INVALID_KEYS");
        }
        Ok(())
    }
    pub fn sends_input(&self) -> bool {
        !matches!(
            self,
            Self::Screenshot {}
                | Self::ObserveView { .. }
                | Self::ObserveWindow { .. }
                | Self::Guide { .. }
                | Self::WaitFor { .. }
                | Self::WaitStable { .. }
                | Self::Wait { .. }
        )
    }

    pub fn points(&self) -> Vec<Point> {
        match self {
            Self::Move { x, y, .. }
            | Self::Click { x, y, .. }
            | Self::DoubleClick { x, y, .. }
            | Self::Scroll { x, y, .. } => vec![Point { x: *x, y: *y }],
            Self::Drag { path, .. } => path.clone(),
            _ => vec![],
        }
    }

    pub fn has_points(&self) -> bool {
        matches!(
            self,
            Self::Move { .. }
                | Self::Click { .. }
                | Self::DoubleClick { .. }
                | Self::Drag { .. }
                | Self::Scroll { .. }
        )
    }

    pub fn keys(&self) -> Option<&Vec<String>> {
        match self {
            Self::Move { keys, .. }
            | Self::Click { keys, .. }
            | Self::DoubleClick { keys, .. }
            | Self::Drag { keys, .. }
            | Self::Scroll { keys, .. } => keys.as_ref(),
            Self::Keypress { keys } => Some(keys),
            _ => None,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_unknown_fields_and_boolean_coordinates() {
        for input in [
            r#"{"type":"screenshot","x":1}"#,
            r#"{"type":"move","x":true,"y":2}"#,
            r#"{"type":"type","text":"x","shell":"bad"}"#,
        ] {
            assert!(serde_json::from_str::<Action>(input).is_err());
        }
    }
    #[test]
    fn unicode_limit_counts_codepoints() {
        assert!(
            Action::Type {
                via_clipboard: false,
                shift_paste: false,
                text: "你".repeat(10_000)
            }
            .validate()
            .is_ok()
        );
        assert!(
            Action::Type {
                via_clipboard: false,
                shift_paste: false,
                text: "你".repeat(10_001)
            }
            .validate()
            .is_err()
        );
    }
    #[test]
    fn rejects_non_bmp_text_before_any_prefix_can_execute() {
        for text in ["safe prefix 😀 suffix", "𠀀", "𝄞"] {
            assert_eq!(
                Action::Type {
                    via_clipboard: false,
                    shift_paste: false,
                    text: text.into()
                }
                .validate()
                .unwrap_err()
                .to_string(),
                "UNSUPPORTED_NON_BMP_TEXT"
            );
        }
        assert!(
            Action::Type {
                via_clipboard: false,
                shift_paste: false,
                text: "中文 éÉ Ωω ✓ ☺".into()
            }
            .validate()
            .is_ok()
        );
    }
    #[test]
    fn rejects_short_drag() {
        assert!(
            Action::Drag {
                path: vec![],
                keys: None
            }
            .validate()
            .is_err()
        );
    }
}
