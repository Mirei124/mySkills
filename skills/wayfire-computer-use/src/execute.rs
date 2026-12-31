use crate::{
    action::{self, Action, Button, KeyboardStep, Point},
    desktop::Input,
};
use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    time::{Duration, Instant},
};

const DEADLINE: Duration = Duration::from_secs(30);
const KEY_SETTLE: Duration = Duration::from_millis(50);

pub(crate) fn text_preflight(text: &str) -> Value {
    let native = action::validate_type_payload(text, false).and_then(|()| {
        text.chars().try_fold(Duration::ZERO, |delay, value| {
            let character_delay = match character(value)? {
                Character::Key(..) => KEY_SETTLE * 2,
                Character::Unicode(..) => crate::desktop::UNICODE_SETTLE * 3,
            };
            Ok(delay + character_delay)
        })
    });
    let clipboard = action::validate_type_payload(text, true);
    let within_deadline = native.as_ref().is_ok_and(|delay| delay < &DEADLINE);
    let recommended_mode = if within_deadline {
        "native"
    } else if clipboard.is_ok() {
        "clipboard_if_authorized"
    } else {
        "payload_too_large"
    };
    json!({
        "status":"ok", "sends_input":false,
        "code_points":text.chars().count(), "utf8_bytes":text.len(),
        "native":{
            "eligible":native.is_ok(),
            "failure":native.as_ref().err().map(ToString::to_string),
            "scheduled_delay_ms":native.as_ref().ok().map(Duration::as_millis),
            "deadline_ms":DEADLINE.as_millis(),
            "delay_within_deadline":within_deadline,
            "max_code_points":action::MAX_NATIVE_TEXT,
        },
        "clipboard":{
            "eligible_payload":clipboard.is_ok(),
            "failure":clipboard.as_ref().err().map(ToString::to_string),
            "requires_authorization":true,
            "max_code_points":action::MAX_CLIPBOARD_TEXT,
            "max_utf8_bytes":action::MAX_CLIPBOARD_BYTES,
        },
        "recommended_mode":recommended_mode,
    })
}

pub fn key(name: &str) -> Result<(u32, u32)> {
    let name = name.to_ascii_uppercase();
    let pair = match name.as_str() {
        "CTRL" | "CONTROL" => (29, 4),
        "SHIFT" => (42, 1),
        "ALT" => (56, 8),
        "SUPER" | "META" => (125, 64),
        "ENTER" | "RETURN" => (28, 0),
        "TAB" => (15, 0),
        "ESC" | "ESCAPE" => (1, 0),
        "BACKSPACE" => (14, 0),
        "DELETE" => (111, 0),
        "LEFT" | "ARROWLEFT" => (105, 0),
        "RIGHT" | "ARROWRIGHT" => (106, 0),
        "UP" | "ARROWUP" => (103, 0),
        "DOWN" | "ARROWDOWN" => (108, 0),
        "HOME" => (102, 0),
        "END" => (107, 0),
        "PAGEUP" => (104, 0),
        "PAGEDOWN" => (109, 0),
        "SPACE" => (57, 0),
        _ => {
            for (letters, start) in [
                ("QWERTYUIOP", 16),
                ("ASDFGHJKL", 30),
                ("ZXCVBNM", 44),
                ("1234567890", 2),
            ] {
                if name.len() == 1
                    && let Some(index) = letters.find(&name)
                {
                    return Ok((start + index as u32, 0));
                }
            }
            if let Some(number) = name.strip_prefix('F').and_then(|n| n.parse::<u32>().ok())
                && (1..=12).contains(&number)
            {
                return Ok((
                    if number <= 10 {
                        58 + number
                    } else {
                        76 + number
                    },
                    0,
                ));
            }
            bail!("UNSUPPORTED_KEY")
        }
    };
    Ok(pair)
}
pub(crate) fn sequence_chord(names: &[String]) -> Result<Vec<(u32, u32)>> {
    ensure!((1..=3).contains(&names.len()), "UNSAFE_SEQUENCE_CHORD");
    let keys = names
        .iter()
        .map(|name| key(name))
        .collect::<Result<Vec<_>>>()?;
    let (&(code, mask), modifiers) = keys.split_last().unwrap();
    ensure!(mask == 0, "UNSAFE_SEQUENCE_CHORD");
    let mut seen = 0;
    for &(_, modifier) in modifiers {
        ensure!(
            matches!(modifier, 1 | 4) && seen & modifier == 0,
            "UNSAFE_SEQUENCE_CHORD"
        );
        seen |= modifier;
    }
    let movement = matches!(code, 102..=109);
    let text_or_tab = matches!(code, 2..=11 | 15..=25 | 30..=38 | 44..=50 | 57);
    let select_all = seen == 4 && code == 30;
    ensure!(
        movement || (seen & 4 == 0 && text_or_tab) || select_all,
        "UNSAFE_SEQUENCE_CHORD"
    );
    Ok(keys)
}

