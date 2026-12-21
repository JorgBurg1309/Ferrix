// SPDX-License-Identifier: GPL-3.0-or-later
//! Windows keyboard input for engines that do not read the keyboard themselves (Servo tabs get raw
//! window messages): virtual-key codes to DOM `key` / `code` names, and the browser shortcut table
//! shared with WebView2 tabs (parsed from ui/shortcuts.js, so there is one list of shortcuts).

use std::collections::HashMap;

/// DOM `key` name of a non-character key (None: the key types a character).
pub fn named_key(vk: u16) -> Option<&'static str> {
    Some(match vk {
        0x08 => "Backspace",
        0x09 => "Tab",
        0x0C => "Clear",
        0x0D => "Enter",
        0x10 | 0xA0 | 0xA1 => "Shift",
        0x11 | 0xA2 | 0xA3 => "Control",
        0x12 | 0xA4 | 0xA5 => "Alt",
        0x13 => "Pause",
        0x14 => "CapsLock",
        0x1B => "Escape",
        0x21 => "PageUp",
        0x22 => "PageDown",
        0x23 => "End",
        0x24 => "Home",
        0x25 => "ArrowLeft",
        0x26 => "ArrowUp",
        0x27 => "ArrowRight",
        0x28 => "ArrowDown",
        0x2C => "PrintScreen",
        0x2D => "Insert",
        0x2E => "Delete",
        0x5B | 0x5C => "Meta",
        0x5D => "ContextMenu",
        0x70..=0x87 => F_KEYS[(vk - 0x70) as usize],
        0x90 => "NumLock",
        0x91 => "ScrollLock",
        0xA6 => "BrowserBack",
        0xA7 => "BrowserForward",
        0xA8 => "BrowserRefresh",
        0xAD => "AudioVolumeMute",
        0xAE => "AudioVolumeDown",
        0xAF => "AudioVolumeUp",
        0xB0 => "MediaTrackNext",
        0xB1 => "MediaTrackPrevious",
        0xB3 => "MediaPlayPause",
        _ => return None,
    })
}

const F_KEYS: [&str; 24] = [
    "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "F13", "F14", "F15",
    "F16", "F17", "F18", "F19", "F20", "F21", "F22", "F23", "F24",
];

/// DOM `code` name (physical key) for a virtual key; `extended` = the extended-key flag of the
/// message (right-hand Ctrl/Alt, numpad Enter).
pub fn code_name(vk: u16, extended: bool) -> String {
    let s = match vk {
        0x41..=0x5A => return format!("Key{}", char::from(vk as u8)),
        0x30..=0x39 => return format!("Digit{}", char::from(vk as u8)),
        0x60..=0x69 => return format!("Numpad{}", vk - 0x60),
        0x70..=0x87 => F_KEYS[(vk - 0x70) as usize],
        0x0D if extended => "NumpadEnter",
        0x10 | 0xA0 => "ShiftLeft",
        0xA1 => "ShiftRight",
        0x11 | 0xA2 if extended => "ControlRight",
        0x11 | 0xA2 => "ControlLeft",
        0xA3 => "ControlRight",
        0x12 | 0xA4 if extended => "AltRight",
        0x12 | 0xA4 => "AltLeft",
        0xA5 => "AltRight",
        0x5B => "MetaLeft",
        0x5C => "MetaRight",
        0x20 => "Space",
        0x6A => "NumpadMultiply",
        0x6B => "NumpadAdd",
        0x6D => "NumpadSubtract",
        0x6E => "NumpadDecimal",
        0x6F => "NumpadDivide",
        0xBA => "Semicolon",
        0xBB => "Equal",
        0xBC => "Comma",
        0xBD => "Minus",
        0xBE => "Period",
        0xBF => "Slash",
        0xC0 => "Backquote",
        0xDB => "BracketLeft",
        0xDC => "Backslash",
        0xDD => "BracketRight",
        0xDE => "Quote",
        0xE2 => "IntlBackslash",
        _ => named_key(vk).unwrap_or("Unidentified"),
    };
    s.to_string()
}

