"""Snapshot lifecycle against a disposable writer and in-memory object service."""
from concurrent.futures import ThreadPoolExecutor
import gzip
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
from pathlib import Path
import secrets
import subprocess
import tempfile
import threading
import time
import urllib.error
import urllib.request

from accounts import api
from media import database, server, uid

billing = secrets.token_hex(24)
storage = secrets.token_hex(24)
objects = {}
hooks = {}
quota = 1000000


class Provider(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def respond(self, status=204, value=b""):
        self.send_response(status)
        self.end_headers()
        self.wfile.write(value if isinstance(value, bytes) else json.dumps(value).encode())

    def key(self):
        assert self.path.startswith("/v1/backups/" + account + "/")
        assert self.headers["Authorization"] == "Bearer " + storage
        return self.path.split("/")[-1]

    def do_GET(self):
        if self.path == "/v1/health":
            assert self.headers["Authorization"] == "Bearer " + billing
            self.respond(200, dict(api=1, status="ok", backups=True))
            return
        key = self.key()
        data = objects[key]
        if hook := hooks.pop("GET", None):
            data = hook(data)
        self.respond(200, data)

    def do_PUT(self):
        key = self.key()
        assert key not in objects and self.headers["Content-Type"] == "application/gzip"
        objects[key] = self.rfile.read(int(self.headers["Content-Length"]))
        self.respond()

    def do_DELETE(self):
        key = self.key()
        if hooks.pop("fail-delete", False):
            self.respond(503)
            return
        objects.pop(key, None)
        self.respond()

    def do_POST(self):
        assert self.path == "/v1/policy"
        assert self.headers["Authorization"] == "Bearer " + billing
        self.respond(200, dict(version=1, revision=time.time_ns(), valid_until="2099-01-01T00:00:00Z",
            tier="Synthetic", rates=[], allowances={"storage.bytes": quota, "campaigns.owned": 4,
            "models.monthly_bytes": 0, "models.monthly_usd_micros": 0},
            capabilities={"developer.api": False, "hosted.mcp": False, "managed.relay": False}))


def wait(check):
    for _ in range(80):
        if check():
            return
        time.sleep(0.1)
    raise AssertionError("Timed out waiting for backup worker")


with tempfile.TemporaryDirectory() as directory, database() as env, ThreadingHTTPServer(("127.0.0.1",0),Provider) as backend:
    root = Path(directory)
    threading.Thread(target=backend.serve_forever,daemon=True).start()

    def sql(statement):
        return subprocess.check_output(["psql","-XqAt","-v","ON_ERROR_STOP=1",env["PWQ_DATABASE_URL"],
                                        "-c",statement], text=True).strip()

    def call(path="", body=None, method=None, expected=200, raw=False, other=None):
        data = json.dumps(body).encode() if body is not None else None
        request = urllib.request.Request(base+"/cloud/backups"+path, data=data, method=method,
            headers={"Authorization":"Bearer "+(other or token), "Content-Type":"application/json"})
        try:
            response=urllib.request.urlopen(request,timeout=10)
        except urllib.error.HTTPError as e:
            response=e
        with response:
            assert response.status==expected, (path,response.status,expected,response.read()[:80])
            if raw:
                return response.read()
            if expected==200:
                return json.load(response)

    sql("CREATE ROLE pwq_runtime LOGIN")
    with server(env) as base:
        user = api(base,"/login",body=dict(username="admin",password=env["PWQ_ADMIN_PASSWORD"]))
        token,account = user["token"],user["user_id"]
        device = api(base,"/devices",token,dict(label="Fixture"))["token"]
        w = api(base,"/workspaces",token)[0]["id"]
        c, source = uid(), uid()
        sql(f"INSERT INTO campaigns VALUES ('{w}','{c}','Test')")
        call(expected=404)

    sql("""
        GRANT USAGE ON SCHEMA public TO pwq_runtime;
        GRANT SELECT,INSERT,UPDATE,DELETE ON ALL TABLES IN SCHEMA public TO pwq_runtime;
        GRANT USAGE ON ALL SEQUENCES IN SCHEMA public TO pwq_runtime;
        REVOKE INSERT,UPDATE,DELETE ON schema_versions, media_probe, recording_default, recording_limits FROM pwq_runtime;
        GRANT EXECUTE ON FUNCTION initial_recording_limit() TO pwq_runtime;
        GRANT INSERT(workspace_id, owner_limit), UPDATE(owner_limit) ON recording_limits TO pwq_runtime;
        REVOKE UPDATE,DELETE ON workspace_audit,game_notices FROM pwq_runtime;
        SELECT pwq_enable_policy();
    """)
    assert sql("SELECT has_column_privilege('pwq_runtime','pwq_backups.objects','size','UPDATE')")=="f"
    assert sql("SELECT has_table_privilege('pwq_runtime','pwq_policy.accounts','UPDATE')")=="f"
    (root/"storage").write_text(storage)
    (root/"billing").write_text(billing)
    (root/"plugin.yaml").write_text("""
apiVersion: plugins.pwq.app/v1
kind: Plugin
metadata: {id: sample, name: Example, version: 1.1.0, publisher: PWQ}
runtime: {type: service}
provides: [entitlements, backups]
permissions: [accounts.identity.read, backups.store]
""")
    registry = root/"registry.yaml"
    registry.write_text(f"""
directory: {root}
providers: {{entitlements: sample}}
installed:
  - id: sample
    enabled: true
    required: true
    grants: [accounts.identity.read, backups.store]
    manifest: plugin.yaml
    service:
      endpoint: http://127.0.0.1:{backend.server_port}
      credentials_file: {root}/billing
      backup_credentials_file: {root}/storage
""")
    runtime=dict(env,PWQ_PLUGIN_REGISTRY=str(registry),PWQ_SCHEMA_MODE="verify",
                 PWQ_DATABASE_URL=env["PWQ_DATABASE_URL"].replace("test@", "pwq_runtime@"))
    del runtime["PWQ_ADMIN_PASSWORD"]
    with server(runtime) as base:
        assert api(base,"/capabilities",token)["tier"]=="Synthetic"
        create = "/" + w + "/" + c
        call(other=device, expected=403)
        assert call(create,{}) == {"id": None}
        note = json.dumps(dict(title="Bay", text="Lantern", secrets=["hidden details"], citations=["secret"]))
        sql(f"""INSERT INTO materials(workspace_id,campaign_id,id,author,kind,visibility,recipients,body,version)
              VALUES('{w}','{c}','{source}','{account}','knowledge','campaign','{{}}','{note}',1)""")
        def usage():
            return int(sql(f"SELECT bytes FROM pwq_policy.accounts WHERE id='{account}'"))
        start = usage()
        assert sql("SELECT count(*) FROM pwq_backups.backup_work")=="1"
        quota = start + 1
        api(base,"/capabilities",token)
        call(create,{},expected=409)
        assert not objects
        quota = 1000000
        api(base,"/capabilities",token)
        key = call(create,{})["id"]
        path = "/"+key
        assert call(create,{})["id"] == key
        assert len(objects)==1 and usage()==start+len(objects[key])
        assert call(path,raw=True)==objects[key]
        doc, = json.loads(gzip.decompress(objects[key]))["documents"]
        assert doc["body"]=={"title":"Bay","text":"Lantern"}
        preview=call(path+"/preview")
        digest=hashlib.sha256(objects[key]).hexdigest()
        assert preview["digest"]==digest and preview["visibility"]=="private"
        request=dict(digest=digest,documents=[source],confirm=True)
        restore=path+"/restore"
        call(restore,dict(request,confirm=False),expected=400)
        call(restore,dict(request,digest="a"*64),expected=409)
        call(restore,dict(request,documents=[source,uid()]),expected=400)
        assert sql("SELECT count(*) FROM materials")=="1"

        def revoke(data):
            sql(f"""INSERT INTO campaign_access VALUES ('{w}','{c}','{account}',gen_random_uuid(),
                  NULL,NULL,true,true,false,true,true)""")
            return data
        hooks["GET"]=revoke
        call(restore, request,expected=403)
        call(path,expected=403)
        call(create,{},expected=403)
        assert sql("SELECT count(*) FROM materials")=="1"
        sql("DELETE FROM campaign_access")
        with ThreadPoolExecutor(max_workers=2) as pool:
            a,b = pool.map(lambda _:call(restore,request)["copies"][0],range(2))
        assert a["id"]==b["id"]!=source and a["created"]!=b["created"]
        copy=json.loads(sql(f"""SELECT jsonb_build_array(visibility,recipients,inherit_access,allow_clone,body)
                            FROM materials WHERE id='{a["id"]}'"""))
        assert copy==["private",[],False,False,dict(title="Bay",text="Lantern",status="unverified")]
        hooks["GET"]=lambda data: b"x"+data[1:]
        call(path,expected=502)
        def revise(data):
            sql(f"UPDATE materials SET version=version+1 WHERE id='{source}'")
            return data
        hooks["GET"]=revise
        call(create,{},expected=409)
        assert len(call())==1 and len(objects)==2
        hooks["GET"]=lambda data: b"x"+data[1:]
        call(create,{},expected=502)
        assert len(call())==1 and len(objects)==3
        call(create,{},expected=409)
        before=usage()
        hooks["fail-delete"]=True
        call(path,method="DELETE",expected=503)
        assert usage()==before and not call() and key in objects
        sql("UPDATE pwq_backups.backup_retirements SET retry_at=now(); UPDATE pwq_backups.objects SET created=now()-interval '2 hours'")
    with server(runtime) as base:
        wait(lambda: not objects and sql("SELECT count(*) FROM pwq_backups.objects")=="0")
        assert sql("SELECT count(*) FROM pwq_backups.restore_receipts")=="0"
        assert usage()==int(sql("SELECT sum(octet_length(body::text)) FROM materials"))
        sql("UPDATE pwq_backups.backup_work SET due=now()")
    with server(runtime) as base:
        wait(lambda: len(objects)==1 and sql("SELECT count(*) FROM pwq_backups.backup_work")=="0")
        assert len(call())==1
        call("/"+call()[0]["id"],method="DELETE")
        assert not objects
    backend.shutdown()

print("Verified private snapshot reuse, quota, post-read grants, concurrent recovery and retirement")
