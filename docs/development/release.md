# Desktop CI and releases

**Desktop checks** runs on every pull request and again on pushes to `main`, including merges. One Ubuntu job checks version metadata, shell scripts, host routing, release rules and Rust formatting. It runs locked `cargo check` with default features and Clippy with all features across the four Rust crates, including tests and examples. The host checks exercise the browser feed reader. Verify the [WebAssembly build](browser.md) separately. Correctness and suspicious-code lints fail the job. These checks can compile dependencies, build scripts and procedural macros. They skip application linking, packaging and release uploads.

**Desktop release** runs on creation of a numeric `X.Y.Z` tag. After merging, fetch the current branch and tag the commit to publish. For example, to release the latest `main` as `0.5.3` if that version is unused, run

```sh
git fetch origin main
git tag -a 0.5.3 origin/main -m "Power Word Quill 0.5.3"
git push origin refs/tags/0.5.3
```

Lightweight and annotated tags work. The tagged commit must be reachable from `origin/main`. CI uses the tag to set the shared app and core version, root lockfile, Mac app version and Windows resources in each disposable build checkout. No extra PR or version commit is required. Local builds keep the checked-in version. Moving or deleting a tag starts no builds. To retry a failed release, rerun the original **Desktop release** workflow.

The release workflow builds the [WebAssembly editor](browser.md) once from the verified commit. All five native jobs download the same internal `web-editor` artifact and require it when compiling the desktop app. It contains no session data.

Each desktop build runs on a [GitHub-hosted runner](https://docs.github.com/en/actions/reference/runners/github-hosted-runners) matching the target OS and CPU.

| Target | Runner | Native checks |
| --- | --- | --- |
| macOS ARM64 | `macos-26` | Rust suites, recorded microphone, code signatures, FFmpeg playback |
| Linux AMD64 | `ubuntu-24.04` | PipeWire frame reader, ELF architecture and dependencies |
| Linux ARM64 | `ubuntu-24.04-arm` | PipeWire frame reader, ELF architecture and dependencies |
| Windows AMD64 | `windows-2025` | MSVC executable, version resources and Whisper DLL interface |
| Windows ARM64 | `windows-11-arm` | MSVC executable, version resources and Whisper DLL interface |

Each runner verifies its archive and starts the unpacked app with `--version` before uploading the archive and its `.sha256` file. This checks the native loader without opening a window or requesting capture permissions. A separate Ubuntu job downloads all five artifacts and verifies their checksums together.

CI caches verified Whisper downloads, native libraries, Linux SDK downloads and compiled Cargo dependencies. Each target reports cache hits. To bypass cache reads and writes, set the Actions repository variable `PWQ_CLEAN_BUILD` to `true` before rerunning the workflow and remove it afterwards. Incremental compilation is enabled only for tests. Local cross-build commands remain available.

After tests and all five checksum checks pass, the publish job verifies that the tag is unchanged and the commit is still on `main` before creating a GitHub Release with the five archives and five SHA-256 files. Existing releases are skipped. The Foundry connector and relay have separate workflows.

The [documentation workflow](docs.md) publishes the manual independently of application releases.
