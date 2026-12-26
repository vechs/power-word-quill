"""Exercise a private, offline PostgreSQL dump and media recovery on synthetic data."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
import urllib.request

from media import database, server, uid


def exercise(env):
    root = Path(env["PWQ_MEDIA_DIR"]).parent
    media = root / "media"
    backup = root / "backup"
    target = root / "recovered"
    process = {k: v for k, v in env.items() if not k.startswith("PG")}
    process.update(PGHOST=str(root), PGDATABASE="postgres", PGUSER="test")

    def tool(*args, success=True):
        result = subprocess.run(
            [sys.executable, "deployment/backup.py", *args], env=process,
            text=True, capture_output=True, timeout=20,
        )
        assert (result.returncode == 0) == success, (result.stdout, result.stderr)
        return result.stdout if success else result.stderr

    def api(path, data=None, headers=None):
        fields = {"Content-Type": "application/json", **(headers or {})}
        if token:
            fields["Authorization"] = "Bearer " + token
        method = "POST" if path == "/login" else ("PUT" if data is not None else "GET")
        if isinstance(data, dict):
            data = json.dumps(data).encode()
        req = urllib.request.Request(base + "/api/v1" + path, data, fields, method=method)
        with urllib.request.urlopen(req, timeout=10) as response:
            if response.headers.get_content_type() == "application/json":
                return json.load(response)
            return response.read()

    def put(track, upload, start, payload):
        return api(track, payload, {"Content-Type": "audio/wav", "Upload-Id": upload,
                                    "Content-Range": f"bytes {start}-{start+len(payload)-1}/64"})

    token = None
    with server(env) as base:
        assert "disconnect" in tool("create", "--media", media, backup, success=False)
        assert not backup.exists()
        token = api("/login", {"username": "admin", "password": env["PWQ_ADMIN_PASSWORD"]})["token"]
        ws = "/workspaces/" + api("/workspaces")[0]["id"]
        cid, sid = uid(), uid()
        api(ws + "/publish", {
            "campaign_id": cid, "id": sid, "campaign": "Harbour", "name": "Voyage",
            "live": False, "revision": "1", "operation_id": uid(), "base": 0,
            "references": [], "lines": [],
        })
        track = ws + "/sessions/" + cid + "/" + sid + "/audio/microphone"
        first, second = uid(), uid()
        assert put(track, first, 0, bytes(64))["complete"]
        assert put(track + "-2", second, 0, bytes(32))["offset"] == 32

    # Do not follow symlinks, write into the source, or overwrite a previous backup.
    tool("create", "--media", media, media / "unsafe", success=False)
    link = media / "audio" / "unexpected"
    link.symlink_to(media)
    tool("create", "--media", media, root / "unsafe", success=False)
    link.unlink()
    tool("verify", root / "unsafe", success=False)
    assert "2 media files" in tool("create", "--media", media, backup)
    assert backup.stat().st_mode & 0o077 == 0
    tool("create", "--media", media, backup, success=False)
    tool("verify", backup)

    # Isolated restore. No drop, clean or overwrite options.
    subprocess.run(["createdb", "recovered"], check=True, env=process)
    subprocess.run(["pg_restore", "--single-transaction", "--exit-on-error", "--no-owner",
                    "--no-privileges", "-d", "recovered", backup / "database.dump"],
                   check=True, env=process)
    shutil.copytree(backup / "audio", target / "audio")
    restored = dict(env, PWQ_MEDIA_DIR=str(target),
                    PWQ_DATABASE_URL=f"postgresql://test@localhost/recovered?host={root}")
    del restored["PWQ_ADMIN_PASSWORD"]
    output = subprocess.check_output(["quill_server", "--audit-media"], env=restored, text=True)
    assert "Verified chunks: 2, invalid: 0, unfinished uploads: 1" in output
    with server(restored) as base:
        assert api(track) == bytes(64)
        assert put(track + "-2", second, 32, bytes([1]) * 32)["complete"]
        assert api(track + "-2") == bytes(32) + bytes([1]) * 32

    # A missing, altered or unexpected file invalidates a backup.
    extra = backup / "audio" / "extra"
    extra.write_bytes(b"unexpected")
    tool("verify", backup, success=False)
    extra.unlink()
    dump = backup / "database.dump"
    original = dump.read_bytes()
    dump.write_bytes(b"interrupted")
    tool("verify", backup, success=False)
    dump.write_bytes(original)
    tool("verify", backup)
    damaged = next((backup / "audio" / first).iterdir())
    damaged.write_bytes(b"damaged")
    tool("verify", backup, success=False)
    damaged.unlink()
    tool("verify", backup, success=False)
    next((media / "audio" / first).iterdir()).write_bytes(b"damaged")
    assert "damaged" in tool("create", "--media", media, root / "corrupt", success=False)
    # The backup operator has no media settings. Refuse a bound database
    # before creating a directory, even if every chunk exists locally.
    process.pop("PWQ_S3_BUCKET", None)
    process["PGDATABASE"] = "recovered"
    subprocess.run(["psql", "-XAtqw", "-v", "ON_ERROR_STOP=1", "-c",
                    "INSERT INTO media_probe (marker) VALUES (gen_random_uuid())"], check=True, env=process)
    assert "bound to S3" in tool("create", "--media", target, root / "bound", success=False)
    assert not (root / "bound").exists()
    print("Private backup, isolated restore, resumable recording, S3 binding and damage checks passed")


if __name__ == "__main__":
    with database() as instance:
        exercise(instance)
