#!/usr/bin/env python3
"""Measure PWQ hybrid compilation in disposable Cargo targets. See compiler-profiling.md."""
import argparse
from collections import Counter
from hashlib import sha256
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
import time

ROOT = Path(__file__).resolve().parents[1]
TARGET = "wasm32-unknown-unknown"
PROFILE = "studio-small"
VARIANTS = {
    "baseline": {},
    "thin": {"CARGO_PROFILE_STUDIO_SMALL_LTO": "thin"},
    "parallel": {"CARGO_PROFILE_STUDIO_SMALL_CODEGEN_UNITS": "16"},
}
BUILD = ["cargo", "build", "--timings", "--offline", "--locked", "--no-default-features",
         "--features", "hybrid", "--profile", PROFILE, "-p", "quill_studio", "--lib", "--target", TARGET]
BINDGEN = ["wasm-bindgen", "--target", "web", "--no-typescript", "--remove-name-section",
           "--remove-producers-section"]
OPT = ["wasm-opt", "-Oz", "--enable-bulk-memory", "--enable-sign-ext", "--enable-mutable-globals",
       "--enable-nontrapping-float-to-int", "--enable-reference-types", "--enable-multivalue"]
BROTLI = """
const z = require("node:zlib");
console.log(z.brotliCompressSync(require("node:fs").readFileSync(process.argv[1]),
  {params: {[z.constants.BROTLI_PARAM_QUALITY]: 6}}).length);
"""


def cargo_stacks(report):
    """Aggregate parallel unit durations in milliseconds, preserving unpartitioned time."""
    _, marker, data = report.partition("const UNIT_DATA = ")
    if not marker:
        raise ValueError("Unsupported Cargo timings report, expected UNIT_DATA")
    units, _ = json.JSONDecoder().raw_decode(data.lstrip())
    stacks = Counter()
    for unit in units:
        name = unit["name"]
        group = "PWQ" if name.startswith("quill_") or name == "power-word-quill" else "Dependencies"
        stem = f"Cargo;{group};{name}{unit['target']}".replace("\n", " ")
        duration = round(unit["duration"] * 1000)
        cursor = 0
        for label, section in unit.get("sections") or ():
            start, end = [round(section[field] * 1000) for field in ("start", "end")]
            if start < cursor or end < start or end > duration:
                raise ValueError(f"Overlapping or out-of-bounds Cargo sections in {name}")
            stacks[stem] += start - cursor
            stacks[f"{stem};{label}"] += end - start
            cursor = end
        stacks[stem] += duration - cursor
    if not sum(stacks.values()):
        raise ValueError("No compilation measured. Use an empty target directory.")
    return "".join(f"{key} {ms}\n" for key, ms in sorted(stacks.items()) if ms)


def timed(cmd, env):
    start = time.monotonic()
    subprocess.run(cmd, check=True, env=env, cwd=ROOT)
    return round(time.monotonic() - start, 3)


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def measure(temp, output, label, env):
    cargo = timed(BUILD, env)
    report = temp / "cargo-timings/cargo-timing.html"
    shutil.copyfile(report, output / f"{label}.html")
    (output / f"{label}.folded").write_text(cargo_stacks(report.read_text()))
    raw = temp / TARGET / PROFILE / "quill_studio.wasm"
    bindgen = timed([*BINDGEN, "--out-dir", temp, raw], env)
    wasm = temp / "quill_studio_bg.wasm"
    opt = timed([*OPT, wasm, "-o", wasm], env)
    compressed = int(subprocess.check_output(["node", "-e", BROTLI, wasm]))
    start = time.monotonic()
    hashes = {p.name: digest(p) for p in [raw, Path(shutil.which("wasm-bindgen")),
                                         Path(shutil.which("wasm-opt")), wasm, temp / "quill_studio.js"]}
    return dict(label=label, cargo_s=cargo, bindgen_s=bindgen, opt_s=opt, raw_bytes=raw.stat().st_size,
                optimized_bytes=wasm.stat().st_size, brotli_bytes=compressed, sha256=hashes,
                hash_ms=round((time.monotonic() - start) * 1000, 2))


def demangle(stacks):
    # Demangled Rust array types can contain semicolons, the folded stack delimiter.
    rows = []
    symbols = {}
    for row in stacks.splitlines():
        chain, weight = row.rsplit(" ", 1)
        frames = chain.split(";")
        rows.append((frames, weight))
        symbols.update(dict.fromkeys(frames))
    result = subprocess.check_output(["c++filt"], input="\n".join(symbols) + "\n", text=True)
    if len(result.splitlines()) != len(symbols):
        raise ValueError("Unexpected number of symbols from c++filt")
    labels = dict(zip(symbols, result.replace(";", ",").splitlines()))
    return "".join(";".join(labels[f] for f in frames) + f" {weight}\n" for frames, weight in rows)


