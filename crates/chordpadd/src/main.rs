//! Reads touchpads through libinput and writes recognised gesture tokens,
//! one per line, to every client of a systemd-provided Unix socket.
//!
//! Runs as a system user that can open touchpad nodes only (see
//! `docs/THREAT_MODEL.md`). It never reads from clients.

mod recogniser;

use std::convert::Infallible;
use std::error::Error;
use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::process::ExitCode;

use recogniser::PinchRecogniser;

use input::event::device::DeviceEvent;
use input::event::gesture::{
    GestureEvent, GestureEventTrait, GesturePinchEvent, GesturePinchEventTrait,
};
use input::event::{Event, EventTrait};
use input::{DeviceCapability, Libinput, LibinputInterface};
use listenfd::ListenFd;
use rustix::event::{poll, PollFd, PollFlags};
use rustix::fs::OFlags;
use rustix::io::Errno;

/// Opens only nodes udev marks as touchpads, read-only.
///
/// The udev rule already limits this account to touchpads; checking here
/// too keeps libinput from touching other devices if that rule is widened.
/// Read-only because the rule grants `0640` (evdev ioctls and reads need no
/// write access; libinput asks for `O_RDWR` for keyboard LEDs).
struct TouchpadsOnly;

impl LibinputInterface for TouchpadsOnly {
    fn open_restricted(&mut self, path: &Path, flags: i32) -> Result<OwnedFd, i32> {
        let errno = |error: io::Error| error.raw_os_error().unwrap_or(Errno::IO.raw_os_error());
        let device_number = std::fs::metadata(path).map_err(errno)?.rdev();
        let udev_device =
            udev::Device::from_devnum(udev::DeviceType::Character, device_number).map_err(errno)?;
        if udev_device
            .property_value("ID_INPUT_TOUCHPAD")
            .and_then(|v| v.to_str())
            != Some("1")
        {
            return Err(Errno::ACCESS.raw_os_error());
        }
        OpenOptions::new()
            .read(true)
            .custom_flags(flags & !(OFlags::RWMODE.bits() as i32))
            .open(path)
            .map(OwnedFd::from)
            .map_err(errno)
    }

    fn close_restricted(&mut self, fd: OwnedFd) {
        drop(fd);
    }
}

/// Sends one line to every client; drops those that are gone or not keeping up.
fn broadcast(clients: &mut Vec<UnixStream>, line: &str) {
    clients.retain_mut(|client| client.write_all(line.as_bytes()).is_ok());
}

fn handle(event: Event, pinch: &mut PinchRecogniser, clients: &mut Vec<UnixStream>) {
    match event {
        Event::Device(DeviceEvent::Added(added)) => {
            let device = added.device();
            if device.has_capability(DeviceCapability::Gesture) {
                eprintln!("reading {}", device.name());
            } else {
                eprintln!(
                    "ignoring {}: libinput reports no gesture support",
                    device.name()
                );
            }
        }
        Event::Gesture(GestureEvent::Pinch(GesturePinchEvent::Begin(begin))) => {
            pinch.begin(begin.finger_count());
        }
        Event::Gesture(GestureEvent::Pinch(GesturePinchEvent::Update(update))) => {
            if let Some(gesture) = pinch.update(update.scale()) {
                broadcast(clients, &format!("{gesture}\n"));
            }
        }
        Event::Gesture(GestureEvent::Pinch(GesturePinchEvent::End(_))) => pinch.end(),
        _ => {}
    }
}

/// A descriptor held in reserve, so the daemon can still accept (and close)
/// a connection after running out of descriptors.
struct ReserveFd(Option<File>);

impl ReserveFd {
    fn open() -> io::Result<Self> {
        File::open("/dev/null").map(|file| Self(Some(file)))
    }

    /// Runs `use_freed` with the reserve closed, then reopens it.
    fn released<T>(&mut self, use_freed: impl FnOnce() -> T) -> io::Result<T> {
        drop(self.0.take());
        let result = use_freed();
        *self = Self::open()?;
        Ok(result)
    }
}

