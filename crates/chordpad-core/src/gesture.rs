//! The gestures this project recognises and their text tokens.
//!
//! A token such as `pinch3-in` is both the wire format between daemon and
//! agent and the key in the bindings file.

use std::fmt;
use std::str::FromStr;

use serde::Deserialize;

/// Finger counts we bind. Two-finger pinches belong to apps (Firefox zoom)
/// and are never ours; see `docs/DECISIONS.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fingers {
    Three,
    Four,
}

impl Fingers {
    const ALL: [Self; 2] = [Self::Three, Self::Four];

    fn count(self) -> u32 {
        match self {
            Self::Three => 3,
            Self::Four => 4,
        }
    }

    /// The bound finger count with this many fingers, if any.
    pub fn from_count(count: u32) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|fingers| fingers.count() == count)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PinchDirection {
    In,
    Out,
}

impl PinchDirection {
    const ALL: [Self; 2] = [Self::In, Self::Out];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(try_from = "String")]
pub struct Gesture {
    fingers: Fingers,
    direction: PinchDirection,
}

impl Gesture {
    pub fn pinch(fingers: Fingers, direction: PinchDirection) -> Self {
        Self { fingers, direction }
    }
}

impl fmt::Display for Gesture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let direction = match self.direction {
            PinchDirection::In => "in",
            PinchDirection::Out => "out",
        };
        write!(f, "pinch{}-{direction}", self.fingers.count())
    }
}

/// Every gesture, so parsing is the inverse of `Display` by construction.
fn all() -> impl Iterator<Item = Gesture> {
    Fingers::ALL.into_iter().flat_map(|fingers| {
        PinchDirection::ALL
            .into_iter()
            .map(move |direction| Gesture::pinch(fingers, direction))
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownGesture(String);

impl fmt::Display for UnknownGesture {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let known: Vec<String> = all().map(|gesture| gesture.to_string()).collect();
        write!(
            f,
            "unknown gesture {:?}; expected one of {}",
            self.0,
            known.join(", ")
        )
    }
}

impl std::error::Error for UnknownGesture {}

impl FromStr for Gesture {
    type Err = UnknownGesture;

    fn from_str(token: &str) -> Result<Self, Self::Err> {
        all()
            .find(|gesture| gesture.to_string() == token)
            .ok_or_else(|| UnknownGesture(token.to_owned()))
    }
}

impl TryFrom<String> for Gesture {
    type Error = UnknownGesture;

    fn try_from(token: String) -> Result<Self, Self::Error> {
        token.parse()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_round_trip() {
        for gesture in all() {
            assert_eq!(gesture.to_string().parse::<Gesture>(), Ok(gesture));
        }
    }

    #[test]
    fn tokens_are_the_documented_names() {
        let tokens: Vec<String> = all().map(|gesture| gesture.to_string()).collect();
        assert_eq!(
            tokens,
            ["pinch3-in", "pinch3-out", "pinch4-in", "pinch4-out"]
        );
    }

    #[test]
    fn rejects_unknown_tokens_naming_the_known_ones() {
        assert!("pinch2-in".parse::<Gesture>().is_err());
        assert!("rotate3-cw".parse::<Gesture>().is_err());
        let error = "swipe3-left".parse::<Gesture>().unwrap_err().to_string();
        assert!(
            error.contains("swipe3-left") && error.contains("pinch4-out"),
            "{error}"
        );
    }
}
