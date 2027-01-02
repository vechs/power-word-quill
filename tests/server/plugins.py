"""Exercise the v1 plugin boundary on two disposable writers without any external API."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import json
import secrets
import shutil
import subprocess
import tempfile
import threading
import time

from accounts import api
from media import database, server

key = secrets.token_urlsafe(40)
events = []


class Receiver(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, status, body=None):
        self.send_response(status)
        self.end_headers()
        if body is not None:
            self.wfile.write(json.dumps(body).encode())

    def do_GET(self):
        assert self.path == "/v1/health"
        assert self.headers["Authorization"] == "Bearer "+key
        self.reply(200, {"status": "ok", "api": 1})

    def do_POST(self):
        assert self.headers["Authorization"] == "Bearer "+key
        payload = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if self.path == "/v1/transform":
            assert set(payload) == {"input"}
            self.reply(200, {"output": payload["input"].upper()})
            return
        assert self.path == "/v1/events"
        assert set(payload) == {"id", "type", "data"}
        assert set(payload["data"]) == {"campaign", "workspace"}
        assert payload["type"] == "campaign.created.v1"
        events.append(payload)
        self.reply(503 if len(events) == 1 else 204)


def wait(test):
    for _ in range(120):
        if test():
            return
        time.sleep(0.1)
    raise AssertionError("Event delivery timeout")


with tempfile.TemporaryDirectory() as temp, database() as env:
    root = Path(temp)
    plugin = root/"plugins"
    shutil.copytree("plugins/examples", plugin)
    (root/"token").write_text(key)
    guest = plugin/"cleanup"
    subprocess.run(["rustc", "--edition", "2024", "--crate-type", "cdylib", "-C", "strip=symbols",
                    "-O", "--target", "wasm32-unknown-unknown", guest/"cleanup.rs",
                    "-o", guest/"cleanup.wasm"], check=True)
    (plugin/"service.yaml").write_text("""
apiVersion: plugins.pwq.app/v1
kind: Plugin
metadata: {id: example, name: Example, publisher: Synthetic, version: 1.0.0}
runtime: {type: service}
permissions: [campaigns.metadata.read, input.transform]
subscriptions: [campaign.created.v1]
provides: [transform]
""")
    with (plugin/"reading/plugin.yaml").open("a") as reading:
        reading.write("""
    - id: campaign
      title: Session library
      location: campaign
      icon: book
      component: dashboard
      sections:
        - {component: summary-card, source: campaign.overview}
        - {component: usage-meter, source: campaign.sessions, format: count}
        - {component: action, action: campaign.sessions}
        - {component: action, action: campaign.notebook}
    - id: workspace
      title: Workspace library
      location: workspace
      icon: spark
      component: dashboard
      sections:
        - {component: summary-card, source: workspace.overview}
        - {component: usage-meter, source: workspace.campaigns, format: count}
""")
    receiver = ThreadingHTTPServer(("127.0.0.1", 0), Receiver)
    threading.Thread(target=receiver.serve_forever, daemon=True).start()
    registry = root/"registry.yaml"
    env["PWQ_PLUGIN_REGISTRY"] = str(registry)
    config = f"""
directory: {plugin}
installed:
  - id: example
    enabled: true
    manifest: service.yaml
    service:
      endpoint: http://127.0.0.1:{receiver.server_port}
      credentials_file: {root}/token
    grants: [campaigns.metadata.read, input.transform]
  - id: reading
    manifest: reading/plugin.yaml
    enabled: true
  - id: cleanup
    enabled: true
    manifest: cleanup/plugin.yaml
    grants: [input.transform]
