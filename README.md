# Power Word Quill

**Record a tabletop session, search what everyone said and replay the exact moment you need.** Power Word Quill transcribes Discord calls and in-person games on your computer. Each campaign has its own recordings, cast, references and notes.

[Download the latest release](https://github.com/vechs/power-word-quill/releases/latest) · [Documentation](https://vechs.github.io/power-word-quill/) · [Screenshot tour](docs/gallery.md) · [Build from source](#build)

[![The Silent Beacon transcript with public rolls and four colour-coded highlights in Session tools](docs/images/transcript.png)](docs/images/transcript.png)

## Campaign Intelligence

> [!WARNING]
> **Obsidian Export is still in early preview.** We recommend starting with a new, separate Obsidian vault. Back it up regularly or use Git to track changes and restore earlier versions of your notes.

**Who has the tide key?** Ask the [Assistant](docs/assistant/overview.md) for the line where Finch spots the Lantern Guild’s seal. The Coastal Almanac says the guild maintains the lights. Did someone from the guild put out the beacon? That’s still an open question.

[![Assistant prompt beside the transcript, before sending a question](docs/images/assistant.png)](docs/images/assistant.png)

- **Keep competing accounts together.** Start a [private note or sourced claim](docs/guide/workspaces.md) from any line. Compare player theories, character statements and confirmed facts in Knowledge, then jump back to the evidence.
- **Follow a clue across sessions.** Ask for the speaker and timestamp, then replay the line. Choose which sessions and active references the Assistant can consult.
- **Review suggested edits.** Ask a tool-capable model to [mark clues in blue](docs/guide/knowledge.md#ask-about-a-subject), add sticky notes or suggest a missing character together with an in-character tag. Accept or reject each suggestion.
- **Turn a session into journal entries.** In [Curate](docs/guide/knowledge.md#prepare-a-review), choose **Knowledge** for a private journal or **Obsidian Export** for a linked vault. [Check each draft against its sources](docs/guide/knowledge.md#decide-what-to-keep), edit it and approve it. **Confirm** saves only approved drafts. New Knowledge entries stay unverified until you classify them.

Choose a [local model](docs/assistant/local.md) or a cloud provider in **Settings → Assistant**. Cloud requests share selected text with your provider. Recordings stay on your computer. You can record, search and review transcripts without an Assistant or vault.

## Record your first session

1. [Install the desktop app](docs/install.md) for Apple Silicon macOS 15+, Linux Wayland or Windows 11. Linux and Windows support both AMD64 and ARM64. Windows support is experimental.
2. Create a [campaign](docs/guide/campaigns.md). Add Discord display names and optionally assign a GM and a default character to each player.
3. Tell everyone before recording. Choose **Capture**, share Discord and select **Start transcript**. For a solo test, open the arrow beside Capture and choose **Transcribe microphone only**.

[Transcribe live, after recording, or both](docs/guide/record.md#choose-when-to-transcribe). Use the [waveform](docs/guide/playback.md#edit-on-the-waveform) to replay a word, split dialogue or review a passage.

The bundled Small Whisper model transcribes English locally. [Choose Medium, Turbo, Large or your own model](docs/guide/settings.md#whisper-models) for transcription or a separate review pass.

## Find the details that matter

- **When did we hear about the key?** [Combine and save filters](docs/guide/search.md) such as `(tag:ic OR tag:narration) AND "key"` across weeks of dialogue. Play a line, slow it down and adjust the microphone and Discord tracks independently.
- **What did we agree on?** Select a passage and press **H**. Add a note, choose a colour and [sort highlights](docs/images/highlights-sort.png) by session, speaker or colour.
- **Which rule applies?** Import a PDF, DOCX or Markdown file. [Reference links](docs/images/references.png) open the relevant section beside the conversation.
- **Who was in the scene?** Keep players separate from [the characters they play](docs/images/actors.png). Use [GM Actor](docs/guide/campaigns.md#switch-the-gms-character) to follow the GM as they switch roles. Mark chapters, correct speakers and merge fragments without losing the audio position.

### Cascade edits or change one line

If the GM switches from narration to Captain Lark halfway through a speech, choose **Captain Lark** on the first line of dialogue. The **Actor** change cascades through the rest of that turn. **Classification** tabs work the same way. If the whole turn belongs to another **Speaker**, use the chevron beside the speaker’s name.

For a one-line aside, **double-click the text or click the pencil**. Change the speaker, actor, classification or wording together. [Direct edits stay on that line](docs/guide/editing.md#cascade-edits-or-change-one-entry).

### Check a questionable line

The [Review Queue](docs/guide/review.md) brings flagged passages and their audio together. Sort by confidence, replay a line or click an underlined word to see alternatives from Whisper. Run Rewhisper with nearby context or edit the passage yourself. Suggested changes wait for your approval.

### Play around one table

The experimental [in-person editor](docs/guide/table.md) lets you draw the table, place players and use a heatmap to find a microphone position. The supported setup targets a **reSpeaker XVF3800 with XIAO ESP32-S3** using six-channel 16 kHz USB firmware. Check the channel routing before your game.

## Themes and accessibility

Switch between light and dark, [pick a theme](docs/images/themes.png) or create your own palette. Adjust transcript text size, increase contrast, reduce motion and [customize shortcuts](docs/guide/shortcuts.md). [Colour vision settings](docs/guide/settings.md#language-and-accessibility) add symbols to dialogue tags and matching numbers to highlights.

## Take your campaign with you

[![The Hollow Beacon in the Knowledge journal with a cover illustration and discussion](docs/images/workspace-knowledge.png)](docs/images/workspace-knowledge.png)

- [Self-host PWQ Server](docs/server/index.md) in early preview. Invite players, share handouts, keep private notes and trace a claim back to the transcript, even while the recording computer is offline.
- [Compare Android and the phone browser](docs/guide/phone.md) for private entries, shared transcripts and playback.
- [Pair an Android phone](docs/guide/local-sync.md) to follow a live transcript and read saved sessions offline with the experimental ARM64 reader.
- [Obsidian](docs/assistant/obsidian.md) keeps generated recaps separate from player notes in a campaign vault.
- [Foundry VTT 14](docs/foundry/index.md) lets you browse permitted journals, actors, items and scenes, publish GM-approved handouts and follow live rolls through the optional [connector and relay](https://github.com/vechs/power-word-quill-connector).
- [Build a monster or encounter](docs/foundry/wizard.md) as the campaign owner and save it in the Campaign Library.
- [Browse local plugins](docs/guide/plugin-library.md) without connecting to a server.
- [Export and import](docs/guide/library.md) a session ZIP with recordings. [Share a session in the browser](docs/guide/library.md#share-one-session-in-a-browser) on this computer or a trusted local network. [Export a transcript](docs/guide/library.md#export-to-file) as Markdown, plain text, CSV, PDF or searchable offline HTML with optional audio. You can also save subtitles, individual audio clips or entire chapters. Other tools can follow the [live JSONL feed](docs/reference/feed.md).

## Build

For the experimental [GPUI browser editor](docs/development/browser.md), run `nix develop . --command ./scripts/build.sh web` on Linux or Apple Silicon macOS, or follow the guide for rustup. Open a local session feed, attach audio and save edits to a copy. Recording and transcription require the desktop app.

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

Install the [Android ARM64 reader](docs/development/android.md#install-a-release) from a signed release APK or build a local prototype with `./scripts/build.sh android-arm64`. [Self-host PWQ Server](docs/server/deploy.md) with prebuilt Linux AMD64 and ARM64 images. The inference worker is optional.

See [macOS signing options](docs/development/signing.md), [Linux runtime packages](docs/platforms/linux.md) and the [developer guide](docs/development/build.md).

## License

[MIT](LICENSE.md). The speech pipeline draws on [Handy](https://github.com/cjpais/Handy) and uses [Earshot](https://github.com/pykeio/earshot) for voice detection. Open **Settings → About** for bundled licences or read the [acknowledgements](https://vechs.github.io/power-word-quill/reference/acknowledgements/).
