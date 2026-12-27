"""Check shared media on two replicas using a fixture or an isolated S3 service."""
from argparse import ArgumentParser
from contextlib import ExitStack, contextmanager
from http.server import ThreadingHTTPServer
from pathlib import Path
import json
import sys
import secrets
import socket
import subprocess
import threading
import time
import urllib.request

from accounts import api
from bucket_versions import ENABLE, Storage, restore
from media import wav_header, database, server, uid
from replicas import probe


@contextmanager
def fake(env):
    with ThreadingHTTPServer(("127.0.0.1", 0), Storage) as storage:
        threading.Thread(target=storage.serve_forever, daemon=True).start()
        try:
            yield "http://127.0.0.1:" + str(storage.server_port)
        finally:
            storage.shutdown()


def wait(predicate):
    end = time.monotonic() + 30
    while not predicate():
        assert time.monotonic() < end, "Health check timed out"
        time.sleep(0.15)


@contextmanager
def minio(env):
    root = Path(env["PWQ_MEDIA_DIR"]).parent
    with socket.socket() as local:
        local.bind(("127.0.0.1", 0))
        address = "127.0.0.1:" + str(local.getsockname()[1])
    options = {"PATH": env["PATH"], "HOME": str(root), "MINIO_BROWSER": "off", "MINIO_UPDATE": "off",
               "MINIO_ROOT_USER": env["AWS_ACCESS_KEY_ID"], "MINIO_ROOT_PASSWORD": env["AWS_SECRET_ACCESS_KEY"]}
    with subprocess.Popen(["minio", "server", "--address", address, str(root / "s3")],
                          env=options, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) as service:
        origin = "http://" + address

        def online():
            assert service.poll() is None, "Local MinIO stopped"
            try:
                return probe(origin + "/minio/health/live") in [200, 204]
            except OSError:
                return False
        try:
            wait(online)
            yield origin
        finally:
            service.terminate()
            service.wait(timeout=15)


@contextmanager
def seaweedfs(env):
    """Run weed mini entirely on loopback with fresh data and no inherited profile."""
    root = Path(env["PWQ_MEDIA_DIR"]).parent
    options = {key: env[key] for key in ("PATH", "AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY")}
    options["HOME"] = str(root)
    args = ["weed", "mini", "-dir=.", "-ip=127.0.0.1", "-ip.bind=127.0.0.1",
            "-master.telemetry=false", "-admin.ui=false", "-admin.port.legacy=0",
            "-webdav=false", "-s3.port.iceberg=0", "-s3.port.lance=0",
            "-filer.localSocket=./filer.sock", "-grpc.localSocketDir=."]
    listeners = {}
    with ExitStack() as ports:
        for part in ("master", "volume", "filer", "s3"):
            for suffix in (".grpc", ""):
                local = ports.enter_context(socket.socket())
                local.bind(("127.0.0.1", 0))
                listeners[f"{part}.port{suffix}"] = local.getsockname()[1]
    args.extend(f"-{name}={port}" for name, port in listeners.items())
    origin = f"http://127.0.0.1:{listeners['s3.port']}"
    with subprocess.Popen(args, cwd=root, env=options, stdout=subprocess.DEVNULL,
                          stderr=subprocess.DEVNULL) as service:
        def online():
            assert service.poll() is None, "Local SeaweedFS stopped"
            try:
                # A private S3 service rejects anonymous bucket listings.
                return probe(origin + "/") == 403
            except OSError:
                return False
        try:
            wait(online)
            yield origin
        finally:
            service.terminate()
            try:
                service.wait(timeout=15)
            except subprocess.TimeoutExpired:
                service.kill()
                service.wait()


