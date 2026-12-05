//! What the agent needs from a compositor: the focused app, and a way to
//! press keys in it.
//!
//! To support another compositor, add a module implementing `FocusSource`
//! (and `KeyInjector`, if it lacks the virtual-keyboard protocol) and a
//! branch in `connect`.

mod niri;
mod virtual_keyboard;

use crate::chord::Chord;
use crate::{BoxError, Failure};

/// Reports which app has keyboard focus.
pub trait FocusSource: Send {
    /// Blocks until the compositor reports a change that may affect focus;
    /// returns the focused window's app id, or `None` if none is focused.
    fn next_focus(&mut self) -> Result<Option<String>, BoxError>;
}

/// Presses a chord in the focused window.
pub trait KeyInjector {
    fn press(&mut self, chord: &Chord) -> Result<(), BoxError>;
}

pub struct Backend {
    pub focus: Box<dyn FocusSource>,
    pub injector: Box<dyn KeyInjector>,
}

/// Picks the backend for the compositor this session runs.
pub fn connect() -> Result<Backend, Failure> {
    if std::env::var_os("NIRI_SOCKET").is_none() {
        return Err(Failure::permanent(
            "unsupported compositor: no NIRI_SOCKET in the environment (supported: niri)",
        ));
    }
    Ok(Backend {
        focus: Box::new(niri::NiriFocus::connect()?),
        injector: Box::new(virtual_keyboard::VirtualKeyboard::connect()?),
    })
}
