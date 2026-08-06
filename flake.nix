{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";
    rust-overlay.url = "github:oxalica/rust-overlay";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = {
    nixpkgs,
    rust-overlay,
    flake-utils,
    ...
  }:
    flake-utils.lib.eachDefaultSystem (
      system: let
        overlays = [(import rust-overlay)];
        pkgs = import nixpkgs {
          inherit system overlays;
        };
      in {
        devShells.default = with pkgs; let
          deps = [
            # Rust toolchain and utilities
            rust-bin.stable.latest.default
            cargo-watch
            pkg-config

            # Node environment and napi tools
            nodejs
            bun
            corepack
            typescript
            typescript-language-server
            napi-rs-cli
          ];
        in
          mkShell {
            buildInputs = deps;
            RUST_SRC_PATH = rustPlatform.rustLibSrc;
            LD_LIBRARY_PATH = lib.makeLibraryPath deps;
          };
      }
    );
}