def exercise(env, origin):
    env.update(AWS_ENDPOINT=origin, PWQ_METRICS_LISTEN="127.0.0.1:0")

    def control(name, payload=None):
        # The control client is independent of the Rust S3 client. Always
        # use loopback, per-test credentials and an isolated bucket.
        auth = env["AWS_ACCESS_KEY_ID"] + ":" + env["AWS_SECRET_ACCESS_KEY"]
        data = Path(env["PWQ_MEDIA_DIR"]).parent / "payload"
        options = []
        if payload is not None:
            data.write_bytes(payload)
            options = ["--upload-file", data]
        return subprocess.run(["curl", "-q", "--noproxy", "*", "--config", "-", "--fail", "--silent",
                        "--aws-sigv4", "aws:amz:us-east-1:s3", *options,
                        origin + "/" + name], input=f'user = "{auth}"\n'.encode(),
                       stdout=subprocess.PIPE, timeout=8, check=True).stdout

    for bucket in ["synthetic", "different"]:
        control(bucket, b"")
    control("synthetic?versioning=", ENABLE)

    def command(action, success=True, **changes):
        result = subprocess.run(["quill_server", action], env=dict(env, **changes),
                                capture_output=True, text=True, timeout=30)
        assert (result.returncode == 0) == success, action
        return result.stdout

    # A rejected bucket configuration must never enrol a local directory.
    command("--init-media-probe", False, AWS_ALLOW_HTTP="false")
    command("--init-media-probe", False, PWQ_S3_BUCKET="")
    command("--init-media-probe", False, AWS_SECRET_ACCESS_KEY="")
    command("--init-media-probe")
    command("--init-media-probe", AWS_ENDPOINT_URL_S3=origin, AWS_ENDPOINT="https://unused.invalid")
    command("--init-media-probe", False, PWQ_S3_BUCKET="different")
    command("--clean-media", False, PWQ_S3_BUCKET="different")
    marker = subprocess.check_output(["psql", "-XAtq", env["PWQ_DATABASE_URL"], "-c",
                                      "SELECT marker FROM media_probe"], text=True).strip()
    key = "synthetic/pwq/probe/" + marker
    with server(env) as primary, server(dict(env, PWQ_S3_BUCKET="different")) as wrong:
        wait(lambda: probe(primary + "/ready") == 204)
        assert probe(wrong + "/health") == 204 and probe(wrong + "/ready") == 503
        admin = api(primary, "/login", body=dict(username="admin", password=env["PWQ_ADMIN_PASSWORD"]))["token"]
        ws = "/workspaces/" + api(primary, "/workspaces", admin)[0]["id"]
        sid, cid, upload = uid(), uid(), uid()
        api(primary, ws + "/publish", admin, dict(campaign_id=cid, id=sid, campaign="Harbour", name="One",
            live=False, revision="1", operation_id=uid(), base=0, references=[], lines=[]), "PUT")
        track = "/api/v1" + ws + "/sessions/" + cid + "/" + sid + "/audio/microphone"
        headers = {"Authorization": "Bearer " + admin}

        def chunk(host, start, status=200):
            req = urllib.request.Request(host + track, bytes([8])*8 if start else wav_header(60) + bytes(8), method="PUT", headers={
                **headers, "Upload-Id": upload, "Content-Type": "audio/wav",
                "Content-Range": f"bytes {start}-{start + 7 if start else 51}/60"})
            assert probe(req) == status

        unfinished = uid()
        req = urllib.request.Request(primary + track + "-2", wav_header(60) + b"A"*8, method="PUT", headers={
            **headers, "Upload-Id": unfinished, "Content-Type": "audio/wav",
            "Content-Range": "bytes 0-51/60"})
        assert probe(req) == 200
        chunk(wrong, 0, 503)
        chunk(primary, 0)
        with subprocess.Popen(["quill_server"], env=env, stdout=subprocess.PIPE, text=True) as second:
            try:
                replica = "http://" + second.stdout.readline().split()[-1]
                monitor = "http://" + second.stdout.readline().split()[-1]
                def check_bucket(healthy):
                    test = subprocess.run([sys.executable, "deployment/smoke.py", replica, "--metrics-port",
                                           monitor.rsplit(":", 1)[1], "--require-bucket"], capture_output=True,
                                          text=True, timeout=20)
                    assert all(value not in test.stdout + test.stderr for value in [marker, admin, sid, upload, origin])
                    report = json.loads(test.stdout)
                    assert report["passed"] == healthy and test.returncode == int(not healthy)
                    assert report["checks"]["liveness"] == "ok"
                    assert report["checks"]["bucket"] == ("ok" if healthy else "missing_or_unhealthy")
                    assert report["checks"]["readiness"] == ("ok" if healthy else "unexpected_http_503")

                wait(lambda: probe(replica + "/ready") == 204)
                check_bucket(True)
                chunk(replica, 52)
                req = urllib.request.Request(primary + track, headers={**headers, "Range": "bytes=50-53"})
                with urllib.request.urlopen(req, timeout=5) as result:
                    assert result.status == 206 and result.read() == bytes([0, 0, 8, 8])
                control(key, b"X"*16)
                wait(lambda: probe(replica + "/ready") == 503)
                check_bucket(False)
                assert probe(replica + "/health") == 204
                with urllib.request.urlopen(monitor + "/metrics", timeout=5) as result:
                    text = result.read().decode()
                    assert "pwq_media_probe_up 0" in text and "pwq_media_probe_enabled 1" in text
                    assert "pwq_media_probe_failures_total 0" not in text
                    assert not any(value in text for value in [marker, admin, sid, upload, origin])
                command("--init-media-probe", False)
                control(key, bytes.fromhex(marker.replace("-", "")))
                wait(lambda: probe(replica + "/ready") == 204 and probe(primary + "/ready") == 204)
                check_bucket(True)
                # Drain the complete range before terminating replicas. A
                # headers-only probe can interrupt the second S3 chunk.
                with urllib.request.urlopen(req, timeout=5) as result:
                    assert result.status == 206 and result.read() == bytes([0, 0, 8, 8])
            finally:
                second.terminate()
    report = command("--audit-media")
    assert "Verified chunks: 3, invalid: 0" in report and "untracked objects: 0" in report
    restore(env, control, command, track, unfinished)
    print("Shared media identity, wrong bucket, resumed upload, readiness and recovery passed")


if __name__ == "__main__":
    parser = ArgumentParser()
    flags = parser.add_mutually_exclusive_group()
    flags.add_argument("--minio", dest="backend", action="store_const", const=minio,
                       help="Use an installed MinIO binary and a throwaway bucket")
    flags.add_argument("--seaweedfs", dest="backend", action="store_const", const=seaweedfs,
                       help="Use an installed weed binary and a throwaway bucket")
    backend = parser.parse_args().backend or fake
    with database() as settings:
        for key in list(settings):
            if key.startswith(("AWS_", "MINIO_")) or key.lower().endswith("_proxy"):
                del settings[key]
        settings.update(PWQ_S3_BUCKET="synthetic", AWS_ALLOW_HTTP="true", AWS_REGION="us-east-1",
                        AWS_ACCESS_KEY_ID=secrets.token_hex(8), AWS_SECRET_ACCESS_KEY=secrets.token_hex(20))
        with backend(settings) as endpoint:
            exercise(settings, endpoint)
