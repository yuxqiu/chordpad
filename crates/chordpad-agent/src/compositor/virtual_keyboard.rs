//! Key injection through `zwp_virtual_keyboard_v1`, offered by niri and
//! wlroots-based compositors.
//!
//! The virtual keyboard carries its own keymap: US layout, so the evdev
//! codes in a chord produce the keysyms its key names say. The compositor
//! does not derive modifier state from a virtual keyboard's key events, so
//! after each key we send the modifier state xkbcommon computes.

use std::io::Write;
use std::os::fd::AsFd;

use rustix::fs::{memfd_create, MemfdFlags};
use rustix::time::{clock_gettime, ClockId};
use wayland_client::globals::{registry_queue_init, BindError, GlobalListContents};
use wayland_client::protocol::wl_keyboard::{KeyState, KeymapFormat};
use wayland_client::protocol::{wl_registry, wl_seat::WlSeat};
use wayland_client::{delegate_noop, Connection, Dispatch, EventQueue, QueueHandle};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};
use xkbcommon::xkb;

use super::KeyInjector;
use crate::chord::{Chord, KeyCode};
use crate::{BoxError, Failure};

/// The keymap sent to the compositor: plain US.
///
/// Without `CONTEXT_NO_ENVIRONMENT_NAMES` xkbcommon fills the empty rules,
/// model and options from XKB_DEFAULT_* in the environment (xkbcommon docs),
/// which could remap the chord, e.g. swap ctrl and alt.
fn us_keymap() -> Option<xkb::Keymap> {
    let context = xkb::Context::new(xkb::CONTEXT_NO_ENVIRONMENT_NAMES);
    xkb::Keymap::new_from_names(
        &context,
        "",
        "",
        "us",
        "",
        None,
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    )
}

/// A compositor without this global cannot host the agent.
fn missing_global(name: &'static str) -> impl Fn(BindError) -> Failure {
    move |error| Failure::permanent(format!("compositor offers no {name}: {error}"))
}

/// xkb keycodes are evdev codes plus 8 (the X11 offset, xkbcommon docs).
fn xkb_keycode(key: KeyCode) -> xkb::Keycode {
    xkb::Keycode::new(u32::from(key.evdev()) + 8)
}

struct WaylandState;

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for WaylandState {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(WaylandState: ignore WlSeat);
delegate_noop!(WaylandState: ZwpVirtualKeyboardManagerV1);
delegate_noop!(WaylandState: ZwpVirtualKeyboardV1);

pub struct VirtualKeyboard {
    queue: EventQueue<WaylandState>,
    keyboard: ZwpVirtualKeyboardV1,
    xkb_state: xkb::State,
}

impl VirtualKeyboard {
    pub fn connect() -> Result<Self, Failure> {
        let connection = Connection::connect_to_env().map_err(Failure::retryable)?;
        let (globals, mut queue) =
            registry_queue_init::<WaylandState>(&connection).map_err(Failure::retryable)?;
        let handle = queue.handle();
        let seat: WlSeat = globals
            .bind(&handle, 1..=1, ())
            .map_err(missing_global("wl_seat"))?;
        let manager: ZwpVirtualKeyboardManagerV1 = globals
            .bind(&handle, 1..=1, ())
            .map_err(missing_global("zwp_virtual_keyboard_manager_v1"))?;
        let keyboard = manager.create_virtual_keyboard(&seat, &handle, ());

        let keymap = us_keymap()
            .ok_or_else(|| Failure::permanent("xkbcommon could not compile the US keymap"))?;
        // The protocol expects the keymap text NUL-terminated, size included.
        let mut keymap_text = keymap
            .get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1)
            .into_bytes();
        keymap_text.push(0);
        let keymap_file = std::fs::File::from(
            memfd_create("chordpad-agent-keymap", MemfdFlags::CLOEXEC)
                .map_err(Failure::retryable)?,
        );
        (&keymap_file)
            .write_all(&keymap_text)
            .map_err(Failure::retryable)?;
        keyboard.keymap(
            KeymapFormat::XkbV1 as u32,
            keymap_file.as_fd(),
            keymap_text.len() as u32,
        );
        queue
            .roundtrip(&mut WaylandState)
            .map_err(Failure::retryable)?;

        Ok(Self {
            queue,
            keyboard,
            xkb_state: xkb::State::new(&keymap),
        })
    }

    fn send_key(&mut self, key: KeyCode, direction: xkb::KeyDirection) {
        let code = key.evdev();
        let state = match direction {
            xkb::KeyDirection::Down => KeyState::Pressed,
            xkb::KeyDirection::Up => KeyState::Released,
        } as u32;
        self.keyboard
            .key(milliseconds_now(), u32::from(code), state);
        self.xkb_state.update_key(xkb_keycode(key), direction);
        self.keyboard.modifiers(
            self.xkb_state.serialize_mods(xkb::STATE_MODS_DEPRESSED),
            self.xkb_state.serialize_mods(xkb::STATE_MODS_LATCHED),
            self.xkb_state.serialize_mods(xkb::STATE_MODS_LOCKED),
            self.xkb_state.serialize_layout(xkb::STATE_LAYOUT_EFFECTIVE),
        );
    }
}

