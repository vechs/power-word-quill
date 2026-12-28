"""Exercise resume and cancellation with an isolated worker and a loopback fault injector."""
from argparse import ArgumentParser
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import json
import os
import subprocess
import tempfile
import threading
import uuid


def exercise(mode):
    job, lease, upload = (str(uuid.uuid4()) for _ in range(3))
    calls, done = [], threading.Event()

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
            if mode == "stalled":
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
                    id=job, lease=lease, speech_version=1, kind="whisper")).encode())
                return
            assert self.headers["Job-Lease"] == lease
            if action == "heartbeat":
                if mode in ["cancelled", "stalled"]:
                    return self.answer(401)
                if calls.count(action) == 1:
                    return self.answer(503)
                return self.answer(204)
            assert action == "complete"
            expected = "Ferry" if mode == "resume" else None
            assert json.loads(body) == {"result": expected}
            self.answer(503 if mode == "resume" and calls.count(action) == 1 else 204)

    with tempfile.TemporaryDirectory() as root, ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as api:
        threading.Thread(target=api.serve_forever, daemon=True).start()
        decoder = Path(root) / "decode"
        decoder.write_text("""#!/usr/bin/env python3
import sys
from pathlib import Path
assert "-l" in sys.argv
assert Path(sys.argv[sys.argv.index("-f")+1]).read_bytes() == b"ABCDEFG"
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
                       PWQ_FFMPEG=str(converter), PWQ_WHISPER_CLI=str(decoder))
            run = subprocess.run(["quill_worker", "--once"], env=env, capture_output=True,
                                 timeout=40 if mode == "stalled" else 12)
            assert (run.returncode == 0) == (mode == "resume"), (mode, calls)
            assert not list(tmp.iterdir())
            if mode == "resume":
                assert calls == ["claim", "audio", "audio", "heartbeat", "heartbeat", "heartbeat",
                                 "complete", "complete"], calls
            elif mode in ["cancelled", "stalled"]:
                assert calls.count("heartbeat") == 1 and calls[-1] == "heartbeat", calls
            else:
                assert calls == ["claim", "audio", "audio", "complete"], calls
        finally:
            done.set()
            api.shutdown()


def chat_provider():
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
            subprocess.run(["quill_worker", "--once"], env=env, check=True, timeout=12)
            assert calls == ["claim", "model", "complete"]
        finally:
            api.shutdown()


if __name__ == "__main__":
    parser = ArgumentParser()
    parser.add_argument("--slow", action="store_true", help="Also test a stalled request across lease checks")
    options = parser.parse_args()
    chat_provider()
    if options.slow:
        exercise("stalled")
    for scenario in ["resume", "replaced", "offset", "cancelled"]:
        exercise(scenario)
    print("Worker resume, retry, cancellation and source identity checks passed")
