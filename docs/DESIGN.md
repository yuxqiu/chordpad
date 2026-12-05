# Design

Touchpad gestures that no other layer of a niri desktop uses, bound per app to
keyboard shortcuts. Two processes; see `THREAT_MODEL.md` for why.

```
touchpad ──libinput──▶ chordpadd (system, dynamic user)
                          │  recognises gestures
                          ▼
             /run/chordpad/gestures.sock  ("pinch3-in\n" …)
                          │
                          ▼
                chordpad-agent (user service)
                 ├─ niri IPC event stream → focused app_id
                 ├─ config: app_id × gesture → key chord
                 └─ virtual keyboard → niri → focused app
```

## Gesture vocabulary

Only gestures that nothing else consumes. Checked against niri
v26.04 (`src/input/mod.rs`, `on_gesture_*`) and Firefox
(`widget/gtk/nsWindow.cpp`, `OnTouchpadPinchEvent`;
`modules/libpref/init/StaticPrefList.yaml`).

| Gesture | Owner today | Ours? |
| --- | --- | --- |
| 1-finger tap, 2-finger tap, 3-finger tap | libinput tap-to-click (left, right, middle) | no |
| 2-finger scroll, 2-finger horizontal swipe | apps (scroll, Firefox back/forward) | no |
| 2-finger pinch and rotate | apps (Firefox zoom) | no |
| 3-finger swipe, any direction | niri (view scroll, workspace switch) | no |
| 4-finger swipe, any direction | niri (overview; niri consumes every direction) | no |
| Hold, any finger count | apps (Firefox stops kinetic scroll) | no |
| 3- and 4-finger pinch in / out | forwarded by niri; Firefox ignores pinches with more than 2 fingers (`apz.gtk.touchpad_pinch.three_fingers.enabled` defaults to `false`) | **yes** |
| 3- and 4-finger rotate | libinput classifies the motion as a 3- or 4-finger swipe, so niri takes it | no |

Tokens: `pinch3-in`, `pinch3-out`, `pinch4-in`, `pinch4-out`. The same
token is the wire format and the config key.

libinput limits (`src/evdev-mt-touchpad-gestures.c`, main):

- No gestures above 4 fingers (`if (tp->gesture.finger_count <= 4)
  tp_gesture_handle_state(...)`).
- With more fingers down than the touchpad has slots, libinput can't tell a
  pinch from a swipe and starts a swipe, which niri takes. 3- and 4-finger
  pinch need a touchpad that tracks 3 and 4 slots.
- Three-finger drag, when enabled, disables 3-finger pinch and hold.

Also free but not bound: 3- and 4-finger hold. A 4-finger tap arrives as a
short hold, because libinput taps stop at 3 fingers. Firefox uses holds of
any finger count only to stop kinetic scrolling.

Not yet checked: whether GTK4 or Chromium apps act on 3- or 4-finger
pinches.

## Recognition (daemon)

One libinput pinch gesture (3 or 4 fingers, begin → end) emits at most one
pinch: `in` when the scale first falls to `PINCH_IN_SCALE`, `out` when it
first rises to `PINCH_OUT_SCALE`. The rest of the gesture is ignored.

The thresholds, their source and the measurements behind them are next to
the constants in `crates/chordpadd/src/recogniser.rs`.

## Wire protocol

Unix stream socket `/run/chordpad/gestures.sock`, created by systemd. One
gesture token per line, ASCII, daemon → agent only. The daemon never reads
from clients except to notice a hang-up, and drops a client that hangs up
(including one that only closes its sending side, `POLLRDHUP`) or whose
write fails or would block. Out of file descriptors, it refuses
new clients instead of exiting.

The daemon starts without a touchpad and picks one up when it is plugged
in. The `touchpad-reader` rule applies when udev adds a touchpad, so after
install it takes a reboot (or replugging an external touchpad).

## Compositor backends (agent)

The agent needs two things from a compositor, each a trait in
`crates/chordpad-agent/src/compositor/mod.rs`:

- `FocusSource`: the focused window's app id. niri: IPC event stream
  (`niri-ipc`'s `WindowsState`). The agent skips niri events its
  `niri-ipc` version cannot parse, since niri adds event kinds in patch
  releases.
- `KeyInjector`: press a chord in the focused window. `zwp_virtual_keyboard_v1`
  (niri, wlroots-based compositors), with its own US keymap that ignores
  `XKB_DEFAULT_*` in the environment.

How to add a compositor is described at the top of that file.

## Testing

- `cargo test --workspace`: tokens, recogniser, chords, bindings, agent,
  and the daemon's handling of running out of file descriptors.
- `scripts/agent-e2e.sh`: the agent against headless sway (virtual keyboard),
  a fake niri socket and a fake chordpadd socket that repeats a gesture;
  `wev` must see only the bound chord, with `XKB_DEFAULT_OPTIONS` set to
  swap ctrl and alt.
- `nix/vm-test.nix` (`checks.<system>.vm`): a NixOS VM with the module.
  It checks the socket's mode and group, that a user outside the client
  group is refused, that a touchpad plugged in after start (a uinput
  multi-touch device) gets the `touchpad-reader` group and is read by the
  sandboxed daemon, and that a three-finger spread on it arrives as
  `pinch3-out`.
- `chordpadd` on a physical touchpad: by hand, with `libinput debug-events`
  alongside.

## Agent config

TOML, written by Home Manager. Each table is a niri app_id and maps tokens
to chords:

```toml
[firefox]
pinch3-in = "ctrl+w"
```

An app or token not listed does nothing. Key names are a fixed table of
evdev codes in `crates/chordpad-agent/src/chord.rs`, listed in the README.

Chords name logical keys. The agent's virtual keyboard bypasses remappers
that read physical keyboards (such as xremap), so the chord is the key the
app sees.

Example bindings:

| app_id | pinch3-in | pinch3-out | pinch4-in | pinch4-out |
| --- | --- | --- | --- | --- |
| `firefox` | `ctrl+w` | `ctrl+shift+t` | `ctrl+shift+tab` | `ctrl+tab` |
