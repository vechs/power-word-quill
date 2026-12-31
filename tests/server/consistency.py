"""Transaction barriers, interrupted storage and worker input consistency."""
from concurrent.futures import ThreadPoolExecutor
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import subprocess
import threading
import time
import urllib.request
import urllib.error
from urllib.parse import parse_qs, urlsplit

from media import wav_header, run, uid


class Bucket(BaseHTTPRequestHandler):
    """Disposable S3-compatible test double with a gate on the next PUT."""

    objects = {}
    started = threading.Event()
    resume = threading.Event()
    pause = False
    refuse_delete = False

    def log_message(self, *args):
        pass

    def answer(self, data=b"", status=200):
        self.send_response(status)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Last-Modified", "Wed, 01 Jan 2025 00:00:00 GMT")
        self.send_header("ETag", '"synthetic"')
        self.end_headers()
        self.wfile.write(data)

    def do_PUT(self):
        data = self.rfile.read(int(self.headers["Content-Length"]))
        if Bucket.pause:
            Bucket.pause = False
            Bucket.started.set()
            assert Bucket.resume.wait(10)
        self.objects[urlsplit(self.path).path] = data
        self.answer()

    def do_GET(self):
        if 'list-type' in self.path:
            url = urlsplit(self.path)
            prefix = url.path.rstrip("/") + "/" + parse_qs(url.query).get("prefix", [""])[0]
            entries = ''.join(
                f'<Contents><Key>{key.split("/", 2)[2]}</Key>'
                f'<LastModified>2025-01-01T00:00:00Z</LastModified><Size>{len(data)}</Size></Contents>'
                for key, data in self.objects.items() if key.startswith(prefix)
            )
            self.answer(f'<ListBucketResult><IsTruncated>false</IsTruncated>{entries}</ListBucketResult>'.encode())
        else:
            self.answer(self.objects[urlsplit(self.path).path])

    def do_DELETE(self):
        if Bucket.refuse_delete:
            self.answer(status=403)
        else:
            self.objects.pop(urlsplit(self.path).path, None)
            self.answer(status=204)


