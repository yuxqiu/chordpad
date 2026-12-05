//! Reads gesture tokens from chordpadd and presses the focused app's bound
//! chord through the compositor.

mod agent;
mod bindings;
mod chord;
mod compositor;

use std::convert::Infallible;
use std::error::Error;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc;
use std::thread;

use chordpad_core::gesture::Gesture;
use clap::Parser;

use agent::{Agent, AgentEvent};
use bindings::Bindings;

pub type BoxError = Box<dyn Error + Send + Sync>;

#[derive(Parser)]
struct Args {
    /// Bindings file (TOML; key names are listed in the README).
    #[arg(long)]
    bindings: PathBuf,
    /// chordpadd's socket (the modules pass the path the system unit uses).
    #[arg(long)]
    socket: PathBuf,
}

type Message = Result<AgentEvent, BoxError>;

/// Sends `next()`'s results to the main loop until one is an error (sent
/// too) or the main loop is gone. Panics abort the process (Cargo profile),
/// so a reader never stops without the main loop hearing of it.
fn forward(sender: mpsc::Sender<Message>, mut next: impl FnMut() -> Message) {
    loop {
        let message = next();
        let failed = message.is_err();
        if sender.send(message).is_err() || failed {
            return;
        }
    }
}

/// Why the agent stopped, which decides whether systemd starts it again.
pub enum Failure {
    /// Retrying cannot help: the bindings are wrong, or the agent cannot run
    /// in this session (unsupported compositor, missing xkb data).
    Permanent(BoxError),
    /// Something may come back, such as chordpadd or the compositor.
    Retryable(BoxError),
}

impl Failure {
    pub fn permanent(error: impl Into<BoxError>) -> Self {
        Self::Permanent(error.into())
    }

    pub fn retryable(error: impl Into<BoxError>) -> Self {
        Self::Retryable(error.into())
    }
}

/// `EX_CONFIG` (sysexits.h) for a permanent failure. The Home Manager unit
/// does not restart on it; it restarts on any other failure.
const EXIT_PERMANENT: u8 = 78;

/// Prints the error with `Display`; returning it from `main` would print its
/// `Debug` form (for a bindings typo, the whole TOML input).
fn main() -> ExitCode {
    let Err(failure) = run(&Args::parse());
    let (error, code) = match failure {
        Failure::Permanent(error) => (error, ExitCode::from(EXIT_PERMANENT)),
        Failure::Retryable(error) => (error, ExitCode::FAILURE),
    };
    eprintln!("chordpad-agent: {error}");
    code
}

/// Starts, then runs until something fails.
fn run(args: &Args) -> Result<Infallible, Failure> {
    let text = std::fs::read_to_string(&args.bindings).map_err(|error| {
        Failure::permanent(format!("reading {}: {error}", args.bindings.display()))
    })?;
    let bindings = Bindings::from_toml(&text).map_err(Failure::permanent)?;
    let backend = compositor::connect()?;
    serve(&args.socket, Agent::new(bindings), backend).map_err(Failure::retryable)
}

/// Upper bound on one line from chordpadd. Not tuned: tokens are short names
/// (the longest today is 10 bytes, plus a newline); the bound only keeps a
/// misbehaving daemon from growing the agent's buffer without limit.
const MAX_TOKEN_LINE: u64 = 256;

/// Reads chordpadd's next known gesture, skipping tokens this agent does not
/// know (a newer chordpadd may send some; they could have no binding here).
fn next_gesture(reader: &mut impl BufRead) -> Result<Gesture, BoxError> {
    loop {
        let mut line = Vec::new();
        reader.take(MAX_TOKEN_LINE).read_until(b'\n', &mut line)?;
        match line.pop() {
            None => return Err("chordpadd closed the socket".into()),
            Some(b'\n') => {}
            Some(_) => return Err("chordpadd sent an over-long or unterminated line".into()),
        }
        match String::from_utf8_lossy(&line).parse::<Gesture>() {
            Ok(gesture) => return Ok(gesture),
            Err(error) => eprintln!("chordpad-agent: skipping {error}"),
        }
    }
}

/// Presses chords until a reader or the injector fails; every error here is
/// worth a retry (chordpadd or the compositor went away).
fn serve(
    socket: &Path,
    mut agent: Agent,
    compositor::Backend {
        mut focus,
        mut injector,
    }: compositor::Backend,
) -> Result<Infallible, BoxError> {
    let gestures = UnixStream::connect(socket)
        .map_err(|error| format!("connecting to {}: {error}", socket.display()))?;

    let (sender, receiver) = mpsc::channel();
    let gesture_sender = sender.clone();
    let mut reader = BufReader::new(gestures);
    thread::spawn(move || {
        forward(gesture_sender, || {
            Ok(AgentEvent::Gesture(next_gesture(&mut reader)?))
        })
    });
    thread::spawn(move || forward(sender, || Ok(AgentEvent::Focus(focus.next_focus()?))));

    for message in receiver {
        if let Some(chord) = agent.handle(message?) {
            injector.press(&chord)?;
        }
    }
    unreachable!("each reader thread sends an error before it stops")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_all(input: &[u8]) -> Vec<Result<String, String>> {
        let mut reader = input;
        let mut results = Vec::new();
        loop {
            match next_gesture(&mut reader) {
                Ok(gesture) => results.push(Ok(gesture.to_string())),
                Err(error) => {
                    results.push(Err(error.to_string()));
                    return results;
                }
            }
        }
    }

    #[test]
    fn reads_gestures_and_skips_unknown_tokens_until_closed() {
        assert_eq!(
            read_all(b"pinch9-in\npinch3-in\npinch4-out\n"),
            [
                Ok("pinch3-in".into()),
                Ok("pinch4-out".into()),
                Err("chordpadd closed the socket".into())
            ]
        );
    }

    #[test]
    fn stops_at_an_over_long_or_unterminated_line() {
        let mut long = vec![b'x'; 1_000_000];
        long.push(b'\n');
        assert_eq!(
            read_all(&long),
            [Err(
                "chordpadd sent an over-long or unterminated line".into()
            )]
        );
        assert_eq!(
            read_all(b"pinch3-in"),
            [Err(
                "chordpadd sent an over-long or unterminated line".into()
            )]
        );
    }
}
