"""Count PWQ's real S3 requests with disposable PostgreSQL and a loopback bucket.

Use --four-hours for one 16 kHz mono PCM session. Only synthetic data is read.
"""
from argparse import ArgumentParser
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
import hashlib
from http.client import IncompleteRead, RemoteDisconnected
from http.server import ThreadingHTTPServer
import json
from pathlib import Path
import secrets
import subprocess
import threading
import time
import urllib.error
import urllib.request
from urllib.parse import urlsplit
import zlib

from accounts import api
from consistency import Bucket
from media import database, server, uid, wav_header

CHUNK = 4 * 1024 * 1024
CLIP = 32 * 1024
READERS = 6


class Object:
    """Keep RAM bounded for the four-hour run by storing only synthetic patterns."""
    def __init__(self, data):
        self.size = len(data)
        self.compressed = zlib.compress(data, level=1)

    def __len__(self):
        return self.size

    def read(self):
        return zlib.decompress(self.compressed)


class Metered(Bucket):
    """Count storage calls and payloads. No credentials, URLs or content are logged."""
    lock = threading.Lock()
    objects = {}
    counts = Counter()
    delay = 0
    entered = threading.Event()
    release = threading.Event()

    def count(self, event, size=0):
        with self.lock:
            self.counts[event] += 1
            if size:
                self.counts["bytes"] += size
            if "/auto/s3/aws4_request" not in self.headers.get("Authorization", ""):
                self.counts["wrong_region"] += 1

    def do_PUT(self):
        payload = self.rfile.read(int(self.headers["Content-Length"]))
        self.count("PUT", len(payload))
        path = urlsplit(self.path).path
        assert path.startswith("/synthetic/audio/")
        assert path.endswith(hashlib.sha256(payload).hexdigest())
        self.objects[path] = Object(payload)
        self.answer()

    def do_GET(self):
        if "list-type" in self.path:
            self.count("LIST")
            super().do_GET()
            return
        obj = self.objects.get(urlsplit(self.path).path)
        if obj is None:
            self.count("missing")
            self.answer(status=404)
            return
        data = obj.read()
        self.count("GET", len(data))
        self.entered.set()
        assert self.release.wait(10)
        if self.delay:
            time.sleep(self.delay)
        self.answer(data)

    def do_HEAD(self):
        self.count("HEAD")
        self.answer(status=405)

    def do_DELETE(self):
        self.count("DELETE")
        super().do_DELETE()


@contextmanager
def phase(name, delivered=0):
    Metered.counts.clear()
    start = time.monotonic()
    yield
    result = dict(Metered.counts)
    if delivered:
        result.update(delivered=delivered, amplification=round(result["bytes"] / delivered, 2))
    result["seconds"] = round(time.monotonic() - start, 3)
    print(name, json.dumps(result, sort_keys=True), flush=True)
    assert "wrong_region" not in result and "HEAD" not in result


