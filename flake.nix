{
  description = "cforum Rust Dev Shell";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";
  inputs.nixpkgs-unstable.url = "github:NixOS/nixpkgs/nixos-unstable";
  inputs.systems.url = "github:nix-systems/default";
  inputs.flake-utils = {
    url = "github:numtide/flake-utils";
    inputs.systems.follows = "systems";
  };

  inputs.rust-overlay.url = "github:oxalica/rust-overlay";

  outputs =
    {
      nixpkgs,
      nixpkgs-unstable,
      flake-utils,
      rust-overlay,
      ...
    }:
    flake-utils.lib.eachDefaultSystem (
      system:
      let
        pkgs = import nixpkgs {
          inherit system;
          overlays = [ (import rust-overlay) ];
        };

        pkgsUnstable = import nixpkgs-unstable { inherit system; };

        rustStable = pkgs.rust-bin.stable.latest.default.override {
          extensions = [
            "rustfmt"
            "clippy"
          ];
        };

        rustNightly = pkgs.rust-bin.selectLatestNightlyWith (
          t: t.default.override { extensions = [ "rustfmt" ]; }
        );

        rustfmtWrapper = pkgs.writeShellScriptBin "rustfmt" ''
          exec "${rustNightly}/bin/rustfmt" "$@"
        '';

        cargo = pkgs.writeShellScriptBin "cargo" ''
          set -euo pipefail

          run_tc() {
            local tc_bin="$1"
            shift
            exec env \
              PATH="$tc_bin:$PATH" \
              RUSTFMT="$tc_bin/rustfmt" \
              "$@"
          }

          if [ "''${1:-}" = "+nightly" ]; then
          shift
            run_tc "${rustNightly}/bin" "${rustNightly}/bin/cargo" "$@"
          elif [ "''${1:-}" = "+stable" ]; then
            shift
            run_tc "${rustStable}/bin" "${rustStable}/bin/cargo" "$@"
          elif [ "''${1:-}" = "fmt" ]; then
            run_tc "${rustNightly}/bin" "${rustNightly}/bin/cargo" "$@"
          else
            run_tc "${rustStable}/bin" "${rustStable}/bin/cargo" "$@"
          fi
        '';

      in
      {
        devShells.default = pkgs.mkShell {
          packages = with pkgs; [
            bashInteractive
            cargo
            rustfmtWrapper
            rustStable
            rustNightly
            rust-analyzer
            entr
            pkgsUnstable.sqlx-cli
            cargo-outdated
            pkg-config
            nodejs
            just
            watchexec
            openssl
          ];

          shellHook = ''
            export PGUSER="''${PGUSER:-$(id -un)}"
          '';
        };
      }
    );
}