fn chord(input: &mut Input, keys: &[(u32, u32)], check: &dyn Fn() -> Result<()>) -> Result<()> {
    let mut mask = 0;
    for &(code, modifier) in keys {
        check()?;
        input.key(code, true)?;
        mask |= modifier;
        input.modifiers(mask)?;
    }
    Ok(())
}

#[derive(Debug, PartialEq)]
enum Character {
    Key(u32, u32),
    Unicode(char),
}
fn character(c: char) -> Result<Character> {
    let special = match c {
        '\n' => Some(28),
        '\t' => Some(15),
        ' ' => Some(57),
        _ => None,
    };
    if let Some(code) = special {
        return Ok(Character::Key(code, 0));
    }
    if c.is_ascii_alphanumeric() {
        let (code, _) = key(&c.to_string())?;
        return Ok(Character::Key(code, u32::from(c.is_ascii_uppercase())));
    }
    let codes = [12, 13, 26, 27, 39, 40, 41, 51, 52, 53, 43];
    for (chars, mask) in [("-=[];'`,./\\", 0), ("_+{}:\"~<>?|", 1)] {
        if let Some(index) = chars.chars().position(|v| v == c) {
            return Ok(Character::Key(codes[index], mask));
        }
    }
    if let Some(index) = "!@#$%^&*()".chars().position(|v| v == c) {
        return Ok(Character::Key(2 + index as u32, 1));
    }
    ensure!(!c.is_control(), "UNSUPPORTED_UNICODE");
    Ok(Character::Unicode(c))
}
fn active(cancel: &dyn Fn() -> Result<()>, deadline: Instant) -> Result<()> {
    cancel()?;
    ensure!(Instant::now() < deadline, "ACTION_TIMEOUT");
    Ok(())
}
fn sleep(duration: Duration, cancel: &dyn Fn() -> Result<()>, deadline: Instant) -> Result<()> {
    let end = Instant::now() + duration;
    while Instant::now() < end {
        active(cancel, deadline)?;
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(())
}
fn set_clipboard(text: &str, cancel: &dyn Fn() -> Result<()>, deadline: Instant) -> Result<()> {
    use wl_clipboard_rs::{
        copy::{MimeSource, MimeType, Options, Source},
        paste,
    };
    // Selection ownership and key input travel on separate Wayland connections.
    // Wait for this offer to become visible before delivering the paste chord.
    let marker = crate::session::token("application/x-wayfire-clipboard-")?;
    Options::new()
        .copy_multi(vec![
            MimeSource {
                source: Source::Bytes(text.as_bytes().into()),
                mime_type: MimeType::Text,
            },
            MimeSource {
                source: Source::Bytes(Box::default()),
                mime_type: MimeType::Specific(marker.clone()),
            },
        ])
        .map_err(|e| anyhow::anyhow!("CLIPBOARD_SET_FAILED: {e}"))?;
    let until = deadline.min(Instant::now() + Duration::from_secs(2));
    loop {
        active(cancel, deadline)?;
        match paste::get_mime_types(paste::ClipboardType::Regular, paste::Seat::Unspecified) {
            Ok(types) if types.contains(&marker) => return Ok(()),
            Ok(_) | Err(paste::Error::ClipboardEmpty) => {}
            Err(error) => bail!("CLIPBOARD_VERIFY_FAILED: {error}"),
        }
        ensure!(Instant::now() < until, "CLIPBOARD_OWNERSHIP_UNCONFIRMED");
        sleep(Duration::from_millis(10), cancel, deadline)?;
    }
}

pub(crate) struct Checks<'a> {
    pub cancel: &'a dyn Fn() -> Result<()>,
    pub keyboard: &'a dyn Fn(bool) -> Result<()>,
    pub pointer: &'a dyn Fn(&Point, bool, bool) -> Result<()>,
    pub completed_steps: &'a Cell<usize>,
}

