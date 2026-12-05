//! Key chords such as `ctrl+shift+tab`, resolved to Linux evdev key codes.
//!
//! Key codes are from `linux/input-event-codes.h`. Names are lowercase and
//! joined with `+`: modifiers first, then exactly one key.

use std::collections::BTreeSet;
use std::fmt;
use std::str::FromStr;

use serde::Deserialize;

/// A Linux evdev key code (`KEY_*` in `linux/input-event-codes.h`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KeyCode(u16);

impl KeyCode {
    /// The evdev code (`KEY_*` in `linux/input-event-codes.h`).
    pub fn evdev(self) -> u16 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum Modifier {
    Ctrl,
    Shift,
    Alt,
    Super,
}

impl Modifier {
    const ALL: [Self; 4] = [Self::Ctrl, Self::Shift, Self::Alt, Self::Super];

    /// The left-hand key for this modifier.
    fn key_code(self) -> KeyCode {
        KeyCode(match self {
            Self::Ctrl => 29,   // KEY_LEFTCTRL
            Self::Shift => 42,  // KEY_LEFTSHIFT
            Self::Alt => 56,    // KEY_LEFTALT
            Self::Super => 125, // KEY_LEFTMETA
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::Ctrl => "ctrl",
            Self::Shift => "shift",
            Self::Alt => "alt",
            Self::Super => "super",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|modifier| modifier.name() == name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(try_from = "String")]
pub struct Chord {
    modifiers: BTreeSet<Modifier>,
    key: KeyCode,
}

impl Chord {
    /// Keys in press order: modifiers, then the key. Release in reverse.
    pub fn press_order(&self) -> Vec<KeyCode> {
        self.modifiers
            .iter()
            .map(|modifier| modifier.key_code())
            .chain([self.key])
            .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvalidChord {
    chord: String,
    reason: String,
}

impl fmt::Display for InvalidChord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid chord {:?}: {}", self.chord, self.reason)
    }
}

impl std::error::Error for InvalidChord {}

impl FromStr for Chord {
    type Err = InvalidChord;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let invalid = |reason: String| InvalidChord {
            chord: text.to_owned(),
            reason,
        };
        let mut parts: Vec<&str> = text.split('+').collect();
        let key_name = parts.pop().expect("split yields at least one part");
        let key = key_code(key_name).ok_or_else(|| {
            let known: Vec<&str> = key_names().collect();
            invalid(format!(
                "unknown key {key_name:?}; expected one of {}",
                known.join(", ")
            ))
        })?;
        let mut modifiers = BTreeSet::new();
        for name in parts {
            let modifier = Modifier::from_name(name).ok_or_else(|| {
                let known: Vec<&str> = modifier_names().collect();
                invalid(format!(
                    "unknown modifier {name:?}; expected one of {}",
                    known.join(", ")
                ))
            })?;
            if !modifiers.insert(modifier) {
                return Err(invalid(format!("modifier {name:?} given twice")));
            }
        }
        Ok(Self { modifiers, key })
    }
}

impl TryFrom<String> for Chord {
    type Error = InvalidChord;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

/// Key names and their codes (`KEY_*` in `linux/input-event-codes.h`). The
/// README lists the same names. Tests check the codes against the US keymap
/// (`compositor::virtual_keyboard`) and the README list against this table.
const KEYS: [(&str, u16); 74] = [
    ("a", 30),
    ("b", 48),
    ("c", 46),
    ("d", 32),
    ("e", 18),
    ("f", 33),
    ("g", 34),
    ("h", 35),
    ("i", 23),
    ("j", 36),
    ("k", 37),
    ("l", 38),
    ("m", 50),
    ("n", 49),
    ("o", 24),
    ("p", 25),
    ("q", 16),
    ("r", 19),
    ("s", 31),
    ("t", 20),
    ("u", 22),
    ("v", 47),
    ("w", 17),
    ("x", 45),
    ("y", 21),
    ("z", 44),
    ("0", 11),
    ("1", 2),
    ("2", 3),
    ("3", 4),
    ("4", 5),
    ("5", 6),
    ("6", 7),
    ("7", 8),
    ("8", 9),
    ("9", 10),
    ("f1", 59),
    ("f2", 60),
    ("f3", 61),
    ("f4", 62),
    ("f5", 63),
    ("f6", 64),
    ("f7", 65),
    ("f8", 66),
    ("f9", 67),
    ("f10", 68),
    ("f11", 87),
    ("f12", 88),
    ("escape", 1),
    ("tab", 15),
    ("return", 28),
    ("space", 57),
    ("backspace", 14),
    ("delete", 111),
    ("insert", 110),
    ("up", 103),
    ("down", 108),
    ("left", 105),
    ("right", 106),
    ("home", 102),
    ("end", 107),
    ("page_up", 104),
    ("page_down", 109),
    ("minus", 12),
    ("equal", 13),
    ("bracketleft", 26),
    ("bracketright", 27),
    ("semicolon", 39),
    ("apostrophe", 40),
    ("grave", 41),
    ("backslash", 43),
    ("comma", 51),
    ("period", 52),
    ("slash", 53),
];

/// Every modifier name a chord can start with.
pub(crate) fn modifier_names() -> impl Iterator<Item = &'static str> {
    Modifier::ALL.into_iter().map(Modifier::name)
}

/// Every key name a chord can end with.
pub(crate) fn key_names() -> impl Iterator<Item = &'static str> {
    KEYS.iter().map(|(name, _)| *name)
}

fn key_code(name: &str) -> Option<KeyCode> {
    KEYS.iter()
        .find(|(key, _)| *key == name)
        .map(|&(_, code)| KeyCode(code))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(chord: &str) -> Vec<u16> {
        chord
            .parse::<Chord>()
            .unwrap()
            .press_order()
            .into_iter()
            .map(|KeyCode(code)| code)
            .collect()
    }

    #[test]
    fn modifiers_press_before_the_key_in_a_fixed_order() {
        // KEY_LEFTCTRL, KEY_LEFTSHIFT, KEY_TAB
        assert_eq!(codes("shift+ctrl+tab"), [29, 42, 15]);
        // KEY_LEFTCTRL, KEY_LEFTSHIFT, KEY_LEFTALT, KEY_T
        assert_eq!(codes("ctrl+alt+shift+t"), [29, 42, 56, 20]);
    }

    /// The backticked parts of the README list item that starts with `item`:
    /// names at odd indices, separators between them.
    fn readme_list(item: &str) -> Vec<&'static str> {
        let readme = include_str!("../../../README.md");
        let start = readme.find(item).expect("README list");
        let rest = &readme[start + 1..];
        let end = [rest.find("\n- "), rest.find("\n\n")]
            .into_iter()
            .flatten()
            .min()
            .unwrap();
        readme[start..start + 1 + end].split('`').collect()
    }