/// Accepts every pending client.
///
/// Out of file descriptors (`EMFILE`, `ENFILE`), the daemon closes its
/// reserve descriptor to accept and at once close one pending connection,
/// then reopens the reserve. Otherwise that connection would keep the
/// listener readable and the loop would spin; this way a client group member
/// holding many connections blocks new clients but does not stop the daemon.
fn accept_clients(
    listener: &UnixListener,
    clients: &mut Vec<UnixStream>,
    reserve: &mut ReserveFd,
) -> io::Result<()> {
    loop {
        match listener.accept() {
            Ok((client, _)) => {
                client.set_nonblocking(true)?;
                clients.push(client);
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(()),
            Err(error) => match Errno::from_io_error(&error) {
                Some(Errno::CONNABORTED) => {}
                // Linux reports EMFILE before looking at the queue, so the
                // reserve accept is what tells whether anything is pending.
                // The accepted connection closes before the reserve reopens.
                Some(Errno::MFILE | Errno::NFILE) => {
                    let nothing_pending = reserve.released(|| {
                        matches!(
                            listener.accept(),
                            Err(error) if error.kind() == io::ErrorKind::WouldBlock
                        )
                    })?;
                    if nothing_pending {
                        return Ok(());
                    }
                }
                _ => return Err(error),
            },
        }
    }
}

/// Blocks until touchpad input, a new client, or a client hang-up, then
/// drops the clients that hung up. Clients are polled only for hang-up
/// (agents never send), so a dead agent's descriptor is freed at once rather
/// than at the next gesture.
fn wait(
    input: impl AsFd,
    listener: &UnixListener,
    clients: &mut Vec<UnixStream>,
) -> io::Result<()> {
    let mut ready: Vec<PollFd> = [
        PollFd::new(&input, PollFlags::IN),
        PollFd::new(listener, PollFlags::IN),
    ]
    .into_iter()
    .chain(
        clients
            .iter()
            .map(|client| PollFd::new(client, PollFlags::RDHUP)),
    )
    .collect();
    match poll(&mut ready, None) {
        Ok(_) | Err(Errno::INTR) => {}
        Err(error) => return Err(error.into()),
    }
    let hung_up: Vec<bool> = ready[2..]
        .iter()
        .map(|client| !client.revents().is_empty())
        .collect();
    drop(ready);
    let mut hung_up = hung_up.into_iter();
    clients.retain(|_| !hung_up.next().expect("one poll entry per client"));
    Ok(())
}

/// Prints errors with `Display`; returning them from `main` would print
/// their `Debug` form.
fn main() -> ExitCode {
    let Err(error) = run();
    eprintln!("chordpadd: {error}");
    ExitCode::FAILURE
}

/// Runs until reading touchpads or accepting clients fails.
fn run() -> Result<Infallible, Box<dyn Error>> {
    let listener = ListenFd::from_env()
        .take_unix_listener(0)?
        .ok_or("no listening socket from systemd; start chordpadd from its socket unit")?;
    listener.set_nonblocking(true)?;
    let mut reserve = ReserveFd::open()?;

    // Touchpads present at start and plugged in later both arrive as
    // device-added events, logged by `handle`.
    let mut libinput = Libinput::new_with_udev(TouchpadsOnly);
    libinput
        .udev_assign_seat("seat0")
        .map_err(|()| "libinput could not assign seat0")?;
    let mut pinch = PinchRecogniser::default();
    let mut clients = Vec::new();

    loop {
        libinput.dispatch()?;
        for event in &mut libinput {
            handle(event, &mut pinch, &mut clients);
        }
        accept_clients(&listener, &mut clients, &mut reserve)?;

        wait(&libinput, &listener, &mut clients)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::path::PathBuf;

    use rustix::process::{getrlimit, setrlimit, Resource, Rlimit};
    use rusty_fork::rusty_fork_test;

    /// A listening socket in the temp dir, unique per test and process.
    fn listen(test: &str) -> (UnixListener, PathBuf) {
        let path =
            std::env::temp_dir().join(format!("chordpadd-{test}-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path).unwrap();
        listener.set_nonblocking(true).unwrap();
        (listener, path)
    }

    rusty_fork_test! {
        /// Runs in its own process: it lowers the process-wide descriptor limit.
        #[test]
        fn out_of_descriptors_refuses_clients_without_failing() {
            let (listener, path) = listen("exhaustion");
            let mut reserve = ReserveFd::open().unwrap();
            let mut clients = Vec::new();
            let mut waiting = [
                UnixStream::connect(&path).unwrap(),
                UnixStream::connect(&path).unwrap(),
            ];

            let original = getrlimit(Resource::Nofile);
            // The count includes read_dir's own descriptor, closed by `count`.
            let open = std::fs::read_dir("/proc/self/fd").unwrap().count() as u64 - 1;
            let lowered = Rlimit { current: Some(open), maximum: original.maximum };
            setrlimit(Resource::Nofile, lowered).unwrap();
            let accepted = accept_clients(&listener, &mut clients, &mut reserve);
            setrlimit(Resource::Nofile, original).unwrap();

            accepted.expect("running out of descriptors is not an error");
            assert!(clients.is_empty());
            for client in &mut waiting {
                assert_eq!(client.read(&mut [0; 1]).unwrap(), 0, "queued client is closed");
            }
            let _later = UnixStream::connect(&path).unwrap();
            accept_clients(&listener, &mut clients, &mut reserve).unwrap();
            assert_eq!(clients.len(), 1, "clients are accepted again");
            std::fs::remove_file(&path).unwrap();
        }
    }

    #[test]
    fn hung_up_clients_are_dropped() {
        let (listener, path) = listen("hang-up");
        let mut reserve = ReserveFd::open().unwrap();
        let mut clients = Vec::new();
        let client = UnixStream::connect(&path).unwrap();
        accept_clients(&listener, &mut clients, &mut reserve).unwrap();
        assert_eq!(clients.len(), 1);

        drop(client);
        let (quiet_input, _writer) = UnixStream::pair().unwrap();
        wait(&quiet_input, &listener, &mut clients).unwrap();
        assert!(clients.is_empty());
        std::fs::remove_file(&path).unwrap();
    }
}
