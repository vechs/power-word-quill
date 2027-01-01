"""Private campaign relay hints and optional control plane using only local fixtures."""
from concurrent.futures import ThreadPoolExecutor
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import secrets
import threading
import urllib.request

from accounts import api
from media import database, server, uid, wav_header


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


def recording(west, east, ws, campaign, owner, editor, viewer, device):
    sid = uid()
    session = ws + "/sessions/" + campaign + "/" + sid
    api(west, ws + "/publish", owner, dict(campaign_id=campaign, campaign="Lantern Coast",
        id=sid, name="Tide", live=False, revision="r1", operation_id=uid(), base=0,
        references=[], lines=[]), "PUT")
    mic, path = session + "/microphone", session + "/foundry-rolls"
    room = api(west, mic, owner, {})["room"]
    info = api(east, mic, owner)
    roll = dict(room=room, opened_ms=info["opened"], offset_ms=info["now"] - info["opened"],
                revision=2, fingerprint=[1] * 32, kind="check", total=43, d20=13)
    api(west, path, owner, roll, status=404)
    take = api(west, mic + "/" + room, editor, dict(action="consent", label="Bell", consent=True))
    for user in [viewer, device]:
        api(east, path, user, roll, status=403)
    for patch, code in [(dict(kind="chat"),400), (dict(text="private"),422), (dict(d20=23),400),
                        (dict(token="private"),422), (dict(revision=1),403), (dict(room=uid()),404),
                        (dict(opened_ms=1),404), (dict(offset_ms=86400000),400),
                        (dict(offset_ms=54000),404), (dict(fingerprint=[1]),422)]:
        api(west, path, owner, dict(roll, **patch), status=code)
    with ThreadPoolExecutor(2) as pool:
        writes = [pool.submit(api, host, path, user, dict(roll,offset_ms=roll["offset_ms"]+i))
                  for i,(host,user) in enumerate([(west,owner),(east,editor)])]
        assert sorted(f.result()["saved"] for f in writes) == [False,True]
    api(west,path,owner,dict(roll,total=3),status=409)
    for i in range(2,34):
        assert api(east,path,editor,dict(roll,fingerprint=[i]*32))["saved"]
    assert api(west,session,owner)["version"] == 1
    for action in ("stop","approve"):
        api(east,mic+"/"+room,editor,dict(action=action,id=take["id"]))
    api(west,path,owner,dict(roll,fingerprint=[6]*32),status=404)
    wav = wav_header(32044) + bytes(32000)
    req = urllib.request.Request(west+"/api/v1"+session+"/audio/"+take["track"],wav,method="PUT",
        headers={"Authorization":"Bearer "+editor,"Content-Type":"audio/wav","Upload-Id":take["id"],
                 "Content-Range":f"bytes 0-{len(wav)-1}/{len(wav)}"})
    with urllib.request.urlopen(req) as response:
        assert json.load(response)["complete"]
    api(west,mic+"/"+room,owner,method="DELETE",status=204)
    assert api(east,mic,owner,{})["room"] != room
    api(east,path,owner,roll,status=404)
    rows = api(east,path,viewer)
    assert len(rows) == 33 and len({r["id"] for r in rows}) == 33
    for row in rows:
        assert set(row) == {"id","room","opened_ms","offset_ms","event_details"}
        assert row["room"] == room and row["opened_ms"] == info["opened"]
        assert row["event_details"] == dict(kind="check",total=43,d20=13)
    catalog = api(west,ws+"/catalog?recordings=true&recovery=true",owner)
    assert catalog["recordings"][campaign+"/"+sid][0]["room_rolls"] == 33
    api(west,session+"?base=1",owner,method="DELETE")
    api(east,path,owner,status=404)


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
    vtt = ws + "/campaigns/" + campaign + "/vtt"
    api(west, vtt, status=401)
    assert api(west, vtt, owner)["provider"] == "none"
    api(west, vtt, owner, dict(provider="unknown", base=0), "PUT", 422)
    api(west, vtt, owner, dict(provider="none", base=0, world="unexpected"), "PUT", 422)
    api(west, path, status=401)
    assert not api(west, path, owner)["configured"]
    def member(name, role):
        invite = api(west, ws + "/invitations", owner, dict(role=role, campaign_id=campaign))
        return api(east, "/register", body=dict(invite, username=name, password=password))
    editor = member("guide", "editor")["token"]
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
    api(west, vtt, token, dict(provider="foundry", **original), "PUT", 403)
    api(west, vtt, editor, dict(provider="foundry", **original), "PUT", 403)
    first = api(west, vtt, owner, dict(provider="foundry", **original), "PUT")
    assert first["provider"] == "foundry" and api(east, path, owner)["world"] == "harbour"
    assert api(east, vtt, token)["provider"] == "none"
    api(west, vtt, owner, dict(base=0,provider="none"), "PUT", 409)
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
    recording(west, east, ws, campaign, owner, editor, token, device)
    managed = dict(base=2, world="harbour", foundry_origin="https://game.example", shared=True)
    api(east, path, editor, managed, "PUT", 403)
    saved = api(east, path, owner, managed, "PUT")
    assert saved["gm_secret"] == service.key and saved["managed"] and saved["browser"]
    assert service.requests == [dict(managed, workspace=workspace,campaign=campaign,payer=signed["user_id"])]
    for account in [owner,editor,token,device]:
        assert "gm_secret" not in api(west, path, account)
    assert api(west,path,device)["foundry_origin"] == ""
    api(west,ws+"/campaigns/"+campaign+"/leave",owner,dict(action="delete",confirmation="DELETE"),status=409)
    api(west, vtt, owner, dict(base=3, provider="owlbear"), "PUT", 409)
    removed = api(west, vtt, owner, dict(base=3, provider="none"), "PUT")
    assert removed["provider"] == "none"
    assert not removed["configured"] and not service.requests[-1]["world"]
    api(east,vtt,token,dict(base=4,provider="owlbear"),"PUT",403)
    api(east,vtt,owner,dict(base=4,provider="owlbear",world="harbour"),"PUT",422)
    selection=api(west,vtt,owner,dict(base=4,provider="owlbear"),"PUT")
    assert selection["provider"]=="owlbear" and not selection["configured"] and not selection["browser"]
    assert api(east,vtt,owner)["provider"]=="owlbear"
    assert api(east,vtt,token)["provider"]=="none"
    api(east,vtt,owner,dict(base=4,provider="none"),"PUT",409)
    assert api(east,vtt,owner,dict(base=5,provider="none"),"PUT")["revision"]==6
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
