# Decisions

## 2026-12-04 — Name: chordpad

- What: the project, crates and units are `chordpad` (`chordpad-core`, `chordpadd` daemon, `chordpad-agent`); NixOS and Home Manager options are `services.chordpad`; the socket is `/run/chordpad/gestures.sock`.
- Why: "chord" is the project's word for the key combination it presses, "pad" the touchpad; unlike "pinch" it still fits if more gestures are added.
- Rejected: `gesture` (too generic to find), `pinchkeys` (too narrow), `fingerspell` (reads as a sign-language tool).

## 2026-12-04 — Reboot after install instead of re-triggering udev

- What: the unit has no `ExecStartPre` that re-triggers udev for touchpads; the README asks for one reboot after install. Replaces the re-trigger added earlier the same day (recorded only in DESIGN at the time).
- Why: libinput's `90-libinput-fuzz-override.rules` copies the kernel's touchpad fuzz into `LIBINPUT_FUZZ_*` and zeroes it, and says it loses that fuzz if triggered more than once. A re-trigger on every daemon start would silently turn off libinput's hysteresis on touchpads whose driver sets a fuzz.
- Evidence: the rule's own comment ("if this rule is triggered more than once, we'll lose the fuzz information"); libinput 1.31.3 `udev/libinput-fuzz-extract.c` prints the property only for non-zero kernel fuzz, and `evdev-mt-touchpad.c` enables hysteresis only when fuzz is non-zero.
- Rejected: setting the touchpad nodes' group and mode from the unit (a second home for the udev rule); re-triggering only nodes without the group (still erases the fuzz on first install).

## 2026-12-04 — chordpadd allows only `AF_NETLINK`

- What: replaces "chordpadd denies `connect()` instead of dropping `AF_UNIX`", and the `AF_UNIX` part of "chordpadd keeps netlink for hot-plug instead of `PrivateNetwork`". `RestrictAddressFamilies` is `AF_NETLINK` alone and the `~connect` filter is gone.
- Why: accepting on the listener systemd passes in needs no `socket(AF_UNIX)`, so the earlier premise (AF_UNIX is needed to accept clients) was wrong. Without AF_UNIX the daemon can neither connect to local sockets nor listen on abstract names, which `~connect` alone allowed.
- Evidence: a transient socket-activated user unit (`systemd-run --user --socket-property=ListenStream=… -p RestrictAddressFamilies=AF_NETLINK`) read all touchpads and kept a client connected; under the same restriction `socat ABSTRACT-LISTEN:…` failed with "Address family not supported by protocol". The earlier strace showed only a netlink `socket()`.

## 2026-12-04 — The agent retries forever, except on bad bindings or an unsupported compositor

