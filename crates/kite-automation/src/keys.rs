//! Key names ("Enter", "Tab", "Meta+A", "a") -> Input.dispatchKeyEvent params.
use anyhow::bail;
use serde_json::{json, Value};

/// Returns (keyDown params, keyUp params).
pub fn key_events(combo: &str) -> anyhow::Result<(Value, Value)> {
    let parts: Vec<&str> = combo.split('+').collect();
    let (key, mods) = parts.split_last().unwrap();
    let mut modifiers = 0;
    for m in mods {
        modifiers |= match *m {
            "Alt" | "Option" => 1,
            "Control" | "Ctrl" => 2,
            "Meta" | "Cmd" | "Command" => 4,
            "Shift" => 8,
            _ => bail!("unknown modifier {m:?} in {combo:?}"),
        };
    }

    let (key, code, key_code, text) = match *key {
        "Enter" => ("Enter".to_string(), "Enter".to_string(), 13, "\r".to_string()),
        "Tab" => ("Tab".into(), "Tab".into(), 9, String::new()),
        "Escape" | "Esc" => ("Escape".into(), "Escape".into(), 27, String::new()),
        "Backspace" => ("Backspace".into(), "Backspace".into(), 8, String::new()),
        "Delete" => ("Delete".into(), "Delete".into(), 46, String::new()),
        "Space" | " " => (" ".into(), "Space".into(), 32, " ".into()),
        "ArrowUp" => ("ArrowUp".into(), "ArrowUp".into(), 38, String::new()),
        "ArrowDown" => ("ArrowDown".into(), "ArrowDown".into(), 40, String::new()),
        "ArrowLeft" => ("ArrowLeft".into(), "ArrowLeft".into(), 37, String::new()),
        "ArrowRight" => ("ArrowRight".into(), "ArrowRight".into(), 39, String::new()),
        "Home" => ("Home".into(), "Home".into(), 36, String::new()),
        "End" => ("End".into(), "End".into(), 35, String::new()),
        "PageUp" => ("PageUp".into(), "PageUp".into(), 33, String::new()),
        "PageDown" => ("PageDown".into(), "PageDown".into(), 34, String::new()),
        k if k.chars().count() == 1 => {
            let c = k.chars().next().unwrap();
            let up = c.to_ascii_uppercase();
            let code = if c.is_ascii_alphabetic() {
                format!("Key{up}")
            } else if c.is_ascii_digit() {
                format!("Digit{c}")
            } else {
                String::new()
            };
            let key = if modifiers & 8 != 0 { up.to_string() } else { c.to_string() };
            (key.clone(), code, up as i64, key)
        }
        k => bail!("unknown key {k:?}"),
    };

    // With Ctrl/Meta held, no text is typed; editing shortcuts need an explicit command.
    let shortcut = modifiers & (2 | 4) != 0;
    let mut down = json!({
        "type": if text.is_empty() || shortcut { "rawKeyDown" } else { "keyDown" },
        "modifiers": modifiers, "key": key, "code": code,
        "windowsVirtualKeyCode": key_code, "nativeVirtualKeyCode": key_code,
    });
    if !text.is_empty() && !shortcut {
        down["text"] = json!(text);
        down["unmodifiedText"] = json!(text);
    }
    if shortcut {
        let cmd = match key.to_ascii_lowercase().as_str() {
            "a" => Some("selectAll"),
            "c" => Some("copy"),
            "v" => Some("paste"),
            "x" => Some("cut"),
            "z" => Some(if modifiers & 8 != 0 { "redo" } else { "undo" }),
            _ => None,
        };
        if let Some(cmd) = cmd {
            down["commands"] = json!([cmd]);
        }
    }
    let up = json!({
        "type": "keyUp", "modifiers": modifiers, "key": key, "code": code,
        "windowsVirtualKeyCode": key_code, "nativeVirtualKeyCode": key_code,
    });
    Ok((down, up))
}
