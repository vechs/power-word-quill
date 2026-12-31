"""Synthetic end-to-end tests for recording storage and delegated jobs."""
import contextlib
import io
import json
import os
import pathlib
import secrets
import statistics
import subprocess
import tempfile
import threading
import time
import urllib.error
import urllib.request
import uuid
import wave
from http.server import BaseHTTPRequestHandler, HTTPServer


def wav_header(total):
    """16 kHz mono PCM header for synthetic resumable uploads."""
    import struct
    return struct.pack("<4sI8sIHHIIHH4sI", b"RIFF", total - 8, b"WAVEfmt ", 16,
                       1, 1, 16000, 32000, 2, 16, b"data", total - 44)


def uid():
    return str(uuid.uuid4())


class Model(BaseHTTPRequestHandler):
    """Local synthetic Ollama-compatible responder."""

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        assert body == {"model": "test", "prompt": "Summarise the crossing.", "stream": False,
                        "options": {"num_ctx": 32768, "num_predict": 4096}}
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b'{"response":"The ferry docked."}')

    def log_message(self, *args):
        pass


def test(base, password):
    auth = None

    def call(path, method="GET", data=None, status=200, headers=None, token=None, size_only=False):
        fields = dict(headers or {})
        if token or auth:
            fields["Authorization"] = "Bearer " + (token or auth)
        if isinstance(data, dict):
            fields["Content-Type"] = "application/json"
            data = json.dumps(data).encode()
        req = urllib.request.Request(base + "/api/v1" + path, data=data,
                                     headers=fields, method=method)
        try:
            response = urllib.request.urlopen(req, timeout=15)
        except urllib.error.HTTPError as error:
            response = error
        with response:
            assert response.status == status, (method, path, response.status)
            payload = response.read()
            if size_only:
                return len(payload)
            if payload and response.headers.get_content_type() == "application/json":
                return json.loads(payload)
            return payload

    auth = call("/login", "POST", {"username": "admin", "password": password})["token"]
    ws = "/workspaces/" + call("/workspaces")[0]["id"]
    cid, sid = uid(), uid()
    call(ws + "/publish", "PUT", {
        "campaign_id": cid, "id": sid, "campaign": "Harbour", "name": "Voyage",
        "live": False, "revision": "1", "operation_id": uid(), "base": 0,
        "references": [], "lines": [],
    })
    session = ws + "/sessions/" + cid + "/" + sid
    track = session + "/audio/microphone"
    audio = io.BytesIO()
    with wave.open(audio, "wb") as recording:
        recording.setparams((1, 2, 16000, 0, "NONE", "NONE"))
        recording.writeframes(bytes(64000))
    blob = audio.getvalue()
    split = len(blob) // 2
    upload = uid()
    info = track + "/uploads/" + upload

    def put(start, chunk, status=200):
        return call(track, "PUT", chunk, status, {
            "Upload-Id": upload, "Content-Type": "audio/wav",
            "Content-Range": f"bytes {start}-{start+len(chunk)-1}/{len(blob)}",
        })

    put(0, bytes(split), 415)
    call(info, status=404)
    assert put(0, blob[:split])["offset"] == split
    call(track, status=404)
    assert not call(info)["complete"]
    put(0, bytes(split), 409)
    assert put(0, blob[:split])["offset"] == split
    put(split + 1, blob[split+1:], 409)
    assert put(split, blob[split:])["complete"]
    assert call(info)["complete"]
    track_info = call(session + "/audio")[0]
    assert track_info["size"] == len(blob) and "peaks" not in track_info
    assert call(session + "/audio?overview=true")[0]["peaks"] == "00" * 1024
    assert call(track) == blob
    call(track, "HEAD")
    assert call(track, status=206, headers={"Range": f"bytes={split-3}-{split+2}"}) == blob[split-3:split+3]
    call(track, status=416, headers={"Range": "bytes=9999999-"})

    # Browser playback never puts the account token in a URL or an audio element.
    listen = urllib.request.Request(base + "/api/v1" + track + "/listen", method="POST",
                                    headers={"Authorization": "Bearer " + auth})
    with urllib.request.urlopen(listen) as response:
        cookie = response.headers["Set-Cookie"].split(";")[0]
    auth, original = None, auth
    assert call(track, status=206, headers={"Cookie": cookie, "Range": "bytes=0-11"}) == blob[:12]
    call(session, headers={"Cookie": cookie}, status=401)
    auth = original

    workers, jobs = ws + "/workers", session + "/jobs"
    def register(capabilities):
        return call(workers, "POST", {"name": "Local", "capabilities": capabilities})

    offers = jobs+"?summary=true&availability=true&preflight=true"
    assert call(offers) == {"offers":[]}
    advertised = register(["whisper"])
    for _ in range(2):
        assert call("/worker/claim", "POST", token=advertised["token"], headers={
            "PWQ-Compute":"gpu","PWQ-Models":"turbo,llm,diarisation"}) is None
        assert call(offers) == {"offers":[{"kind":"whisper", "model":"turbo",
                                           "compute":"gpu","diarise":True}]}
    call(workers + "/" + advertised["id"], "DELETE", status=204)
    assert call(offers) == {"offers":[]}
    worker = register(["rewhisper"])
    key = worker["token"]
    call(track, token=key, status=401)
    call(jobs, "POST", {"kind": "rewhisper", "track": "microphone"})
    lease = call("/worker/claim", "POST", token=key)
    assert call("/worker/claim", "POST", token=key) is None
    assert call(offers) == {"offers":[{"kind":"rewhisper","model":"default",
                                      "compute":None,"diarise":False}]}
    job = "/worker/" + lease["id"]
    headers = {"Job-Lease": lease["lease"]}
    assert call(job + "/audio", token=key, headers=headers) == blob
    call(job + "/heartbeat", "POST", token=key, headers=headers, status=204)
    call(workers + "/" + worker["id"], "DELETE", status=204)
    call(job + "/complete", "POST", {"result": "late"}, token=key, headers=headers, status=401)
    assert call(jobs)[0]["status"] == "cancelled"

    def run(worker, **config):
        env = {k: v for k, v in os.environ.items() if not k.startswith(("PWQ_LLM_", "PWQ_OPENAI_", "PWQ_OLLAMA_"))}
        env.update(PWQ_SERVER_URL=base, PWQ_WORKER_TOKEN=worker["token"], **config)
        subprocess.run(["quill_worker", "--once"], check=True, env=env, timeout=90)
        assert call(jobs)[0]["status"] == "completed"

    call(jobs, "POST", {"kind": "llm", "prompt": "Summarise the crossing."})
    with HTTPServer(("127.0.0.1", 0), Model) as model:
        threading.Thread(target=model.serve_forever, daemon=True).start()
        try:
            run(register(["llm"]), PWQ_OLLAMA_URL=f"http://127.0.0.1:{model.server_port}/api/generate",
                PWQ_OLLAMA_MODEL="test")
            assert call(jobs)[0]["result"] == "The ferry docked."
            assert call(jobs+"?speech=true") == []
            llm = call(jobs+"?summary=true")[0]
            assert llm["kind"] == "llm" and "result" not in llm
            panel = call(jobs+"?summary=true&availability=true")
            assert panel["jobs"][0] == llm and "llm" in panel["recent"]
            assert set(panel) == {"jobs", "recent"}
            assert call(jobs+"/"+llm["id"]+"?result=true")["result"] == "The ferry docked."
        finally:
            model.shutdown()
    # A worker cannot attach timing for an unrelated upload. Plain-text
    # completions from earlier workers must remain valid on the same lease.
    worker = register(["whisper", "rewhisper"])
    key = worker["token"]
    call(jobs, "POST", {"kind": "whisper", "track": "microphone"})
    lease = call("/worker/claim", "POST", token=key)
    job = "/worker/" + lease["id"]
    assert lease["speech_version"] == 1
    headers = {"Job-Lease": lease["lease"]}
    result = {"result": "Ferry", "speech": {"upload_id": uid(), "segments": [
        {"start_ms": 20, "end_ms": 650, "text": "Ferry", "words": []}]}}
    call(job + "/complete", "POST", result, token=key, headers=headers, status=400)
    assert not lease["diarise"]
    result["speech"]["upload_id"] = upload
    result["speech"]["segments"][0]["speaker_number"] = 1
    call(job + "/complete", "POST", result, token=key, headers=headers, status=400)
    call(jobs, "POST", {"kind": "llm", "prompt": "Test", "diarise": True}, status=400)
    call(job + "/complete", "POST", {"result": "Ferry"}, token=key, headers=headers, status=204)
    assert not call(jobs)[0]["has_speech"]
    call(jobs + "/" + lease["id"], status=404)
    assert call(jobs + "/" + lease["id"]+"?result=true")["result"] == "Ferry"

    queued = call(jobs, "POST", {"kind": "whisper", "track": "microphone"})
    control = jobs + "/" + queued["id"]
    assert call(jobs)[0]["estimate_seconds"] >= 1
    call(control+"?result=true",status=404)
    assert call(jobs+"?summary=true")[0]["estimate_seconds"] >= 1
    lease = call("/worker/claim", "POST", token=key)
    job = "/worker/" + lease["id"]
    headers = {"Job-Lease": lease["lease"]}
    assert call(jobs)[0]["phase"] == "downloading"
    call(job + "/heartbeat", "POST", token=key, headers={**headers, "Job-Phase": "body"}, status=400)
    call(job + "/heartbeat", "POST", token=key, headers={**headers, "Job-Phase": "preparing"}, status=204)
    assert call(jobs)[0]["phase"] == "preparing"
    call(control+"/cancel", "POST", status=204)
    assert call(jobs)[0]["status"] == "cancelled"
    call(control+"/retry", "POST", status=204)
    call(control+"/retry", "POST", status=409)
    assert call(jobs)[0]["status"] == "queued"
    replacement = call("/worker/claim", "POST", token=key)
    assert lease["lease"] != replacement["lease"]
    call(job + "/complete", "POST", {"result": "late"}, token=key, headers=headers, status=401)
    call(job + "/complete", "POST", {"result": None}, token=key,
         headers={"Job-Lease": replacement["lease"]}, status=204)
    assert call(jobs)[0]["status"] == "failed"

    def claim_clip(source, token):
        queue = source + "/jobs"
        scoped = call(queue, "POST", {"kind": "whisper", "track": "microphone",
                                      "start_ms": 1000, "end_ms": 1900})
        clip = call("/worker/claim", "POST", token=token,
                    headers={"PWQ-Compute": "cpu", "PWQ-Models": "whisper"})
        assert clip["id"] == scoped["id"]
        return ("/worker/" + clip["id"] + "/audio", {"Job-Lease": clip["lease"]},
                queue + "/" + clip["id"] + "/cancel")

    # Exercise the actual worker process with a deterministic decoder.
    with tempfile.TemporaryDirectory() as tools:
        decoder = pathlib.Path(tools) / "decoder"
        decoder.write_text("""#!/usr/bin/env python3
import json, pathlib, sys
args = sys.argv
assert "-ojf" in args and "-otxt" in args and args[args.index("-l")+1] == "en"
stem = pathlib.Path(args[args.index("-of")+1])
stem.with_suffix(".txt").write_text(" Ferry")
stem.with_suffix(".json").write_text(json.dumps({
    "params": {"model": "/private/path"},
    "transcription": [{"text": " Ferry", "offsets": {"from": 20, "to": 650},
        "tokens": [{"text": " Ferry", "offsets": {"from": 25, "to": 625}, "p": 0.6}]}]
}))
""")
        decoder.chmod(0o700)
        # Original upload is already mono 16 kHz WAV. Keep CI independent of FFmpeg.
        convert = pathlib.Path(tools) / "convert"
        convert.write_text("""#!/usr/bin/env python3
import shutil, sys
if "-ss" in sys.argv:
    assert sys.argv[sys.argv.index("-ss")+1] == "1000ms"
    assert sys.argv[sys.argv.index("-t")+1] == "900ms"
shutil.copyfile(sys.argv[sys.argv.index("-i")+1], sys.argv[-1])
""")
        convert.chmod(0o700)
        # Merely installing a diariser should not grant consent to invoke it.
        diariser = pathlib.Path(tools) / "diariser"
        diariser.write_text("""#!/usr/bin/env python3
import json, pathlib, sys, os
assert "PWQ_WORKER_TOKEN" not in os.environ and "PWQ_SERVER_URL" not in os.environ
assert pathlib.Path(sys.argv[1]).read_bytes()[:4] == b"RIFF"
pathlib.Path(__file__).with_suffix(".called").touch()
pathlib.Path(sys.argv[2]).write_text(json.dumps([dict(start_ms=0,end_ms=650,speaker_number=3)]))
""")
        diariser.chmod(0o700)
        for kind in ("whisper", "rewhisper"):
            queued = call(jobs, "POST", {"kind": kind, "track": "microphone"})
            run(worker, PWQ_WHISPER_MODEL="test", PWQ_WHISPER_CLI=str(decoder), PWQ_FFMPEG=str(convert),
                PWQ_DIARISER=str(diariser))
            assert not diariser.with_suffix(".called").exists()
            item = call(jobs)[0]
            assert item["has_speech"] and "segments" not in item
            metadata = call(jobs+"?speech=true")
            assert metadata[0]["id"] == queued["id"]
            assert all(j["has_speech"] and j["upload_id"] == upload and j["status"] == "completed"
                       and not {"result", "segments", "prompt"}.intersection(j) for j in metadata)
            review = jobs + "/" + queued["id"]
            call(review, token=key, status=401)
            detail = call(review)
            assert detail["upload_id"] == upload and detail["current_audio"]
            assert detail["version"] == queued["version"]
            assert detail["segments"] == [{"text": "Ferry", "start_ms": 20, "end_ms": 650,
                "words": [{"text": "Ferry", "start_ms": 25, "end_ms": 625, "confidence": 0.6}]}]
            assert call(track + "?upload_id=" + upload) == blob
            assert not call(session)["lines"]

        # Future jobs wait, and old or incompatible workers must never claim ranges.
        speech = {"kind": "whisper", "track": "microphone"}
        # Lease scope is enforced on the server even when the worker ignores
        # the clip, attempts a full fallback or resumes outside its window.
        audio_path, proof, cancel = claim_clip(session, key)

        def request_range(bounds, status=206):
            return call(audio_path, headers={**proof, "Range": "bytes=" + bounds},
                        token=key, status=status)

        assert request_range("0-43") == blob[:44]
        assert request_range("32044-60843") == blob[32044:60844]
        assert request_range("32045-60843") == blob[32045:60844]
        for bounds in ["0-44", "0-", "32043-60843", "32044-60844", "32044-", "-1"]:
            request_range(bounds, 403)
        for method in ("GET", "HEAD"):
            call(audio_path, method, headers=proof, token=key, status=403)
        call(cancel, "POST", status=204)
        request_range("0-43", 401)
        request_range("32044-60843", 401)
        call(audio_path, headers=proof, token=key, status=401)

        for invalid in [{"model": "/tmp/model"}, {"start_ms": 50}, {"start_ms": 50, "end_ms": 40},
                        {"compute": "remote"}, {"kind": "llm", "prompt": "test", "model": "small"}]:
            call(jobs, "POST", {**speech, **invalid}, status=400)
        later = int(time.time()*1000) + 3600000
        planned = call(jobs, "POST", {**speech, "not_before_ms": later})
        assert call(jobs)[0]["not_before_ms"] == later
        assert call("/worker/claim", "POST", token=key) is None
        call(jobs + "/" + planned["id"], "DELETE", status=204)
        call(jobs, "POST", {**speech, "model": "turbo", "compute": "gpu", "start_ms": 1000, "end_ms": 1900})
        for offered in [{}, {"PWQ-Compute": "cpu", "PWQ-Models": "turbo"},
                        {"PWQ-Compute": "gpu", "PWQ-Models": "large"}]:
            assert call("/worker/claim", "POST", token=key, headers=offered) is None
        run(worker, PWQ_WHISPER_TURBO_MODEL="turbo-test", PWQ_WORKER_GPU="1",
            PWQ_WHISPER_CLI=str(decoder), PWQ_FFMPEG=str(convert))
        item = call(jobs)[0]
        assert item["compute"] == "gpu" and item["model"] == "turbo"
        segment = call(jobs+"/"+item["id"])["segments"][0]
        assert (segment["start_ms"],segment["end_ms"]) == (1020,1650)
        assert segment["words"][0]["start_ms"] == 1025

        # Request-specific consent, model and hardware must all match.
        queued = call(jobs, "POST", dict(**speech, diarise=True, start_ms=1000, end_ms=1900))
        for models in ["whisper", "diarisation,medium"]:
            assert call("/worker/claim", "POST", token=key, headers={
                "PWQ-Compute": "cpu", "PWQ-Models": models}) is None
        run(worker, PWQ_WHISPER_MODEL="test", PWQ_WHISPER_CLI=str(decoder), PWQ_FFMPEG=str(convert),
            PWQ_DIARISER=str(diariser))
        assert diariser.with_suffix(".called").is_file()
        assert call(jobs+"?summary=true")[0]["diarise"]
        segment = call(jobs+"/"+queued["id"])["segments"][0]
        assert segment["speaker_number"] == 3 and segment["start_ms"] == 1020
        assert not call(session)["lines"]

    if os.environ.get("PWQ_WHISPER_MODEL"):
        worker = register(["whisper", "rewhisper"])
        for kind in ("whisper", "rewhisper"):
            call(jobs, "POST", {"kind": kind, "track": "microphone"})
            run(worker)
            print(kind, "completed")
    # Hold the browser connection past the server's five-second permission
    # check. Fill the socket first so some chunks are fetched after the wait.
    previous, upload = upload, uid()
    part = bytes(1024 * 1024)
    size = 16 * len(part)
    for start in range(0, size, len(part)):
        call(track, "PUT", part if start else wav_header(size) + part[44:], headers={
            "Upload-Id": upload, "Content-Type": "audio/wav", "If-Match": f'"{previous}"',
            "Content-Range": f"bytes {start}-{start+len(part)-1}/{size}",
        })
    call(control+"/retry", "POST", status=409)
    assert not call(review)["current_audio"]
    assert not call(jobs+"?speech=true")
    call(track + "?upload_id=" + previous, status=412, headers={"Range": "bytes=0-11"})
    call(review, "DELETE", status=204)
    call(review, status=404)
    playback = urllib.request.Request(base + "/api/v1" + track, headers={"Cookie": cookie})
    with urllib.request.urlopen(playback, timeout=15) as stream:
        assert stream.read(1) == b"R"
        time.sleep(5.2)
        assert sum(len(data) for data in iter(lambda: stream.read(len(part)), b"")) == size - 1
    # A draft from reviewed worker speech must still match that job and
    # exact track when saved. Other editors cannot use the requester's job.
    row = dict(id=uid(), speaker="Alex", text="The fairy", time="12:00", source="Microphone",
               recording_offset_ms=200, duration_ms=650, tag="ic", notes=[])
    sid = uid()
    call(ws+"/publish","PUT",dict(id=sid,campaign_id=cid,campaign="Harbour",name="Review",
         live=False, revision="1", operation_id=uid(),base=0,references=[],lines=[row]))
    session = ws+"/sessions/"+cid+"/"+sid
    track = session+"/audio/microphone"
    upload = uid()
    put(0,blob)
    reviewer = register(["whisper"])["token"]

    def propose(count=1):
        call(session+"/jobs","POST",dict(kind="whisper",track="microphone"))
        job = call("/worker/claim","POST",token=reviewer)
        lines = [dict(start_ms=205,end_ms=850,text="The ferry",words=[])]
        for i in range(1, count):
            lines.append(dict(start_ms=4000*i, end_ms=4000*i+3500,
                              text="The ferryman waits below the old stone arch by the river.", words=[]))
        patch = dict(result=" ".join(line["text"] for line in lines),
                     speech=dict(upload_id=upload,segments=lines))
        call("/worker/"+job["id"]+"/complete","POST",patch,headers={"Job-Lease":job["lease"]},
             token=reviewer,status=204)
        return dict(base=call(session)["version"],operation_id=uid(),job_id=job["id"],track="microphone",
                    upload_id=upload,changes=[dict(id=row["id"],text="The ferry")])

    submit = session+"/edit/speech"
    draft = propose()
    assert call(session)["lines"] == [row]
    for bad in [dict(job_id=uid()),dict(upload_id=uid()),dict(track="mixed")]:
        call(submit,"POST",{**draft,**bad},status=412)
    invitation=call(ws+"/invitations","POST",dict(role="editor",campaign_id=cid))
    editor=call("/register","POST",dict(invitation,username="guest",password=password))["token"]
    current = session+"/jobs?speech=true"
    assert call(current,token=editor) == []
    results = session+"/jobs/"+draft["job_id"]+"?result=true"
    assert call(session+"/jobs?summary=true",token=editor) == []
    call(results,token=editor,status=404)
    call(results,token=reviewer,status=401)
    text = call(results)
    assert text["result"] == "The ferry" and "segments" not in text and text["upload_id"] == upload
    assert all("result" not in job and "segments" not in job for job in call(session+"/jobs?summary=true"))
    call(current,token=reviewer,status=401)
    call(submit,"POST",draft,token=editor,status=412)
    stale = propose()
    assert call(submit,"POST",draft) == {"version":2}
    assert call(submit,"POST",draft) == {"version":2}
    assert call(session)["lines"] == [dict(row,text="The ferry")]
    call(submit,"POST",stale,status=409)
    assert not call(current)

    obsolete = propose()
    previous,upload = upload, uid()
    call(track,"PUT",blob,headers={"Upload-Id":upload, "Content-Type":"audio/wav",
        "Content-Range":f"bytes 0-{len(blob)-1}/{len(blob)}", "If-Match":f'"{previous}"'})
    call(submit,"POST",obsolete,status=412)
    removed = propose()
    call(session+"/jobs/"+removed["job_id"],"DELETE",status=204)
    call(submit,"POST",removed,status=412)
    assert call(session)["version"] == 2
    assert not call(current)
    # Pass only this fixture's disposable login through stdin, never argv.
    call(session+"/edit","POST",dict(base=2,operation_id=uid(),
         changes=[dict(id=row["id"],text=row["text"])]))
    propose()
    subprocess.run(["node",pathlib.Path(__file__).with_name("editor-client.mjs")],
        input=json.dumps(dict(base=base,token=auth,workspace=ws.split("/")[-1],
                              campaign=cid,session=sid,upload=upload)),
        check=True,text=True,timeout=45)
    assert call(session)["version"] == 6
    assert not call(current)
    if os.environ.get("PWQ_PROFILE_JOB_LIST") == "1":
        # Synthetic output size only. Neither decoding nor playback takes place.
        for _ in range(25):
            propose(3600)
        assert len(call(current)) == 25
        def measure(path):
            durations = []
            for _ in range(5):
                start = time.perf_counter()
                length = call(path,size_only=True)
                durations.append(1000*(time.perf_counter()-start))
            return {"bytes": length, "median_ms": round(statistics.median(durations),2)}
        history, summary = measure(session+"/jobs"), measure(current)
        jobs_panel = measure(session+"/jobs?summary=true")
        assert max(summary["bytes"],jobs_panel["bytes"]) < history["bytes"]
        print("25 jobs, 3600 segments each", {"history": history, "speech": summary, "jobs":jobs_panel})
    # Detect PCM independently of chunking, without treating other WAV
    # encodings or compressed uploads as byte-addressable samples.
    helper = register(["whisper"])
    key = helper["token"]
    for mime, data, restricted in [
        ("audio/wav", blob, True),
        ("audio/wav", blob[:24] + bytes.fromhex("401f0000803e0000") + blob[32:], False),
        ("audio/mpeg", bytes.fromhex("fffb9000") + bytes(1020), False),
    ]:
        previous, upload = upload, uid()
        for start, end in ((0, 28), (28, len(data))):
            call(track, "PUT", data[start:end], headers={
                "Upload-Id": upload, "Content-Type": mime, "If-Match": f'"{previous}"',
                "Content-Range": f"bytes {start}-{end-1}/{len(data)}",
            })
        audio_path, proof, cancel = claim_clip(session, key)
        assert call(audio_path, headers={**proof, "Range": "bytes=0-43"},
                    token=key, status=206) == data[:44]
        if restricted:
            call(audio_path, headers=proof, token=key, status=403)
        else:
            assert call(audio_path, headers=proof, token=key) == data
        call(cancel, "POST", status=204)
    print("Resumable recording, range playback, scoped leases, revocation and inference passed")


