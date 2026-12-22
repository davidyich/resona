use serde_json::Value;

// Key positions and protocol masks must stay in the same order as
// desktop/dictation.ts. Extended Windows scan codes carry bit 8.
const MODIFIERS: [(&str, u8); 5] = [
    ("Control", 2),
    ("Alt", 1),
    ("Shift", 8),
    ("Meta", 4),
    ("Fn", 16),
];
const KEYS: &[(&str, i16, Option<i16>)] = &[
    ("KeyA", 0, Some(0x1e)),
    ("KeyB", 11, Some(0x30)),
    ("KeyC", 8, Some(0x2e)),
    ("KeyD", 2, Some(0x20)),
    ("KeyE", 14, Some(0x12)),
    ("KeyF", 3, Some(0x21)),
    ("KeyG", 5, Some(0x22)),
    ("KeyH", 4, Some(0x23)),
    ("KeyI", 34, Some(0x17)),
    ("KeyJ", 38, Some(0x24)),
    ("KeyK", 40, Some(0x25)),
    ("KeyL", 37, Some(0x26)),
    ("KeyM", 46, Some(0x32)),
    ("KeyN", 45, Some(0x31)),
    ("KeyO", 31, Some(0x18)),
    ("KeyP", 35, Some(0x19)),
    ("KeyQ", 12, Some(0x10)),
    ("KeyR", 15, Some(0x13)),
    ("KeyS", 1, Some(0x1f)),
    ("KeyT", 17, Some(0x14)),
    ("KeyU", 32, Some(0x16)),
    ("KeyV", 9, Some(0x2f)),
    ("KeyW", 13, Some(0x11)),
    ("KeyX", 7, Some(0x2d)),
    ("KeyY", 16, Some(0x15)),
    ("KeyZ", 6, Some(0x2c)),
    ("Digit0", 29, Some(0x0b)),
    ("Digit1", 18, Some(0x02)),
    ("Digit2", 19, Some(0x03)),
    ("Digit3", 20, Some(0x04)),
    ("Digit4", 21, Some(0x05)),
    ("Digit5", 23, Some(0x06)),
    ("Digit6", 22, Some(0x07)),
    ("Digit7", 26, Some(0x08)),
    ("Digit8", 28, Some(0x09)),
    ("Digit9", 25, Some(0x0a)),
    ("F1", 122, Some(0x3b)),
    ("F2", 120, Some(0x3c)),
    ("F3", 99, Some(0x3d)),
    ("F4", 118, Some(0x3e)),
    ("F5", 96, Some(0x3f)),
    ("F6", 97, Some(0x40)),
    ("F7", 98, Some(0x41)),
    ("F8", 100, Some(0x42)),
    ("F9", 101, Some(0x43)),
    ("F10", 109, Some(0x44)),
    ("F11", 103, Some(0x57)),
    ("F12", 111, Some(0x58)),
    ("F13", 105, Some(0x64)),
    ("F14", 107, Some(0x65)),
    ("F15", 113, Some(0x66)),
    ("F16", 106, Some(0x67)),
    ("F17", 64, Some(0x68)),
    ("F18", 79, Some(0x69)),
    ("F19", 80, Some(0x6a)),
    ("F20", 90, Some(0x6b)),
    ("Fn", 63, None),
    ("Space", 49, Some(0x39)),
    ("Enter", 36, Some(0x1c)),
    ("Tab", 48, Some(0x0f)),
    ("Escape", 53, Some(0x01)),
    ("Backspace", 51, Some(0x0e)),
    ("Delete", 117, Some(0x153)),
    ("Insert", 114, Some(0x152)),
    ("Home", 115, Some(0x147)),
    ("End", 119, Some(0x14f)),
    ("PageUp", 116, Some(0x149)),
    ("PageDown", 121, Some(0x151)),
    ("ArrowUp", 126, Some(0x148)),
    ("ArrowDown", 125, Some(0x150)),
    ("ArrowLeft", 123, Some(0x14b)),
    ("ArrowRight", 124, Some(0x14d)),
    ("Backquote", 50, Some(0x29)),
    ("Minus", 27, Some(0x0c)),
    ("Equal", 24, Some(0x0d)),
    ("BracketLeft", 33, Some(0x1a)),
    ("BracketRight", 30, Some(0x1b)),
    ("Backslash", 42, Some(0x2b)),
    ("IntlBackslash", 10, Some(0x56)),
    ("Semicolon", 41, Some(0x27)),
    ("Quote", 39, Some(0x28)),
    ("Comma", 43, Some(0x33)),
    ("Period", 47, Some(0x34)),
    ("Slash", 44, Some(0x35)),
    ("Numpad0", 82, Some(0x52)),
    ("Numpad1", 83, Some(0x4f)),
    ("Numpad2", 84, Some(0x50)),
    ("Numpad3", 85, Some(0x51)),
    ("Numpad4", 86, Some(0x4b)),
    ("Numpad5", 87, Some(0x4c)),
    ("Numpad6", 88, Some(0x4d)),
    ("Numpad7", 89, Some(0x47)),
    ("Numpad8", 91, Some(0x48)),
    ("Numpad9", 92, Some(0x49)),
    ("NumpadDecimal", 65, Some(0x53)),
    ("NumpadMultiply", 67, Some(0x37)),
    ("NumpadAdd", 69, Some(0x4e)),
    ("NumpadDivide", 75, Some(0x135)),
    ("NumpadEnter", 76, Some(0x11c)),
    ("NumpadSubtract", 78, Some(0x4a)),
    ("NumpadEqual", 81, None),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Mac,
}

