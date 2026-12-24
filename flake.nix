{
  description = "Power Word Quill development shells and Wayland packages";
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  inputs.rust-overlay = {
    url = "github:oxalica/rust-overlay";
    inputs.nixpkgs.follows = "nixpkgs";
  };

  outputs = { self, nixpkgs, rust-overlay }:
    let
      pkgsFor = system: import nixpkgs { inherit system; overlays = [ rust-overlay.overlays.default ]; };
      rustToolchain = (builtins.fromTOML (builtins.readFile ./rust-toolchain.toml)).toolchain;
      # The CLI and the wasm-bindgen crate must agree on the exact schema version.
      cargoLock = builtins.fromTOML (builtins.readFile ./Cargo.lock);
      bindgenVersion = (nixpkgs.lib.findSingle (p: p.name == "wasm-bindgen")
        (throw "Missing wasm-bindgen in Cargo.lock")
        (throw "Expected one wasm-bindgen version in Cargo.lock")
        cargoLock.package).version;
      webTools = pkgs: [
        pkgs.python3
        pkgs."wasm-bindgen-cli_${builtins.replaceStrings [ "." ] [ "_" ] bindgenVersion}"
      ];
      webTarget = "wasm32-unknown-unknown";
      linuxSystems = [ "x86_64-linux" "aarch64-linux" ];
      catalogue = builtins.fromJSON (builtins.readFile ./crates/quill_core/src/models.json);
      optionalModels = map (m: nixpkgs.lib.toLower m.name) (builtins.tail catalogue.models);
      perSystem = system: let
        pkgs = pkgsFor system;
        inherit (pkgs) lib;
        minimal = pkgs.rust-bin.stable.${rustToolchain.channel}.minimal;
        toolchain = minimal.override {
          extensions = rustToolchain.components;
          targets = [ webTarget ];
        };
        rust = pkgs.makeRustPlatform { cargo = toolchain; rustc = toolchain; };
        whisperSource = pkgs.fetchurl {
          url = "https://codeload.github.com/ggml-org/whisper.cpp/tar.gz/refs/tags/v1.9.6";
          name = "whisper.cpp-1.9.6.tar.gz";
          sha256 = "7ab15dc88022d2425ad94dcffd8abbf1b6d7018089b4e48d6b40780738e0b445";
        };
        fetchModel = m: pkgs.fetchurl {
          url = catalogue.base + m.file;
          inherit (m) sha256;
        };
        model = fetchModel (builtins.head catalogue.models);
        whisper = pkgs.stdenv.mkDerivation {
          pname = "quill-whisper";
          version = "1.9.6";
          src = ./adapters/whisper;
          nativeBuildInputs = with pkgs; [ cmake ninja shaderc python3 ];
          buildInputs = with pkgs; [ vulkan-headers vulkan-loader spirv-headers ];
          postUnpack = ''
            mkdir whisper-src
            tar -xzf ${whisperSource} --strip-components=1 -C whisper-src
            cmakeFlagsArray+=("-DWHISPER_SOURCE=$PWD/whisper-src")
          '';
          cmakeFlags = [ "-DGGML_VULKAN=ON" "-DGGML_OPENMP=OFF" "-DCMAKE_BUILD_WITH_INSTALL_RPATH=ON" ];
          installPhase = ''
            install -Dm755 libCallWhisper.so "$out/lib/libCallWhisper.so"
          '';
        };
        libs = with pkgs; [
          wayland libxkbcommon fontconfig freetype vulkan-loader libglvnd
          pipewire dbus libx11
        ];
        # The nixpkgs Cargo hook requires aws-lc-sys to find AWS-LC via pkg-config.
        desktopInputs = libs ++ [ whisper pkgs.aws-lc ];
        tools = with pkgs; [ pipewire ffmpeg tesseract poppler-utils ];
        drivers = "/run/opengl-driver/lib:" + lib.makeLibraryPath libs;
        withModels = requested: rust.buildRustPackage {
          pname = "power-word-quill";
          version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).workspace.package.version;
          src = lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.unions [
              ./Cargo.toml ./Cargo.lock ./rust-toolchain.toml ./clippy.toml
              ./crates ./LICENSE.md ./scripts ./platform/linux/pipewire ./vendor/gpui
            ];
          };
          PWQ_GIT_REVISION = self.rev or "";
          cargoBuildFlags = [ "-p" "power-word-quill" ];
          cargoTestFlags = [ "-p" "power-word-quill" ];
          cargoLock = {
            lockFile = ./Cargo.lock;
            outputHashes."zed-font-kit-0.14.1-zed" = "sha256-KXygi0olNQi5yM8eaJVykNDtbPMDjT+cWPBF8UrtXR4=";
          };
          nativeBuildInputs = (with pkgs; [ pkg-config cmake makeWrapper ]) ++ webTools pkgs;
          preBuild = "bash scripts/build-web.sh";
          PWQ_REQUIRE_WEB = "1";
          dontUseCmakeConfigure = true;
          buildInputs = desktopInputs;
          CALL_NOTES_WHISPER_LIB_DIR = "${whisper}/lib";
          buildFeatures = [ "power-word-quill/live-whisper" ];
          checkFeatures = [ "power-word-quill/live-whisper" ];
          postInstall = ''
            ${pkgs.python3}/bin/python3 scripts/package-rust-licenses.py "$out/share/licenses/power-word-quill" "${pkgs.stdenv.hostPlatform.rust.rustcTarget}"
            install -Dm644 crates/quill/assets/power-word-quill.svg "$out/share/icons/hicolor/scalable/apps/power-word-quill.svg"
            install -Dm644 crates/quill/assets/local.callnotes.discord.desktop "$out/share/applications/local.callnotes.discord.desktop"
            bash platform/linux/pipewire/build-frames.sh "$TMPDIR/frames"
            install -Dm755 "$TMPDIR/frames/quill-pipewire-frames" "$out/bin/tools/quill-pipewire-frames"
            mkdir -p "$out/bin/models"
            ${lib.concatMapStringsSep "\n" (m:
              lib.optionalString (m.name == "Small" || builtins.elem (lib.toLower m.name) requested)
                ''ln -s ${fetchModel m} "$out/bin/models/${m.file}"''
            ) catalogue.models}
            wrapProgram "$out/bin/power-word-quill" \
              --prefix PATH : "${lib.makeBinPath tools}" \
              --prefix LD_LIBRARY_PATH : "${drivers}:${whisper}/lib" \
              --set-default XKB_CONFIG_ROOT "${pkgs.xkeyboard-config}/share/X11/xkb" \
              --set-default XLOCALEDIR "${pkgs.libx11}/share/X11/locale" \
              --set-default CALL_NOTES_MODEL "${model}"
          '';
          meta.mainProgram = "power-word-quill";
        };
        app = withModels [ ];
      in {
        package = app;
        inherit withModels;
        app = { type = "app"; meta.description = "Power Word Quill desktop for Wayland"; program = "${app}/bin/power-word-quill"; };
        shell = pkgs.mkShell {
          packages = tools ++ webTools pkgs ++ [ toolchain pkgs.pkg-config pkgs.cmake ];
          buildInputs = desktopInputs;
          LD_LIBRARY_PATH = "${drivers}:${whisper}/lib";
          XKB_CONFIG_ROOT = "${pkgs.xkeyboard-config}/share/X11/xkb";
          XLOCALEDIR = "${pkgs.libx11}/share/X11/locale";
          CALL_NOTES_WHISPER_LIB_DIR = "${whisper}/lib";
          CALL_NOTES_MODEL = "${model}";
        };
      };
      builds = nixpkgs.lib.genAttrs linuxSystems perSystem;
      defaults = attr: builtins.mapAttrs (_: build: { default = build.${attr}; }) builds;
      # Use the host Xcode or Command Line Tools for Swift, Clang and signing.
      macPkgs = pkgsFor "aarch64-darwin";
      macShell = { targets ? [ ], extraTools ? [ ] }:
        let
          rust = macPkgs.rust-bin.stable.${rustToolchain.channel}.minimal.override {
            extensions = rustToolchain.components ++ [ "rust-src" "rust-analyzer" ];
            targets = [ webTarget ] ++ targets;
          };
        in macPkgs.mkShellNoCC {
          name = "power-word-quill-dev";
          packages = webTools macPkgs ++ (with macPkgs; [
            cmake
            pkg-config
            (lib.getBin ffmpeg) # Playback tests run outside the app bundle.
          ]) ++ extraTools;
          # Expose Rust directly to avoid rust-overlay's compiler wrapper.
          # Cargo and Swift need to share the same Apple SDK.
          shellHook = ''
            export PATH="${rust}/bin:$PATH"
          '';
          RUST_SRC_PATH = "${rust}/lib/rustlib/src/rust/library";
        };
      # Consume the caller's own Stylix module. Plain nix run and standalone
      # installations have no dependency on Stylix or a particular theme.
      module = homeManager: { config, lib, pkgs, ... }:
        let
          cfg = config.programs.power-word-quill;
          base = builds.${pkgs.stdenv.hostPlatform.system}.withModels cfg.whisperModels;
          colors = config.lib.stylix.colors;
          palette = builtins.toJSON {
            inherit (colors) base00 base05 base08 base0D base0E;
          };
          themed = pkgs.symlinkJoin {
            name = "power-word-quill-stylix";
            paths = [ base ];
            nativeBuildInputs = [ pkgs.makeWrapper ];
            postBuild = ''
              wrapProgram "$out/bin/power-word-quill" \
                --set POWER_WORD_QUILL_BASE16 ${lib.escapeShellArg palette}
            '';
            meta.mainProgram = "power-word-quill";
          };
          packages = if homeManager then [ "home" "packages" ] else [ "environment" "systemPackages" ];
        in {
          options.programs.power-word-quill = {
            enable = lib.mkEnableOption "Power Word Quill";
            whisperModels = lib.mkOption {
              type = lib.types.listOf (lib.types.enum optionalModels);
              default = [ ];
              example = [ "medium" "turbo" ];
              description = "Additional Whisper models to install alongside Small for offline use.";
            };
            useStylix = lib.mkOption {
              type = lib.types.bool;
              default = config.stylix.enable or false;
              defaultText = lib.literalExpression "config.stylix.enable or false";
              description = "Make the active Stylix Base16 palette available in Settings → Theme.";
            };
          };
          config = lib.mkIf cfg.enable (lib.setAttrByPath packages [
            (if cfg.useStylix then
              if config.stylix.enable or false then themed
              else throw "Enable Stylix or disable programs.power-word-quill.useStylix."
            else base)
          ]);
        };
    in {
      nixosModules.default = module false;
      homeManagerModules.default = module true;
      packages = builtins.mapAttrs (_: build: {
        default = build.package;
        all-models = build.withModels optionalModels;
      }) builds;
      apps = defaults "app";
      devShells = defaults "shell" // {
        aarch64-darwin = {
          default = macShell { };
          cross = macShell {
            extraTools = with macPkgs; [ ninja shaderc ];
            targets = [
              "x86_64-unknown-linux-gnu"
              "aarch64-unknown-linux-gnu"
              "x86_64-pc-windows-gnu"
              "aarch64-pc-windows-gnullvm"
            ];
          };
        };
      };
    };
}