@contextlib.contextmanager
def database():
    with tempfile.TemporaryDirectory() as root:
        pg = pathlib.Path(root) / "postgres"
        subprocess.run(["initdb", "-D", pg, "-A", "trust", "-U", "test"], check=True,
                       stdout=subprocess.DEVNULL)
        subprocess.run(["pg_ctl", "-D", pg, "-l", str(pg / "log"), "-o",
                        f"-c listen_addresses='' -k '{root}'", "start"], check=True)
        try:
            password = secrets.token_hex(18)
            env = {k: v for k, v in os.environ.items() if not k.startswith("PWQ_")}
            env.update(PWQ_DATABASE_URL=f"postgresql://test@localhost/postgres?host={root}",
                       PWQ_LISTEN="127.0.0.1:0", PWQ_MEDIA_DIR=root + "/media",
                       PWQ_ADMIN_PASSWORD=password)
            yield env
        finally:
            subprocess.run(["pg_ctl", "-D", pg, "stop", "-m", "fast"], check=True)


@contextlib.contextmanager
def server(env, *args):
    with subprocess.Popen(["quill_server", *args], env=env, stdout=subprocess.PIPE, text=True) as host:
        try:
            address = host.stdout.readline().strip().split()[-1]
            assert address.startswith("127.0.0.1:")
            yield "http://" + address
        finally:
            host.terminate()


def run(test, *, storage=None):
    with database() as env:
        if storage is not None:
            env.update(storage)
        with server(env) as base:
            if storage is None:
                test(base, env["PWQ_ADMIN_PASSWORD"])
            else:
                test(base, env["PWQ_ADMIN_PASSWORD"], env)


if __name__ == "__main__":
    run(test)