/// `code` names whose shortcut key name is not the typed character (same as CODE_KEYS in
/// ui/shortcuts.js).
fn code_key(code: &str) -> Option<&'static str> {
    Some(match code {
        "Equal" => "=",
        "Minus" | "NumpadSubtract" => "-",
        "NumpadAdd" => "+",
        "Numpad0" => "0",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        _ => return None,
    })
}

/// The combo string of a key press as ui/shortcuts.js builds it ("Ctrl+Shift+T", "F5", "Ctrl+,").
/// `key` is the DOM key value (named key or typed character).
pub fn combo(ctrl: bool, alt: bool, shift: bool, code: &str, key: &str) -> String {
    let name = if let Some(l) = code.strip_prefix("Key") {
        l.to_string()
    } else if let Some(d) = code.strip_prefix("Digit") {
        d.to_string()
    } else if let Some(k) = code_key(code) {
        k.to_string()
    } else {
        key.to_string()
    };
    let mut s = String::new();
    if ctrl {
        s.push_str("Ctrl+");
    }
    if alt {
        s.push_str("Alt+");
    }
    if shift {
        s.push_str("Shift+");
    }
    s + &name
}

/// The shortcut table (combo -> command) of ui/shortcuts.js.
pub fn shortcut_map(js: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Some(start) = js.find("const MAP = {") else {
        return map;
    };
    let body = &js[start..];
    let body = &body[..body.find("};").unwrap_or(body.len())];
    // Pairs look like  "Ctrl+T": "newTab"
    let parts: Vec<&str> = body.split('"').collect();
    let mut i = 1;
    while i + 2 < parts.len() {
        if parts[i + 1].trim() == ":" {
            map.insert(parts[i].to_string(), parts[i + 2].to_string());
            i += 4;
        } else {
            i += 2;
        }
    }
    for n in 1..=9 {
        map.insert(format!("Ctrl+{n}"), format!("tab{n}"));
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    const JS: &str = include_str!("../ui/shortcuts.js");

    #[test]
    fn map_from_shortcuts_js() {
        let m = shortcut_map(JS);
        assert_eq!(m["Ctrl+T"], "newTab");
        assert_eq!(m["Ctrl+Shift+T"], "reopenTab");
        assert_eq!(m["F12"], "devtools");
        assert_eq!(m["Alt+ArrowLeft"], "back");
        assert_eq!(m["Ctrl+,"], "settings");
        assert_eq!(m["Ctrl+="], "zoomIn");
        assert_eq!(m["Ctrl+9"], "tab9");
        assert!(m.len() > 50, "{}", m.len());
    }

    #[test]
    fn combos_match_the_js_rules() {
        let m = shortcut_map(JS);
        let c = combo(true, false, false, &code_name(0x54, false), "t");
        assert_eq!(c, "Ctrl+T");
        assert_eq!(m[&c], "newTab");
        assert_eq!(
            combo(true, false, true, &code_name(0x54, false), "T"),
            "Ctrl+Shift+T"
        );
        assert_eq!(
            combo(false, false, false, &code_name(0x74, false), "F5"),
            "F5"
        );
        assert_eq!(
            combo(true, false, false, &code_name(0xBB, false), "="),
            "Ctrl+="
        );
        assert_eq!(
            combo(true, false, false, &code_name(0xBC, false), ","),
            "Ctrl+,"
        );
        assert_eq!(
            combo(false, true, false, &code_name(0x25, false), "ArrowLeft"),
            "Alt+ArrowLeft"
        );
        assert_eq!(m["Alt+ArrowLeft"], "back");
    }

    #[test]
    fn key_names() {
        assert_eq!(named_key(0x0D), Some("Enter"));
        assert_eq!(named_key(0x41), None);
        assert_eq!(named_key(0x7B), Some("F12"));
        assert_eq!(code_name(0x41, false), "KeyA");
        assert_eq!(code_name(0x35, false), "Digit5");
        assert_eq!(code_name(0x0D, true), "NumpadEnter");
        assert_eq!(code_name(0x11, true), "ControlRight");
        assert_eq!(code_name(0x25, false), "ArrowLeft");
        assert_eq!(code_name(0xFF, false), "Unidentified");
    }
}
