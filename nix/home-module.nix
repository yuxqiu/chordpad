# chordpad-agent: maps gesture names from chordpadd to key chords in the
# focused app. Needs services.chordpad on the system, with this user in its
# clientGroup.
self:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.chordpad;
  socketPath = import ./socket-path.nix;
  bindingsFile = (pkgs.formats.toml { }).generate "chordpad-bindings.toml" cfg.bindings;
in
{
  options.services.chordpad = {
    enable = lib.mkEnableOption "chordpad-agent";
    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
    };
    bindings = lib.mkOption {
      type = lib.types.attrsOf (lib.types.attrsOf lib.types.str);
      default = { };
      example = {
        firefox = {
          pinch3-in = "ctrl+w";
          pinch3-out = "ctrl+shift+t";
          pinch4-in = "ctrl+shift+tab";
          pinch4-out = "ctrl+tab";
        };
      };
      description = "App id → gesture token → chord. Checked when the agent starts; key names are listed in the README.";
    };
  };

  config = lib.mkIf cfg.enable {
    systemd.user.services.chordpad-agent = {
      Unit = {
        Description = "Per-app touchpad gesture bindings";
        PartOf = [ "graphical-session.target" ];
        After = [ "graphical-session.target" ];
        # The agent exits whenever chordpadd is away, e.g. while a NixOS switch
        # has its socket stopped, so it must keep retrying.
        StartLimitIntervalSec = 0;
      };
      Service = {
        ExecStart = "${cfg.package}/bin/chordpad-agent --bindings ${bindingsFile} --socket ${socketPath}";
        Restart = "on-failure";
        # One retry a second, so the agent is back soon after chordpadd
        # returns; while it stays down, each try adds a few journal lines.
        RestartSec = 1;
        # EX_CONFIG (sysexits.h): wrong bindings or an unsupported compositor;
        # retrying cannot help.
        RestartPreventExitStatus = 78;
      };
      Install.WantedBy = [ "graphical-session.target" ];
    };
  };
}