def test(base, password, env):
    remote = 'PWQ_S3_BUCKET' in env
    root = Path(env["PWQ_MEDIA_DIR"])
    psql = ["psql", "-XAtq", "-v", "ON_ERROR_STOP=1", env["PWQ_DATABASE_URL"]]

    def sql(statement):
        return subprocess.check_output([*psql, "-c", statement], text=True).strip()

    def maintain(clean=False, success=True):
        action = "--clean-media" if clean else "--audit-media"
        result = subprocess.run(["quill_server", action], env=env, text=True,
                                capture_output=True, timeout=20)
        assert (result.returncode == 0) == success, (result.stdout, result.stderr)
        return result.stdout.splitlines()[-1] if result.stdout else ""

    admin = None

    def api(path, data=None, method=None, *, headers=None, token=None, status=200):
        fields = {"Content-Type": "application/json", **(headers or {})}
        if admin:
            fields["Authorization"] = "Bearer " + (token or admin)
        if isinstance(data, dict):
            data = json.dumps(data).encode()
        request = urllib.request.Request(base + "/api/v1" + path, data, fields, method=method)
        try:
            response = urllib.request.urlopen(request, timeout=15)
        except urllib.error.HTTPError as error:
            response = error
        with response:
            assert response.status == status, (path, response.status, status)
            body = response.read()
            return json.loads(body) if body and response.headers.get_content_type() == "application/json" else body

    admin = api("/login", dict(username="admin", password=password))["token"]
    ws = "/workspaces/" + api("/workspaces")[0]["id"]
    cid, sid, line = uid(), uid(), uid()
    session = ws + "/sessions/" + cid + "/" + sid
    materials = ws + "/campaigns/" + cid + "/materials"
    track = session + "/audio/microphone"
    lines = [dict(id=line, speaker="Robin", text="A ferry", tag="ic", time="10:00", notes=[])]

    def publish(version, rows):
        return api(ws + "/publish", dict(id=sid, campaign_id=cid, campaign="Example",
                   name="Sample", live=False, revision=str(version), base=version,
                   operation_id=uid(), lines=rows, references=[]), "PUT")

    def send(upload, payload, start=0, previous=None, **options):
        headers = {"Content-Type": "audio/wav", "Upload-Id": upload,
                   "Content-Range": f"bytes {start}-{start+len(payload)-1}/52"}
        if previous:
            headers["If-Match"] = f'"{previous}"'
        return api(track, payload, "PUT", headers=headers, **options)

    publish(0, lines)
    def serialize(table, operation, concurrent):
        # Hold an ordinary table lock so the first request pauses after its
        # checks. Confirm the second request actually waits on a transaction,
        # rather than relying on the scheduler to pick an interleaving.
        def wait_for_lock(predicate):
            for _ in range(100):
                if sql("SELECT count(*) FROM pg_locks WHERE NOT granted AND " + predicate) == "1":
                    return
                time.sleep(.02)
            raise AssertionError(predicate)

        with ThreadPoolExecutor(2) as tasks, subprocess.Popen(
                psql, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True) as gate:
            gate.stdin.write(f"BEGIN; LOCK TABLE {table} IN SHARE MODE; SELECT 1;\n")
            gate.stdin.flush()
            assert gate.stdout.readline().strip() == "1"
            try:
                first = tasks.submit(operation)
                wait_for_lock(f"relation='{table}'::regclass")
                second = tasks.submit(concurrent)
                wait_for_lock("locktype='transactionid'")
            finally:
                gate.communicate("COMMIT;\n")
            return first.result(), second.result()

    if not remote:
        note = dict(base=0, title="Ferry", text="Example", kind="knowledge",
                    visibility="private", session=sid, line=line, source_version=1)
        save, update = serialize("materials",
            lambda: api(materials + "/" + uid(), note, "PUT"), lambda: publish(1, []))
        assert save["version"] == 1 and update["version"] == 2
        assert api(materials)[0]["source_version"] == 1
        api(materials + "/" + uid(), note, "PUT", status=409)
        publish(2, lines)
        api(materials + "/" + uid(), note, "PUT", status=409)

        invite = api(ws+"/invitations", dict(role="player", campaign_id=cid))
        player = api("/register", dict(invite, username="reader", password=password))
        handout = dict(base=0, title="Clue", text="Evidence", kind="handout",
                       visibility="selected", recipients=[player["user_id"]])
        serialize("materials", lambda: api(materials + "/" + uid(), handout, "PUT"),
                  lambda: api(ws+"/members/"+player["user_id"], method="DELETE", status=204))
        assert all(not m["recipients"] for m in api(materials))

    version = api(session)["version"]
    first, next_id, stale = uid(), uid(), uid()
    send(first, wav_header(52) + b"12345678")
    send(stale, wav_header(52) + b"abcd", previous=first)
    send(next_id, wav_header(52) + b"abcdefgh", previous=first)
    send(stale, b"efgh", 48, previous=first, status=409)
    send(uid(), wav_header(52) + b"88888888", previous=first, status=409)
    send(uid(), wav_header(52) + b"99999999", status=409)
    assert api(track) == wav_header(52) + b"abcdefgh"

    jobs = session + "/jobs"
    worker = api(ws + "/workers", dict(name="Studio", capabilities=["whisper"]))["token"]

    def claim(current, revision):
        api(jobs, dict(kind="whisper", track="microphone", upload_id=current, version=revision))
        job = api("/worker/claim", method="POST", token=worker)
        return "/worker/" + job["id"], {"Job-Lease": job["lease"]}

    def cancelled(job, headers):
        api(job + "/heartbeat", method="POST", headers=headers, token=worker, status=401)
        api(job + "/complete", dict(result="stale"), headers=headers, token=worker, status=401)
        assert api(jobs)[0]["status"] == "cancelled"

    # Atomically remove the prompt on claim, even if the response is lost.
    # A later worker cannot receive it. Audio on the same version is retryable.
    other = api(ws + "/workers", dict(name="Standby", capabilities=["llm", "whisper"]))["token"]
    owner = api(ws + "/workers", dict(name="Lab", capabilities=["llm"]))["token"]
    prompt = api(jobs, dict(kind="llm", prompt="Summarise a synthetic crossing."))["id"]
    summary=jobs+"?summary=true"
    assert 0 < api(summary)[0]["check_after_ms"] <= 120000
    sql(f"UPDATE inference_jobs SET created_at=now()-interval '3 minutes' WHERE id='{prompt}'")
    assert api(summary)[0]["queue_state"] == "waiting"
    availability = summary + "&availability=true"
    observed = api(availability)
    assert observed["offers"] == api(availability + "&preflight=true")["offers"]
    assert all(set(offer)=={"kind","model","compute","diarise"} for offer in observed["offers"])
    sql(f"UPDATE inference_jobs SET not_before=now()+interval '1 hour' WHERE id='{prompt}'")
    later=api(summary)[0]
    assert "offers" not in api(availability)
    assert later["queue_state"] == "scheduled" and later["check_after_ms"] > 120000
    sql(f"UPDATE inference_jobs SET not_before=now()-interval '5 seconds' WHERE id='{prompt}'")
    assert 0 < api(summary)[0]["check_after_ms"] <= 115000
    with ThreadPoolExecutor(2) as tasks:
        replies = list(tasks.map(lambda token:api("/worker/claim", method="POST", token=token), [owner,other]))
    assert replies.count(None) == 1
    issued = next(item for item in replies if item)
    assert issued["id"] == prompt and issued["prompt"] == "Summarise a synthetic crossing."
    assert sql(f"SELECT prompt IS NULL FROM inference_jobs WHERE id='{prompt}'") == "t"
    sql(f"UPDATE inference_jobs SET expires=now()-interval '1 second' WHERE id='{prompt}'")
    expired=api(summary)[0]
    assert expired["status"] == "running" and expired["queue_state"] == "expired"
    assert not ({"prompt","lease","worker_id","check_after_ms"} & expired.keys())
    assert api("/worker/claim", method="POST", token=other) is None
    assert api(jobs)[0]["status"] == "failed"
    api(jobs+"/"+prompt+"/retry", method="POST", status=409)

    job, old = claim(next_id, version)
    sql("UPDATE inference_jobs SET expires=now()-interval '1 second' WHERE status='running'")
    assert api(summary)[0]["queue_state"] == "expired"
    retry = api("/worker/claim", method="POST", token=other)
    active=api(summary)[0]
    assert active["attempts"] == 2 and 0 < active["check_after_ms"] <= 120000
    assert "queue_state" not in active
    assert job == "/worker/"+retry["id"] and retry["lease"] != old["Job-Lease"]
    api(job+"/heartbeat", method="POST", token=worker, headers=old, status=401)
    api(job+"/complete", dict(result="Recovered"), token=other,
        headers={"Job-Lease": retry["lease"]}, status=204)
    job = claim(next_id, version)
    current = uid()
    send(current, wav_header(52) + b"87654321", previous=next_id)
    cancelled(*job)
    api(jobs, dict(kind="whisper", track="microphone", upload_id=next_id), status=409)
    job = claim(current, version)
    version = publish(version, lines)["version"]
    cancelled(*job)
    api(jobs, dict(kind="whisper", track="microphone", version=version-1), status=409)

    if not remote:
        # The completion already owns the session lock. It must finish before
        # the next edit or be rejected, never be attached to the new revision.
        job, headers = claim(current, version)
        _, edit = serialize("inference_jobs",
            lambda: api(job+"/complete", dict(result="Current"), headers=headers, token=worker, status=204),
            lambda: publish(version, lines))
        assert api(jobs)[0]["version"] == version and edit["version"] == version+1

    if remote:
        # While storage is slow, revocation and deletion must not wait for PUT.
        device = api("/devices", dict(label="Recorder"))
        invite = api(ws+"/invitations", dict(role="editor", campaign_id=cid))
        editor = api("/register", dict(invite, username="editor", password=password))
        for action in ("device", "member", "delete"):
            Bucket.pause = True
            Bucket.started.clear()
            Bucket.resume.clear()
            who = {"device": device, "member": editor}.get(action)
            with ThreadPoolExecutor(1) as pool:
                put = pool.submit(send, uid(), wav_header(52) + b"XXXXXXXX", previous=current,
                                  token=who["token"] if who else admin,
                                  status={"device": 401, "member": 404, "delete": 409}[action])
                try:
                    assert Bucket.started.wait(8)
                    if action == "delete":
                        api(session + f"?base={version}", method="DELETE")
                        version = publish(version+1, lines)["version"]
                    else:
                        route = "/devices/"+device["id"] if action == "device" else ws+"/members/"+editor["user_id"]
                        api(route, method="DELETE", status=204)
                finally:
                    Bucket.resume.set()
                put.result()
            assert api(track) == wav_header(52) + b"87654321"

    # Force a database rollback after writing a physical object.
    failed = uid()
    sql("ALTER TABLE audio_chunks ADD CONSTRAINT synthetic_failure CHECK (false) NOT VALID")
    try:
        send(failed, wav_header(52) + b"ZZZZZZZZ", previous=current, status=500)
    finally:
        sql("ALTER TABLE audio_chunks DROP CONSTRAINT synthetic_failure")
    assert api(track) == wav_header(52) + b"87654321"
    assert sql(f"SELECT count(*) FROM audio_staging WHERE upload_id='{failed}'") == "1"
    assert "invalid: 0" in maintain(clean=True)
    send(failed, wav_header(52) + b"ZZZZZZZZ", previous=current)
    assert sql(f"SELECT count(*) FROM audio_staging WHERE upload_id='{failed}'") == "0"
    assert api(track) == wav_header(52) + b"ZZZZZZZZ"

    if not remote:
        foreign = root/"audio"/"unowned"
        foreign.write_bytes(b"leave alone")
        active = next((root/"audio"/failed).iterdir())
        active.write_bytes(b"changed!")
        assert "invalid: 1" in maintain(success=False)
        active.write_bytes(wav_header(52) + b"ZZZZZZZZ")
        linked = root/"audio"/uid()
        linked.symlink_to(root, target_is_directory=True)
        send(linked.name, wav_header(52) + b"testtest", previous=failed, status=503)
        linked.unlink()
    sql("UPDATE audio_uploads SET updated_at=now()-interval '8 days' WHERE received<size;"
        "UPDATE audio_staging SET touched=now()-interval '8 days'")
    if remote:
        Bucket.refuse_delete = True
        maintain(clean=True, success=False)
        assert int(sql("SELECT count(*) FROM audio_staging")) > 0
        Bucket.refuse_delete = False
    report = maintain(clean=True)
    assert 'staged chunks: 0' in report and 'invalid: 0' in report
    assert api(track) == wav_header(52) + b"ZZZZZZZZ"
    api(track + "/uploads/" + stale, status=410)
    if remote:
        assert len(Bucket.objects) == 4
    else:
        assert foreign.read_bytes() == b"leave alone"
        assert not list((root/"audio"/stale).iterdir())
    # Delete while an object is still being written. The committed intent
    # must outlive the upload and cover superseded and partial recordings.
    leave = ws + "/campaigns/" + cid + "/leave"
    delete = dict(action="delete", confirmation="DELETE")
    if remote:
        Bucket.started.clear()
        Bucket.resume.clear()
        Bucket.pause = True
        with ThreadPoolExecutor(1) as tasks:
            put = tasks.submit(send, uid(), wav_header(52) + b"changing", previous=failed, status=404)
            try:
                assert Bucket.started.wait(5)
                api(leave, delete, status=204)
            finally:
                Bucket.resume.set()
            put.result()
    else:
        send(uid(), wav_header(52) + b"part", previous=failed)
        api(leave, delete, status=204)
    api(track, status=404)
    for _ in range(100):
        if sql("SELECT count(*) FROM deleted_chunks") == "0":
            break
        time.sleep(.02)
    for table in ("sessions", "materials", "revisions", "inference_jobs", "audio_tracks",
                  "audio_uploads", "audio_chunks", "audio_staging", "deleted_chunks"):
        assert sql("SELECT count(*) FROM " + table) == "0", table
    if remote:
        assert not Bucket.objects
    else:
        assert [p for p in (root/"audio").rglob("*") if p.is_file()] == [foreign]
    print("Passed", "S3 test double" if remote else "filesystem", report.strip())


if __name__ == "__main__":
    run(test, storage={})
    with ThreadingHTTPServer(("127.0.0.1", 0), Bucket) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            run(test, storage=dict(PWQ_S3_BUCKET="synthetic", AWS_ALLOW_HTTP="true",
                AWS_ENDPOINT=f"http://127.0.0.1:{server.server_port}", AWS_REGION="us-east-1",
                AWS_ACCESS_KEY_ID="test", AWS_SECRET_ACCESS_KEY="test"))
        finally:
            server.shutdown()
