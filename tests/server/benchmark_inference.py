"""Opt-in end-to-end benchmark on synthetic evidence in a disposable PWQ installation."""
import argparse
import contextlib
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import threading
import time
import urllib.request

from accounts import api
from media import database, server, uid, wav_header


class Stub(BaseHTTPRequestHandler):
    """A deterministic response for transport and orchestration measurements."""

    def log_message(self, *args):
        pass

    def do_POST(self):
        data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        first = json.loads(data["prompt"].split("\n", 1)[1])["evidence"][0]
        title = "Recap" if isinstance(first[0], list) else first[-1]
        claim = dict(category="Session", status="unverified", title=title,
                     text="The ferry arrived.", sources=[1])
        self.send_response(200)
        self.end_headers()
        self.wfile.write(json.dumps(dict(response=json.dumps(dict(claims=[claim])))).encode())


@contextlib.contextmanager
def language(provider):
    if provider == "mock":
        with HTTPServer(("127.0.0.1", 0), Stub) as model:
            threading.Thread(target=model.serve_forever, daemon=True).start()
            try:
                yield dict(PWQ_OLLAMA_URL=f"http://127.0.0.1:{model.server_port}/api/generate",
                           PWQ_OLLAMA_MODEL="fixture")
            finally:
                model.shutdown()
        return

    prefix = "PWQ_OLLAMA_" if provider == "ollama" else "PWQ_OPENAI_"
    keys = [prefix + "MODEL", prefix + "URL", "PWQ_LLM_CONTEXT_TOKENS", "PWQ_LLM_OUTPUT_TOKENS"]
    if not all(os.environ.get(key) for key in keys[:2]):
        raise SystemExit(f"Set {prefix}MODEL and {prefix}URL to run real inference.")
    if provider == "openai-compatible":
        keys.append("PWQ_OPENAI_API_KEY")
    selected = {k: os.environ[k] for k in keys if k in os.environ}
    yield dict(PWQ_LLM_PROVIDER=provider, PWQ_LLM_MODEL_LABEL="benchmark", **selected)


def once(worker, scratch, timeout):
    """Measure cold-start worker time, including claim and completion."""
    start = time.monotonic()
    peak = 0
    with subprocess.Popen(["quill_worker", "--once"], env=worker) as process:
        try:
            while process.poll() is None:
                if time.monotonic() - start > timeout:
                    raise TimeoutError("Worker step timed out")
                size = 0
                for path in scratch.rglob("*"):
                    with contextlib.suppress(FileNotFoundError):
                        if path.is_file():
                            size += path.stat().st_size
                peak = max(peak, size)
                time.sleep(0.005)
        finally:
            if process.poll() is None:
                process.terminate()
        if process.returncode:
            raise RuntimeError("Worker failed. Check model configuration.")
    return time.monotonic() - start, peak


def dialogue():
    samples = [
        "The ferry left at sunrise for the island.",
        "The logbook lists two passengers and a courier.",
        "I think the courier carries the missing key.",
        "The harbour bell rang before the tide turned.",
        "I saw a sealed envelope under the captain's desk.",
        "Let's follow that trail to the lighthouse.",
    ]
    rows = []
    for i in range(2564):
        seconds = i * 14400 // 2564
        rows.append(dict(id=uid(), time=time.strftime("%H:%M:%S", time.gmtime(seconds)),
                         speaker=f"Speaker {(i // 11) % 4}", actor=None, tag="ic", notes=[],
                         text=f"{samples[i % len(samples)]} Log {1 + i // 6}."))
    return rows


def review(base, path, admin, worker, scratch, provider, rows):
    start = time.monotonic()
    current = api(base, path, admin, dict(operation_id=uid(), version=1, tags=["ic"],
                                          location="workspace", question=""))
    extraction = current["total"]
    elapsed = []
    peak = 0
    while current["status"] == "queued":
        step, size = once(worker, scratch, 1900)
        peak = max(peak, size)
        elapsed.append(step)
        current = api(base, path, admin)["runs"][0]
        if current["completed"] != len(elapsed):
            raise RuntimeError("No progress. Check prompt capacity and provider response schema.")
    seconds = time.monotonic() - start
    if current["status"] != "completed":
        raise RuntimeError("Review did not complete")
    return dict(provider=provider, entries=len(rows), dialogue_bytes=current["bytes"],
                extraction_steps=extraction, synthesis_steps=len(elapsed)-extraction,
                claims=len(current["drafts"]), wall_seconds=round(seconds, 3),
                worker_median_ms=round(statistics.median(elapsed)*1000, 2),
                worker_p95_ms=round(sorted(elapsed)[math.ceil(.95*len(elapsed))-1]*1000, 2),
                entries_per_second=round(len(rows)/seconds, 2), scratch_peak_bytes=peak,
                reported_input_tokens=current["input_tokens"] if current["model"] else None,
                reported_output_tokens=current["output_tokens"] if current["model"] else None)


