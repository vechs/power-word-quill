"""Restore an isolated PostgreSQL snapshot with the corresponding S3 object versions."""
from pathlib import Path
import subprocess
import urllib.request
from urllib.parse import parse_qs, quote, urlsplit
from xml.etree import ElementTree as ET

from accounts import api
from consistency import Bucket
from media import wav_header, server, uid

ENABLE = (b'<VersioningConfiguration xmlns="http://s3.amazonaws.com/doc/2006-03-01/">'
          b'<Status>Enabled</Status></VersioningConfiguration>')


class Storage(Bucket):
    """Loopback subset of S3 used when the optional MinIO binary is absent."""
    history = {}
    enabled = False

    def do_PUT(self):
        url = urlsplit(self.path)
        if url.path in ["/synthetic", "/different"]:
            payload = self.rfile.read(int(self.headers["Content-Length"]))
            if url.query == "versioning=":
                assert payload == ENABLE
                Storage.enabled = True
            self.answer()
            return
        payload = self.rfile.read(int(self.headers["Content-Length"]))
        self.objects[url.path] = payload
        if self.enabled and url.path.startswith("/synthetic/"):
            self.history.setdefault(url.path, []).append((uid(), payload))
        self.answer()

    def do_GET(self):
        url = urlsplit(self.path)
        if url.path == '/synthetic' and url.query == "versions=":
            tree = ET.Element("ListVersionsResult")
            ET.SubElement(tree, 'IsTruncated').text = 'false'
            for path, entries in self.history.items():
                for version, payload in entries:
                    node = ET.SubElement(tree, "Version" if payload is not None else "DeleteMarker")
                    ET.SubElement(node, "Key").text = path.split("/", 2)[2]
                    ET.SubElement(node, "VersionId").text = version
                    ET.SubElement(node, "IsLatest").text = str(version == entries[-1][0]).lower()
            self.answer(ET.tostring(tree))
        elif "versionId" in parse_qs(url.query):
            version, = parse_qs(url.query)["versionId"]
            data = dict(self.history[url.path]).get(version)
            if data is None:
                self.answer(status=404)
            else:
                self.answer(data)
        elif 'list-type' in self.path or url.path in self.objects:
            super().do_GET()
        else:
            self.answer(status=404)

    def do_DELETE(self):
        path = urlsplit(self.path).path
        if self.enabled and path.startswith("/synthetic/"):
            self.history.setdefault(path, []).append((uid(), None))
        super().do_DELETE()


def restore(env, control, command, track, unfinished):
    def versions():
        listing = ET.fromstring(control("synthetic?versions="))
        assert listing.findtext("{*}IsTruncated") == "false"
        return {(node.findtext("{*}Key"), node.findtext("{*}VersionId")):
                (node.tag.endswith("DeleteMarker"), node.findtext("{*}IsLatest") == "true")
                for node in listing if node.tag.endswith(("Version", "DeleteMarker"))}

    # All replicas have stopped. Capture the current object IDs, including
    # delete markers, at the same boundary as the database dump.
    root = Path(env["PWQ_MEDIA_DIR"]).parent
    pg = {k: v for k, v in env.items() if not k.startswith("PG")}
    pg.update(PGHOST=str(root), PGDATABASE="postgres", PGUSER="test")

    def run(*args):
        subprocess.run(args, env=pg, check=True, timeout=30)

    backup = root / "database.dump"
    run("pg_dump", "-Fc", "-f", backup)
    snapshot = {key: version for (key, version), (deleted, latest) in versions().items()
                if latest and not deleted}
    assert len(snapshot) == 4   # probe, two completed chunks, one in progress
    partial, = [key for key in snapshot if unfinished in key]

    # Let PWQ retire the interrupted upload after the backup. Object deletion
    # hides the current key. The snapshot version must still be recoverable.
    run("psql", "-Xq", "-v", "ON_ERROR_STOP=1", "-c",
        "UPDATE audio_uploads SET updated_at=now()-interval '8 days' WHERE received<size")
    for _ in range(2):
        assert "stale uploads: 0" in command("--clean-media")
    after = versions()
    assert after[partial, snapshot[partial]] == (False, False)
    assert [key for (key, _), (deleted, _) in after.items() if deleted] == [partial]

    run("createdb", "recovered")
    run("pg_restore", "--single-transaction", "--exit-on-error", "--no-owner",
        "--no-privileges", "-d", "recovered", backup)
    target = dict(PWQ_DATABASE_URL=f"postgresql://test@localhost/recovered?host={root}",
                  PWQ_S3_BUCKET="different")
    command("--audit-media", False, **target)  # No matching marker yet.

    def recover(key):
        version = quote(snapshot[key], safe="")
        data = control(f"synthetic/{key}?versionId={version}")
        control("different/" + key, data)

    for key in snapshot:
        if key != partial:
            recover(key)
    # A matching marker alone cannot detect missing or corrupted objects.
    assert "invalid: 1" in command("--audit-media", False, **target)
    control("different/" + partial, b"!" * 8)
    assert "invalid: 1" in command("--audit-media", False, **target)
    # A bounded read must still reject a valid prefix with trailing bytes.
    recover(partial)
    control("different/" + partial, control("different/" + partial) + b"!")
    assert "invalid: 1" in command("--audit-media", False, **target)
    recover(partial)
    assert "Verified chunks: 3, invalid: 0, unfinished uploads: 1" in command("--audit-media", **target)
    restored = dict(env, **target)
    password = restored.pop("PWQ_ADMIN_PASSWORD")
    with server(restored) as host:
        token = api(host, "/login", body=dict(username="admin", password=password))["token"]
        headers = {"Authorization": "Bearer " + token}

        def read(path):
            req = urllib.request.Request(host + path, headers=headers)
            with urllib.request.urlopen(req, timeout=5) as response:
                return response.read()

        assert read(track) == wav_header(60) + bytes(8) + bytes([8]) * 8
        req = urllib.request.Request(host + track + "-2", b"B"*8, method="PUT", headers={
            **headers, "Upload-Id": unfinished, "Content-Type": "audio/wav",
            "Content-Range": "bytes 52-59/60"})
        with urllib.request.urlopen(req, timeout=5) as response:
            assert response.status == 200
        assert read(track + "-2") == wav_header(60) + b"A"*8 + b"B"*8
    assert versions() == after   # Recovery never wrote to the original store.
    print("Versioned recording cleanup, PostgreSQL restore, playback and upload recovery passed")