pub fn execute(
    input: &mut Input,
    action: &Action,
    width: u32,
    height: u32,
    checks: Checks<'_>,
) -> Result<()> {
    action.validate()?;
    let points = action.points();
    for point in &points {
        ensure!(
            point.x >= 0
                && point.y >= 0
                && point.x < i64::from(width)
                && point.y < i64::from(height),
            "COORDINATE_OUT_OF_BOUNDS"
        );
    }
    let keys: Vec<_> = action
        .keys()
        .into_iter()
        .flatten()
        .map(|k| key(k))
        .collect::<Result<_>>()?;
    let chars = match action {
        Action::Type {
            text,
            via_clipboard: false,
            ..
        } => text.chars().map(character).collect::<Result<Vec<_>>>()?,
        _ => vec![],
    };
    let deadline = Instant::now() + DEADLINE;
    let cancel = checks.cancel;
    let result = (|| {
        let check_target = |may_send| {
            active(cancel, deadline)?;
            (checks.keyboard)(may_send)?;
            active(cancel, deadline)
        };
        let check = || check_target(true);
        let pointer = |point: &Point, at_cursor, may_send| {
            active(cancel, deadline)?;
            (checks.pointer)(point, at_cursor, may_send)?;
            active(cancel, deadline)
        };
        if let Some(point) = points.first() {
            pointer(point, false, false)?;
        }
        chord(input, &keys, &check)?;
        match action {
            Action::WaitStable { .. }
            | Action::ObserveWindow { .. }
            | Action::ObserveView { .. }
            | Action::Guide { .. }
            | Action::WaitFor { .. }
            | Action::ClickElement { .. } => {
                bail!("ACTION_REQUIRES_OWNER")
            }
            Action::Screenshot {} | Action::Keypress { .. } => {}
            Action::KeySequence { steps } => {
                for step in steps {
                    check_target(false)?;
                    match step {
                        KeyboardStep::Keypress { keys } => {
                            chord(input, &sequence_chord(keys)?, &check)?;
                            input.release()?;
                            sleep(Duration::from_millis(50), cancel, deadline)?;
                        }
                        KeyboardStep::Wait { duration_ms } => {
                            let end = Instant::now() + Duration::from_millis(*duration_ms);
                            while Instant::now() < end {
                                sleep(
                                    end.saturating_duration_since(Instant::now())
                                        .min(Duration::from_millis(50)),
                                    cancel,
                                    deadline,
                                )?;
                                check_target(false)?;
                            }
                        }
                    }
                    checks.completed_steps.set(checks.completed_steps.get() + 1);
                }
                check_target(false)?;
            }
            Action::Wait { duration_ms } => {
                sleep(Duration::from_millis(*duration_ms), cancel, deadline)?
            }
            Action::Type {
                text,
                via_clipboard: true,
                shift_paste,
            } => {
                ensure!(
                    input
                        .desktop
                        .state
                        .globals
                        .contains_key("zwlr_data_control_manager_v1"),
                    "CLIPBOARD_UNAVAILABLE"
                );
                check()?;
                set_clipboard(text, cancel, deadline)?;
                check()?;
                input.key(29, true)?;
                if *shift_paste {
                    input.key(42, true)?;
                }
                input.modifiers(if *shift_paste { 5 } else { 4 })?;
                check()?;
                input.key(47, true)?;
                input.key(47, false)?;
                sleep(Duration::from_millis(50), cancel, deadline)?;
            }
            Action::Type { .. } => {
                for c in chars {
                    active(cancel, deadline)?;
                    match c {
                        Character::Unicode(c) => input.unicode(c, check)?,
                        Character::Key(code, mask) => {
                            // Activate this keyboard before setting Shift. A
                            // compositor can switch keyboards on the first key
                            // event and replace modifiers sent before that event.
                            check()?;
                            if mask != 0 {
                                input.key(42, true)?;
                            }
                            input.modifiers(mask)?;
                            sleep(KEY_SETTLE, cancel, deadline)?;
                            check()?;
                            input.key(code, true)?;
                            input.key(code, false)?;
                            // A Wayland roundtrip acknowledges the compositor,
                            // not an input-method relay or the focused client.
                            // Keep this character's modifiers stable while it
                            // is delivered before beginning the next character.
                            sleep(KEY_SETTLE, cancel, deadline)?;
                            if mask != 0 {
                                input.key(42, false)?;
                            }
                            input.modifiers(0)?;
                        }
                    }
                }
            }
            Action::Drag { path, .. } => {
                pointer(&path[0], false, true)?;
                input.motion(path[0].x as u32, path[0].y as u32, width, height)?;
                pointer(&path[0], true, true)?;
                input.button(272, true)?;
                for point in &path[1..] {
                    pointer(point, false, true)?;
                    input.motion(point.x as u32, point.y as u32, width, height)?;
                    sleep(Duration::from_millis(10), cancel, deadline)?;
                }
                input.button(272, false)?;
            }
            _ => {
                if matches!(action, Action::Click { .. }) {
                    check()?;
                }
                pointer(&points[0], false, true)?;
                input.motion(points[0].x as u32, points[0].y as u32, width, height)?;
                match action {
                    Action::Click { button, .. } => {
                        let code = match button {
                            Button::Left => 272,
                            Button::Right => 273,
                            Button::Wheel | Button::Middle => 274,
                            Button::Back => 275,
                            Button::Forward => 276,
                        };
                        check()?;
                        pointer(&points[0], true, true)?;
                        input.button(code, true)?;
                        input.button(code, false)?;
                    }
                    Action::DoubleClick { .. } => {
                        for _ in 0..2 {
                            pointer(&points[0], true, true)?;
                            input.button(272, true)?;
                            input.button(272, false)?;
                            sleep(Duration::from_millis(60), cancel, deadline)?;
                        }
                    }
                    Action::Scroll {
                        scroll_x, scroll_y, ..
                    } => {
                        pointer(&points[0], true, true)?;
                        if *scroll_y != 0 {
                            input.axis(false, *scroll_y as f64 / 10.)?;
                        }
                        if *scroll_x != 0 {
                            input.axis(true, *scroll_x as f64 / 10.)?;
                        }
                    }
                    _ => {}
                }
            }
        };
        Ok(())
    })();
    let release = input.release();
    match (result, release) {
        (Err(error), _) => Err(error),
        (Ok(()), Err(error)) => Err(error),
        (Ok(()), Ok(())) => {
            std::thread::sleep(Duration::from_millis(50));
            Ok(())
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aliases_and_function_keys() {
        assert_eq!(key("CONTROL").unwrap(), (29, 4));
        assert_eq!(key("F11").unwrap(), (87, 0));
        assert_eq!(key("F12").unwrap(), (88, 0));
        assert!(key("CMD").is_err());
        assert!(key("F13").is_err());
    }
    #[test]
    fn characters_preserve_text_semantics() {
        assert_eq!(character('A').unwrap(), Character::Key(30, 1));
        assert_eq!(character('!').unwrap(), Character::Key(2, 1));
        assert_eq!(character('你').unwrap(), Character::Unicode('你'));
        assert!(character('\0').is_err());
    }
}
