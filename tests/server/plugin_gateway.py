"""Hosted document and API checks with a disposable provider and no client credentials at the service."""
from concurrent.futures import ThreadPoolExecutor
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import hashlib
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


secret = secrets.token_urlsafe(32)


class Provider(BaseHTTPRequestHandler):
    allow_api = True

    def log_message(self, *args):
        pass

    def reply(self, value):
        assert self.headers["Authorization"] == "Bearer " + secret
        self.send_response(200)
        self.end_headers()
        self.wfile.write(json.dumps(value).encode())

    def do_GET(self):
        assert self.path == "/v1/health"
        self.reply({"status": "ok", "api": 1})

    def do_POST(self):
        assert self.path == "/v1/policy"
        request = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        assert set(request) == {"account"}
        self.reply(dict(version=1, revision=time.time_ns(), valid_until="2099-01-01T00:00:00Z",
                        tier="Test", rates=[], allowances={"campaigns.owned": 2, "storage.bytes": 1000000,
                        "api.calls_per_minute": 100, "models.monthly_bytes": 0, "models.monthly_usd_micros": 0},
                        capabilities={"developer.api": self.allow_api, "hosted.mcp": True, "managed.relay": False}))


def cloud(base, path, bearer, body=None, status=200, method=None):
    req = urllib.request.Request(base + "/cloud/" + path, json.dumps(body).encode() if body is not None else None,
                                 {"Authorization": "Bearer " + bearer, "Content-Type": "application/json"}, method=method)
    try:
        response = urllib.request.urlopen(req, timeout=10)
    except urllib.error.HTTPError as error:
        response = error
    with response:
        if status is None:
            return response.status
        assert response.status == status, (path, response.status, status)
        if status == 200:
            assert "no-store" in response.headers["Cache-Control"]
            return json.load(response)


