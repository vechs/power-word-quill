"""Exercise real HTTP routes and migrations with throwaway PostgreSQL data."""
from concurrent.futures import ThreadPoolExecutor
import json
import urllib.error
import urllib.request

from media import run, uid


def exercise_discussion(call, materials, item, player, gm, viewer, admin, editor):
    token = player["token"]
    path = materials + "/" + uid()
    post = dict(item, visibility="campaign")
    call(path, token, post, method="PUT")
    thread = path + "/discussion"
    first = uid()
    entry = thread + "/comments/" + first
    reaction = thread + "/reactions"
    body = dict(base=1, text="The ferry went east.")
    like = dict(base=1, emoji="👍", active=True)
    empty = dict(comments=[], total=0, reactions=[], more=False)
    assert call(thread + "?base=1", viewer) == empty
    call(thread + "?base=1&after=-1", gm, status=400)
    call(entry, viewer, body, method="PUT", status=403)
    call(reaction, viewer, like, method="PUT", status=403)
    call(reaction, gm, dict(like, emoji="unsupported"), method="PUT", status=400)
    call(entry, gm, dict(body, base=2), method="PUT", status=409)
    call(entry, gm, dict(body, reply_to=first), method="PUT", status=400)
    call(entry, gm, dict(body, reply_to=uid()), method="PUT", status=404)
    for bad in ["   ", "a\x00b", "🚢"*1025]:
        call(entry, gm, dict(body, text=bad), method="PUT", status=400)
    with ThreadPoolExecutor(4) as pool:
        def post_once(_):
            return call(entry, token, body, method="PUT")
        assert list(pool.map(post_once, range(4))) == [dict(ok=True, version=1)] * 4
    call(entry, gm, body, method="PUT", status=409)
    call(entry, token, dict(body, text="Another comment"), method="PUT", status=409)
    for who in [token, gm, gm]:
        assert call(reaction, who, like, method="PUT") == dict(ok=True, version=1)
    mine = call(thread + "?base=1", gm)
    assert mine["total"] == 1 and not mine["more"]
    assert mine["reactions"] == [dict(emoji="👍", count=2, mine=True)]
    assert mine["comments"][0]["author"] == player["user_id"]
    assert isinstance(mine["comments"][0]["created_at"], str)
    assert mine["comments"][0]["id"] == first
    assert mine["comments"][0]["reply_to_seq"] is None
    assert call(thread + "?base=1", viewer)["reactions"] == [dict(emoji="👍", count=2, mine=False)]
    for _ in range(2):
        call(reaction, gm, dict(like, active=False), method="PUT")
    assert call(thread + "?base=1", gm)["reactions"] == [dict(emoji="👍", count=1, mine=False)]

    # Concurrent writers share a per-material sequence without advancing the note revision.
    def reply(n):
        call(thread + "/comments/" + uid(), editor,
             dict(body, reply_to=first, text="Clue " + str(n)), method="PUT")
    with ThreadPoolExecutor(4) as pool:
        list(pool.map(reply, range(50)))
    page = call(thread + "?base=1", viewer)
    assert page["more"] and page["total"] == 51
    assert [c["seq"] for c in page["comments"]] == list(range(1, 51))
    tail = call(thread + "?base=1&after=50", viewer)
    assert not tail["more"] and len(tail["comments"]) == 1
    last = tail["comments"][0]
    assert last["seq"] == 51 and last["reply_to"] == first and last["reply_to_seq"] == 1
    call(thread + "/comments/" + uid(), token, dict(body, reply_to=last["id"]), method="PUT")
    call(path, token, dict(post, base=1, title="Second crossing"), method="PUT")
    call(thread + "?base=1", gm, status=409)
    assert call(thread + "?base=2", gm)["total"] == 52
    call(reaction, gm, like, method="PUT", status=409)

    # A different note cannot link to a private or public comment by UUID.
    other = materials + "/" + uid()
    call(other, admin, item, method="PUT")
    call(other + "/discussion/comments/" + uid(), admin,
         dict(body, reply_to=first), method="PUT", status=404)
    call(other + "/discussion?base=1", gm, status=404)
    call(other + "/discussion/reactions", gm, like, method="PUT", status=404)
    call(other + "?base=1", admin, method="DELETE", status=204)

    call(path + "/unshare", token, dict(base=2), method="PUT")
    assert call(thread + "?base=3", token) == empty
    call(thread + "?base=2", admin, status=404)
    call(entry, gm, body, method="PUT", status=404)
    call(path, token, dict(post, base=3), method="PUT")
    assert call(thread + "?base=4", gm) == empty
    call(entry, gm, dict(body, base=4), method="PUT")
    call(path + "?base=4", token, method="DELETE", status=204)
    call(thread + "?base=4", token, status=404)
    # Sharing the same local note again cannot accept a previous discussion draft.
    assert call(path, token, post, method="PUT") == dict(version=5)
    call(entry, gm, body, method="PUT", status=409)
    assert call(thread + "?base=5", gm) == empty
    call(path + "?base=5", token, method="DELETE", status=204)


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
    # Android identifies the current account via the workspaces endpoint and
    # restricts selected recipients to members of this published campaign.
    access = call("/workspaces", player["token"])[0]
    assert access["user_id"] == player["user_id"] and access["campaign_id"] == cid
    members = call(ws + "/members", player["token"])
    me = next(row for row in members if row["user_id"] == access["user_id"])
    assert me["name"] == "player" and me["role"] == "player" and me["campaign_id"] == cid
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
    standalone = materials + "/" + uid()
    knowledge = dict(item, kind="knowledge", category="Session")
    for malformed in [dict(session=sid), dict(line=entry["id"]), dict(source_version=4)]:
        call(standalone, gm, dict(knowledge, **malformed), method="PUT", status=400)
    call(standalone, gm, dict(knowledge, line=entry["id"], session=sid, source_version=3),
         method="PUT", status=409)
    call(standalone, gm, knowledge, method="PUT")
    card = next(m for m in call(materials, gm) if m["id"] == standalone.split("/")[-1])
    assert card["category"] == "Session" and card["status"] == "unverified"
    assert not {"session", "line", "time", "source_version"}.intersection(card)
    exercise_discussion(call, materials, item, player, gm, viewer, admin, editor)
    thread = handout + "/discussion"
    call(thread + "/comments/" + uid(), player["token"], dict(base=4, text="Selected only"), method="PUT")
    call(thread + "?base=4", admin, status=404)
    # Race a member's reaction with their removal. A previously authorised
    # write may win the lock, but no reaction may outlive the old audience.
    def race_revoke():
        request = urllib.request.Request(base + "/api/v1" + thread + "/reactions",
            json.dumps(dict(base=4, emoji="❤️", active=True)).encode(), method="PUT",
            headers={"Content-Type":"application/json", "Authorization":"Bearer "+player["token"]})
        try:
            with urllib.request.urlopen(request, timeout=15) as response:
                return response.status
        except urllib.error.HTTPError as error:
            return error.code

    with ThreadPoolExecutor(3) as pool:
        writes = [pool.submit(race_revoke) for _ in range(2)]
        call(ws + "/members/" + player["user_id"], admin, method="DELETE", status=204)
        assert all(w.result() in (200, 404) for w in writes)
    assert race_revoke() == 404
    assert call("/workspaces", player["token"]) == []
    call(ws + "/catalog", player["token"], status=404)
    call(materials, player["token"], status=404)
    call(thread + "?base=4", player["token"], status=404)
    after_revocation = call(thread + "?base=5", gm)
    assert after_revocation["total"] == 0 and after_revocation["reactions"] == []
    code = call(ws + "/invitations", admin, dict(role="player", campaign_id=cid))
    call("/join", player["token"], code)
    assert all(m["kind"] != "handout" for m in call(materials, player["token"]))
    call(session + "?base=4", pub, method="DELETE")
    call(session, viewer, status=404)
    call(thread + "?base=5", gm, status=404)
    assert not call(ws + "/catalog", viewer)["sessions"]
    call("/devices/" + device["id"], admin, method="DELETE", status=204)
    call("/workspaces", pub, status=401)
    print("Session sync, CAS, revocation, private materials and discussion passed")


if __name__ == "__main__":
    run(test)
