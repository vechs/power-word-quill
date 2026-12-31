"""Pair a physical PostgreSQL restore point with a frozen, unversioned media copy."""
from contextlib import contextmanager
from http.server import ThreadingHTTPServer
import os
from pathlib import Path
import secrets
import subprocess
import tempfile
import threading
from urllib.parse import urlsplit
from urllib.request import Request, urlopen

from accounts import api
from consistency import Bucket
from media import server, uid, wav_header
from physical_failover import command, sql, wait
from recording_inventory import inventory, seal, verify
from replicas import probe


class Unversioned(Bucket):
    """Only the R2-style subset used by the application, on loopback."""
    objects = {}

    def parse_request(self):
        if not super().parse_request():
            return False
        if ("version" in urlsplit(self.path).query.lower()
                or "/auto/s3/aws4_request" not in self.headers.get("Authorization", "")):
            self.answer(status=403)
            return False
        return True

    def do_GET(self):
        if "list-type" not in self.path and urlsplit(self.path).path not in self.objects:
            return self.answer(status=404)
        super().do_GET()


@contextmanager
def postgres(node, archive, *, restore=False):
    data = node / "data"
    if restore:
        command("pg_verifybackup", "-w", archive, data)
        with (data / "postgresql.auto.conf").open("a") as settings:
            settings.write(f"""
archive_mode = off
hot_standby = off
restore_command = 'cp {archive}/%f %p'
recovery_target_name = 'pwq-frozen-copy'
recovery_target_action = 'promote'
""")
        (data / "recovery.signal").touch()
    else:
        node.mkdir()
        command("initdb", "-D", data, "-A", "trust", "-U", "test", "-E", "UTF8", "--no-locale")
        with (data / "postgresql.auto.conf").open("a") as settings:
            settings.write(f"""
archive_mode = on
archive_command = 'test ! -e {archive}/%f && cp %p {archive}/%f'
""")
    control = ["pg_ctl", "-D", data]
    try:
        command(*control, "-l", node / "log", "-o", f"-c listen_addresses='' -k {node}", "start")
        # pg_ctl can return while PostgreSQL still rejects clients during replay.
        wait(lambda: subprocess.run(["pg_isready", "-q", "-h", node, "-U", "test",
                                     "-d", "postgres"], timeout=5).returncode == 0,
             "database accepting clients")
        assert sql(node, "SELECT pg_is_in_recovery()") == "f"
        yield
    finally:
        if (data / "postmaster.pid").exists():
            command(*control, "stop", "-m", "fast")


def archived_segment(source):
    wal = sql(source, "SELECT pg_walfile_name(pg_switch_wal())")
    completed = source / "data" / "pg_wal" / "archive_status" / (wal + ".done")
    wait(completed.exists, "finished WAL archive")


def frozen_copy():
    # Inputs are immutable bytes. The primary can be lost after copying.
    return {key.replace("/synthetic/", "/restored/", 1): data
            for key, data in Unversioned.objects.items()
            if key.startswith(("/synthetic/audio/", "/synthetic/pwq/probe/"))}


def operator(env, *args, success=True):
    result = subprocess.run(["quill_server", *args], env=env,
                            capture_output=True, text=True, timeout=30)
    assert result.returncode == (0 if success else 1), args[0]
    return result.stdout


def upload(url, token, data):
    req = Request(url, data, method="PUT", headers={
        "Authorization": "Bearer " + token, "Content-Type": "audio/wav", "Upload-Id": uid(),
        "Content-Range": f"bytes 0-{len(data)-1}/{len(data)}"})
    assert probe(req) == 200


