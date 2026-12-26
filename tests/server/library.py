"""Exercise real HTTP routes and migrations with throwaway PostgreSQL data."""
from concurrent.futures import ThreadPoolExecutor
import json
import urllib.error
import urllib.request

from media import run, uid


def test(base, password):
    def call(path, token=None, data=None, *, method=None, status=200):
        headers = {"Content-Type": "application/json"}
        if token:
            headers["Authorization"] = "Bearer " + token
        req = urllib.request.Request(base + "/api/v1" + path,
                                     json.dumps(data).encode() if data is not None else None,
                                     headers=headers, method=method)
        try:
            response = urllib.request.urlopen(req, timeout=15)
        except urllib.error.HTTPError as error:
            response = error
        with response:
            content = response.read()
            assert response.status == status, (method, path, response.status, status)
            if content:
                return json.loads(content)

    call("/workspaces", status=401)
    call("/login", data=dict(username="admin", password="not the password"), status=401)
    login = call("/login", data=dict(username="admin", password=password))
    admin = login["token"]
    device = call("/devices", admin, {"label": "Desktop"})
    pub = device["token"]
    call("/devices", pub, {"label": "Unexpected"}, status=403)
    ws = "/workspaces/" + call("/workspaces", pub)[0]["id"]
    cid, sid = uid(), uid()
    session = ws + "/sessions/" + cid + "/" + sid
    entry = dict(id=uid(), speaker="Robin", text="The ferry", actor=None,
                 tag="ic", notes=[], time="12:34:56", recording_offset_ms=123)
    initial = dict(campaign_id=cid, campaign="Harbour", id=sid, name="One", live=True,
                   revision="local", operation_id=uid(), base=0, references=[], lines=[entry])

    def publish(payload, status=200):
        return call(ws + "/publish", pub, payload, method="PUT", status=status)

    assert publish(initial) == publish(initial) == {"version": 1}
    publish(dict(initial, name="Reused operation"), 409)
    other = uid()
    publish(dict(initial, campaign_id=other, operation_id=uid()))
    foundry = dict(entry, id=uid(), foundry=True)
    publish(dict(initial, prefix=1, suffix=1, base=1, operation_id=uid()), 400)
    assert publish(dict(initial, prefix=1, suffix=0, base=1, lines=[foundry],
                        operation_id=uid()))["version"] == 2
    assert call(session, pub)["lines"] == [entry, foundry]

    def invite(role):
        code = call(ws + "/invitations", admin, dict(role=role, campaign_id=cid))
        account = dict(code, username=role, password=password)
        identity = call("/register", data=account)
        call("/register", data=dict(account, username=role + "2"), status=403)
        return identity

    viewer = invite("viewer")["token"]
    player = invite("player")
    gm = invite("gm")["token"]
    editor = invite("editor")["token"]
    assert len(call(ws + "/catalog", viewer)["sessions"]) == 1
    call(ws + "/sessions/" + other + "/" + sid, viewer, status=404)
    call(ws + "/invitations", gm, {"role": "gm"}, status=403)
    call(ws + "/publish", editor, initial, method="PUT", status=403)
    mutation = dict(base=2, operation_id=uid(), changes=[dict(id=entry["id"], actor="Scout")])
    call(session + "/edit", viewer, mutation, status=403)
    call(session + "/edit", editor, dict(mutation, changes=[dict(id=foundry["id"], text="No")]), status=403)
    highlight = dict(id=uid(), text="Remember this", colour=10)
    mutation["changes"][0]["notes"] = [highlight]
    assert call(session + "/edit", editor, mutation) == {"version": 3}
    assert call(session, viewer)["lines"][0]["notes"] == [highlight]
    assert call(session + "/edit", editor, mutation) == {"version": 3}
    assert call(session, admin)["lines"][0]["recording_offset_ms"] == 123
    assert call(session + "/edit", editor, dict(mutation, operation_id=uid()), status=409)["version"] == 3

    def concurrent_change(name):
        payload = dict(initial, operation_id=uid(), name=name, base=3)
        # Same base for two writers. The loser must receive 409.
        req = urllib.request.Request(base + "/api/v1" + ws + "/publish",
                                     json.dumps(payload).encode(), method="PUT",
                                     headers={"Content-Type": "application/json",
                                              "Authorization": "Bearer " + pub})
        try:
            with urllib.request.urlopen(req, timeout=10) as response:
                return response.status
        except urllib.error.HTTPError as error:
            return error.code
    with ThreadPoolExecutor(2) as executor:
        assert sorted(executor.map(concurrent_change, ["A", "B"])) == [200, 409]

    materials = ws + "/campaigns/" + cid + "/materials"
    item = dict(base=0, title="Ferry", kind="note", text="Investigate", visibility="private")
    call(materials + "/" + uid(), viewer, item, method="PUT", status=403)
    call(materials + "/" + uid(), player["token"], item, method="PUT")
    call(materials + "/" + uid(), gm, dict(item, visibility="gm"), method="PUT")
    handout = materials + "/" + uid()
    share = dict(item, kind="handout", visibility="selected", recipients=[player["user_id"]])
    png = ("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8"
           "/x8AAwMCAO+jRZkAAAAASUVORK5CYII=")
    call(handout, gm, dict(share, png="not an image"), method="PUT", status=400)
    call(handout, gm, dict(share, png=png), method="PUT")
    image = handout + "/image?base="
    assert call(image+"1", player["token"]) == png
    call(image+"1", admin, status=404)
    call(image+"1", viewer, status=404)
    assert all("png" not in m for m in call(materials, gm))
    call(handout, gm, dict(share, base=1), method="PUT")
    call(image+"1", player["token"], status=404)
    assert call(image+"2", player["token"]) == png
    revoke = handout + "/unshare"
    call(revoke, admin, dict(base=2), method="PUT", status=404)
    call(revoke, gm, dict(base=1), method="PUT", status=404)
    assert call(revoke, gm, dict(base=2), method="PUT") == {"version":3}
    call(image+"3", player["token"], status=404)
    assert len(call(materials, player["token"])) == 1
    call(handout, gm, dict(share, base=3, png=""), method="PUT")
    call(image+"4", gm, status=404)
    call(handout, admin, dict(share, base=1), method="PUT", status=409)
    assert not call(materials, admin) and not call(materials, viewer)
    assert len(call(materials, player["token"])) == 2
    assert len(call(materials, gm)) == 2
    claim = dict(item, kind="knowledge", visibility="campaign", session=sid,
                 line=entry["id"], status="confirmed")
    call(materials + "/" + uid(), player["token"], claim, method="PUT", status=403)
    claim_path = materials + "/" + uid()
    theory = dict(claim, status="theory")
    call(claim_path, player["token"], dict(theory, category="Hidden"), method="PUT", status=400)
    call(claim_path, player["token"], dict(theory, category="Item"), method="PUT")
    call(claim_path, player["token"], dict(theory, base=1), method="PUT")
    visible = call(materials, viewer)[0]
    assert visible["time"] == entry["time"] and visible["category"] == "Item"
    call(ws + "/members/" + player["user_id"], admin, method="DELETE", status=204)
    call(materials, player["token"], status=404)
    code = call(ws + "/invitations", admin, dict(role="player", campaign_id=cid))
    call("/join", player["token"], code)
    assert all(m["kind"] != "handout" for m in call(materials, player["token"]))
    call(session + "?base=4", pub, method="DELETE")
    call(session, viewer, status=404)
    assert not call(ws + "/catalog", viewer)["sessions"]
    call("/devices/" + device["id"], admin, method="DELETE", status=204)
    call("/workspaces", pub, status=401)
    print("Session sync, CAS, device revocation, invite scope and private materials passed")


if __name__ == "__main__":
    run(test)
