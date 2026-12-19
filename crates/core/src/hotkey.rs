//! A global hotkey as `RegisterHotKey` wants it (MOD_* bits + a virtual-key
//! code), written the way the GTK app shows it: "Alt + F10".

use serde::{Deserialize, Serialize};

pub const MOD_ALT: u32 = 0x1;
pub const MOD_CONTROL: u32 = 0x2;
pub const MOD_SHIFT: u32 = 0x4;
pub const MOD_WIN: u32 = 0x8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Hotkey {
    pub mods: u32,
    pub vk: u32,
}

impl Hotkey {
    pub const fn new(mods: u32, vk: u32) -> Self {
        Self { mods, vk }
    }
}

/// Virtual-key names; also how gpui names the keys (lower-cased).
const NAMED: &[(u32, &str)] = &[
    (0x08, "Backspace"),
    (0x09, "Tab"),
    (0x0D, "Enter"),
    (0x13, "Pause"),
    (0x1B, "Escape"),
    (0x20, "Space"),
    (0x21, "PageUp"),
    (0x22, "PageDown"),
    (0x23, "End"),
    (0x24, "Home"),
    (0x25, "Left"),
    (0x26, "Up"),
    (0x27, "Right"),
    (0x28, "Down"),
    (0x2C, "PrintScreen"),
    (0x2D, "Insert"),
    (0x2E, "Delete"),
];

/// "F10", "1", "A", "PageUp", "Num 5", … for a virtual-key code.
pub fn key_name(vk: u32) -> String {
    match vk {
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(vk).map(String::from).unwrap_or_default(),
        0x60..=0x69 => format!("Num {}", vk - 0x60),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        _ => NAMED.iter().find(|(v, _)| *v == vk).map(|(_, n)| n.to_string()).unwrap_or_else(|| format!("0x{vk:02X}")),
    }
}

/// The virtual-key code for a key name ("f10", "a", "1", "pageup", …), as
/// `key_name` writes it or gpui reports it. Case-insensitive.
pub fn vk_from_name(name: &str) -> Option<u32> {
    let up = name.trim().to_ascii_uppercase();
    let mut chars = up.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c.is_ascii_alphanumeric() {
            return Some(c as u32);
        }
    }
    if let Some(n) = up.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()) {
        return (1..=24).contains(&n).then_some(0x6F + n);
    }
    if let Some(n) = up.strip_prefix("NUM ").and_then(|n| n.parse::<u32>().ok()) {
        return (n <= 9).then_some(0x60 + n);
    }
    NAMED.iter().find(|(_, n)| n.to_ascii_uppercase() == up).map(|(v, _)| *v)
}

impl std::fmt::Display for Hotkey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut parts = Vec::new();
        for (bit, name) in [(MOD_CONTROL, "Ctrl"), (MOD_ALT, "Alt"), (MOD_SHIFT, "Shift"), (MOD_WIN, "Super")] {
            if self.mods & bit != 0 {
                parts.push(name.to_string());
            }
        }
        parts.push(key_name(self.vk));
        f.write_str(&parts.join(" + "))
    }
}

impl Hotkey {
    /// "Alt+F10": GSR's compact form, shown beside the dropdown items.
    pub fn compact(&self) -> String {
        self.to_string().replace(" + ", "+")
    }
}

impl std::str::FromStr for Hotkey {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let mut mods = 0;
        let mut vk = None;
        for part in s.split('+').map(str::trim).filter(|p| !p.is_empty()) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => mods |= MOD_CONTROL,
                "alt" => mods |= MOD_ALT,
                "shift" => mods |= MOD_SHIFT,
                "super" | "win" => mods |= MOD_WIN,
                _ => vk = Some(vk_from_name(part).ok_or_else(|| format!("unknown key {part:?}"))?),
            }
        }
        vk.map(|vk| Hotkey { mods, vk }).ok_or_else(|| format!("no key in {s:?}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_and_parse_round_trip() {
        for s in ["Alt + 1", "Alt + F10", "Ctrl + Alt + Shift + Super + PageUp", "Shift + Num 5", "Alt + A"] {
            let h: Hotkey = s.parse().unwrap();
            assert_eq!(h.to_string(), s);
        }
        assert_eq!("alt+f10".parse::<Hotkey>().unwrap(), Hotkey::new(MOD_ALT, 0x79));
        assert!("Alt".parse::<Hotkey>().is_err());
        assert!("Alt + Nope".parse::<Hotkey>().is_err());
    }

    #[test]
    fn gpui_key_names() {
        assert_eq!(vk_from_name("f9"), Some(0x78));
        assert_eq!(vk_from_name("a"), Some(0x41));
        assert_eq!(vk_from_name("1"), Some(0x31));
        assert_eq!(vk_from_name("pagedown"), Some(0x22));
        assert_eq!(vk_from_name("f25"), None);
    }
}
