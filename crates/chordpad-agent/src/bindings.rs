//! Per-app bindings from gestures to chords, loaded from TOML:
//!
//! ```toml
//! [firefox]
//! pinch3-in = "ctrl+w"
//! pinch3-out = "ctrl+shift+t"
//! ```
//!
//! Table names are the compositor's app id for the window. Every gesture and
//! chord is checked at load, so a typo fails the agent's start, not a gesture.

use std::collections::HashMap;

use serde::Deserialize;

use chordpad_core::gesture::Gesture;

use crate::chord::Chord;

/// App id → gesture → chord.
#[derive(Debug, Deserialize)]
#[serde(transparent)]
pub struct Bindings(HashMap<String, HashMap<Gesture, Chord>>);

impl Bindings {
    pub fn from_toml(text: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(text)
    }

    pub fn chord_for(&self, app_id: &str, gesture: Gesture) -> Option<&Chord> {
        self.0.get(app_id)?.get(&gesture)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gesture(token: &str) -> Gesture {
        token.parse().unwrap()
    }

    const EXAMPLE: &str = r#"
        [firefox]
        pinch3-out = "ctrl+t"
        pinch3-in = "ctrl+w"

        ["com.mitchellh.ghostty"]
        pinch3-in = "ctrl+alt+shift+w"
    "#;

    #[test]
    fn looks_up_the_chord_for_the_focused_app() {
        let bindings = Bindings::from_toml(EXAMPLE).unwrap();
        assert_eq!(
            bindings.chord_for("firefox", gesture("pinch3-in")),
            Some(&"ctrl+w".parse().unwrap())
        );
        assert_eq!(
            bindings.chord_for("com.mitchellh.ghostty", gesture("pinch3-in")),
            Some(&"ctrl+alt+shift+w".parse().unwrap())
        );
    }

    #[test]
    fn unbound_gestures_and_apps_do_nothing() {
        let bindings = Bindings::from_toml(EXAMPLE).unwrap();
        assert_eq!(bindings.chord_for("firefox", gesture("pinch4-in")), None);
        assert_eq!(bindings.chord_for("Slack", gesture("pinch3-in")), None);
    }

    #[test]
    fn typos_fail_at_load() {
        for bad in [
            "[firefox]\npinch2-in = \"ctrl+w\"",
            "[firefox]\npinch3-in = \"ctl+w\"",
            "[firefox]\nrotate3-cw = \"ctrl+tab\"",
            "[firefox]\npinch3-in = 7",
        ] {
            assert!(
                Bindings::from_toml(bad).is_err(),
                "{bad:?} should be rejected"
            );
        }
    }

    #[test]
    fn errors_point_at_the_offending_entry() {
        let error = Bindings::from_toml("[firefox]\npinch3-in = \"ctl+w\"")
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("line 2") && error.contains("unknown modifier \"ctl\""),
            "{error}"
        );
    }
}
