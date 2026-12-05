# NixOS VM test of the system side: the udev rule, the sandboxed chordpadd
# unit, hot-plug, and a real 3-finger spread on a virtual touchpad arriving
# as `pinch3-out` on the socket.
self:
{ pkgs, ... }:
let
  socketPath = import ./socket-path.nix;
  # A multi-touch touchpad through uinput, 100 × 60 mm at 40 units/mm.
  # `touchpad.py pinch-out` spreads three fingers: two move up, the thumb down.
  touchpad = pkgs.writers.writePython3Bin "touchpad" { libraries = [ pkgs.python3Packages.evdev ]; } ''
    import sys
    import time

    from evdev import AbsInfo, UInput, ecodes as e

    RES = 40
    W, H = 100 * RES, 60 * RES
    abs_axis = [
        (e.ABS_X, AbsInfo(0, 0, W, 0, 0, RES)),
        (e.ABS_Y, AbsInfo(0, 0, H, 0, 0, RES)),
        (e.ABS_MT_SLOT, AbsInfo(0, 0, 4, 0, 0, 0)),
        (e.ABS_MT_TRACKING_ID, AbsInfo(0, 0, 65535, 0, 0, 0)),
        (e.ABS_MT_POSITION_X, AbsInfo(0, 0, W, 0, 0, RES)),
        (e.ABS_MT_POSITION_Y, AbsInfo(0, 0, H, 0, 0, RES)),
    ]
    keys = [
        e.BTN_LEFT, e.BTN_TOUCH, e.BTN_TOOL_FINGER, e.BTN_TOOL_DOUBLETAP,
        e.BTN_TOOL_TRIPLETAP, e.BTN_TOOL_QUADTAP,
    ]
    device = UInput(
        {e.EV_KEY: keys, e.EV_ABS: abs_axis},
        name="chordpad test touchpad",
        input_props=[e.INPUT_PROP_POINTER, e.INPUT_PROP_BUTTONPAD],
    )


    def frame(points):
        for slot, (x, y) in enumerate(points):
            device.write(e.EV_ABS, e.ABS_MT_SLOT, slot)
            device.write(e.EV_ABS, e.ABS_MT_POSITION_X, int(x))
            device.write(e.EV_ABS, e.ABS_MT_POSITION_Y, int(y))
        device.write(e.EV_ABS, e.ABS_X, int(points[0][0]))
        device.write(e.EV_ABS, e.ABS_Y, int(points[0][1]))
        device.syn()
        time.sleep(0.012)


    def pinch_out():
        # Fingers at top left and right, thumb at bottom centre.
        start = [(40 * RES, 25 * RES), (60 * RES, 25 * RES), (50 * RES, 40 * RES)]
        for slot, (x, y) in enumerate(start):
            device.write(e.EV_ABS, e.ABS_MT_SLOT, slot)
            device.write(e.EV_ABS, e.ABS_MT_TRACKING_ID, slot + 1)
            device.write(e.EV_ABS, e.ABS_MT_POSITION_X, int(x))
            device.write(e.EV_ABS, e.ABS_MT_POSITION_Y, int(y))
        device.write(e.EV_KEY, e.BTN_TOUCH, 1)
        device.write(e.EV_KEY, e.BTN_TOOL_TRIPLETAP, 1)
        device.write(e.EV_ABS, e.ABS_X, int(start[0][0]))
        device.write(e.EV_ABS, e.ABS_Y, int(start[0][1]))
        device.syn()
        time.sleep(0.012)
        # Fingers move up and outwards, the thumb down: the spread doubles.
        for step in range(1, 41):
            d = step * 0.4 * RES
            frame([
                (start[0][0] - d / 2, start[0][1] - d),
                (start[1][0] + d / 2, start[1][1] - d),
                (start[2][0], start[2][1] + d / 2),
            ])
        for slot in range(3):
            device.write(e.EV_ABS, e.ABS_MT_SLOT, slot)
            device.write(e.EV_ABS, e.ABS_MT_TRACKING_ID, -1)
        device.write(e.EV_KEY, e.BTN_TOUCH, 0)
        device.write(e.EV_KEY, e.BTN_TOOL_TRIPLETAP, 0)
        device.syn()


    # Created, then kept until told to act, so the daemon sees it hot-plugged.
    for command in sys.stdin:
        if command.strip() == "pinch-out":
            pinch_out()
            print("done", flush=True)
  '';
in
pkgs.testers.runNixOSTest {
  name = "chordpad";
  nodes.machine = {
    imports = [ self.nixosModules.default ];
    services.chordpad = {
      enable = true;
      clientGroup = "users";
    };
    users.users.alice.isNormalUser = true;
    users.users.mallory.isNormalUser = true;
    users.groups.outsiders = { };
    users.users.mallory.group = pkgs.lib.mkForce "outsiders";
    environment.systemPackages = [
      touchpad
      pkgs.socat
      pkgs.libinput
    ];
  };

  testScript = ''
    from datetime import timedelta

    machine.wait_for_unit("sockets.target")
    machine.succeed("test -S ${socketPath}")
    machine.succeed("stat -c '%a %G' ${socketPath} | grep -x '660 users'")

    # The first client starts chordpadd; it runs before any touchpad exists.
    machine.succeed("su alice -c 'socat -u UNIX-CONNECT:${socketPath} - > /tmp/gestures' >&2 &")
    machine.wait_for_unit("chordpadd.service")

    # A user outside the client group cannot connect.
    machine.fail("su mallory -c 'socat -u UNIX-CONNECT:${socketPath} - </dev/null'")

    # Hot-plug a touchpad: the udev rule gives it to touchpad-reader, 0640,
    # and the sandboxed daemon opens it.
    # The touchpad script reads commands from a FIFO that a sleeping writer
    # keeps open, so the device lives until the test ends.
    machine.succeed("mkfifo /tmp/touchpad-in")
    machine.succeed("touchpad > /tmp/touchpad-out 2>&1 < /tmp/touchpad-in &")
    machine.succeed("sleep infinity 2>/dev/null > /tmp/touchpad-in &")
    machine.wait_until_succeeds("journalctl -u chordpadd | grep -q 'reading chordpad test touchpad'", timeout=timedelta(seconds=30))
    node = machine.succeed(
        "for d in /sys/class/input/event*; do grep -qx 'chordpad test touchpad' $d/device/name && echo /dev/input/''${d##*/}; done"
    ).strip()
    machine.succeed(f"stat -c '%a %G' {node} | grep -x '640 touchpad-reader'")

    # A 3-finger spread arrives as pinch3-out.
    machine.succeed("echo pinch-out > /tmp/touchpad-in")
    machine.wait_until_succeeds("grep -q done /tmp/touchpad-out", timeout=timedelta(seconds=30))
    machine.wait_until_succeeds("grep -qx pinch3-out /tmp/gestures", timeout=timedelta(seconds=30))
  '';
}
