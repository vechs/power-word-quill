"""Opt-in campaign extensions. Disposable PostgreSQL and a literal loopback sink only."""
from concurrent.futures import ThreadPoolExecutor
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
from pathlib import Path
import subprocess
import tempfile
import threading
import time

from accounts import api
from media import database, server, uid


class Sink(BaseHTTPRequestHandler):
    def do_POST(self):
        assert self.path == "/pwq-extension-test"
        assert "Authorization" not in self.headers
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.server.posts.append(body)
        if body["event"] == "session_cancelled":
            self.send_response(307)
            self.send_header("Location", "/never-follow")
        else:
            self.send_response(204)
        self.end_headers()

    def log_message(self, *args):
        pass


def exercise(env, endpoint, posts):
    password = env["PWQ_ADMIN_PASSWORD"]
    with server(env) as host:
        owner = api(host, "/login", body=dict(username="admin", password=password))["token"]
        wid = api(host, "/workspaces", owner)[0]["id"]
        ws = "/workspaces/" + wid
        cid = api(host, ws + "/campaigns", owner, dict(name="Private synthetic harbour"))["id"]
        other = api(host, ws + "/campaigns", owner, dict(name="Other"))["id"]
        path = ws + "/campaigns/" + cid + "/extensions"

        def member(role):
            invitation = api(host, ws + "/invitations", owner, dict(role=role, campaign_id=cid))
            return api(host, "/register", body=dict(invitation, username="sample-" + role, password=password))

        guide = member("gm")
        gm = guide["token"]
        viewer = member("viewer")["token"]
        device = api(host, "/devices", gm, dict(label="Device"))["token"]
        assert api(host, path, gm)["destinations"] == []

    with tempfile.TemporaryDirectory() as root:
        config = Path(root) / "targets.json"
        target = dict(workspace=wid, campaign=cid, kind="loopback", label="Fixture", url=endpoint)
        config.write_text(json.dumps([target]))
        configured = dict(env, PWQ_EXTENSIONS_FILE=str(config))
        with server(configured) as a, server(configured) as b:
            for denied in [owner, viewer, device]:
                api(a, path, denied, status=403)
            api(a, ws + "/campaigns/" + other + "/extensions", gm, status=404)
            response = api(a, path, gm)
            assert endpoint not in json.dumps(response)
            destination = response["destinations"][0]
            body = dict(id=uid(), destination=destination["id"], event="session_reminder", confirm=True)
            for denied in [owner, viewer, device]:
                api(a, path, denied, body, status=403)
            api(a, path, gm, dict(body, confirm=False), status=400)
            api(a, path, gm, dict(body, url=endpoint), status=422)
            api(a, path, gm, dict(body, event="custom"), status=400)
            api(a, path, gm, dict(body, at=0), status=400)
            api(a, path, gm, dict(body, destination=uid()), status=404)
            assert not posts
            later = dict(body, at=int(time.time())+3600)
            api(a, path, gm, later)
            api(b, path + "/" + later["id"], gm, method="DELETE", status=204)
            assert not posts
            # Same approval across two replicas can be claimed only once.
            approve = dict(body, id=uid())
            with ThreadPoolExecutor(2) as pool:
                results = [pool.submit(api, host, path, gm, approve, "POST", None) for host in [a, b]]
                assert sorted(job.result() for job in results) == [200, 409]
            until(lambda: state(b, path, gm, approve["id"]) == "delivered")
            assert posts == [destination["events"]["session_reminder"]]
            redirect = dict(body, id=uid(), event="session_cancelled")
            api(a, path, gm, redirect)
            until(lambda: len(posts) == 2 and state(b, path, gm, redirect["id"]) == "unconfirmed")
            assert posts[1] == destination["events"]["session_cancelled"]
            assert all(set(item) == {"event", "message", "version"} for item in posts)
            # A one-shot reminder survives a service restart.
            reminder = dict(body, id=uid(), at=int(time.time())+4)
            api(b, path, gm, reminder)

        with server(configured) as host:
            until(lambda: state(host, path, gm, reminder["id"]) == "delivered")
            assert len(posts) == 3
            revoked = dict(body, id=uid(), at=int(time.time())+3600)
            api(host, path, gm, revoked)
            # A demotion and immediate reappointment cannot restore consent.
            for role in ["viewer", "gm"]:
                sql(env, f"UPDATE memberships SET role='{role}' WHERE user_id='{guide['user_id']}'")
            assert state(host, path, gm, revoked["id"]) == "cancelled"
            changed = dict(body, id=uid(), at=int(time.time())+3600)
            api(host, path, gm, changed)
        config.write_text(json.dumps([dict(target, label="Changed")]))
        sql(env, f"UPDATE extension_deliveries SET due=now() WHERE id='{changed['id']}'")
        with server(configured) as host:
            until(lambda: state(host, path, gm, changed["id"]) == "cancelled")
            api(host, path, gm, dict(body, id=uid()), status=404)
        assert len(posts) == 3


def state(host, path, token, key):
    return next(r["status"] for r in api(host, path, token)["deliveries"] if r["id"] == key)


def sql(env, statement):
    subprocess.run(["psql", "-XAtq", "-v", "ON_ERROR_STOP=1", env["PWQ_DATABASE_URL"], "-c", statement],
                   check=True, capture_output=True)


def until(condition):
    deadline = time.monotonic() + 15
    while not condition():
        assert time.monotonic() < deadline, "No delivery status change"
        time.sleep(0.1)


if __name__ == "__main__":
    with database() as env, HTTPServer(("127.0.0.1", 0), Sink) as sink:
        sink.posts = []
        threading.Thread(target=sink.serve_forever, daemon=True).start()
        try:
            exercise(env, f"http://127.0.0.1:{sink.server_port}/pwq-extension-test", sink.posts)
        finally:
            sink.shutdown()
        print("Campaign extension checks passed")