def exercise(root, endpoint):
    source, restored, archive = root / "source", root / "restored", root / "archive"
    archive.mkdir()
    restored.mkdir()
    login = dict(username="admin", password=secrets.token_hex(20))
    env = dict(PATH=os.environ["PATH"], HOME=str(root), PWQ_LISTEN="127.0.0.1:0",
               PWQ_DATABASE_URL=f"postgresql://test@localhost/postgres?host={source}",
               PWQ_ADMIN_PASSWORD=login["password"], PWQ_MEDIA_DIR=str(root / "media"),
               PWQ_S3_BUCKET="synthetic", AWS_REGION="auto", AWS_ENDPOINT_URL_S3=endpoint,
               AWS_ACCESS_KEY_ID=secrets.token_hex(8), AWS_SECRET_ACCESS_KEY=secrets.token_hex(20),
               AWS_ALLOW_HTTP="true")
    audio = wav_header(60) + bytes(16)
    with postgres(source, archive):
        operator(env, "--init-media-probe")
        command("pg_basebackup", "-h", source, "-U", "test", "-D", restored / "data",
                "-X", "none", "-c", "fast", "--manifest-checksums=SHA256")
        with server(env) as base:
            wait(lambda: probe(base + "/ready") == 204, "primary readiness")
            token = api(base, "/login", body=login)["token"]
            device = api(base, "/devices", token, dict(label="Lost tablet"))
            ws = "/workspaces/" + api(base, "/workspaces", token)[0]["id"]
            cid, sid = uid(), uid()
            api(base, ws + "/publish", token, dict(campaign_id=cid, id=sid, campaign="Harbour",
                name="One", live=False, revision="1", operation_id=uid(), base=0,
                references=[], lines=[]), "PUT")
            track = "/api/v1" + ws + "/sessions/" + cid + "/" + sid + "/audio/microphone"
            upload(base + track, token, audio)

        # Stop every writer while pairing the media copy and named restore point.
        objects = Unversioned.objects
        seal(root, inventory(objects))
        snapshot = frozen_copy()
        verify(root, inventory(snapshot), success=True)
        marker, = [key for key in snapshot if "/pwq/probe/" in key]
        chunk, = [key for key in snapshot if "/audio/" in key]
        sql(source, "SELECT pg_create_restore_point('pwq-frozen-copy')")
        archived_segment(source)

        with server(env) as base:
            wait(lambda: probe(base + "/ready") == 204, "resumed primary")
            api(base, "/devices/" + device["id"], token, method="DELETE", status=204)
            api(base, "/workspaces", device["token"], status=401)
            upload(base + track + "-2", token, wav_header(60) + b"X" * 16)
        archived_segment(source)
        later = frozen_copy()
        assert len(later) == len(snapshot) + 1
        objects.clear()

    env.pop("PWQ_ADMIN_PASSWORD")
    env.update(PWQ_S3_BUCKET="restored",
               PWQ_DATABASE_URL=f"postgresql://test@localhost/postgres?host={restored}")
    with postgres(restored, archive, restore=True):
        # Neither restoring the base alone nor replaying all WAL can satisfy both.
        assert sql(restored, "SELECT count(*) FROM audio_uploads") == "1"
        assert sql(restored, "SELECT count(*) FROM devices") == "2"
        operator(env, "--invalidate-restored-credentials", "--confirm-database", "postgres")
        assert sql(restored, "SELECT count(*) FROM devices") == "0"

        objects[chunk] = snapshot[chunk]
        verify(root, inventory(objects))
        operator(env, "--audit-media", success=False)
        assert marker not in objects
        objects[marker] = bytes(16)  # Same length, different bucket identity.
        verify(root, inventory(objects))
        operator(env, "--audit-media", success=False)
        objects[marker] = snapshot[marker]
        del objects[chunk]
        verify(root, inventory(objects))
        operator(env, "--audit-media", success=False)
        objects[chunk] = audio[:-1] + b"X"
        verify(root, inventory(objects))
        operator(env, "--audit-media", success=False)

        # A later copy can pass the audit. Gate on an exact manifest as well.
        objects.update(later)
        verify(root, inventory(objects))
        assert "untracked objects: 1" in operator(env, "--audit-media")
        objects.clear()
        objects.update(snapshot)
        verify(root, inventory(objects), success=True)
        verified = operator(env, "--audit-media")
        assert "Verified chunks: 1, invalid: 0" in verified and "untracked objects: 0" in verified
        with server(env) as base:
            wait(lambda: probe(base + "/ready") == 204, "restored readiness")
            for old in [token, device["token"]]:
                api(base, "/workspaces", old, status=401)
            fresh = api(base, "/login", body=login)["token"]
            request = Request(base + track, headers={"Authorization": "Bearer " + fresh,
                                                     "Range": "bytes=40-51"})
            with urlopen(request, timeout=10) as response:
                assert response.status == 206 and response.read() == audio[40:52]
        verify(root, inventory(objects), success=True)


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run this rehearsal with Python assertions enabled")
    for name in list(os.environ):
        if name.startswith(("PWQ_", "AWS_", "PG")) or name.lower().endswith("_proxy"):
            del os.environ[name]
    with tempfile.TemporaryDirectory(dir="/tmp") as folder, ThreadingHTTPServer(
            ("127.0.0.1", 0), Unversioned) as storage:
        threading.Thread(target=storage.serve_forever, daemon=True).start()
        try:
            exercise(Path(folder), f"http://127.0.0.1:{storage.server_port}")
        finally:
            storage.shutdown()
    print("Verified named WAL recovery, unversioned snapshot integrity and restored credential revocation.")
