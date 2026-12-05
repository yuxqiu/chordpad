{
  description = "Touchpad pinches as keyboard shortcuts in the app you are using";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs =
    { self, nixpkgs, ... }:
    let
      # nix/package.nix builds on any Linux; these are the systems nixpkgs
      # builds Rust and libinput for on Linux.
      forAllSystems = nixpkgs.lib.genAttrs [
        "x86_64-linux"
        "aarch64-linux"
      ];
    in
    {
      packages = forAllSystems (system: {
        default = nixpkgs.legacyPackages.${system}.callPackage ./nix/package.nix { };
      });

      checks = forAllSystems (system: {
        vm = import ./nix/vm-test.nix self { pkgs = nixpkgs.legacyPackages.${system}; };
      });

      nixosModules.default = import ./nix/nixos-module.nix self;
      homeModules.default = import ./nix/home-module.nix self;

      devShells = forAllSystems (system: {
        default = nixpkgs.legacyPackages.${system}.mkShell {
          inputsFrom = [ self.packages.${system}.default ];
          packages = with nixpkgs.legacyPackages.${system}; [
            clippy
            rustfmt
          ];
        };
      });
    };
}