- What: the Home Manager unit restarts the agent every second with no start limit, except on exit status 78 (`EX_CONFIG`), which the agent uses for permanent failures: an unreadable or invalid bindings file, or a session it cannot run in (no `NIRI_SOCKET`, no `wl_seat` or `zwp_virtual_keyboard_manager_v1`, no xkb data for the US keymap), e.g. logging into another desktop with the module enabled. `Failure::Permanent` and `Failure::Retryable` in the agent's `main.rs` carry that choice.
- Why: the agent exits whenever chordpadd is away; a NixOS switch that changes `chordpadd.service` stops its socket until the start phase, and the default limit (5 starts in 10 s) left the agent dead until re-login. Neither a bindings error nor the session's compositor can change while the agent retries, so retrying them only fills the journal.
- Rejected: reconnecting inside the agent (a second retry loop next to systemd's).

## 2026-12-04 — Hand-written `TryFrom<String>` for serde instead of `serde_with`

- What: `Gesture` and `Chord` deserialize through `#[serde(try_from = "String")]` and a one-line `TryFrom` that calls `parse`.
- Why: `serde_with::DeserializeFromStr` would replace two short impls with a dependency, and `Gesture` lives in the crate the privileged daemon builds.

## 2026-12-04 — Chord key names are a hand-written evdev table

- What: `chord.rs` maps a fixed list of lowercase key names to `linux/input-event-codes.h` codes; the README lists the same names. Tests check every code against the US keymap's keysym of the same name, and the README list against the table.
- Why: chord parsing stays pure and runs before any keymap exists, so a typo fails at load with the list of names; the table is small, sourced, and its codes are pinned by tests.
- Rejected: resolving names through xkbcommon keysyms and the agent's US keymap (covers every key, but parsing would need a compiled keymap read from xkb data files, and keysym-to-keycode lookup needs a uniqueness check per key).

## 2026-12-04 — Bindings file is app tables at the top level

- What: the bindings TOML is `[app_id]` tables of token → chord, with no `[apps]` wrapper; Home Manager writes `services.chordpad.bindings` as is.
- Why: nothing else is configured in that file, so the wrapper only added a level.

## 2026-12-04 — chordpadd survives descriptor exhaustion; clients are not keyed by uid

- What: replaces the uid half of "One daemon connection per user; agent aborts on panic". Clients are a plain list. The daemon drops clients that hang up (polled for `POLLRDHUP`), and on `EMFILE`/`ENFILE` it closes a reserve descriptor to accept and close one pending connection instead of exiting.
- Why: keying by uid does not bound a member's connections. NixOS gives every normal user 65536 subordinate uids, and a process in a user namespace keeps its kernel supplementary groups, so it passes the socket's group check under any of them.
- Evidence: `unshare --user --map-auto --map-root-user --setuid 7` connected to a `0660 group users` socket and showed peer uid 100006. With `ulimit -n 24` and 30 clients, chordpadd kept running with 0 CPU ticks over 2 s, closed an extra client at once, and accepted a new client after the others left. A trace showed Linux returns `EMFILE` from `accept` even with nothing queued, which is why the reserve accept, not the first one, decides whether to stop.
- Rejected: a fixed client cap (no source for the number); raising `LimitNOFILE` (moves the limit, does not remove it).

## 2026-12-04 — chordpadd denies `connect()` instead of dropping `AF_UNIX`

- Replaced by "chordpadd allows only `AF_NETLINK`".
- What: the unit's syscall filter denies `connect`, `/dev/shm` is inaccessible and IPC is private. Extends "chordpadd keeps netlink for hot-plug".
- Why: `AF_UNIX` is needed to accept clients, and without a network namespace it also reaches the system D-Bus and abstract sockets such as Xwayland's. The daemon never connects anywhere.
- Evidence: `strace -f` of chordpadd with clients connecting: only `socket`/`bind` on `NETLINK_KOBJECT_UEVENT` and `accept4`, no `connect`. Under `systemd-run --user -p SystemCallFilter=~connect -p SystemCallErrorNumber=EPERM` the daemon reads touchpads and serves clients, while `connect` to `/run/dbus/system_bus_socket` fails with EPERM. The unit keeps systemd's default action, killing the process with SIGSYS, so a future `connect` shows up as a crash rather than a silent error.
- Rejected: `PrivateNetwork` (see the netlink entry); `PrivateDevices` (cannot coexist with `DeviceAllow` for input nodes).

## 2026-12-04 — One daemon connection per user; agent aborts on panic

- The per-uid half is replaced by "chordpadd survives descriptor exhaustion; clients are not keyed by uid"; `panic = "abort"` still holds.
- What: chordpadd keys clients by peer uid (`SO_PEERCRED`), a new connection replacing the old. Both binaries build with `panic = "abort"`.
- Why: without a bound, a client-group member could exhaust the daemon's descriptors and make `accept` fail. Unwinding would let a panicked agent reader thread die while the main loop keeps running with stale focus, pressing one app's chord in another.
- Rejected: a fixed client cap (no source for the number); treating `EMFILE` as transient (the pending connection keeps the listener readable, so the loop spins).

## 2026-12-04 — No rotation gestures

- What: removed `rotate3-cw|ccw` and `rotate4-cw|ccw` and the recogniser's rotation phase; the daemon emits pinches only. Replaces the rotate half of "Bind only gestures nothing else uses".
- Why: on a laptop touchpad they almost never trigger; rotation is too hard to perform.
- Evidence: attempts on a laptop touchpad, logged with `libinput debug-events` 1.31.3: about 12 three-finger rotations all arrived as `GESTURE_SWIPE` (niri takes those); about 10 knob turns with the thumb gave 6 swipes and 4 pinches with at most 7° of rotation (3 cancelled), below the 12° lock. Cause in libinput `src/evdev-mt-touchpad-gestures.c`, `tp_gesture_detect_motion_gestures`: with 3+ fingers it tracks only the top- and bottom-most touches and starts a swipe if they are within 7 mm vertically after the swipe timeout or move in the same or neighbouring direction, which turning fingertips do. Not tried: an external trackpad.
- Rejected: computing rotation from raw touches in the daemon (niri would still receive the swipe and act on it); tuning the thresholds (libinput reports almost no rotation to tune).

## 2026-12-04 — Agent talks to compositors through two traits

- What: `FocusSource` (focused app id) and `KeyInjector` (press a chord), selected in `compositor::connect`. niri uses its IPC event stream and the generic `zwp_virtual_keyboard_v1` injector.
- Why: adding a compositor should be easy. Focus tracking is compositor-specific; virtual-keyboard injection is shared by niri and wlroots compositors, so it is its own backend rather than part of the niri one.
- Rejected: one `Compositor` trait with both methods (a wlroots compositor would duplicate the injector).

## 2026-12-04 — chordpadd keeps netlink for hot-plug instead of `PrivateNetwork`

- Still holds for netlink; `AF_UNIX` was later dropped ("chordpadd allows only `AF_NETLINK`").
- What: the unit allows `AF_UNIX` and `AF_NETLINK`, denies all IP, and has no `PrivateNetwork`.
- Why: libinput's udev backend listens to udevd's netlink rebroadcast, which udevd sends in its own (initial) network namespace, so under `PrivateNetwork` a touchpad plugged in later would not be seen [unverified]. The daemon gets no IP family either way.
- Rejected: `PrivateNetwork=true` (internal touchpad works, external ones need a restart).

## 2026-12-04 — Stream socket, one token per line

- What: `ListenStream`, newline-terminated tokens (replaces the `SOCK_SEQPACKET` in the first design draft).
- Why: Rust's standard library has Unix stream sockets but not seqpacket; tokens are short ASCII with no embedded newlines, so lines frame them.

## 2026-12-04 — Bind only gestures nothing else uses

- What: the daemon recognises 3- and 4-finger pinch and rotate only (rotate removed, see "No rotation gestures"). It does not grab the touchpad, and does not reuse gestures that niri, libinput or apps already act on.
- Why: without a grab, every gesture also reaches niri and the focused app, so reusing a taken gesture would fire two actions.
- Evidence: niri v26.04 `src/input/mod.rs`: `on_gesture_swipe_begin` consumes every 3- and 4-finger swipe; pinch and hold are forwarded to clients for any finger count. Firefox `OnTouchpadPinchEvent` returns early for more than 2 fingers unless `apz.gtk.touchpad_pinch.three_fingers.enabled` (default `false`, `StaticPrefList.yaml`). libinput's gesture docs: rotation is reported within pinch gestures.
- Rejected: grabbing the touchpad and forwarding what we don't use (a virtual touchpad needs `uinput` and supervising hot-plug); Even More Gestures' exact set (2-finger rotate and pinch collide with Firefox zoom; 4-finger swipe collides with niri's overview).

## 2026-12-04 — Two processes: touchpad reader as a system service, actions in a user agent

- What: `chordpadd` runs as a dynamic system user whose only device access is touchpad nodes (own group via udev), recognises gestures and writes gesture names to a socket. `chordpad-agent` runs as the user, tracks the focused app through niri IPC and injects key chords through niri's virtual keyboard.
- Why: on the assumed host (`THREAT_MODEL.md`) user processes cannot read raw input devices, and this project keeps it so. Injection inside the session is already possible, so only reading needs a boundary.
- Rejected: one user-side process (needs touchpad access for the session); running the reader in the `input` group (would expose every keyboard to the daemon); having the daemon inject keys (needs `/dev/uinput` and the focused app, so niri IPC, in the privileged process); `/dev/uinput` in the agent (needs a `uaccess` rule on it, and reaches the console and logind's power key).

## 2026-12-04 — Rust, own repository

- What: both processes in Rust, in this repository.
- Why: author's choice.
