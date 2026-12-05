{
  lib,
  rustPlatform,
  pkg-config,
  libinput,
  udev,
  libxkbcommon,
}:
rustPlatform.buildRustPackage {
  pname = "chordpad";
  version = (lib.importTOML ../Cargo.toml).workspace.package.version;

  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../crates
      # A chord test checks the README's key list against the key table.
      ../README.md
    ];
  };
  cargoLock.lockFile = ../Cargo.lock;

  nativeBuildInputs = [ pkg-config ];
  buildInputs = [
    libinput
    udev
    libxkbcommon
  ];

  meta = {
    license = lib.licenses.mit;
    platforms = lib.platforms.linux;
  };
}
