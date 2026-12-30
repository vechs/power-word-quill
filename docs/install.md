# Install Power Word Quill

[Download a release](https://github.com/vechs/power-word-quill/releases/latest) and the matching checksum. Choose ARM64 for Apple Silicon. For Linux or Windows, AMD64 covers Intel and AMD x86-64 processors.

| Desktop target | Window rendering | Capture and speaker detection |
| --- | --- | --- |
| macOS 15+, Apple Silicon | Metal | ScreenCaptureKit, AVFoundation and Vision |
| Linux amd64 and arm64, Wayland | Vulkan preferred, EGL fallback | Desktop portal, PipeWire and Tesseract |
| Windows 11 amd64 and arm64, experimental | Direct3D 11 | Discord window capture, WASAPI process loopback and Tesseract |

Use the ZIP or tarball for your operating system and CPU. The five packages share the GPUI interface. Windows support remains experimental. Each archive includes the English Whisper model and a matching `.sha256` file is provided separately. On macOS or Linux, keep the two downloads together and run `shasum -a 256 -c <archive>.sha256`. In Windows PowerShell use `Get-FileHash <archive>.zip -Algorithm SHA256` and compare the result with the checksum file. Extract the entire archive.

- **macOS arm64** includes FFmpeg and FFprobe. Automated builds can be ad hoc signed or [Developer ID signed and notarised](development/signing.md#sign-github-releases). Check the extracted app with `spctl --assess --type execute --verbose "Power Word Quill.app"`. See [Mac signing](development/signing.md) for local development builds and permissions.
- **Linux amd64 and arm64** require a Wayland desktop and the [Linux runtime dependencies](platforms/linux.md).
- **Windows amd64 and arm64** require the [Windows runtime tools](#windows-preview).

## Android ARM64 reader

Use the [signed APK and installation guide](development/android.md#install-a-release) to follow a paired desktop or browse PWQ Server. The experimental reader supports offline transcripts. Capture and transcription stay on the desktop.

## Windows preview

Extract the ZIP with `CallWhisper.dll` and `models/` beside the executable. Install FFmpeg with FFprobe, Tesseract with English data and Poppler’s `pdftotext` on PATH. MSVC builds also need the matching Visual C++ runtime. Allow desktop microphone access. Discord audio stays scoped to its process tree even if capture fails.

## Before your first call

**Trying a new build safely.** GPUI reads campaigns from the normal transcript root. Close other copies before writing to the same campaign. The Mac desktop keeps its settings separate from the retired SwiftUI app. To test with an empty library and skip legacy migration, set `CALL_NOTES_PREVIEW_HOME` to a new directory before launching the executable. Import a ZIP there to try an existing campaign without changing the original.

[Try a solo recording](guide/record.md) before joining the table. For an alternative installation, see [NixOS and Stylix](platforms/nixos.md) or [build from source](development/build.md).