impl KeyInjector for VirtualKeyboard {
    fn press(&mut self, chord: &Chord) -> Result<(), BoxError> {
        let keys = chord.press_order();
        for &key in &keys {
            self.send_key(key, xkb::KeyDirection::Down);
        }
        for &key in keys.iter().rev() {
            self.send_key(key, xkb::KeyDirection::Up);
        }
        // The roundtrip flushes the queued requests before waiting.
        self.queue.roundtrip(&mut WaylandState)?;
        Ok(())
    }
}

/// `wl_keyboard.key` timestamps are milliseconds on CLOCK_MONOTONIC, wrapping.
fn milliseconds_now() -> u32 {
    let now = clock_gettime(ClockId::Monotonic);
    (now.tv_sec as u64 * 1000 + now.tv_nsec as u64 / 1_000_000) as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chord::{key_names, modifier_names};

    /// Each key name, pressed through the keymap the compositor receives,
    /// gives the keysym of the same name: xkeyboard-config checks the
    /// hand-written key codes.
    #[test]
    fn every_key_name_types_its_keysym() {
        let keymap = us_keymap().expect("US keymap");
        for name in key_names() {
            let chord: Chord = name.parse().unwrap();
            let key = *chord.press_order().last().unwrap();
            let expected = xkb::keysym_from_name(name, xkb::KEYSYM_CASE_INSENSITIVE);
            assert_eq!(
                keymap.key_get_syms_by_level(xkb_keycode(key), 0, 0),
                [expected],
                "{name}"
            );
        }
    }

    /// Each modifier name, pressed through the same keymap, activates the
    /// xkb modifier of that meaning.
    #[test]
    fn every_modifier_name_activates_its_modifier() {
        let keymap = us_keymap().expect("US keymap");
        for name in modifier_names() {
            let xkb_modifier = match name {
                "ctrl" => xkb::MOD_NAME_CTRL,
                "shift" => xkb::MOD_NAME_SHIFT,
                "alt" => xkb::MOD_NAME_ALT,
                "super" => xkb::MOD_NAME_LOGO,
                other => panic!("no xkb modifier known for {other:?}"),
            };
            let chord: Chord = format!("{name}+a").parse().unwrap();
            let modifier = chord.press_order()[0];
            let mut state = xkb::State::new(&keymap);
            state.update_key(xkb_keycode(modifier), xkb::KeyDirection::Down);
            assert!(
                state.mod_name_is_active(xkb_modifier, xkb::STATE_MODS_DEPRESSED),
                "{name}"
            );
        }
    }
}
