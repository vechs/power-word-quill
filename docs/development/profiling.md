# Performance profiling

## Local profiles

Start with the [synthetic desktop recording](runtime-profiling.md) in an isolated campaign. Render a folded stack file with `python3 scripts/render-flamegraph.py INPUT.folded OUTPUT.svg`. Hover over a frame to see its full symbol and share of all active thread samples. Use `--unit milliseconds` only for aggregated Cargo unit times. Parallel threads and concurrent compilations contribute independently, so these widths cannot be read as elapsed wall time.

For the hybrid portal, [compare Cargo, wasm-bindgen and Binaryen](compiler-profiling.md). For paired Linux linker measurements and nightly compiler trials, see [Compiler probes](release.md#compiler-probes).

## GitHub Actions flame charts

Use Python 3.9 or later and a recent authenticated GitHub CLI with `gh api --slurp` and read access to Actions. From the repository root, pass the IDs of successful workflow runs from **one push**. Keep release tags and branch checks separate, even when they target the same commit.

The release baseline is [0.6.7](https://github.com/vechs/power-word-quill/actions/runs/52418661254). The second command captures the five workflows from [main at ed26f919](https://github.com/vechs/power-word-quill/commit/ed26f91959e9ed62d90ecad6b9feba6a623d1dd0).

```sh
python3 scripts/profile-actions.py --output dist/profiles/release-0.6.7 52418661254
python3 scripts/profile-actions.py --output dist/profiles/main-ed26f919 \
  52492454769 52492454698 52492455091 52492454754 52492454831
```

For a new measurement, use `gh run list --commit FULL_SHA --event push` to find the run IDs and choose a fresh output directory. Use `--repo OWNER/REPO` for a fork. The default is attempt 1. Pass `--attempt N` for a later attempt. Use a full rerun for comparisons because a partial retry omits successful jobs. Collect results before GitHub expires the run metadata.

Open `index.html` locally. Expand a job to inspect step offsets and durations, including steps shorter than the one-second timestamp resolution. Gold jobs show the estimated chain that finished last. The estimate follows known PWQ job names and dependencies. Keep `chain()` and `python3 tests/build/test_profile_actions.py` current when changing the workflows. Waiting for the editor artifact within a desktop job remains part of that job.

The machine-readable `actions.json` separates three measurements.

- **Wall time** runs from the earliest workflow creation to the final job completion. Retries start at the recorded attempt start time. Gaps include time spent waiting for runners.
- **Occupied time** counts seconds with at least one job running.
- **Total job time** adds concurrent jobs separately. It measures runner usage before any billing adjustments.

Compare equivalent workflows, hardware and [cache conditions](release.md#build-caches-and-timing). Inspect the next-longest parallel job before projecting a speedup. A shorter test job can leave elapsed time unchanged when packaging finishes later.

## OpenTelemetry traces

`traces.otlp.json` contains a local [OTLP JSON](https://opentelemetry.io/docs/specs/otlp/) trace per workflow attempt reconstructed from [GitHub Actions job and step timestamps](https://docs.github.com/en/rest/actions/workflow-jobs). Each workflow span contains job spans and each job contains step spans. These timings cannot attribute CPU work inside a step.

The IDs follow the [GitHub receiver](https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/githubreceiver) convention for workflow, job and uniquely named step spans. Repeated step names include their step number in a separate ID scheme. The exporter reads workflow metadata only and sends nothing to a collector. Keep outputs private if job or step names contain sensitive information.