def session(base, env, total, require_shared):
    admin = api(base, "/login", body=dict(username="admin", password=env["PWQ_ADMIN_PASSWORD"]))["token"]
    ws = "/workspaces/" + api(base, "/workspaces", admin)[0]["id"]
    campaign, sid, upload = uid(), uid(), uid()
    api(base, ws + "/publish", admin, dict(campaign_id=campaign, id=sid, campaign="Example",
        name="Harbour", live=False, revision="1", operation_id=uid(), base=0,
        references=[], lines=[]), "PUT")
    track = f"{ws}/sessions/{campaign}/{sid}/audio/microphone"
    url = base + "/api/v1" + track

    def request(method="GET", data=None, headers=None, token=admin):
        return urllib.request.Request(url, data=data, method=method,
            headers={"Authorization": "Bearer " + token, **(headers or {})})

    def upload_at(start):
        count = min(CHUNK, total - start)
        payload = (bytes([start // CHUNK % 251]) * count if start
                   else wav_header(total) + bytes(count - 44))
        req = request("PUT", payload, {"Upload-Id": upload, "Content-Type": "audio/wav",
                      "Content-Range": f"bytes {start}-{start + count - 1}/{total}"})
        with urllib.request.urlopen(req, timeout=30) as response:
            return json.load(response)

    def read(start, length=CLIP, token=admin):
        req = request(headers={"Range": f"bytes={start}-{start + length - 1}",
                               "If-Match": f'"{upload}"'}, token=token)
        with urllib.request.urlopen(req, timeout=20) as response:
            assert response.status == 206
            assert response.headers["Content-Range"] == f"bytes {start}-{start + length - 1}/{total}"
            return response.read()

    def denied(start, token=admin):
        try:
            read(start, token=token)
        except IncompleteRead as error:
            assert not error.partial
        except (RemoteDisconnected, ConnectionResetError):
            pass
        else:
            raise AssertionError("Expected interrupted playback")

    parts = (total + CHUNK - 1) // CHUNK
    with phase("upload"):
        assert not upload_at(0)["complete"]
        assert upload_at(0)["offset"] == CHUNK  # Same PUT retry
        api(base, track, admin, status=404)  # No incomplete playback
        for start in range(CHUNK, total, CHUNK):
            assert upload_at(start)["offset"] == min(total, start + CHUNK)
        assert Metered.counts["PUT"] == parts
    with phase("metadata"):
        with urllib.request.urlopen(request("HEAD"), timeout=10) as response:
            assert int(response.headers["Content-Length"]) == total
        api(base, track, uid(), status=401)
        assert not Metered.counts
    with phase("stream", total):
        with urllib.request.urlopen(request(), timeout=60) as response:
            for start in range(0, total, CHUNK):
                data = response.read(min(CHUNK, total - start))
                if not start:
                    assert data[:44] == wav_header(total)
                    data = data[44:]
                assert data == bytes([start // CHUNK % 251]) * len(data)
        assert Metered.counts["GET"] == parts
    with phase("sequential_seeks", 16 * CLIP):
        for i in range(16):
            start = (1 + i * max(1, (parts - 2) // 16)) % (parts - 1)
            assert read(start * CHUNK + CLIP) == bytes([start % 251]) * CLIP
        assert Metered.counts["GET"] == 16
    with phase("straddling_seek", CLIP):
        assert read(CHUNK - CLIP // 2) == bytes(CLIP // 2) + b"\x01" * (CLIP // 2)
        assert Metered.counts["GET"] == 2
    with ThreadPoolExecutor(max_workers=READERS) as group:
        with phase("same_chunk_bursts", 4 * READERS * CLIP):
            # Ensure the requests overlap despite local scheduling jitter.
            Metered.delay = 0.25
            for _ in range(4):
                barrier = threading.Barrier(READERS, timeout=5)

                def seek(index):
                    barrier.wait()
                    return read((index + 1) * CLIP)

                assert list(group.map(seek, range(READERS))) == [bytes(CLIP)] * READERS
            Metered.delay = 0
            # Strict benchmark mode requires real overlap. Keep CI independent
            # of thread scheduling. Rust unit tests enforce deterministic sharing.
            assert 4 <= Metered.counts["GET"] <= 4 * READERS
            if require_shared:
                assert Metered.counts["GET"] == 4
        with phase("revoked_during_read"):
            device = api(base, "/devices", admin, {"label": "Tablet"})
            Metered.entered.clear()
            Metered.release.clear()
            revoked = group.submit(denied, CLIP, device["token"])
            assert Metered.entered.wait(5)
            retained = group.submit(read, 2 * CLIP)
            api(base, "/devices/" + device["id"], admin, method="DELETE", status=204)
            Metered.release.set()
            revoked.result()
            assert retained.result() == bytes(CLIP)
    with phase("stale_or_damaged"):
        original, = [key for key in Metered.objects if f"/{upload}/0-" in key]
        obj = Metered.objects[original]
        payload = obj.read()
        for damaged in (payload[:-1], payload + b"!", payload[:-1] + b"!", None):
            if damaged is None:
                del Metered.objects[original]
            else:
                Metered.objects[original] = Object(damaged)
            denied(CLIP)
        Metered.objects[original] = obj
        assert read(CLIP) == bytes(CLIP)
    with phase("interrupted_upload"):
        interrupted = urllib.request.Request(url + "-2", method="PUT",
            data=wav_header(total) + bytes(CLIP - 44),
            headers={"Authorization": "Bearer " + admin, "Upload-Id": uid(),
                     "Content-Type": "audio/wav", "Content-Range": f"bytes 0-{CLIP-1}/{total}"})
        with urllib.request.urlopen(interrupted, timeout=10) as response:
            assert not json.load(response)["complete"]
        api(base, track + "-2", admin, status=404)
        assert Metered.counts == Counter(PUT=1, bytes=CLIP)
    return parts, track, upload


def replace_during_playback(base, env, track, original):
    """The old immutable object still exists after a successful replacement."""
    admin = api(base, "/login", body=dict(username="admin", password=env["PWQ_ADMIN_PASSWORD"]))["token"]
    url = base + "/api/v1" + track
    replacement = uid()
    payload = wav_header(CLIP) + b"!" * (CLIP - 44)
    headers = {"Authorization": "Bearer " + admin, "If-Match": f'"{original}"'}

    def expect_interrupted():
        req = urllib.request.Request(url, headers={**headers, "Range": f"bytes=0-{CLIP-1}"})
        try:
            with urllib.request.urlopen(req, timeout=15) as response:
                response.read()
        except urllib.error.HTTPError as error:
            # A late request pinned to the retired ID fails before headers.
            assert error.code == 412
            error.close()
        except IncompleteRead as error:
            assert not error.partial
        except (RemoteDisconnected, ConnectionResetError):
            pass
        else:
            raise AssertionError("Retired upload was still playable")

    with ThreadPoolExecutor(max_workers=2) as group:
        Metered.entered.clear()
        Metered.release.clear()
        try:
            clients = [group.submit(expect_interrupted) for _ in range(2)]
            assert Metered.entered.wait(5)
            req = urllib.request.Request(url, payload, method="PUT", headers={
                **headers, "Upload-Id": replacement, "Content-Type": "audio/wav",
                "Content-Range": f"bytes 0-{CLIP-1}/{CLIP}"})
            with urllib.request.urlopen(req, timeout=10) as response:
                assert json.load(response)["complete"]
        finally:
            Metered.release.set()
        for client in clients:
            client.result()
    expect_interrupted()
    req = urllib.request.Request(url, headers={**headers, "If-Match": f'"{replacement}"'})
    with urllib.request.urlopen(req, timeout=10) as response:
        assert response.read() == payload


def main():
    parser = ArgumentParser()
    parser.add_argument("--four-hours", action="store_true")
    parser.add_argument("--require-shared", action="store_true")
    args = parser.parse_args()
    total = 14400 * 32000 + 44 if args.four_hours else 2 * CHUNK + CLIP
    with database() as settings, ThreadingHTTPServer(("127.0.0.1", 0), Metered) as storage:
        # Use only temporary secrets and no ambient profile or proxy settings.
        env = {k: settings[k] for k in ("PATH", "PWQ_DATABASE_URL", "PWQ_LISTEN",
                                        "PWQ_MEDIA_DIR", "PWQ_ADMIN_PASSWORD")}
        env.update(HOME=str(Path(env["PWQ_MEDIA_DIR"]).parent), AWS_REGION="auto",
                   PWQ_S3_BUCKET="synthetic", AWS_ALLOW_HTTP="true",
                   AWS_ENDPOINT_URL_S3=f"http://127.0.0.1:{storage.server_port}",
                   AWS_ACCESS_KEY_ID=secrets.token_hex(8), AWS_SECRET_ACCESS_KEY=secrets.token_hex(20))
        Metered.release.set()
        threading.Thread(target=storage.serve_forever, daemon=True).start()
        try:
            with server(env) as base:
                parts, track, upload = session(base, env, total, args.require_shared)
            with phase("stale_cleanup"):
                subprocess.run(["psql", "-Xq", "-v", "ON_ERROR_STOP=1", env["PWQ_DATABASE_URL"],
                                "-c", "UPDATE audio_uploads SET updated_at=now()-interval '8 days' "
                                      "WHERE received<size"], check=True)
                report = subprocess.check_output(["quill_server", "--clean-media"], env=env,
                                                 text=True, timeout=120)
                assert "stale uploads: 1" in report and "stale uploads: 0" in report
                assert Metered.counts == Counter(LIST=2, GET=parts * 2 + 1,
                                                 bytes=2 * total + CLIP, DELETE=1)
            with phase("offline_audit"):
                report = subprocess.check_output(["quill_server", "--audit-media"], env=env,
                                                 text=True, timeout=120)
                assert f"Verified chunks: {parts}, invalid: 0" in report
                assert Metered.counts == Counter({"LIST": 1, "GET": parts, "bytes": total})
            with server(env) as replica, phase("replaced_during_read"):
                replace_during_playback(replica, env, track, upload)
        finally:
            storage.shutdown()


if __name__ == "__main__":
    main()