    #[test]
    fn readme_lists_exactly_the_modifier_names() {
        let parts = readme_list("- Modifiers:");
        let listed: BTreeSet<&str> = parts.iter().skip(1).step_by(2).copied().collect();
        let modifiers: BTreeSet<&str> = modifier_names().collect();
        assert_eq!(listed, modifiers);
    }

    /// The README's key list (ranges written `a`–`z`) names exactly the keys.
    #[test]
    fn readme_lists_exactly_the_key_names() {
        let parts = readme_list("- Keys:");
        let mut listed = BTreeSet::new();
        let mut i = 1;
        while i < parts.len() {
            if parts.get(i + 1) == Some(&"–") {
                listed.extend(expand_range(parts[i], parts[i + 2]));
                i += 4;
            } else {
                listed.insert(parts[i].to_owned());
                i += 2;
            }
        }
        let keys: BTreeSet<String> = key_names().map(str::to_owned).collect();
        assert_eq!(listed, keys);
    }

    /// `a`–`z` and `0`–`9` by character, `f1`–`f12` by number.
    fn expand_range(first: &str, last: &str) -> Vec<String> {
        match (first.strip_prefix('f'), last.strip_prefix('f')) {
            (Some(from), Some(to)) => {
                let (from, to): (u32, u32) = (from.parse().unwrap(), to.parse().unwrap());
                (from..=to).map(|n| format!("f{n}")).collect()
            }
            _ => {
                let (from, to) = (first.chars().next().unwrap(), last.chars().next().unwrap());
                (from..=to).map(String::from).collect()
            }
        }
    }

    #[test]
    fn rejects_malformed_chords() {
        for bad in [
            "",
            "ctrl+",
            "ctrl+ctrl+w",
            "hyper+w",
            "ctrl+W",
            "f13",
            "ctrl+w+t",
        ] {
            assert!(bad.parse::<Chord>().is_err(), "{bad:?} should be rejected");
        }
    }
}
