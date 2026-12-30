"""Run the actual PWQ server and worker against two isolated synthetic language endpoints."""
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
import secrets
import subprocess
import threading

from accounts import api
from media import database, server, uid


class Model(BaseHTTPRequestHandler):
    """Only the model is simulated. No worker authorisation may cross this boundary."""

    def log_message(self, *args):
        pass

    def do_POST(self):
        assert "Job-Lease" not in self.headers
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        assert body["model"] == "synthetic/private" and body["stream"] is False
        if self.path == "/api/generate":
            assert "Authorization" not in self.headers
            assert body["options"] == {"num_ctx": 32768, "num_predict": 4096}
            prompt = body["prompt"]
        else:
            assert self.path == "/v1/chat/completions"
            assert self.headers["Authorization"] == "Bearer provider-only"
            assert body["max_completion_tokens"] == 4096
            message, = body["messages"]
            assert message["role"] == "user"
            prompt = message["content"]

        assert "PRIVATE" not in prompt and "worker_" not in prompt
        evidence = json.loads(prompt.split("\n", 1)[1])["evidence"]
        index = len(self.server.calls) % 3
        if index < 2:
            # Check the final one-row group restarts source numbering.
            start = index * 128
            assert evidence == [[i + 1, 1700000000000 + start + i, "Keeper", None, "ic", f"The ferry arrived {start + i}"]
                                for i in range(128 if index == 0 else 1)]
            title = f"Part {index + 1}"
            sources = [len(evidence)]
        else:
            assert [row[:3] for row in evidence] == [[[1], "Session", "Part 1"], [[2], "Session", "Part 2"]]
            title = "Voyage"
            sources = [1, 2]

        result = json.dumps(dict(claims=[dict(category="Session", status="unverified",
                                              title=title, text="Ferry arrived.", sources=sources)]))
        if self.path == "/api/generate":
            # Some backends omit counts. Never substitute an estimate.
            reply = dict(response=result, done=True, done_reason="stop")
        else:
            reply = dict(choices=[dict(finish_reason="stop", message=dict(content=result))],
                         usage=dict(prompt_tokens=47, completion_tokens=13, model="PRIVATE"))
        self.server.calls.append(self.path)
        self.send_response(200)
        self.end_headers()
        self.wfile.write(json.dumps(reply).encode())


def test(env, base, model):
    user = api(base, "/login", body=dict(username="admin", password=env["PWQ_ADMIN_PASSWORD"]))["token"]
    workspace = "/workspaces/" + api(base, "/workspaces", user)[0]["id"]
    worker = api(base, workspace + "/workers", user, dict(name="Local", capabilities=["llm"]))["token"]
    campaign, session = uid(), uid()
    lines = [dict(id=uid(), time="10:00", utc_ms=1700000000000 + i, speaker="Keeper", actor=None, tag="ic",
                  text=f"The ferry arrived {i}", notes=[dict(id=uid(), text="PRIVATE", colour=1)])
             for i in range(129)]
    lines.insert(1, dict(lines[0], id=uid(), text="PRIVATE", tag="rules", notes=[]))
    data = dict(campaign_id=campaign, id=session, name="Voyage", campaign="Port", live=False,
                revision="1", operation_id=uid(), base=0, references=[], lines=lines)
    api(base, workspace + "/publish", user, data, "PUT")
    path = f"{workspace}/sessions/{campaign}/{session}/intelligence"
    origin = f"http://127.0.0.1:{model.server_port}"
    local = dict(PWQ_WORKER_TOKEN=worker, PWQ_OLLAMA_MODEL="synthetic/private",
                 PWQ_OLLAMA_URL=origin + "/api/generate")
    cloud = dict(PWQ_WORKER_TOKEN=env["PWQ_MANAGED_WORKER_TOKEN"], PWQ_LLM_PROVIDER="openai-compatible",
                 PWQ_OPENAI_MODEL="synthetic/private", PWQ_OPENAI_API_KEY="provider-only",
                 PWQ_OPENAI_URL=origin + "/v1/chat/completions")

    def once(config, **overrides):
        # An isolated environment excludes the operator's own endpoints and credentials.
        settings = dict(PATH=os.environ["PATH"], PWQ_SERVER_URL=base, PWQ_LLM_MODEL_LABEL="public-alias",
                        **config, **overrides)
        subprocess.run(["quill_worker", "--once"], env=settings, check=True, timeout=15)

    for location in ("workspace", "managed"):
        managed = location == "managed"
        config = cloud if managed else local
        run = api(base, path, user, dict(operation_id=uid(), version=1, tags=["ic"],
                                        question="", location=location))
        assert run["status"] == "queued" and run["total"] == 2
        calls = len(model.calls)
        once(local if managed else cloud)
        once(config, PWQ_LLM_CONTEXT_TOKENS="2048", PWQ_LLM_OUTPUT_TOKENS="512")
        assert len(model.calls) == calls  # Neither wrong pool nor too-small model claims this task.
        for completed in range(1, 4):
            once(config)
            current = next(r for r in api(base, path, user)["runs"] if r["id"] == run["id"])
            assert current["completed"] == completed
            assert current["input_tokens"] == (47 * completed if managed else 0)
            assert current["output_tokens"] == (13 * completed if managed else 0)
            assert current["model"] == ("public-alias" if managed else None)
            if completed < 3:
                assert current["status"] == "queued" and current["drafts"] == []
        assert current["status"] == "completed" and current["total"] == 3
        summary, first, last = current["drafts"]
        assert summary["decision"] == "pending" and summary["title"] == "Voyage"
        assert first["sources"] == [lines[-2]["id"]] and last["sources"] == [lines[-1]["id"]]
        assert summary["sources"] == first["sources"] + last["sources"]
        once(config)
        assert model.calls[calls:] == ["/v1/chat/completions" if managed else "/api/generate"] * 3
    print("Workspace and managed review, source numbering, synthesis and provider usage passed")


if __name__ == "__main__":
    with database() as env:
        env.update(PWQ_MANAGED_WORKER_TOKEN="worker_" + secrets.token_hex(24), PWQ_INFERENCE_REGION="east")
        with server(env) as base, HTTPServer(("127.0.0.1", 0), Model) as model:
            subprocess.run(["psql", "-Xq", "-v", "ON_ERROR_STOP=1", env["PWQ_DATABASE_URL"], "-c",
                            "INSERT INTO intelligence_plans SELECT id, 100000, now()+interval '1 day', "
                            "'east' FROM users WHERE username='admin'"], check=True)
            model.calls = []
            threading.Thread(target=model.serve_forever, daemon=True).start()
            try:
                test(env, base, model)
            finally:
                model.shutdown()