"""
    def rejected(reason=b"plugin"):
        run = subprocess.run(["quill_server", "--check-config"], env=env, capture_output=True)
        assert run.returncode and key.encode() not in run.stderr and reason in run.stderr.lower(), run.stderr

    for bad in [config.replace("campaigns.metadata.read, ", ""), config.replace("service.yaml", "../token"),
                config.replace("id: reading", "id: cleanup"), config.replace("id: reading", "id: different")]:
        registry.write_text(bad)
        rejected()

    for suffix in [b"\xff", b"\0", b"\x1f", b"\x7f", "\u0085".encode()]:
        registry.write_bytes(config.encode() + b"# " + suffix)
        rejected(b"plugin yaml")
    registry.write_text(config)
    service = plugin/"service.yaml"
    original = service.read_bytes()
    service.write_bytes(original + b"# \x00")
    rejected(b"control character")
    service.write_bytes(original)

    module = guest/"cleanup.wasm"
    binary = module.read_bytes()
    for header in [b"not wasm", b"\0asm\x02\0\0\0"]:
        module.write_bytes(header + binary[8:])
        rejected(b"binary webassembly")
    module.write_bytes(binary)
    elsewhere = plugin/"other.wasm"
    module.rename(elsewhere)
    module.symlink_to(elsewhere)
    rejected(b"outside allowed directory")
    module.unlink()
    elsewhere.rename(module)

    # A projected ConfigMap or Secret is a symlink through ..data. Keep these
    # valid under the approved root but reject package links leaving it.
    outside = root/"outside.yaml"
    service.rename(outside)
    service.symlink_to(outside)
    rejected(b"outside allowed directory")
    service.unlink()
    projected = plugin/"..revision"
    projected.mkdir()
    outside.rename(projected/service.name)
    (plugin/"..data").symlink_to(projected.name, target_is_directory=True)
    service.symlink_to(Path("..data")/service.name)
    for path in (registry, root/"token"):
        target = path.with_suffix(".projected")
        path.rename(target)
        path.symlink_to(target.name)
    subprocess.run(["quill_server", "--check-config"], env=env, check=True)

    def sql(cmd):
        return subprocess.check_output(["psql","-XqAt","-v","ON_ERROR_STOP=1",env["PWQ_DATABASE_URL"],
                                        "-c",cmd],text=True).strip()

    try:
        with server(env) as a:
            user = api(a, "/login", body=dict(username="admin", password=env["PWQ_ADMIN_PASSWORD"]))
            token = user["token"]
            data = api(a, "/capabilities", token)
            assert key not in json.dumps(data)
            assert [p["id"] for p in data["plugins"]] == ["reading"]
            assert api(a, "/account/settings", token)["plugins"] == data["plugins"]
            dashboard = data["plugins"][0]["pages"][1]
            assert dashboard["location"] == "campaign" and len(dashboard["sections"]) == 4
            assert "values" not in dashboard and not data["capabilities"]["billing"]
            workspace = data["plugins"][0]["pages"][2]
            assert workspace["location"] == "workspace" and len(workspace["sections"]) == 2
            assert "values" not in workspace
            settings = dict(version="1.0.0", revision=0, values=dict(summary=True,frequency="Weekly",signature="demo"))
            path = "/plugins/reading/pages/digest"
            api(a, "/plugins/reading/pages/campaign", token, settings, status=400)
            api(a, path, None, settings, status=401)
            api(a, path, token, {**settings, "values":{"secret":True}}, status=400)
            api(a, path, token, {**settings, "version":"2.0.0"}, status=409)
            assert api(a, path, token, settings)["saved"]
            api(a, path, token, settings, status=409)
            advertised = api(a, "/capabilities", token)["plugins"][0]["pages"][0]
            assert "values" not in advertised and advertised["revision"] == 0
            saved = api(a, "/account/settings", token)["plugins"][0]["pages"][0]
            assert saved["values"] == settings["values"] and saved["revision"] == 1
            for plugin_id,expected in (("cleanup","Hello"),("example","  HELLO  ")):
                value = api(a,"/plugins/"+plugin_id+"/transform",token,dict(input="  Hello  ",version="1.0.0"))
                assert value == dict(output=expected)
            assert sql("SELECT pwq_plugin_pause('reading',true)") == "t"
            assert "plugins" not in api(a,"/capabilities",token)
            api(a, path, token, settings, status=404)
            assert sql("SELECT pwq_plugin_pause('reading',false)") == "t"
            wid = api(a,"/workspaces",token)[0]["id"]
            sql(f"BEGIN; INSERT INTO campaigns VALUES ('{wid}',gen_random_uuid(),'Discard'); ROLLBACK;")
            assert sql("SELECT count(*) FROM pwq_plugins.delivery") == "0"
            api(a,"/workspaces/"+wid+"/campaigns",token,dict(name="Secret title"))
            wait(lambda: len(events)==1)
        with server(env) as b,server(env) as c:
            assert api(b,"/account/settings",token)["plugins"][0]["pages"][0]["values"] == settings["values"]
            assert api(c,"/account/settings",token)["plugins"][0]["pages"][0]["revision"] == 1
            wait(lambda: sql("SELECT count(*) FROM pwq_plugins.delivery")=="0")
            assert len(events)==2 and events[0]==events[1]
        manifest = plugin/"reading/plugin.yaml"
        original = manifest.read_text()
        manifest.write_text(original.replace("1.0.0", "1.1.0"))
        with server(env) as upgraded:
            fresh = api(upgraded,"/account/settings",token)["plugins"][0]["pages"][0]
            assert fresh["revision"] == 0 and "values" not in fresh
            api(upgraded,path,token,settings,status=409)
            changed = dict(version="1.1.0",revision=0,values=dict(settings["values"],signature="updated"))
            assert api(upgraded,path,token,changed)["saved"]
        manifest.write_text(original)
        with server(env) as rolled_back:
            previous = api(rolled_back,"/account/settings",token)["plugins"][0]["pages"][0]
            assert previous["revision"] == 1 and previous["values"] == settings["values"]
        # Combined installations can carry independent page providers too.
        sql("CREATE OR REPLACE FUNCTION public.pwq_entitlement_version() RETURNS integer LANGUAGE sql AS 'SELECT 1'")
        with server(env) as combined:
            profile = api(combined, "/account/settings", token)
            assert profile["managed_billing"] and len(profile["plugins"]) == 2
            assert profile["plugins"][1]["pages"][0]["component"] == "plan-comparison"
    finally:
        receiver.shutdown()
        receiver.server_close()
print("Plugin grants, native settings, WASI and service transforms, pause, rollback and replica retry passed")
