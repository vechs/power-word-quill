# Power Word Quill

**Record a tabletop session, search what everyone said and replay the exact moment you need.** Power Word Quill transcribes Discord calls and in-person games on your computer. Each campaign has its own recordings, cast, references and notes.

[Download the latest release](https://github.com/vechs/power-word-quill/releases/latest) · [Documentation](https://vechs.github.io/power-word-quill/) · [Screenshot tour](docs/gallery.md) · [Build from source](#build)

[![A transcript of The Lantern Coast with separate microphone and Discord volume controls, linked references and annotated highlights](docs/images/transcript.png)](docs/images/transcript.png)

## Record your first session

1. [Install the desktop app](docs/install.md) for Apple Silicon macOS 15+, Linux Wayland or Windows 11. Linux and Windows support both AMD64 and ARM64. Windows support is experimental.
2. Create a [campaign](docs/guide/campaigns.md). Add Discord display names and optionally assign a GM and a default character to each player.
3. Tell everyone before recording. Choose **Capture**, share Discord and select **Start transcript**. For a solo test, open the arrow beside Capture and choose **Transcribe microphone only**.

[Transcribe live, after recording, or both](docs/guide/record.md#choose-when-to-transcribe). Use the [waveform](docs/guide/playback.md#edit-on-the-waveform) to replay a word, split dialogue or review a passage.

The bundled Small Whisper model transcribes English locally. [Choose Medium, Turbo, Large or your own model](docs/guide/settings.md#whisper-models) for transcription or a separate review pass. Recording, search and the local review queue work without an AI provider. The [optional assistant](docs/assistant/overview.md) can send selected campaign context to a provider you choose.

## Find the details that matter

- **Who had the key?** [Combine and save filters](docs/guide/search.md) such as `(tag:ic OR tag:narration) AND "key"` across weeks of dialogue. Play a line, slow it down and adjust the microphone and Discord tracks independently.
- **Was the guard telling the truth?** [Tag dialogue](docs/guide/editing.md#classify-dialogue) and check the [campaign knowledge base](docs/guide/knowledge.md) for the source of a claim. Track theories, conflicting accounts and confirmed facts even without a vault.
- **What did we agree on?** Select a passage and press **H**. Add a note, choose a colour and [sort highlights](docs/images/highlights-sort.png) by session, speaker or colour. [Colour vision settings](docs/guide/settings.md#language-and-accessibility) add symbols to tags and matching numbers to highlights.
- **Which rule applies?** Import a PDF, DOCX or Markdown file. [Reference links](docs/images/references.png) open the relevant section beside the conversation.
- **Who was in the scene?** Keep players separate from [the characters they play](docs/images/actors.png). Use [GM Actor](docs/guide/campaigns.md#switch-the-gms-character) to follow the GM as they switch roles. Mark chapters, correct speakers and merge fragments without losing the audio position.

### Check a questionable line

The [Review Queue](docs/guide/review.md) brings flagged passages and their audio together. Replay a line, run Rewhisper with nearby context or edit it yourself. Suggested changes wait for your approval.

[![Review Queue with two flagged passages, playback speed and separate audio levels](docs/images/review.png)](docs/images/review.png)

### Play around one table

The experimental [in-person editor](docs/guide/table.md) lets you draw the table, place players and use a heatmap to find a microphone position. The supported setup targets a **reSpeaker XVF3800 with XIAO ESP32-S3** using six-channel 16 kHz USB firmware. Check the channel routing before your game.

[![Six seats around a rectangular table with a microphone placement heatmap](docs/images/in-person.png)](docs/images/in-person.png)

## Take your campaign with you

- [Obsidian](docs/assistant/obsidian.md) keeps generated recaps separate from player notes in a campaign vault.
- [Foundry VTT 14](docs/foundry/index.md) adds player-visible rolls, chat and encounter markers to the timeline through the optional [connector and relay](https://github.com/vechs/power-word-quill-connector).
- [Export and import](docs/guide/library.md) a session ZIP with recordings, or export Markdown. Other tools can follow the [live JSONL feed](docs/reference/feed.md).

## Build

Run these Bash commands at the repository root. Use a path without spaces on macOS and Linux. The first build downloads the pinned dependencies and English Whisper model. Optimized archives and SHA-256 checksums go to `dist/`.

| Host | `./scripts/build.sh` | `./scripts/build.sh all` |
| --- | --- | --- |
| Apple Silicon Mac | macOS arm64 | All five targets |
| Linux or WSL 2 | Linux for the current CPU | Linux and Windows, both CPUs |
| Windows 11 with Git Bash or MSYS2 MinGW64 | Windows for the shell’s CPU | Windows, both CPUs |

For one specific package use `./scripts/build.sh <target>` with `macos-arm64`, `linux-amd64`, `linux-arm64`, `windows-amd64` or `windows-arm64`. For example, `./scripts/build.sh windows-amd64` builds the x64 Windows ZIP from any host above.

Use Rust 1.100.0 with Cargo and Python 3. Rustup reads [rust-toolchain.toml](rust-toolchain.toml) automatically in this checkout and installs the pinned compiler, rustfmt and Clippy. The Nix shells use the same toolchain file.

**macOS** requires Xcode or Command Line Tools with Swift and the macOS 15.2+ SDK for capture, media and signing. With Homebrew, run `brew install cmake pkg-config ninja shaderc`. The root [flake.nix](flake.nix) also provides a native Mac shell and a `cross` shell with the Linux and Windows targets.

```sh
nix develop . --command ./scripts/build.sh macos-arm64
nix develop .#cross --command ./scripts/build.sh all
```

**Linux or WSL 2** uses a glibc distribution and downloads Zig and LLVM-MinGW as needed. In WSL, clone under your Linux home directory. On Debian 13, install these build tools. [NixOS](docs/platforms/nixos.md) also supports `nix build .`.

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

See [macOS signing options](docs/development/signing.md), [Linux runtime packages](docs/platforms/linux.md) and the [developer guide](docs/development/build.md).

## License

[MIT](LICENSE.md). The speech pipeline draws on [Handy](https://github.com/cjpais/Handy) and uses [Earshot](https://github.com/pykeio/earshot) for voice detection. Open **Settings → About** for bundled licences or read the [acknowledgements](https://vechs.github.io/power-word-quill/reference/acknowledgements/).