with database() as env, tempfile.TemporaryDirectory() as root, ThreadingHTTPServer(("127.0.0.1", 0), Provider) as service:
    def sql(statement):
        return subprocess.check_output(["psql", "-XqAt", "-v", "ON_ERROR_STOP=1", env["PWQ_DATABASE_URL"],
                                        "-c", statement], text=True).strip()

    sql("CREATE ROLE pwq_runtime LOGIN")
    with server(env) as base:
        login = api(base, "/login", body=dict(username="admin", password=env["PWQ_ADMIN_PASSWORD"]))
        token, payer = login["token"], login["user_id"]
        w = api(base, "/workspaces", token)[0]["id"]
        device = api(base, "/devices", token, dict(label="Fixture"))["token"]
        cloud(base, "grants", token, status=404)
    c, note, other, player, session = [uid() for _ in range(5)]
    sql(f"""
        GRANT SELECT,INSERT,UPDATE,DELETE ON ALL TABLES IN SCHEMA public TO pwq_runtime;
        GRANT USAGE ON ALL SEQUENCES IN SCHEMA public TO pwq_runtime;
        INSERT INTO campaigns VALUES ('{w}','{c}','Temporary');
        INSERT INTO users(id,username,password_hash) VALUES ('{player}','synthetic','inert');
        INSERT INTO memberships(workspace_id,user_id,role) VALUES ('{w}','{player}','player');
        INSERT INTO sessions(workspace_id,campaign_id,id,body,version,summary)
            VALUES ('{w}','{c}','{session}','{{"secret":"hidden"}}',2,'{{"name":"Lantern","live":false}}');
        INSERT INTO materials(workspace_id,campaign_id,id,author,kind,visibility,recipients,body,version,allow_clone)
            VALUES ('{w}','{c}','{note}','{player}','note','gm','{{}}','{{"title":"Fog","text":"灯","secrets":["hidden"]}}',1,true),
                   ('{w}','{c}','{other}','{player}','note','private','{{}}','{{"title":"private","text":"hidden"}}',1,true);
        SELECT pwq_enable_policy();
    """)
    path = Path(root)
    (path/"key").write_text(secret)
    (path/"manifest.yaml").write_text("""
apiVersion: plugins.pwq.app/v1
kind: Plugin
metadata: {id: sample, name: Synthetic, version: 1.0.0, publisher: Tests}
runtime: {type: service}
provides: [entitlements, gateway]
permissions: [accounts.identity.read]
""")
    (path/"registry.yaml").write_text(f"""
directory: {path}
providers: {{entitlements: sample}}
installed:
  - id: sample
    manifest: manifest.yaml
    enabled: true
    required: true
    grants: [accounts.identity.read]
    service:
      endpoint: http://127.0.0.1:{service.server_port}
      credentials_file: {path}/key
""")
    runtime = dict(env, PWQ_DATABASE_URL=env["PWQ_DATABASE_URL"].replace("test@", "pwq_runtime@"),
                   PWQ_SCHEMA_MODE="verify", PWQ_PLUGIN_REGISTRY=str(path/"registry.yaml"))
    del runtime["PWQ_ADMIN_PASSWORD"]
    threading.Thread(target=service.serve_forever, daemon=True).start()
    with server(runtime) as base, server(runtime) as replica:
        assert api(base, "/capabilities", token)["capabilities"]["developer_api"]
        spec = dict(workspace=w, campaign=c, audience="api", scopes=["notes:read"])
        cloud(base, "grants", device, spec, 401)
        cloud(base, "grants", token, dict(spec, scopes=["all"]), 400)
        cloud(base, "grants", token, dict(spec, campaign=uid()), 403)
        grant = cloud(base, "grants", token, spec)
        key = grant["token"]
        mcp = cloud(replica, "grants", token, dict(spec, audience="mcp"))["token"]
        listing = cloud(base, "grants", token)
        assert len(listing) == 2 and all("token" not in row and "digest" not in row for row in listing)
        cloud(base, "v1/notes", mcp, status=401)
        cloud(base, "v1/sessions", key, status=403)
        rows = cloud(replica, "v1/notes", key)
        assert rows == [dict(id=note, version=1, kind="note", title="Fog", excerpt="灯")]
        checkpoint = cloud(base, "v1/notes/changes", key, {"known": {}})["changed"]
        assert list(checkpoint) == [note]
        assert not cloud(replica, "v1/notes/changes", key, {"known": checkpoint})["changed"]

        def rpc(bearer=mcp, **args):
            message = dict(jsonrpc="2.0", id=4, method="tools/call", params=dict(name="notes", arguments=args))
            data = cloud(base, "mcp", bearer, message)
            if "error" in data:
                assert data["error"]["code"] == -32602
                return None
            return json.loads(data["result"]["content"][0]["text"])

        assert rpc() == rows
        info = cloud(base, "mcp", mcp, dict(jsonrpc="2.0", id=3, method="tools/list"))
        assert [tool["name"] for tool in info["result"]["tools"]] == ["notes"]
        page = rpc(view="catalogue")
        assert page["entries"] == [[1, "note", "Fog"]] and note not in str(page)
        previous = json.dumps(["notes", None, rpc()], separators=(",", ":"), ensure_ascii=False).encode()
        assert hashlib.sha256(previous).hexdigest() == page["revision"]
        selected = dict(revision=page["revision"], positions=[1])
        assert rpc(view="read", **selected) == {"entries": [[1, "灯"]]}
        assert rpc(view="cite", **selected) == {"entries": [dict(id=note, version=1, position=1)]}
        for bad in ([False], [1, 1], [2], [0], [], ["1"]):
            assert rpc(view="read", revision=page["revision"], positions=bad) is None
        sql(f"UPDATE materials SET allow_clone=false WHERE id='{note}'")
        assert rpc(view="cite", **selected) is None
        assert cloud(base, "v1/notes/changes", key, {"known": checkpoint})["removed"] == [note]
        session_key = cloud(base, "grants", token, dict(spec, scopes=["sessions:read"]))["token"]
        assert cloud(base, "v1/sessions", session_key) == [dict(id=session, version=2, title="Lantern")]
        sql(f"""INSERT INTO campaign_access VALUES
                 ('{w}','{c}','{payer}','{uid()}','{{}}',NULL,true,false,true,false,false)""")
        assert cloud(base, "v1/sessions", session_key) == []
        sql("UPDATE campaign_access SET transcript=false")
        cloud(replica, "v1/sessions", session_key, status=403)
        sql("UPDATE campaign_access SET copy=false")
        cloud(replica, "v1/notes", key, status=403)
        sql("DELETE FROM campaign_access")
        Provider.allow_api = False
        assert not api(base, "/capabilities", token)["capabilities"]["developer_api"]
        cloud(replica, "v1/notes", key, status=403)
        cloud(replica, "grants", token, spec, 403)
        assert rpc(view="catalogue")["entries"] == []
        Provider.allow_api = True
        assert api(base, "/capabilities", token)["capabilities"]["developer_api"]
        # Account budget is shared between keys and servers, even after rotation.
        sql(f"""DELETE FROM pwq_plugins.calls;
                INSERT INTO pwq_plugins.calls(payer,grant_id,tool)
                SELECT '{payer}',gen_random_uuid(),'notes' FROM generate_series(1,99)""")
        with ThreadPoolExecutor(2) as workers:
            status = list(workers.map(lambda origin: cloud(origin, "v1/notes", key, status=None), (base, replica)))
        assert sorted(status) == [200, 429]
        assert sql(f"SELECT pwq_policy_mcp_call('{payer}')") == "f"
        cloud(base, "grants/" + grant["id"], token, method="DELETE")
        cloud(replica, "v1/notes", key, status=401)
        sql(f"UPDATE users SET password_hash='changed' WHERE id='{payer}'")
        assert sql("SELECT count(*) FROM pwq_plugins.grants") == "0"
        # A handover confers GM privileges on a former player. Retire existing
        # document delegates before they acquire that wider audience.
        player_token = secrets.token_hex(32)
        digest = hashlib.sha256(player_token.encode()).hexdigest()
        sql(f"""INSERT INTO devices(id,user_id,digest,label,expires,is_login)
                VALUES ('{uid()}','{player}',decode('{digest}','hex'),'User',now()+interval '1 day',true);
                UPDATE memberships SET role='viewer',campaign_id='{c}',guest_until=now()+interval '1 hour',
                 library_access=false WHERE user_id='{player}'""")
        assert api(base, "/capabilities", player_token)["capabilities"]["developer_api"]
        cloud(base, "grants", player_token, spec, 403)
        sql(f"UPDATE memberships SET role='player',campaign_id=NULL,guest_until=NULL WHERE user_id='{player}'")
        player_grant = cloud(base, "grants", player_token, spec)["token"]
        player_sessions = cloud(base, "grants", player_token, dict(spec,scopes=["sessions:read"]))["token"]
        sql(f"""BEGIN;
                UPDATE memberships SET role='editor' WHERE workspace_id='{w}' AND user_id='{payer}';
                UPDATE memberships SET role='owner' WHERE workspace_id='{w}' AND user_id='{player}';
                COMMIT;""")
        cloud(replica, "v1/notes", player_grant, status=401)
        assert cloud(base, "v1/sessions", player_sessions)[0]["id"] == session
        sql(f"""INSERT INTO password_factors(user_id,sealed,recovery,pending_until)
                VALUES ('{player}','synthetic','{{}}',now()+interval '1 hour')""")
        assert cloud(base, "v1/sessions", player_sessions)[0]["id"] == session
        sql(f"UPDATE password_factors SET pending_until=NULL WHERE user_id='{player}'")
        cloud(base, "v1/sessions", player_sessions, status=401)
    service.shutdown()
print("Scoped grants, replica revocation, quotas, changes, private projections and MCP citations passed")
