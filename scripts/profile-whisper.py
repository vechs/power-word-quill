#!/usr/bin/env python3
"""Profile the hidden macOS recording fixture with a synthetic, clocked microphone."""
import argparse
import hashlib
import json
import mmap
import os
import platform
from pathlib import Path
import re
import resource
import shutil
import subprocess
import sys
import tempfile
import time
import uuid

SCRIPT = Path(__file__).resolve().parent
ROOT = SCRIPT.parent
SPEECH = [
    "We should return to the lighthouse.",
    "The tide is turning. Follow the lanterns.",
    "The captain is waiting at the gate.",
]


def speech(tmp):
    pcm = bytearray()
    for index, phrase in enumerate(SPEECH):
        source = tmp / f"{index}.aiff"
        subprocess.run(["/usr/bin/say", "-v", "Samantha", "-o", source, phrase], check=True)
        pcm.extend(subprocess.check_output([
            "ffmpeg", "-nostdin", "-loglevel", "error", "-i", source, "-ar", "16000",
            "-ac", "1", "-f", "f32le", "-"
        ]))
        pcm.extend(bytes(1280 * 75))
    return pcm


def checksum(path):
    digest = hashlib.sha256()
    with path.open("rb") as source:
        for block in iter(lambda: source.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def cpu():
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    return usage.ru_utime + usage.ru_stime


def run(args, pcm, root, backend, profile):
    campaign = root / "Transcripts" / "Synthetic"
    folder = campaign / ".callnotes"
    folder.mkdir(parents=True)
    for directory in (root, folder):
        (directory / "synthetic-fixture").touch()
    info = dict(id=str(uuid.UUID(int=100)), name="Synthetic", serverName="Example",
                channelMembers=["Alex", "Sam"], gm="Sam")
    (campaign.parent / ".call-notes-campaigns.json").write_text(json.dumps({"campaigns": [info]}))
    (root / "model.bin").symlink_to(args.model.resolve(strict=True))
    (root / "synthetic.pcm").write_bytes(pcm)
    binary = root / "power-word-quill"
    shutil.copy(args.binary, binary)
    helper = root / "power-word-quill-media"
    shutil.copyfile(ROOT / "tests/microphone/profile-input.py", helper)
    helper.chmod(0o700)
    sample = root / "sample.txt"
    env = dict(os.environ, CALL_NOTES_PREVIEW_HOME=str(root), PWQ_PROFILE_WHISPER=backend,
               DYLD_LIBRARY_PATH=str(args.native.resolve(strict=True)))
    start = cpu()
    with subprocess.Popen([binary], env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                          text=True) as app:
        sampler = None
        try:
            if profile:
                time.sleep(0.25)
                sampler = subprocess.Popen([
                    "/usr/bin/sample", str(app.pid), str(int(len(pcm) / 64000) + 20),
                    "2", "-mayDie", "-file", sample
                ])
            output = app.communicate(timeout=135)[0]
        finally:
            if app.poll() is None:
                app.kill()
            if sampler:
                sampler.wait(timeout=30)
    elapsed = cpu() - start
    match = re.search(r"PWQ_RECORDING ([\d.]+) ([\d.]+) (\d+) (\d+)", output)
    if app.returncode or not match:
        raise RuntimeError("Failed to capture synthetic recording. " + output[-1200:])
    lines = [json.loads(row)["text"] for feed in campaign.glob("*.jsonl")
             for row in feed.read_text().splitlines() if row.strip()]
    if not lines:
        raise RuntimeError("Recording produced no transcript")
    if profile:
        subprocess.run([sys.executable, SCRIPT / "macos-sample.py", sample,
                        args.output / f"{backend}.folded"], check=True)
    stats = dict(backend=backend, profile=profile, seconds=float(match[1]),
                 drain=float(match[2]), rows=int(match[3]), frames=int(match[4]),
                 transcript=hashlib.sha256(json.dumps(lines).encode()).hexdigest())
    if not profile:
        stats["cpu"] = round(elapsed, 3)
    print(json.dumps(stats), flush=True)
    return stats


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--native", type=Path, default=ROOT / ".build/whisper-adapter")
    parser.add_argument("--model", type=Path, default=ROOT / ".build/ggml-small.en-q5_1.bin")
    parser.add_argument("--output", type=Path, default=ROOT / "dist/performance/runtime")
    parser.add_argument("--backend", choices=["CPU", "Metal"], nargs="+", default=["CPU", "Metal"])
    parser.add_argument("--runs", type=int, default=3, help="Unprofiled repeats per backend")
    parser.add_argument("--skip-sample", action="store_true")
    args = parser.parse_args()
    if sys.platform != "darwin":
        parser.error("The recording benchmark requires macOS")
    if args.runs < 0 or (args.runs == 0 and args.skip_sample):
        parser.error("Select at least one sampled or unsampled run")
    with args.binary.open("rb") as handle, mmap.mmap(handle.fileno(), 0, access=mmap.ACCESS_READ) as data:
        if data.find(b"PWQ_RECORDING ") < 0:
            parser.error("Expected the special pwq_frame_bench build with live-whisper")
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as tmp:
        pcm = speech(Path(tmp))
    results = dict(audio_seconds=len(pcm) / 64000, audio_sha256=hashlib.sha256(pcm).hexdigest(),
                   macos=platform.mac_ver()[0], model_sha256=checksum(args.model),
                   adapter_sha256=checksum(args.native / "libCallWhisper.dylib"),
                   binary_sha256=checksum(args.binary), runs=[])
    for index in range(0 if args.skip_sample else -1, args.runs):
        for backend in args.backend if index % 2 == 0 or index < 0 else reversed(args.backend):
            with tempfile.TemporaryDirectory() as tmp:
                results["runs"].append(run(args, pcm, Path(tmp).resolve(), backend, index < 0))
                (args.output / "runtime.json").write_text(json.dumps(results, indent=2) + "\n")


if __name__ == "__main__":
    main()