def upload(base, path, admin, seconds):
    # Canonical 16 kHz mono 16-bit PCM. Generate one second once, then
    # repeat it in bounded chunks without buffering a four-hour file.
    import struct
    pulse = b"".join(struct.pack("<h", round(1000*math.sin(i*math.pi/20))) for i in range(1600))
    block = pulse + bytes(32000-len(pulse))
    size = seconds*len(block)+44
    offset = 0
    upload_id = uid()
    for start in range(0, seconds, 250):
        chunk = (wav_header(size) if not offset else b"") + block*min(seconds-start, 250)
        end = offset + len(chunk)
        req = urllib.request.Request(base + "/api/v1" + path, chunk, method="PUT", headers={
            "Authorization":"Bearer "+admin, "Content-Type":"audio/wav", "Upload-Id":upload_id,
            "Content-Range":f"bytes {offset}-{end-1}/{size}"})
        with urllib.request.urlopen(req, timeout=90) as reply:
            progress = json.load(reply)
            if progress["offset"] != end or progress["complete"] != (end == size):
                raise RuntimeError("Incomplete synthetic audio upload")
        offset = end
    return size


def speech(base, session, admin, worker, scratch, args):
    start = time.monotonic()
    size = upload(base, session + "/audio/microphone", admin, args.audio_seconds)
    upload_seconds = time.monotonic() - start
    jobs = session + "/jobs"
    api(base, jobs, admin, dict(kind="whisper", track="microphone"))
    config = dict(worker, PWQ_WHISPER_MODEL=str(args.whisper_model or "synthetic"))
    if args.whisper_model:
        config["PWQ_WORKER_GPU"] = "1" if args.gpu else "0"
        if "PWQ_WHISPER_CLI" in os.environ:
            config["PWQ_WHISPER_CLI"] = os.environ["PWQ_WHISPER_CLI"]
    else:
        decoder = scratch.parent / "mock-decoder"
        decoder.write_text("""#!/usr/bin/env python3
import sys
from pathlib import Path
Path(sys.argv[sys.argv.index("-of")+1] + ".txt").write_text("Synthetic tones.")
""")
        decoder.chmod(0o700)
        config["PWQ_WHISPER_CLI"] = str(decoder)
    seconds, peak = once(config, scratch, 6*3600+600)
    if api(base, jobs + "?summary=true", admin)[0]["status"] != "completed":
        raise RuntimeError("Speech job did not complete")
    return dict(decoder="whisper-cli" if args.whisper_model else "mock",
                audio_seconds=args.audio_seconds, pcm_file_bytes=size,
                upload_seconds=round(upload_seconds, 3), worker_seconds=round(seconds, 3),
                scratch_peak_bytes=peak, audio_seconds_per_worker_second=round(args.audio_seconds/seconds, 2))


def benchmark(base, password, args, llm):
    admin = api(base, "/login", body=dict(username="admin", password=password))["token"]
    workspace = "/workspaces/" + api(base, "/workspaces", admin)[0]["id"]
    campaign, sid = uid(), uid()
    rows = dialogue()
    api(base, workspace + "/publish", admin,
        dict(campaign_id=campaign, id=sid, name="Voyage", campaign="Harbour", live=False,
             revision="1", operation_id=uid(), base=0, references=[], lines=rows), "PUT")
    session = f"{workspace}/sessions/{campaign}/{sid}"
    token = api(base, workspace+"/workers", admin, dict(name="Benchmark", capabilities=["llm","whisper"]))["token"]
    with tempfile.TemporaryDirectory() as root:
        scratch = Path(root) / "worker"
        scratch.mkdir()
        worker = dict(PATH=os.environ["PATH"], TMPDIR=str(scratch),
                      PWQ_SERVER_URL=base, PWQ_WORKER_TOKEN=token)
        result = dict(review=review(base, session+"/intelligence", admin, dict(worker, **llm),
                                  scratch, args.provider, rows))
        if args.audio_seconds:
            result["speech"] = speech(base, session, admin, worker, scratch, args)
        return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--provider", choices=["mock","ollama","openai-compatible"], default="mock",
                        help="Non-mock providers send generated text to the configured URL and may incur charges")
    parser.add_argument("--audio-seconds", type=int, default=0, help="Generate up to 14400 seconds of synthetic PCM")
    parser.add_argument("--whisper-model", type=Path, help="Explicitly run whisper-cli with this local model")
    parser.add_argument("--gpu", action="store_true", help="Allow acceleration in a compatible whisper-cli")
    args = parser.parse_args()
    if not 0 <= args.audio_seconds <= 14400:
        parser.error("Use 0 to 14400 audio seconds")
    if args.whisper_model and (not args.audio_seconds or not args.whisper_model.is_file()):
        parser.error("Provide a local model file and positive --audio-seconds")
    if args.gpu and not args.whisper_model:
        parser.error("--gpu requires --whisper-model")
    with language(args.provider) as llm, database() as env, server(env) as base:
        result = benchmark(base, env["PWQ_ADMIN_PASSWORD"], args, llm)
    print(json.dumps(result, indent=2))
