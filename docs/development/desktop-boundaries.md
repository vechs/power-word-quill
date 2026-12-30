# Investigating a desktop crate split

Keep one desktop executable and one GPUI runtime. Test a small export library first. The question is whether a developer editing a view can reuse enough compiled work to shorten the next build. No modules have moved as part of this investigation.

## Where the time goes

These clean Linux AMD64 [compiler probes](release.md#compiler-probes) used Rust 1.100, three Cargo jobs and separate runners. Times below exclude six extra linker replays per build. The final unit includes optimisation, code generation and the first link.

| Trial | Binary unit started | Binary unit duration | Whole build |
| --- | ---: | ---: | ---: |
| [ThinLTO, one unit](https://github.com/vechs/power-word-quill/actions/runs/52571146373) | 307s | 273s | 581s |
| [ThinLTO, one unit, repeat](https://github.com/vechs/power-word-quill/actions/runs/52573919057) | 300s | 252s | 552s |
| [LTO off, 16 units](https://github.com/vechs/power-word-quill/actions/runs/52573919057) | 360s | 69s | 429s |

In the first two runs the last dependency to finish was respectively `quill_core` and `gpui-base`. The binary started immediately afterwards. A new crate depending on both could simply extend this sequence. Cargo's timings do not assign the 252–273 seconds to individual modules. A split needs a separate edit-and-rebuild benchmark.

## Candidate boundaries

At `8b7ed9cd`, 124 of the 162 Rust files in `crates/quill/src/ui.rs` and its module tree contained `impl Desktop`. Rust requires inherent implementations to live in the crate that defines the type. Moving the directory alone would take its shared state and much of the host with it.

1. **Export writers.** Try a private `quill_export` library for plain text, CSV and PDF. Replace the writers' dependency on `store::Line` with borrowed, authorised row fields and a formatted timestamp. Take a `&mut dyn Write` so the library compiles the writer once. Keep selection, reviewed visibility, audio, file checks, temporary files and final rename in `store::exports`. Verify CSV formula escaping, PDF font embedding, Unicode and reviewed output. Include any new versioned package in the workspace, lockfile and `scripts/release-version.py`.
2. **Shared controls.** Move self-contained drawing into `quill_ui` only where it can take values and callbacks. For example, pass resolved colours to the die painter in `ui/magic/die.rs`. Keep Foundry events, animation state and GPUI focus in the host. Use `quill_design` for portable style choices.
3. **Defer whole services.** Media reads store settings and feed types, while storage uses media for model paths and encoding. Server recovery calls `ui::recover_documents` and the UI consumes server types. Break those cycles with explicit inputs and an authorised document writer before attempting either split.

## Keep native builds independent

`crates/quill/build.rs` watches Git metadata and `dist/pwq-web.zip`. On macOS every rerun invokes Swift for five sources, including the capture picker and keychain bridge. Preserve the ZIP timestamp on identical builds. A minimal Cargo 1.100 test also marked an absent watched file dirty on every build. Check both editor-present and editor-absent cases with `cargo build --locked -p power-word-quill -vv` twice. Keep the release requirement for a verified editor.

Keep the picker in the window process. Preserve the static `QuillCapture` link, Swift runtime search paths, separate `MacMedia.swift` helper and signing order. The `macos-26` runner and macOS 15 deployment target serve different purposes. Neither needs to change for a Rust library experiment.

## How to decide

Compare identical profiles in independent worktrees with separate target directories. Record a clean build, unchanged build, view-only edit and export-only edit with `--timings`. Alternate worktrees for at least three repetitions on the same host. Compare medians and ranges, executable size and [synthetic recording performance](runtime-profiling.md). Keep the trial only if view edits improve beyond run-to-run variation and the archive, export and platform checks pass.