pub const PLATFORM: Platform = if cfg!(target_os = "macos") {
    Platform::Mac
} else {
    Platform::Windows
};

fn function(key: &str) -> bool {
    key.starts_with('F') && key.as_bytes().get(1).is_some_and(u8::is_ascii_digit)
}

fn typing(key: &str) -> bool {
    key.starts_with("Key")
        || key.starts_with("Digit")
        || key.starts_with("Numpad")
        || matches!(
            key,
            "Backquote"
                | "Minus"
                | "Equal"
                | "BracketLeft"
                | "BracketRight"
                | "Backslash"
                | "IntlBackslash"
                | "Semicolon"
                | "Quote"
                | "Comma"
                | "Period"
                | "Slash"
        )
}

impl Platform {
    pub fn default_hold(self) -> &'static str {
        if self == Self::Mac {
            "Fn"
        } else {
            "Control+Meta"
        }
    }
    pub fn default_hands_free(self) -> &'static str {
        if self == Self::Mac {
            "Fn+Space"
        } else {
            "Alt+KeyD"
        }
    }
    fn keys(self) -> impl Iterator<Item = (&'static str, i16)> {
        KEYS.iter().filter_map(move |&(name, mac, win)| {
            Some((name, if self == Self::Mac { mac } else { win? }))
        })
    }

    pub fn normalize(self, value: &str) -> Option<String> {
        if value.len() > 50 {
            return None;
        }
        if value == "Control+Meta" && self == Self::Windows {
            return Some(value.to_owned());
        }
        let mut parts = value.split('+').collect::<Vec<_>>();
        let key = parts.pop()?;
        if !self.keys().any(|(name, _)| name == key) {
            return None;
        }
        let mut ordered: Vec<_> = MODIFIERS
            .iter()
            .filter_map(|(name, _)| parts.contains(name).then_some(*name))
            .collect();
        if ordered.len() != parts.len()
            || (self == Self::Windows && ordered.contains(&"Fn"))
            || (key == "Fn" && !ordered.is_empty())
            || (ordered == ["Shift"] && typing(key))
            || (ordered.is_empty() && key != "Fn" && !function(key))
        {
            return None;
        }
        ordered.push(key);
        Some(ordered.join("+"))
    }

    fn legacy(self, value: &Value) -> Option<String> {
        match value.as_u64() {
            Some(8) if self == Self::Mac => Some("Fn".into()),
            Some(v @ 8..=10) => Some(format!("F{v}")),
            _ => self.normalize(value.as_str()?),
        }
    }

    pub fn initial_hold(self, value: &Value, migrated: bool) -> String {
        if !migrated
            && self == Self::Windows
            && (matches!(value.as_str(), Some("Alt+KeyD" | "F8")) || value.as_u64() == Some(8))
        {
            return self.default_hold().into();
        }
        self.legacy(value)
            .unwrap_or_else(|| self.default_hold().into())
    }

    pub fn initial_hands_free(self, value: &Value, hold: &str, meetings: &[&str]) -> String {
        let next = self
            .legacy(value)
            .unwrap_or_else(|| self.default_hands_free().into());
        let fallback = if self == Self::Mac {
            "Fn+Enter"
        } else {
            "Control+Alt+KeyD"
        };
        let used: Vec<_> = std::iter::once(hold)
            .chain(meetings.iter().copied())
            .map(identity)
            .collect();
        [
            next.as_str(),
            fallback,
            "Control+Shift+KeyD",
            "Control+Alt+Shift+KeyD",
        ]
        .into_iter()
        .find(|candidate| !used.contains(&identity(candidate)))
        .unwrap_or(&next)
        .to_owned()
    }

    pub fn native(self, shortcut: &str) -> Option<(i16, u8)> {
        let normalized = self.normalize(shortcut)?;
        if normalized == "Control+Meta" {
            return Some((-1, 6));
        }
        let mut parts = normalized.split('+').collect::<Vec<_>>();
        let key = parts.pop()?;
        let code = self.keys().find(|(name, _)| *name == key)?.1;
        let mask = MODIFIERS
            .iter()
            .filter(|(name, _)| parts.contains(name))
            .fold(0, |v, (_, bit)| v | bit);
        Some((code, mask))
    }

    pub fn shortcut(self, code: i16, mask: u8) -> Option<String> {
        if self == Self::Windows && (code, mask) == (-1, 6) {
            return Some("Control+Meta".into());
        }
        let key = self.keys().find(|(_, id)| *id == code)?.0;
        if key == "Fn" && mask & 16 != 0 {
            return None;
        }
        self.from_key(key, mask)
    }

    pub fn from_key(self, key: &str, mask: u8) -> Option<String> {
        if self == Self::Windows
            && mask == 6
            && matches!(
                key,
                "ControlLeft" | "ControlRight" | "MetaLeft" | "MetaRight"
            )
        {
            return Some("Control+Meta".into());
        }
        let mut parts: Vec<_> = MODIFIERS
            .iter()
            .filter_map(|(name, bit)| {
                (mask & bit != 0 && !(key == "Fn" && *name == "Fn")).then_some(*name)
            })
            .collect();
        parts.push(key);
        self.normalize(&parts.join("+"))
    }

    /// Convert a focused editor's physical key to the meeting preferences
    /// format. The modifier mask is shared with the dictation helper.
    pub fn meeting_key(self, code: &str, mask: u8) -> Option<String> {
        let key = code
            .strip_prefix("Key")
            .or_else(|| code.strip_prefix("Digit"))
            .unwrap_or(code);
        let mut parts = Vec::new();
        if self == Self::Mac && mask & 4 != 0 {
            parts.push("Command");
        }
        for (name, bit) in [("Control", 2), ("Alt", 1), ("Shift", 8)] {
            if mask & bit != 0 {
                parts.push(name);
            }
        }
        if parts.is_empty() || parts == ["Shift"] || !crate::meeting::allowed(key) {
            return None;
        }
        parts.push(key);
        Some(parts.join("+"))
    }

    pub(crate) fn capture_args(self) -> [String; 3] {
        let codes = |test: fn(&str) -> bool| {
            self.keys()
                .filter(|(name, _)| test(name))
                .map(|(_, code)| code.to_string())
                .collect::<Vec<_>>()
                .join(",")
        };
        [codes(|_| true), codes(function), codes(typing)]
    }

    pub fn label(self, shortcut: &str, space: &str) -> String {
        shortcut
            .split('+')
            .map(|part| {
                match part {
                    "Control" => "Ctrl",
                    "Alt" if self == Self::Mac => "Option",
                    "Meta" if self == Self::Mac => "Cmd",
                    "Meta" => "Win",
                    "Backquote" => "`",
                    "Minus" => "-",
                    "Equal" => "=",
                    "BracketLeft" => "[",
                    "BracketRight" => "]",
                    "Backslash" => "\\",
                    "IntlBackslash" => "ISO \\",
                    "Semicolon" => ";",
                    "Quote" => "'",
                    "Comma" => ",",
                    "Period" => ".",
                    "Slash" => "/",
                    "ArrowUp" => "↑",
                    "ArrowDown" => "↓",
                    "ArrowLeft" => "←",
                    "ArrowRight" => "→",
                    "Space" => space,
                    other => other
                        .strip_prefix("Key")
                        .or_else(|| other.strip_prefix("Digit"))
                        .unwrap_or(other),
                }
                .replacen("Numpad", "Num ", 1)
            })
            .collect::<Vec<_>>()
            .join(" + ")
    }
}

pub(crate) fn identity(shortcut: &str) -> String {
    let mut keys: Vec<_> = shortcut
        .split('+')
        .map(|part| match part {
            "Meta" => "Command",
            other => other
                .strip_prefix("Key")
                .or_else(|| other.strip_prefix("Digit"))
                .unwrap_or(other),
        })
        .collect();
    keys.sort_unstable();
    keys.join("+")
}

pub fn collide(hold: &str, hands_free: &str, meetings: &[&str]) -> bool {
    let mut used = std::collections::HashSet::new();
    [hold, hands_free]
        .into_iter()
        .chain(meetings.iter().copied())
        .filter(|s| !s.is_empty())
        .any(|s| !used.insert(identity(s)))
}
