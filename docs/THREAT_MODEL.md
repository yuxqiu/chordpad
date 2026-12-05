# Threat model

Scope: the gesture daemon and its user agent on a NixOS desktop running
niri. This file covers only what this project adds to the host below.

## Assumed host

- **Accepted:** code running as the user can inject input into the session
  and read every key. niri offers virtual-keyboard and wlr-virtual-pointer to
  every unsandboxed client, and `org.freedesktop.a11y.KeyboardMonitor` has no
  caller check.
- **Protected:** raw input devices. No login user is in `input` or `uinput`'s
  group, and no udev rule tags touchpads `uaccess`. Some touchpad tools
  install such a rule; with it logind gives the logged-in user read-write
  ACLs on the touchpad, and property 1 below does not hold.

## What this project must keep true

1. **No user process can open the touchpad device.** Only the daemon's
   account can open touchpad nodes, and that account can open nothing else
   under `/dev/input` that other users cannot (joystick nodes are
   world-readable by systemd's default rules). (The compositor still receives touchpad descriptors
   from logind, as it does for every input device.)
2. **What reaches the user is gesture names only.** The daemon sends tokens
   such as `pinch3-out` or `pinch4-in`, at the moment each is recognised. No
   coordinates, finger positions, contact counts outside a recognised
   gesture, or raw timing.
3. **The daemon takes no input from the user side.** Its socket is
   write-only towards clients, so a compromised client cannot steer it.
4. **The daemon cannot inject input or reach the compositor.** Injection
   happens in the user agent, with powers the session already has.

## Adversaries

| Adversary | Gets | Does not get |
| --- | --- | --- |
| Any process running as the user (compromised package, agent, plugin) | The gesture-name stream; key injection (already had it) | Touchpad contacts, motion or timing; any keyboard device |
| A compromised daemon (bug in libinput or the daemon's event handling, fed by a hostile touchpad) | Touchpad events; writing to its socket, so it can send any gesture token and make agents press their bound chords; `NETLINK_USERSOCK` messages to a cooperating process of any user (systemd cannot narrow `AF_NETLINK` by protocol, and a network namespace would cut udev hot-plug); evdev ioctls on the touchpads, which the kernel allows on a read-only descriptor (`drivers/input/evdev.c`, `evdev_do_ioctl`): grabbing a touchpad away from the compositor while it runs, or changing its axis ranges for every reader until the device is re-added | Keyboards (file permissions), network, any Unix socket of its own (so no connecting to the system D-Bus or X11, and no listening on abstract names), a writable path shared with other processes (its `/tmp` is private; `/dev/shm`, `/dev/ptmx` and `/dev/pts` are inaccessible), the compositor, injecting keys other than the agents' bound chords |
| A member of the client group | The gesture-name stream; holding enough connections to keep other agents from connecting while it holds them, and to make a touchpad plugged in meanwhile go unread until it is replugged or the daemon restarts (libinput does not retry a failed open) | Steering or stopping the daemon (it reads nothing from clients, and when out of file descriptors it refuses new clients instead of exiting) |
| Another local user | Nothing, unless in the socket's group | Everything |

## Accepted

- **The gesture-name stream leaks coarse activity:** when the user makes one
  of the bound gestures. Any process of the user can read it.
- **The agent injects keys** through a channel every session process already
  has. A compromised agent is no worse than any other compromised user
  process.
- **The daemon runs while the screen is locked.** Gesture names keep flowing;
  the agent may inject a bound chord into whatever niri focuses. Same power
  as any session process at the lock screen.
- **The daemon does not know which session is active.** It reads every
  touchpad on `seat0` and sends to every connected agent, so with several
  users logged in, one user's pinches reach the others' agents, which press
  their own bindings in their own sessions.

## Mechanisms

- udev rule: touchpad nodes (`ID_INPUT_TOUCHPAD=1`) get group
  `touchpad-reader`, mode `0640`. The daemon's only extra group is
  `touchpad-reader`; it is not in `input`.
- The daemon's `open_restricted` also refuses any node udev does not mark
  as a touchpad, and opens touchpads read-only.
- systemd (`nix/nixos-module.nix`): `DynamicUser`, `DevicePolicy=closed`
  with `char-input r`, address family `AF_NETLINK` only (udev hot-plug;
  clients are accepted on the listener systemd passes in),
  `IPAddressDeny=any`, `/dev/shm`, `/dev/ptmx` and `/dev/pts` inaccessible and a private IPC namespace, plus
  systemd's other sandboxing options (see the module).
- The socket is created by a systemd socket unit (`SocketMode=0660`,
  `services.chordpad.clientGroup`), so the daemon never chooses who may
  connect.
