"""Exercise a private, offline PostgreSQL dump and media recovery on synthetic data."""
import datetime as dt
import json
from pathlib import Path
import shutil
import subprocess
import sys
import urllib.error
import urllib.request

from media import wav_header, database, server, uid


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

    def api(path, data=None, headers=None, method=None):
        fields = {"Content-Type": "application/json", **(headers or {})}
        if token:
            fields.setdefault("Authorization", "Bearer " + token)
        method = method or ("POST" if path == "/login" else ("PUT" if data is not None else "GET"))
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
        assert put(track, first, 0, wav_header(64) + bytes(20))["complete"]
        assert put(track + "-2", second, 0, wav_header(64)[:32])["offset"] == 32

        worker = api(ws + "/workers", {"name": "Local", "capabilities": ["rewhisper"]}, method="POST")
        jobs = ws + "/sessions/" + cid + "/" + sid + "/jobs"
        api(jobs, {"kind": "rewhisper", "track": "microphone"}, method="POST")
        api("/worker/claim", headers={"Authorization": "Bearer " + worker["token"]}, method="POST")
        assert api(jobs)[0]["status"] == "running"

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

    # Offline host monitoring must reflect creation time and failure without
    # exposing directory names, file names, workspace or upload identifiers.
    collector = root / "collector"
    collector.mkdir()

    def sample(success):
        result = subprocess.run([sys.executable, "deployment/host_metrics.py",
                                 "--collector", collector, "backup", backup],
                                capture_output=True, text=True, env=process, timeout=15)
        assert success == (result.returncode == 0)
        output = (collector / "pwq-backup.prom").read_text()
        for secret in (str(root), first, second, token, env["PWQ_ADMIN_PASSWORD"]):
            assert secret not in result.stderr + result.stdout + output
        assert f"pwq_backup_verified {int(success)}" in output.splitlines()
        if not success:
            assert "pwq_backup_created_timestamp_seconds" not in output
        return output

    manifest = backup / "manifest.json"
    original_record = manifest.read_text()
    record = json.loads(original_record)
    created = int(dt.datetime.fromisoformat(record["created"]).timestamp())
    assert f"pwq_backup_created_timestamp_seconds {created}" in sample(True).splitlines()
    for stamp in ["2099-09-30T00:00:00+00:00", "not-a-date", None]:
        manifest.write_text(json.dumps({**record, "created": stamp}))
        sample(False)
    manifest.write_text(original_record)
    sample(True)

    # Preview only. Include a UTC year boundary, two backups on the same
    # day, and a schema transition whose newest copy must survive expiry.
    archive = root / "retention"
    archive.mkdir()
    (archive / "unrelated-private-data").write_text("unchanged")
    names = []
    for i, when in enumerate(["2024-01-04T23", "2024-01-04T12", "2024-01-03T12",
                              "2024-01-02T12", "2023-12-29T12", "2023-12-28T12",
                              "2023-12-27T12", "2023-12-18T12"]):
        stamp = dt.datetime.fromisoformat(when).replace(tzinfo=dt.timezone.utc)
        name = stamp.strftime("pwq-%Y%m%dT%H%M%SZ")
        names.append(name)
        copy = archive / name
        shutil.copytree(backup, copy)
        labelled = dict(record, created=stamp.isoformat(), schema=1 if i >= 6 else 2)
        (copy / "manifest.json").write_text(json.dumps(labelled))
    preview = ("plan-retention", archive)
    before = {p: p.read_bytes() for p in archive.rglob("*") if p.is_file()}
    short = json.loads(tool(*preview))
    assert not short["complete"] and not short["review_for_expiry"] and short["keep"] == names
    policy = (*preview, "--daily", "2", "--weekly", "1")
    report = json.loads(tool(*policy))
    assert report["complete"] and report["ignored"] == 1
    assert report["keep"] == [names[i] for i in (0, 1, 2, 4, 6)]
    assert report["review_for_expiry"] == [names[i] for i in (3, 5, 7)]
    assert "unrelated-private-data" not in str(report) and str(root) not in str(report)
    assert before == {p: p.read_bytes() for p in archive.rglob("*") if p.is_file()}
    tool(*preview, "--daily", "0", success=False)
    unsafe = archive / "pwq-20241231T000000Z"
    unsafe.symlink_to(backup)
    tool(*policy, success=False)
    unsafe.unlink()
    (archive / names[-1] / "database.dump").write_bytes(b"incomplete")
    tool(*policy, success=False)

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
    def invalidate(*args, success=False):
        command = ["quill_server", "--invalidate-restored-credentials", *args]
        result = subprocess.run(command, env=restored, timeout=15, capture_output=True, text=True)
        assert (result.returncode == 0) == success, (result.stdout, result.stderr)
        assert token not in result.stdout + result.stderr
        return result.stdout if success else result.stderr

    def sql(statement):
        return subprocess.check_output(["psql", "-XAtqw", "-v", "ON_ERROR_STOP=1", "-d", "recovered",
                                        "-c", statement], text=True, env=process).strip()

    confirmation = ("--confirm-database", "recovered")
    assert "confirm-database" in invalidate()
    assert "does not match" in invalidate("--confirm-database", "postgres")
    with server(restored) as base:
        assert "disconnect" in invalidate(*confirmation)
        assert api(track) == wav_header(64) + bytes(20)
        assert put(track + "-2", second, 32, wav_header(64)[32:] + bytes([1]) * 20)["complete"]
        assert api(track + "-2") == wav_header(64)[:32] + wav_header(64)[32:] + bytes([1]) * 20

    # Reject newer schemas. An interrupted invalidation must also roll back
    # all login, invitation and worker changes together.
    sql("INSERT INTO schema_versions VALUES (99999)")
    assert "matching" in invalidate(*confirmation)
    sql("DELETE FROM schema_versions WHERE version=99999")
    sql("""
        WITH handout AS (
            INSERT INTO materials(workspace_id,campaign_id,id,author,kind,visibility,recipients,body,version,allow_clone)
            SELECT workspace_id,id,gen_random_uuid(),(SELECT id FROM users WHERE username='admin'),
                   'handout','campaign','{}','{"title":"Port","text":"Letter"}',1,true FROM campaigns LIMIT 1
            RETURNING workspace_id,campaign_id,id,author)
        INSERT INTO public_handouts(workspace_id,campaign_id,material_id,issuer,version,id,digest,expires)
            SELECT workspace_id,campaign_id,id,author,1,gen_random_uuid(),decode(repeat('ab',32),'hex'),
                   now()+interval '1 hour' FROM handout;
        INSERT INTO invitations(digest,workspace_id,role) SELECT 'synthetic',id,'player' FROM workspaces;
        INSERT INTO account_codes(user_id,purpose,digest) SELECT id,'reset','synthetic' FROM users WHERE username='admin';
        INSERT INTO password_factors(user_id,sealed,recovery,pending_until)
            SELECT id,'pending','{}',now() FROM users WHERE username='admin';
        INSERT INTO users(id,username,password_hash) VALUES(gen_random_uuid(),'synthetic','invalid');
        INSERT INTO password_factors(user_id,sealed,recovery)
            SELECT id,'enrolled','{synthetic}' FROM users WHERE username='synthetic';
        INSERT INTO desktop_requests(id,challenge) VALUES (gen_random_uuid(), 'fixture');
        CREATE FUNCTION fail_restore() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN RAISE EXCEPTION 'interrupted'; END; $$;
        CREATE TRIGGER pause_before_commit BEFORE UPDATE ON inference_jobs
            FOR EACH STATEMENT EXECUTE FUNCTION fail_restore();
    """)
    invalidate(*confirmation)
    assert sql("SELECT count(*) FROM account_codes") == "1"
    assert sql("SELECT count(*) FROM password_factors") == "2"
    assert sql("SELECT count(*) FROM devices") == "1"
    assert sql("SELECT count(*) FROM invitations") == "1"
    assert sql("SELECT count(*) FROM public_handouts") == "1"
    assert sql("SELECT count(*) FROM inference_workers WHERE token_hash IS NOT NULL") == "1"
    sql("DROP TRIGGER pause_before_commit ON inference_jobs")
    assert "invalidated" in invalidate(*confirmation, success=True)
    assert sql("SELECT count(*) FROM invitations") == "0"
    assert sql("SELECT count(*) FROM public_handouts") == "0"
    assert sql("SELECT count(*) FROM desktop_requests") == "0"
    assert sql("SELECT count(*) FROM account_codes") == "0"
    assert sql("SELECT cardinality(recovery) FROM password_factors WHERE pending_until IS NULL") == "0"
    assert sql("SELECT count(*) FROM password_factors") == "1"
    assert sql("SELECT count(*) FROM inference_jobs WHERE status='cancelled' AND lease IS NULL") == "1"
    with server(restored) as base:
        for path, kwargs in [(track, {}), ("/worker/claim", dict(method="POST",
                              headers={"Authorization": "Bearer " + worker["token"]}))]:
            try:
                api(path, **kwargs)
            except urllib.error.HTTPError as error:
                assert error.code == 401
            else:
                raise AssertionError("Restored credential was accepted")
        token = None
        token = api("/login", {"username": "admin", "password": env["PWQ_ADMIN_PASSWORD"]})["token"]
        assert api(track) == wav_header(64) + bytes(20)
        assert api(track + "-2") == wav_header(64)[:32] + wav_header(64)[32:] + bytes([1]) * 20
        assert api(jobs)[0]["status"] == "cancelled"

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
    sample(False)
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
    print("Private backup, isolated restore, credential invalidation, resumable recording, S3 binding and damage checks passed")


if __name__ == "__main__":
    with database() as instance:
        exercise(instance)
