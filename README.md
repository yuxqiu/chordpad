# chordpad

Pinch your touchpad to press a keyboard shortcut in the app you are using.

With chordpad you can close a browser tab by pinching three fingers
together, or switch tabs by pinching four. Each app gets its own shortcuts,
and gestures you don't bind do nothing.

It runs on [niri](https://github.com/YaLTeR/niri) and is set up through
NixOS and Home Manager.

## Gestures

| Name | What you do |
| --- | --- |
| `pinch3-in` | Pinch three fingers together |
| `pinch3-out` | Spread three fingers apart |
| `pinch4-in` | Pinch four fingers together |
| `pinch4-out` | Spread four fingers apart |

Each pinch triggers its shortcut once. Swipes stay with niri, and
two-finger pinches stay with your apps (such as zooming in a browser).

Your touchpad must track at least three or four fingers at once. Most
recent laptop touchpads do.

## Install

Add chordpad to your flake inputs:

```nix
inputs.chordpad.url = "github:yuxqiu/chordpad";
```

In your NixOS configuration, turn on the touchpad service and let your
user's group receive gestures:

```nix
imports = [ inputs.chordpad.nixosModules.default ];
services.chordpad = {
  enable = true;
  clientGroup = "users";
};
```

In your Home Manager configuration, choose shortcuts for each app:

```nix
imports = [ inputs.chordpad.homeModules.default ];
services.chordpad = {
  enable = true;
  bindings.firefox = {
    pinch3-in = "ctrl+w";         # close tab
    pinch3-out = "ctrl+shift+t";  # reopen the tab you just closed
    pinch4-in = "ctrl+shift+tab"; # previous tab
    pinch4-out = "ctrl+tab";      # next tab
  };
};
```

Rebuild both and reboot once, so the touchpad service can read your
touchpad. Then pinch in Firefox.

## Choosing shortcuts

Apps are named by their app ID. To find one, run this and click the app's
window:

```sh
niri msg pick-window
```

A shortcut is written as modifiers, then one key, joined with `+`, for
example `ctrl+shift+tab`.

- Modifiers: `ctrl`, `shift`, `alt`, `super`
- Keys: `a`–`z`, `0`–`9`, `f1`–`f12`, `escape`, `tab`, `return`, `space`,
  `backspace`, `delete`, `insert`, `up`, `down`, `left`, `right`, `home`,
  `end`, `page_up`, `page_down`, `minus`, `equal`, `bracketleft`,
  `bracketright`, `semicolon`, `apostrophe`, `grave`, `backslash`, `comma`,
  `period`, `slash`

Shortcuts are sent as written, with a US layout, so a key remapper that
works on your physical keyboard does not change them.

A mistake in your bindings stops the agent when it starts, with a message
that shows the wrong entry and what was expected. Read it with
`journalctl --user -u chordpad-agent`.

## Troubleshooting

- Nothing happens: check that the touchpad service sees your touchpad with
  `journalctl -u chordpadd`. It logs `reading <touchpad name>` for each
  touchpad it uses, or `ignoring <touchpad name>` for one that cannot report
  multi-finger gestures.
- `reading` but pinches never trigger: your touchpad may track fewer than
  three fingers at once.
- Check the agent with `systemctl --user status chordpad-agent`.
- chordpad reads the touchpad on its own, so niri's touchpad settings (such
  as turning the touchpad off) do not apply to it.
- A pinch that only sometimes triggers needs a slightly bigger movement.
  Four-finger pinches move less than three-finger ones.

## Development

```sh
nix develop -c cargo test --workspace
nix develop -c cargo build --workspace
nix shell nixpkgs#sway nixpkgs#wev nixpkgs#socat nixpkgs#coreutils -c scripts/agent-e2e.sh
nix build .#checks.x86_64-linux.vm   # NixOS VM test of the touchpad service
```

How it works is in [docs/DESIGN.md](docs/DESIGN.md), what it protects in
[docs/THREAT_MODEL.md](docs/THREAT_MODEL.md), and why it is built this way
in [docs/DECISIONS.md](docs/DECISIONS.md).

## License

MIT, see [LICENSE](LICENSE).
