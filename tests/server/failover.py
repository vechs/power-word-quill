"""Run a writer switchover and rolling drain without an external database or network."""
from contextlib import contextmanager
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import secrets
import subprocess
import tempfile
import threading
import time
from urllib import request

from accounts import api
from media import wav_header, uid
from replicas import probe


def wait(condition, message):
    deadline = time.monotonic() + 45
    while not condition():
        assert time.monotonic() < deadline, message
        time.sleep(0.1)


@contextmanager
def cluster(root, env, *, source=None):
    # Both PostgreSQL servers listen only on private Unix sockets. Neither
    # server can accept remote clients or collide with an installed cluster.
    root.mkdir(mode=0o700)
    data = root / "data"
    args = dict(env=env, check=True, timeout=45, stdout=subprocess.DEVNULL)
    if source is None:
        subprocess.run(["initdb", "-D", data, "-A", "trust", "-U", "test"], **args)
    else:
        subprocess.run(["pg_basebackup", "-D", data, "-U", "test", "-h", source, "-X", "stream",
                        "-c", "fast", "-R"], **args)
    control = ["pg_ctl", "-D", data]
    options = f"-c listen_addresses='' -c wal_level=replica -k '{root}'"
    subprocess.run([*control, "-l", root/"log", "-o", options, "start"], **args)
    try:
        yield control
    finally:
        if (data/"postmaster.pid").exists():
            subprocess.run([*control, "stop", "-m", "fast"], **args)


@contextmanager
def replica(env):
    with subprocess.Popen(["quill_server"], env=env, stdout=subprocess.PIPE, text=True) as process:
        try:
            addr = process.stdout.readline().strip().split()[-1]
            assert addr.startswith("127.0.0.1:")
            yield process, addr
        finally:
            process.terminate()
            process.wait(timeout=15)


@contextmanager
def balanced(hosts):
    # Single synthetic origin, round robin with active readiness probes and
    # no cookies or transparent retries. A lost response is retried explicitly.
    class Route(BaseHTTPRequestHandler):
        picks = []

        def log_message(self, *args):
            pass

        def forward(self):
            for offset in range(len(hosts)):
                index = (len(self.picks) + offset) % len(hosts)
                upstream = hosts[index]
                try:
                    if probe("http://" + upstream + "/ready") == 204:
                        break
                except OSError:
                    pass
            else:
                self.send_error(503)
                return
            self.picks.append(index)
            size = int(self.headers.get("content-length", "0"))
            assert size < 65536
            payload = self.rfile.read(size)
            headers = {key: value for key, value in self.headers.items()
                       if key.lower() not in ("host", "connection", "content-length")}
            backend = HTTPConnection(upstream, timeout=10)
            try:
                backend.request(self.command, self.path, payload, headers)
                response = backend.getresponse()
                body = response.read()
                self.send_response(response.status)
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)
            finally:
                backend.close()

        do_GET = do_POST = do_PUT = forward

    with ThreadingHTTPServer(("127.0.0.1", 0), Route) as proxy:
        threading.Thread(target=proxy.serve_forever, daemon=True).start()
        try:
            yield "http://127.0.0.1:" + str(proxy.server_port), Route.picks
        finally:
            proxy.shutdown()


def failover(root):
    endpoint = root / "writer"
    primary, standby = root / "a", root / "b"
    endpoint.symlink_to(primary)
    password = secrets.token_hex(18)
    env = {k: v for k, v in os.environ.items() if not k.startswith(("PWQ_", "PG", "AWS_"))}
    env.update(PWQ_DATABASE_URL=f"postgresql://test@localhost/postgres?host={endpoint}",
               PWQ_LISTEN="127.0.0.1:0", PWQ_ADMIN_PASSWORD=password, PWQ_DRAIN_SECONDS="3",
               PWQ_MEDIA_DIR=str(root/"media"), PWQ_DB_MAX_CONNECTIONS="4")

    def sql(host, statement):
        return subprocess.check_output(["psql", "-XAtq", "-v", "ON_ERROR_STOP=1", "-h", host,
            "-U", "test", "-d", "postgres", "-c", statement], text=True, env=env, timeout=5).strip()

    with cluster(primary, env) as control, cluster(standby, env, source=primary) as candidate, \
            replica(env) as (first, east), replica(env) as (_, west), \
            balanced([east, west]) as (base, picks):
        token = api(base, "/login", body=dict(username="admin", password=password))["token"]
        ws = "/workspaces/" + api(base, "/workspaces", token)[0]["id"]
        cid, sid, upload = uid(), uid(), uid()
        snapshot = dict(campaign_id=cid, id=sid, campaign="Harbour", name="Ferry", live=False,
                        revision="1", operation_id=uid(), base=0, references=[], lines=[])
        version = api(base, ws+"/publish", token, snapshot, "PUT")
        assert version == {"version": 1}
        path = ws + "/sessions/" + cid + "/" + sid + "/audio/microphone"
        url = base + "/api/v1" + path
        auth = {"Authorization": "Bearer " + token}

        def chunk(start):
            headers = {**auth, "Upload-Id": upload, "Content-Type": "audio/wav",
                       "Content-Range": f"bytes {start}-{start + 7 if start else 51}/60"}
            req = request.Request(url, bytes([8])*8 if start else wav_header(60) + bytes(8), method="PUT", headers=headers)
            with request.urlopen(req, timeout=15) as response:
                assert json.load(response)["offset"] == (start + 8 if start else 52)

        chunk(0)
        assert picks == [0, 1, 0, 1]
        # Acknowledge replication before fencing. This tests promotion, not
        # the availability promises of an asynchronous cloud service.
        lsn = sql(primary, "SELECT pg_current_wal_flush_lsn()")
        wait(lambda: sql(standby, f"SELECT pg_last_wal_replay_lsn()>='{lsn}'") == "t", "WAL replay")
        subprocess.run([*control, "stop", "-m", "fast"], env=env, check=True, timeout=20)
        route = root / "replacement"
        route.symlink_to(standby)
        route.replace(endpoint)
        assert sql(endpoint, "SELECT pg_is_in_recovery()") == "t"
        for host in [east, west]:
            assert probe("http://" + host + "/health") == 204
            assert probe("http://" + host + "/ready") == 503
        assert probe(base + "/api/v1/account") == 503
        subprocess.run([*candidate, "promote", "-w"], env=env, check=True, timeout=20)
        wait(lambda: all(probe("http://" + host + "/ready") == 204
                         for host in [east, west]), "Both replicas must detect the new writer")
        assert sql(endpoint, "SELECT pg_is_in_recovery()") == "f"
        assert api(base, ws+"/publish", token, snapshot, "PUT") == version
        assert api(base, path + "/uploads/" + upload, token)["offset"] == 52
        chunk(52)
        assert picks[-3:] == [0, 1, 0]
        first.terminate()
        wait(lambda: probe("http://" + east + "/ready") == 503, "Draining replica")
        assert probe("http://" + east + "/health") == 204
        with request.urlopen(request.Request(url, headers=auth), timeout=10) as response:
            assert response.read() == wav_header(60) + bytes(8) + bytes([8])*8
        updated = dict(snapshot, base=1, name="Return", operation_id=uid())
        assert api(base, ws+"/publish", token, updated, "PUT") == {"version": 2}
        assert picks[-2:] == [1, 1]
        assert first.wait(timeout=10) == 0
        assert api(base, ws + "/catalog", token)["sessions"][0]["name"] == "Return"
    print("Single origin, non-sticky requests, physical standby promotion and rolling drain passed")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        failover(Path(tmp))
