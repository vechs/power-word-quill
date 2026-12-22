# Apple Silicon build host. Use Xcode or Command Line Tools for the macOS SDK,
# Clang, Swift, signing and system utilities.
{ pkgs, gpuiToolchain }:
let
  mkShell = { targets ? [ ], extraTools ? [ ] }:
    let
      rust = pkgs.rust-bin.stable.${gpuiToolchain.channel}.minimal.override {
        extensions = gpuiToolchain.components ++ [ "rust-src" "rust-analyzer" ];
        inherit targets;
      };
    in
    pkgs.mkShellNoCC {
      name = "power-word-quill-dev";
      packages = (with pkgs; [
        cmake
        pkg-config
        python3
        (lib.getBin ffmpeg) # Playback tests run outside the app bundle.
      ]) ++ extraTools;
      # rust-overlay propagates a compiler wrapper even in mkShellNoCC. Expose
      # the pinned binaries directly so Cargo and Swift use the same Apple SDK.
      shellHook = ''
        export PATH="${rust}/bin:$PATH"
      '';
      RUST_SRC_PATH = "${rust}/lib/rustlib/src/rust/library";
    };
in {
  default = mkShell { };
  cross = mkShell {
    extraTools = [ pkgs.ninja pkgs.shaderc ];
    targets = [
      "x86_64-unknown-linux-gnu"
      "aarch64-unknown-linux-gnu"
      "x86_64-pc-windows-gnu"
      "aarch64-pc-windows-gnullvm"
    ];
  };
}
