"""Private campaign relay hints and optional control plane using only local fixtures."""
from concurrent.futures import ThreadPoolExecutor
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import secrets
import threading
import urllib.request

from accounts import api
from media import database, server


class Service(BaseHTTPRequestHandler):
    def do_POST(self):
        assert self.path == "/internal/relay"
        assert self.headers["Authorization"] == "Bearer " + self.server.token
        payload = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.server.requests.append(payload)
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        if payload["world"]:
            self.wfile.write(json.dumps(dict(world=payload["world"], gm_secret=self.server.key,
                                            relay_url="https://tenant.relay.example")).encode())
        else:
            self.wfile.write(b"{}")

    def log_message(self, *_):
        pass


def check(env, west, east, service):
    password = env["PWQ_ADMIN_PASSWORD"]
    signed = api(west, "/login", body=dict(username="admin", password=password))
    owner = signed["token"]
    workspace = api(west, "/workspaces", owner)[0]["id"]
    ws = "/workspaces/" + workspace
    campaign = api(west, ws + "/campaigns", owner, dict(name="Lantern Coast"))["id"]
    path = ws + "/campaigns/" + campaign + "/foundry-relay"
    with urllib.request.urlopen(west) as response:
        csp = response.headers['Content-Security-Policy']
        assert "connect-src 'self' wss://relay.example wss://*.relay.example;" in csp
    api(west, path, status=401)
    assert not api(west, path, owner)["configured"]
    def member(name, role):
        invite = api(west, ws + "/invitations", owner, dict(role=role, campaign_id=campaign))
        return api(east, "/register", body=dict(invite, username=name, password=password))
    gm = member("guide", "gm")["token"]
    player = member("reader", "viewer")
    token = player["token"]
    device = api(west, "/devices", token, dict(label="Synthetic desktop"))["token"]
    original = dict(shared=False, world="harbour", relay_url="https://relay.example", base=0)
    for missing in [token, device]:
        api(west, path, missing, original, "PUT", 403)
    api(west, path, owner, dict(original,token="bad"), "PUT", 422)
    for patch in [dict(world="x/other"), dict(relay_url="https://user@relay.example"),
                  dict(relay_url="http://relay.example"), dict(relay_url="https://relay.example/path")]:
        api(west, path, owner, dict(original, **patch), "PUT", 400)
    first = api(west, path, gm, original, "PUT")
    assert first["browser"] and first["editable"]
    assert not api(east, path, device)["configured"]
    assert api(east, path, token)["world"] == ""
    with ThreadPoolExecutor(2) as pool:
        body = dict(original, base=1, shared=True)
        futures = [pool.submit(api, host, path, owner, body, "PUT", None) for host in (west, east)]
        assert sorted(f.result() for f in futures) == [200, 409]
    current = api(east, path, device)
    assert current["configured"] and current["shared"] and not current["editable"]
    assert current["world"] == "harbour" and current["revision"] == 2
    assert not service.requests
    managed = dict(base=2, world="harbour", foundry_origin="https://game.example", shared=True)
    api(east, path, gm, managed, "PUT", 403)
    saved = api(east, path, owner, managed, "PUT")
    assert saved["gm_secret"] == service.key and saved["managed"] and saved["browser"]
    assert service.requests == [dict(managed, workspace=workspace,campaign=campaign,payer=signed["user_id"])]
    for account in [owner,gm,token,device]:
        assert "gm_secret" not in api(west, path, account)
    assert api(west,path,device)["foundry_origin"] == ""
    api(west,ws+"/campaigns/"+campaign+"/leave",owner,dict(action="delete",confirmation="DELETE"),status=409)
    removed = api(west, path, owner, dict(base=3, world="", shared=False), "PUT")
    assert not removed["configured"] and not service.requests[-1]["world"]
    api(west, ws + "/members/" + player["user_id"], owner, method="DELETE", status=204)
    api(east, path, device, status=404)


if __name__ == "__main__":
    with database() as fixture, ThreadingHTTPServer(("127.0.0.1",0),Service) as control:
        control.token = secrets.token_hex(32)
        control.key = secrets.token_hex(32)
        control.requests = []
        threading.Thread(target=control.serve_forever,daemon=True).start()
        fixture.update(PWQ_RELAY_ORIGINS="https://relay.example,https://*.relay.example",
                       PWQ_MANAGED_RELAY_ORIGIN=f"http://127.0.0.1:{control.server_port}",
                       PWQ_MANAGED_RELAY_TOKEN=control.token)
        try:
            with server(fixture) as west, server(fixture) as east:
                check(fixture, west, east, control)
        finally:
            control.shutdown()
    print("Relay privacy, revocation, concurrent edits and managed provisioning passed")
