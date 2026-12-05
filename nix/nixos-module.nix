# chordpadd: reads touchpads only and publishes gesture names on a socket.
# See docs/THREAT_MODEL.md for what each setting protects.
self:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.chordpad;
  # The only group, besides its own, that chordpadd runs with.
  readerGroup = "touchpad-reader";
  socketPath = import ./socket-path.nix;
in
{
  options.services.chordpad = {
    enable = lib.mkEnableOption "chordpadd, the touchpad gesture daemon";
    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
    };
    clientGroup = lib.mkOption {
      type = lib.types.str;
      example = "users";
      description = "Group whose members may read gesture names from ${socketPath}.";
    };
  };

  config = lib.mkIf cfg.enable {
    users.groups.${readerGroup} = { };

    # Touchpad nodes leave the `input` group for one only chordpadd joins.
    # 99-local.rules runs after 50-udev-default.rules (GROUP="input") and
    # 60-input-id.rules (sets ID_INPUT_TOUCHPAD). niri opens devices through
    # logind, so it does not depend on the group.
    services.udev.extraRules = ''
      SUBSYSTEM=="input", KERNEL=="event*", ENV{ID_INPUT_TOUCHPAD}=="1", GROUP="${readerGroup}", MODE="0640"
    '';

    # systemd owns the socket, so the daemon never decides who may connect.
    systemd.sockets.chordpadd = {
      description = "chordpadd gesture-name socket";
      wantedBy = [ "sockets.target" ];
      socketConfig = {
        ListenStream = socketPath;
        SocketGroup = cfg.clientGroup;
        SocketMode = "0660";
      };
    };

    systemd.services.chordpadd = {
      description = "Touchpad gesture daemon";
      requires = [ "chordpadd.socket" ];
      after = [ "chordpadd.socket" ];
      wantedBy = [ "multi-user.target" ];
      serviceConfig = {
        ExecStart = "${cfg.package}/bin/chordpadd";
        DynamicUser = true;
        SupplementaryGroups = [ readerGroup ];
        Restart = "on-failure";

        DevicePolicy = "closed";
        DeviceAllow = [ "char-input r" ];
        # libinput's udev backend needs a netlink socket for device hot-plug.
        # Clients are accepted on the listener systemd passes in, which needs
        # no AF_UNIX socket of the daemon's own; without one it can neither
        # connect to local sockets (system D-Bus, X11) nor listen on abstract
        # names. Traced: chordpadd creates only the netlink socket.
        RestrictAddressFamilies = [ "AF_NETLINK" ];
        IPAddressDeny = "any";
        # The places under /dev that other processes could also use:
        # /dev/shm and POSIX message queues are writable after
        # ProtectSystem=strict, and DevicePolicy=closed still allows ptys.
        InaccessiblePaths = [
          "/dev/shm"
          "/dev/ptmx"
          "/dev/pts"
        ];
        PrivateIPC = true;

        CapabilityBoundingSet = "";
        LockPersonality = true;
        MemoryDenyWriteExecute = true;
        NoNewPrivileges = true;
        PrivateTmp = true;
        ProcSubset = "pid";
        ProtectClock = true;
        ProtectControlGroups = true;
        ProtectHome = true;
        ProtectHostname = true;
        ProtectKernelLogs = true;
        ProtectKernelModules = true;
        ProtectKernelTunables = true;
        ProtectProc = "invisible";
        ProtectSystem = "strict";
        RestrictNamespaces = true;
        RestrictRealtime = true;
        SystemCallArchitectures = "native";
        SystemCallFilter = [
          "@system-service"
          "~@privileged @resources"
        ];
        UMask = "0077";
      };
    };
  };
}
