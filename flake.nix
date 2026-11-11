{
  description = "Declarative Mod Organizer 2 instances";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    flake-parts.url = "github:hercules-ci/flake-parts";
    fenix = {
      url = "github:nix-community/fenix";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs =
    inputs:
    inputs.flake-parts.lib.mkFlake { inherit inputs; } {
      systems = [
        "x86_64-linux"
      ];

      flake.homeManagerModules.default = ./nix/home-manager;

      perSystem =
        {
          pkgs,
          system,
          ...
        }:
        {
          devShells.default =
            pkgs.mkShell.override { stdenv = pkgs.stdenvAdapters.useMoldLinker pkgs.stdenv; }
              {
                packages = [
                  (inputs.fenix.packages.${system}.stable.withComponents [
                    "cargo"
                    "clippy"
                    "rust-analyzer"
                    "rust-src"
                    "rustc"
                    "rustfmt"
                  ])
                  pkgs.tombi
                ];
              };
        };
    };
}
