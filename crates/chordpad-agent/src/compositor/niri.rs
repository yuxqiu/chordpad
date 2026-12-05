//! Focus tracking through niri's IPC event stream.

use niri_ipc::socket::Socket;
use niri_ipc::state::{EventStreamStatePart, WindowsState};
use niri_ipc::{Event, Reply, Request, Response};

use super::FocusSource;
use crate::{BoxError, Failure};

pub struct NiriFocus {
    next_event: Box<dyn FnMut() -> std::io::Result<Event> + Send>,
    windows: WindowsState,
}

impl NiriFocus {
    pub fn connect() -> Result<Self, Failure> {
        let mut socket = Socket::connect().map_err(Failure::retryable)?;
        let reply: Reply = socket
            .send(Request::EventStream)
            .map_err(Failure::retryable)?;
        match reply {
            Ok(Response::Handled) => {}
            Ok(other) => {
                return Err(Failure::retryable(format!(
                    "niri answered EventStream with {other:?}"
                )))
            }
            Err(message) => {
                return Err(Failure::retryable(format!(
                    "niri refused EventStream: {message}"
                )))
            }
        }
        Ok(Self {
            next_event: Box::new(socket.read_events()),
            windows: WindowsState::default(),
        })
    }
}

impl FocusSource for NiriFocus {
    fn next_focus(&mut self) -> Result<Option<String>, BoxError> {
        let event = loop {
            match (self.next_event)() {
                Ok(event) => break event,
                // niri adds event variants in patch releases (niri-ipc docs);
                // the line is already consumed, so skip what this build can't
                // parse. Window events this build knows still parse.
                Err(error) if error.kind() == std::io::ErrorKind::InvalidData => {
                    eprintln!("chordpad-agent: skipping a niri event this build does not understand: {error}");
                }
                Err(error) => return Err(error.into()),
            }
        };
        self.windows.apply(event);
        Ok(self
            .windows
            .windows
            .values()
            .find(|window| window.is_focused)
            .and_then(|window| window.app_id.clone()))
    }
}
