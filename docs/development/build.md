# Build from source

Run these Bash commands at the repository root. Use a path without spaces on macOS and Linux. The first build downloads the pinned dependencies and English Whisper model. Optimized archives and SHA-256 checksums go to `dist/`.

| Host | `./scripts/build.sh` | `./scripts/build.sh all` |
| --- | --- | --- |
| Apple Silicon Mac | macOS arm64 | All five targets |
| Linux or WSL 2 | Linux for the current CPU | Linux and Windows, both CPUs |
| Windows 11 with Git Bash or MSYS2 MinGW64 | Windows for the shell’s CPU | Windows, both CPUs |

For one specific package use `./scripts/build.sh <target>` with `macos-arm64`, `linux-amd64`, `linux-arm64`, `windows-amd64` or `windows-arm64`. For example, `./scripts/build.sh windows-amd64` builds the x64 Windows ZIP from any host above.

Use Rust 1.100.0 with Cargo and Python 3. Rustup reads [rust-toolchain.toml](https://github.com/vechs/power-word-quill/blob/main/rust-toolchain.toml) automatically in this checkout and installs the pinned compiler, rustfmt and Clippy. The Nix shells use the same toolchain file.

## Faster local desktop builds

Use `./scripts/build.sh --fast-dev` for the current host, or put a desktop target after the flag, for example `./scripts/build.sh --fast-dev macos-arm64`. The macOS app goes to `dist/fast-dev/macos-arm64/Power Word Quill.app`. Desktop archives and their checksums also go under `dist/fast-dev/`. The same signing and hardware requirements apply. On Windows, Developer PowerShell also accepts `./scripts/build-windows.ps1 -Arch amd64 -DesktopProfile fast-dev`.

To build only the Rust executable, use `cargo build --locked -p power-word-quill --profile fast-dev`. Use the packaging script for the full microphone, Whisper and browser editor setup. Keep the Cargo target directory between edits to reuse incremental work.

The local profile retains optimisation level 3, disables link-time optimisation and uses 16 codegen units. Binaries and build directories can be larger. Normal builds, CI packages, notarisation and performance comparisons use the regular release profile. Web and Android builds keep their own profiles. See [desktop crate boundaries](desktop-boundaries.md) for the build investigation.

## Host prerequisites

**macOS** requires Xcode or Command Line Tools with Swift and the macOS 15.2+ SDK for capture, media and signing. With Homebrew, run `brew install cmake pkg-config ninja shaderc`. The root [flake.nix](https://github.com/vechs/power-word-quill/blob/main/flake.nix) also provides a native Mac shell and a `cross` shell with the Linux and Windows targets.

```sh
nix develop . --command ./scripts/build.sh macos-arm64
nix develop .#cross --command ./scripts/build.sh all
```

**Linux or WSL 2** uses a glibc distribution and downloads Zig and LLVM-MinGW as needed. In WSL, clone under your Linux home directory. On Debian 13, install these build tools. [NixOS](../platforms/nixos.md) also supports `nix build .`.

```sh
sudo apt-get update
sudo apt-get install build-essential binutils pkg-config cmake ninja-build glslc curl ca-certificates git python3 xz-utils zip unzip perl
./scripts/build.sh
```

**Windows** uses PowerShell, CMake, `python` on PATH, Visual Studio C++ Build Tools for the target CPUs and the Windows SDK with `rc.exe` and `fxc.exe`. For ARM64, install the Visual Studio C++ Clang tools and MSBuild support for LLVM (ClangCL) to build the portable Whisper DLL. Git Bash and MSYS2 load MSVC automatically. For both targets run the following, or use Developer PowerShell directly with `./scripts/build-windows.ps1 -Arch amd64` or `-Arch arm64`.

```sh
rustup target add x86_64-pc-windows-msvc aarch64-pc-windows-msvc
./scripts/build.sh all
```

Use `BUILD_JOBS=1 ./scripts/build.sh` on small VMs. After building all five targets on a Mac, run `bash tests/build/check.sh` to verify the archives.

## Bundle extra Whisper models for offline use

Every package includes **Small**. Set `PWQ_WHISPER_MODELS` to a comma-separated selection of `medium`, `turbo` and `large`, or to `all`. This example packages Small and Turbo on the current host.

```sh
PWQ_WHISPER_MODELS=turbo ./scripts/build.sh
```

In Developer PowerShell set `$env:PWQ_WHISPER_MODELS = "medium,turbo"` before running the Windows build script. Use the same selection when running `tests/build/check.sh`. The build verifies each download against the [shared model catalogue](https://github.com/vechs/power-word-quill/blob/main/crates/quill_core/src/models.json) and reuses verified files from `.build/`. All four weights together occupy about 2.38 GB per package before compression. On macOS the build adds the selected weights before signing. Rebuilding without the variable returns the bundle to Small only.

On Linux, `nix build .#all-models` includes all four. NixOS and Home Manager users can select individual extras declaratively with `programs.power-word-quill.whisperModels = [ "medium" "turbo" ];`. These pure Nix builds ignore the shell variable.

## Browser build

Build the [WebAssembly editor](browser.md) with `nix develop . --command ./scripts/build.sh web` on Linux or Apple Silicon macOS. The shell supplies the target and matching CLI. The desktop build script prepares the editor automatically when both tools are installed. With raw Cargo or native PowerShell, build the web target first so the desktop binary embeds `dist/pwq-web.zip`. Native-only builds without this bundle still support standalone HTML. Set `PWQ_REQUIRE_WEB=1` to fail a desktop build if the bundle is absent.

## Server builds

[Build and test the standalone Rust server and worker](../server/api.md) or [build the container images](../server/deploy.md). A desktop build needs neither service.

## Workspace layout

| Path | Responsibility |
| --- | --- |
| `crates/quill_sync` | Read-only library protocol, desktop host, client and encrypted offline cache |
| `crates/quill_mobile` | [Android ARM64 reader](android.md) with its own workspace and lockfile |
| [crates/quill_web](https://github.com/vechs/power-word-quill/tree/main/crates/quill_web) | GPUI WebAssembly session editor and local browser file controls |
| [crates/quill](https://github.com/vechs/power-word-quill/tree/main/crates/quill) | Shared GPUI app, media pipeline, platform bindings, assets and translations |
| [crates/quill_core](https://github.com/vechs/power-word-quill/tree/main/crates/quill_core) | Portable transcription, campaign storage, review and integrations |
| [crates/wayland](https://github.com/vechs/power-word-quill/tree/main/crates/wayland) | Linux screen sharing through the desktop portal and its command-line probe |
| [platform/macos](https://github.com/vechs/power-word-quill/tree/main/platform/macos) | Swift capture and media helpers and app metadata |
| [platform/linux/pipewire](https://github.com/vechs/power-word-quill/tree/main/platform/linux/pipewire) | PipeWire frame reader used with the Wayland portal |
| [platform/windows](https://github.com/vechs/power-word-quill/tree/main/platform/windows) | Windows executable icon and version resources for MSVC and LLVM-MinGW |
| [adapters/whisper](https://github.com/vechs/power-word-quill/tree/main/adapters/whisper) | Shared C++ bridge to whisper.cpp and its CMake project |
| [tests](https://github.com/vechs/power-word-quill/tree/main/tests) | Build, microphone and Foundry integration checks |

The desktop package is `power-word-quill`. Its portable library is `quill_core`, which also provides the `quill-migrate` utility for legacy archives and [batch ZIP migration](../guide/library.md#migrate-several-campaign-zips). Use `cargo run --locked -p quill_core --bin quill-migrate -- --help` for both forms. The `quill-wayland` probe and the `quill-pipewire-frames` helper run separately from the desktop. Existing settings, campaign catalogues, keyring entries, ZIP archives and relay connections keep their original identifiers for compatibility.

The root crates share a [Cargo workspace](https://github.com/vechs/power-word-quill/blob/main/Cargo.toml) and one [lockfile](https://github.com/vechs/power-word-quill/blob/main/Cargo.lock). The desktop, browser editor, sync library and core inherit the workspace version. The Wayland probe keeps its own version. Windows capture and playback live in [windows_media.rs](https://github.com/vechs/power-word-quill/blob/main/crates/quill/src/windows_media.rs). The pinned [GPUI source](https://github.com/vechs/power-word-quill/blob/main/vendor/README.md) remains a separate workspace with its own upstream lockfile.

[Signing on macOS](signing.md) · [Run tests](testing.md) · [Release process](release.md) · [Maintain this site](docs.md)

### Dependency compatibility

The PDF exporter uses Skrifa to draw searchable text and checks font embedding permissions before subsetting system fonts. The desktop and Android lockfiles also contain private compatibility packages. Their versions contain `+pwq` and their source lives in this repository.

- `crates/compat/accesskit_unix` exposes the [NexAccess](https://docs.rs/nexaccess-unix/) AT-SPI adapter to GPUI on Linux and FreeBSD. Remove this desktop patch once GPUI's Unix adapter uses zbus 6 directly.
- `crates/compat/paste` forwards the macros requested by rav1e to pastey. Remove this patch from both workspaces once the AV1 encoder uses pastey directly.
- `crates/compat/fontdb` forwards cosmic-text 0.19's font database calls to fontdb 0.24. Remove it once GPUI supports a release that uses the updated database.
- `crates/quill_mobile/compat/ttf-parser` implements the two font queries used by Android GPUI 0.3 with Skrifa. Check SVG glyph coverage and colour emoji when updating the mobile renderer.

The desktop, Wayland probe and Linux screen reader adapter share one version of zbus 6. After upgrades, run `cargo tree --locked --target x86_64-unknown-linux-gnu -i zbus --depth 1` and repeat for `aarch64-unknown-linux-gnu`. Check that ashpd and NexAccess use the same version. On Wayland, use Orca to verify focus changes and transcript updates. Run the [four dependency audits](../server/security.md) and check both the WebAssembly and Android targets as well as the native build.

### Check translated labels

Use the same English key in the desktop and phone code. Edit the seven JSON files in `crates/quill/locales` together. Run `python3 tests/build/test_translations.py` to check literal `tr("…")` calls, duplicate keys and missing translations. Dynamic labels still need specific tests. The desktop Rust catalogue tests also check placeholder names.

For the Rust portal, put fixed display strings in the shared catalogues. The server generator recognises literal keys in `caption`, `command`, `labelled`, `refresh_button` and `tool_icon`. Register static choices returned by helper functions in the generator. Keep submitted values and imported titles separate from their translated surroundings.

For the classic server UI, wrap fixed text in `tr('…')` in its browser client, or mark an initial label with `data-message` in the HTML. Run `python3 scripts/server-locales.py` and include the generated `crates/quill_server/web/messages.json`. This small subset comes from the same seven JSON files. Invite codes, protocol values and user content stay unchanged.