def sample_rustc(temp, output, env):
    # Keep sampling overhead separate from all measured builds.
    sample = temp / "rustc.sample"
    wrapper = temp / "rustc-wrapper"
    wrapper.write_text("""#!/usr/bin/env python3
import os, subprocess, sys
args = sys.argv[1:]
if '--crate-name' not in args or args[args.index('--crate-name') + 1] != 'quill_portal':
    os.execvp(args[0], args)
# Preserve Cargo's jobserver descriptors in rustc.
compiler = subprocess.Popen(args, close_fds=False)
sampler = subprocess.Popen(['/usr/bin/sample', str(compiler.pid), '20', '5', '-file', os.environ['PWQ_SAMPLE']])
status = compiler.wait()
sys.exit(sampler.wait() or status)
""")
    wrapper.chmod(0o700)
    clean("quill_portal", env)
    timed(BUILD, {**env, "RUSTC_WRAPPER": str(wrapper), "PWQ_SAMPLE": str(sample)})
    raw = temp / "sample.folded"
    subprocess.run([sys.executable, ROOT / "scripts/macos-sample.py", sample, raw], check=True)
    (output / "rustc-quill_portal.folded").write_text(demangle(raw.read_text()))


def clean(package, env):
    subprocess.run(["cargo", "clean", "--offline", "--target", TARGET, "--profile", PROFILE,
                    "-p", package], cwd=ROOT, env=env, check=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cargo-report", type=Path, help="Convert an existing Cargo timing report to folded stacks on stdout")
    parser.add_argument("--output", type=Path, default=ROOT / "dist/performance/compiler")
    parser.add_argument("--rounds", type=int, default=1)
    variants_group = parser.add_mutually_exclusive_group()
    variants_group.add_argument("--baseline-only", action="store_true", help="Only measure the shipping profile")
    variants_group.add_argument("--nightly-frontend", action="store_true",
                                help="Compare the active nightly's default and -Zthreads=4 on the WASM target")
    parser.add_argument("--sample", action="store_true", help="Also sample rustc on macOS")
    args = parser.parse_args()
    if args.cargo_report:
        sys.stdout.write(cargo_stacks(args.cargo_report.read_text(encoding="utf-8")))
        return
    if args.rounds < 1:
        parser.error("Use at least one round")
    if args.sample and sys.platform != "darwin":
        parser.error("--sample requires macOS")
    for key in os.environ:
        if key.startswith("CARGO_PROFILE_STUDIO_SMALL_") or key in {"RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER"}:
            parser.error(f"Unset {key} to measure the shipping profile without wrappers")
    variants = {"baseline": {}} if args.baseline_only else VARIANTS
    if args.nightly_frontend:
        if "nightly" not in subprocess.check_output(["rustc", "-V"], text=True):
            parser.error("Select nightly before using --nightly-frontend")
        flag = "CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS"
        flags = os.environ.get(flag, "")
        if "RUSTFLAGS" in os.environ or "CARGO_ENCODED_RUSTFLAGS" in os.environ:
            parser.error("Unset global Rust flags so Cargo honours the target-specific frontend setting")
        variants = {"nightly": {}, "threads4": {flag: (flags + " -Zthreads=4").strip()}}
    args.output.mkdir(parents=True, exist_ok=True)
    tools = {tool: subprocess.check_output([tool, "--version"], text=True).strip()
             for tool in ("cargo", "rustc", "wasm-bindgen", "wasm-opt", "node")}
    tools["revision"] = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True, cwd=ROOT).strip()
    (args.output / "toolchain.json").write_text(json.dumps(tools, indent=2) + "\n")
    with (args.output / "measurements.jsonl").open("w") as log:
        for i in range(args.rounds):
            for variant in reversed(variants) if i % 2 else variants:
                with TemporaryDirectory(prefix="pwq-compiler-") as directory:
                    temp = Path(directory).resolve()
                    env = {**os.environ, **variants[variant], "CARGO_TARGET_DIR": str(temp),
                           "CARGO_BUILD_BUILD_DIR": str(temp)}
                    for kind in ("cold", "warm"):
                        if kind == "warm":
                            clean("quill_studio", env)
                        row = measure(temp, args.output, f"{variant}-{i+1}-{kind}", env)
                        print(json.dumps(row), file=log, flush=True)
                        print(row["label"], row["cargo_s"], row["bindgen_s"], row["opt_s"], row["brotli_bytes"])
                    if args.sample and variant == next(iter(variants)) and i == 0:
                        sample_rustc(temp, args.output, env)


if __name__ == "__main__":
    main()
