"""Exercise resume and cancellation with an isolated worker and a loopback fault injector."""
from argparse import ArgumentParser
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import json
import os
import subprocess
import tempfile
import threading
import struct
import uuid


def exercise(mode):
    job, lease, upload = (str(uuid.uuid4()) for _ in range(3))
    calls, done = [], threading.Event()
    clipped = mode in ("clip", "clip-replaced", "probe-revoked")
    # No giant fixture. Serve just the requested bytes of a four-hour WAV.
    size = 44 + 4 * 3600 * 32000
    received = []

    class Fixture(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def answer(self, status, data=b"", headers=None):
            self.send_response(status)
            for name, value in (headers or {}).items():
                self.send_header(name, value)
            self.end_headers()
            self.wfile.write(data)

        def do_GET(self):
            assert self.path == f"/api/v1/worker/{job}/audio"
            assert self.headers["Job-Lease"] == lease
            calls.append("audio")
            headers = {"ETag": f'"{upload}"', "Content-Type": "audio/wav"}
            if mode == "checkpoints":
                block = 4 * 1024 * 1024
                total = 3 * block + 7
                start = sum(received)
                if start:
                    assert self.headers["If-Match"] == headers["ETag"]
                    assert self.headers["Range"] == f"bytes={start}-"
                    headers["Content-Range"] = f"bytes {start}-{total - 1}/{total}"
                headers["Content-Length"] = str(total - start)
                payload = bytes([len(received)]) * min(total - start, block)
                received.append(len(payload))
                return self.answer(206 if start else 200, payload, headers)
            if mode == "probe-revoked":
                assert self.headers["Range"] == "bytes=0-43"
                return self.answer(401)
            if mode == "resume-revoked" and calls.count("audio") > 1:
                assert self.headers["Range"] == "bytes=3-"
                return self.answer(403)
            if clipped:
                if calls.count("audio") == 1:
                    assert self.headers["Range"] == "bytes=0-43"
                    payload = struct.pack("<4sI8sIHHIIHH4sI", b"RIFF", size-8, b"WAVEfmt ", 16,
                                          1, 1, 16000, 32000, 2, 16, b"data", size-44)
                    start, end = 0, 43
                else:
                    assert self.headers["If-Match"] == headers["ETag"]
                    start, end = size - 30000 * 32 + sum(received[1:]), size - 1
                    assert self.headers["Range"] == f"bytes={start}-{end}"
                    if mode == "clip-replaced":
                        headers["ETag"] = f'"{uuid.uuid4()}"'
                    # Interrupt the first clip response, then serve its tail.
                    payload = bytes(128 if len(received) == 1 else end - start + 1)
                headers["Content-Length"] = str(end-start+1)
                headers["Content-Range"] = f"bytes {start}-{end}/{size}"
                received.append(len(payload))
                self.answer(206, payload, headers)
            elif mode == "stalled":
                self.answer(200, b"ABC", dict(headers, **{"Content-Length": "7"}))
                done.wait(45)
            elif calls.count("audio") == 1:
                # Drop the connection without sending the final bytes.
                self.answer(200, b"ABC", dict(headers, **{"Content-Length": "7"}))
            else:
                assert self.headers["If-Match"] == headers["ETag"]
                assert self.headers["Range"] == "bytes=3-"
                if mode == "replaced":
                    headers["ETag"] = f'"{uuid.uuid4()}"'
                headers["Content-Length"] = "4"
                headers["Content-Range"] = "bytes 2-5/7" if mode == "offset" else "bytes 3-6/7"
                self.answer(206, b"DEFG", headers)

        def do_POST(self):
            action = self.path.split("/")[-1]
            body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
            calls.append(action)
            if action == "claim":
                assert calls == ["claim"]
                self.answer(200, json.dumps(dict(
                    id=job, lease=lease, speech_version=1, kind="whisper",
                    start_ms=14370000 if clipped else None, end_ms=14400000 if clipped else None)).encode())
                return
            assert self.headers["Job-Lease"] == lease
            if action == "heartbeat":
                if mode in ["cancelled", "stalled"]:
                    return self.answer(401)
                if calls.count(action) == 1:
                    return self.answer(503)
                return self.answer(204)
            assert action == "complete"
            expected = "Ferry" if mode in ("resume", "clip", "checkpoints") else None
            assert json.loads(body) == {"result": expected}
            self.answer(503 if mode == "resume" and calls.count(action) == 1 else 204)

    with tempfile.TemporaryDirectory() as root, ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as api:
        threading.Thread(target=api.serve_forever, daemon=True).start()
        decoder = Path(root) / "decode"
        decoder.write_text("""#!/usr/bin/env python3
import sys
from pathlib import Path
assert "-l" in sys.argv
recording = Path(sys.argv[sys.argv.index("-f")+1])
if recording.stat().st_size == 12 * 1024 * 1024 + 7:
    with recording.open("rb") as stream:
        for i in range(3):
            assert stream.read(4194304) == bytes([i]) * 4194304
        assert stream.read() == bytes([3]) * 7
elif recording.stat().st_size > 7:
    import wave
    with wave.open(str(recording)) as wav:
        assert wav.getnframes() == 30 * 16000 and len(wav.readframes(480000)) == 960000
else:
    assert recording.read_bytes() == b"ABCDEFG"
Path(sys.argv[sys.argv.index("-of")+1]+".txt").write_text("Ferry")
""")
        converter = Path(root) / "convert"
        converter.write_text("""#!/usr/bin/env python3
import sys, shutil
shutil.copyfile(sys.argv[sys.argv.index("-i")+1],sys.argv[-1])
""")
        for tool in (converter, decoder):
            tool.chmod(0o700)
        tmp = Path(root) / "tmp"
        tmp.mkdir()
        try:
            env = dict(PATH=os.environ["PATH"], TMPDIR=str(tmp),
                       PWQ_SERVER_URL="http://127.0.0.1:" + str(api.server_port),
                       PWQ_WORKER_TOKEN="worker_synthetic", PWQ_WHISPER_MODEL="synthetic",
                       PWQ_FFMPEG="should-not-run" if clipped else str(converter), PWQ_WHISPER_CLI=str(decoder))
            run = subprocess.run(["quill_worker", "--once"], env=env, capture_output=True,
                                 timeout=40 if mode == "stalled" else 12)
            assert (run.returncode == 0) == (mode in ("resume", "clip", "checkpoints")), (mode, calls)
            assert not list(tmp.iterdir())
            if mode == "resume":
                assert calls == ["claim", "audio", "audio", "heartbeat", "heartbeat", "heartbeat",
                                 "complete", "complete"], calls
            elif mode == "checkpoints":
                assert received == [4194304, 4194304, 4194304, 7], received
                assert calls.count("claim") == calls.count("complete") == 1
            elif mode == "clip":
                assert received == [44, 128, 959872], received
                print(f"Last 30 seconds of four-hour PCM WAV: {sum(received)} of {size} bytes")
            elif mode == "probe-revoked":
                assert calls == ["claim", "audio"], calls
            elif mode == "resume-revoked":
                assert calls == ["claim", "audio", "audio"], calls
            elif mode in ["cancelled", "stalled"]:
                assert calls.count("heartbeat") == 1 and calls[-1] == "heartbeat", calls
            else:
                assert calls == ["claim", "audio", "audio", "complete"], calls
        finally:
            done.set()
            api.shutdown()


def chat_provider(drain=False):
    started = threading.Event()
    finish = threading.Event()
    """Separate the worker lease and model key, including metadata on completion."""
    job, lease = str(uuid.uuid4()), str(uuid.uuid4())
    calls = []

    class Fixture(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_POST(self):
            body = self.rfile.read(int(self.headers.get("Content-Length", 0)))
            if self.path == "/v1/chat/completions":
                assert self.headers["Authorization"] == "Bearer model-key"
                assert self.headers.get("Job-Lease") is None
                assert json.loads(body) == dict(model="local/demo", stream=False,
                    messages=[dict(role="user", content="Which ferry?")], max_completion_tokens=256)
                data = dict(choices=[dict(message=dict(content="The blue ferry."), finish_reason="stop")],
                            usage=dict(prompt_tokens=10, completion_tokens=4, model="hidden"),
                            server_id="ignored")
                calls.append("model")
                if drain:
                    started.set()
                    assert finish.wait(10)
            else:
                assert self.headers["Authorization"] == "Bearer worker_synthetic"
                if self.path == "/api/v1/worker/claim":
                    assert self.headers["PWQ-Intelligence"] == "1"
                    assert self.headers["PWQ-Prompt-Bytes"] == "7680"
                    data = dict(id=job, lease=lease, kind="llm", prompt="Which ferry?")
                    calls.append("claim")
                else:
                    assert self.path == f"/api/v1/worker/{job}/complete"
                    assert self.headers["Job-Lease"] == lease
                    assert json.loads(body) == dict(result="The blue ferry.",
                        usage=dict(input_tokens=10, output_tokens=4, model="demo"))
                    data = None
                    calls.append("complete")
            self.send_response(200)
            self.end_headers()
            self.wfile.write(json.dumps(data).encode())

    with ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as api:
        threading.Thread(target=api.serve_forever, daemon=True).start()
        origin = f"http://127.0.0.1:{api.server_port}"
        try:
            env = dict(PATH=os.environ["PATH"], PWQ_SERVER_URL=origin, PWQ_WORKER_TOKEN="worker_synthetic",
                       PWQ_LLM_PROVIDER="openai-compatible", PWQ_OPENAI_MODEL="local/demo",
                       PWQ_OPENAI_API_KEY="model-key", PWQ_OPENAI_URL=origin + "/v1/chat/completions",
                       PWQ_LLM_CONTEXT_TOKENS="8192", PWQ_LLM_OUTPUT_TOKENS="256", PWQ_LLM_MODEL_LABEL="demo")
            if drain:
                with subprocess.Popen(["quill_worker"], env=env, stderr=subprocess.PIPE) as worker:
                    try:
                        assert started.wait(6)
                        worker.terminate()
                        # Hold the provider reply until the worker has handled TERM.
                        import select
                        assert select.select([worker.stderr], [], [], 5)[0]
                        assert worker.stderr.readline().strip() == b"Worker draining."
                        finish.set()
                        assert worker.wait(timeout=8) == 0
                    finally:
                        finish.set()
                        if worker.poll() is None:
                            worker.kill()
            else:
                subprocess.run(["quill_worker", "--once"], env=env, check=True, timeout=12)
            assert calls == ["claim", "model", "complete"]
        finally:
            api.shutdown()


if __name__ == "__main__":
    parser = ArgumentParser()
    parser.add_argument("--slow", action="store_true", help="Also test a stalled request across lease checks")
    options = parser.parse_args()
    chat_provider()
    if os.name == "posix":
        chat_provider(drain=True)
    if options.slow:
        exercise("stalled")
    for scenario in ["resume", "replaced", "offset", "cancelled", "clip", "clip-replaced", "probe-revoked", "resume-revoked", "checkpoints"]:
        exercise(scenario)
    print("Worker resume, retry, cancellation and source identity checks passed")
