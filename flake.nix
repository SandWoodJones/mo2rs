{
  description = "Declarative Mod Organizer 2 instances";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    flake-parts.url = "github:hercules-ci/flake-parts";
    fenix = {
      url = "github:nix-community/fenix";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    crane.url = "github:ipetkov/crane";
  };

  outputs =
    inputs:
    inputs.flake-parts.lib.mkFlake { inherit inputs; } {
      systems = [
        "x86_64-linux"
      ];

      flake.homeManagerModules.default =
        {
          lib,
          pkgs,
          ...
        }:
        {
          imports = [ ./nix/home-manager ];
          programs.modorganizer2.package = lib.mkDefault (
            pkgs.callPackage ./nix/wrapped.nix {
              mo2rs-unwrapped = inputs.self.packages.${pkgs.stdenv.hostPlatform.system}.unwrapped;
            }
          );
        };

      perSystem =
        {
          pkgs,
          system,
          ...
        }:
        let
          toolchain = inputs.fenix.packages.${system}.fromToolchainFile {
            file = ./rust-toolchain.toml;
            sha256 = "sha256-+xUr6Al1wZSqX8aEsq7DpuFOK4Ve/i+qTl+K5uWQ9GM=";
          };
          craneLib = (inputs.crane.mkLib pkgs).overrideToolchain toolchain;
        in
        {
          packages = rec {
            unwrapped = craneLib.buildPackage {
              src = craneLib.cleanCargoSource ./.;
              nativeBuildInputs = [ pkgs.installShellFiles ];
              postInstall = ''
                installShellCompletion --cmd mo2 \
                  --bash <(COMPLETE=bash $out/bin/mo2) \
                  --fish <(COMPLETE=fish $out/bin/mo2) \
                  --zsh <(COMPLETE=zsh $out/bin/mo2)
              '';
              meta.mainProgram = "mo2";
            };
            default = pkgs.callPackage ./nix/wrapped.nix { mo2rs-unwrapped = unwrapped; };
          };

          devShells.default =
            pkgs.mkShell.override { stdenv = pkgs.stdenvAdapters.useMoldLinker pkgs.stdenv; }
              {
                packages = [
                  toolchain
                  pkgs.tombi
                ];
              };
        };
    };
}
