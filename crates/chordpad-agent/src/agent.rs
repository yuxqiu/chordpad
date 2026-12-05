//! The agent's decisions: which chord, if any, a gesture presses now.

use chordpad_core::gesture::Gesture;

use crate::bindings::Bindings;
use crate::chord::Chord;

pub enum AgentEvent {
    Gesture(Gesture),
    /// The focused window's app id, or `None` when nothing is focused.
    Focus(Option<String>),
}

pub struct Agent {
    bindings: Bindings,
    focused_app: Option<String>,
}

impl Agent {
    pub fn new(bindings: Bindings) -> Self {
        Self {
            bindings,
            focused_app: None,
        }
    }

    /// Returns the chord to press for this event.
    pub fn handle(&mut self, event: AgentEvent) -> Option<Chord> {
        match event {
            AgentEvent::Focus(app) => {
                self.focused_app = app;
                None
            }
            AgentEvent::Gesture(gesture) => self
                .bindings
                .chord_for(self.focused_app.as_deref()?, gesture)
                .cloned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent() -> Agent {
        Agent::new(Bindings::from_toml("[firefox]\npinch3-in = \"ctrl+w\"").unwrap())
    }

    fn gesture(token: &str) -> AgentEvent {
        AgentEvent::Gesture(token.parse().unwrap())
    }

    #[test]
    fn gesture_presses_the_focused_apps_chord() {
        let mut agent = agent();
        agent.handle(AgentEvent::Focus(Some("firefox".into())));
        assert_eq!(
            agent.handle(gesture("pinch3-in")),
            Some("ctrl+w".parse().unwrap())
        );
    }

    #[test]
    fn follows_focus_changes() {
        let mut agent = agent();
        agent.handle(AgentEvent::Focus(Some("firefox".into())));
        agent.handle(AgentEvent::Focus(Some("Slack".into())));
        assert_eq!(agent.handle(gesture("pinch3-in")), None);
    }

    #[test]
    fn nothing_focused_presses_nothing() {
        let mut agent = agent();
        assert_eq!(agent.handle(gesture("pinch3-in")), None);
        agent.handle(AgentEvent::Focus(Some("firefox".into())));
        agent.handle(AgentEvent::Focus(None));
        assert_eq!(agent.handle(gesture("pinch3-in")), None);
    }
}
