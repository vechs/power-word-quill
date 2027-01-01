"""Exercise real HTTP routes and migrations with throwaway PostgreSQL data."""
from concurrent.futures import ThreadPoolExecutor
import json
import urllib.error
import urllib.request

from accounts import accept_handoff, seed_legacy_transfer
from media import database, server, uid


def exercise_private_sync(call, materials, item, png, gm, player):
    a, b = uid(), uid()
    peer, path = materials + "/" + a, materials + "/" + b
    call(peer, gm, item, method="PUT")
    body = dict(item, create_only=True, tags=["pier"], images=[], png=png,
                related=[a], expected_related=[], private_relations={a: 'investigates'})
    sync = path + "/private-sync"
    assert call(sync, gm, body, method="PUT") == dict(version=1)
    # A browser with a lost create receipt can rediscover the same ID. Even
    # concurrent resubmission cannot overwrite the original revision.
    call(sync, gm, dict(body, title="Collision"), method="PUT", status=409)
    mine = next(m for m in call(materials, gm) if m["id"] == b)
    assert mine["version"] == 1 and mine["title"] == item["title"]
    assert mine["private_relations"] == {a: "investigates"}
    assert call(path + "/image?base=1", gm) == png
    assert not any(m["id"] == b for m in call(materials, player))
    updated = dict(body, base=1, create_only=False, related=[], png="", private_relations={})
    call(sync, gm, updated, method="PUT", status=409)
    updated["expected_related"] = [a]
    call(sync, player, updated, method="PUT", status=409)
    call(peer, gm, dict(item, base=1, visibility="campaign"), method="PUT")
    private = next(m for m in call(materials, gm) if m["id"] == b)
    assert not private["private_sync"] and not private["private_pull"]
    assert "private_relations" not in private
    call(sync, gm, updated, method="PUT", status=409)
    call(peer, gm, dict(item, base=2), method="PUT")
    assert call(sync, gm, updated, method="PUT") == dict(version=2)
    call(sync, gm, updated, method="PUT", status=409)
    call(path + "/image?base=2", gm, status=404)
    call(path + "?base=2", gm, method="DELETE", status=204)
    # A pending reservation cannot resurrect a deliberately removed note.
    call(sync, gm, body, method="PUT", status=409)
    call(peer + "?base=3", gm, method="DELETE", status=204)
    left, right = uid(), uid()
    quest = dict(item, kind="knowledge", category="Quest", progress="open")
    for document in (left, right):
        call(materials + "/" + document, gm, quest, method="PUT")
    def depends_on(target):
        return dict(quest, base=1, tags=[], images=[], png="", related=[target],
                    expected_related=[], private_relations={target: "dependsOn"})
    call(materials + "/" + left + "/private-sync", gm, depends_on(right), method="PUT")
    call(materials + "/" + right + "/private-sync", gm, depends_on(left), method="PUT", status=400)
    call(materials + "/" + left, gm, dict(quest, base=2, visibility="campaign", related=[right]), method="PUT")
    assert "private_relations" not in next(m for m in call(materials, player) if m["id"] == left)
    call(materials + "/" + left + "?base=3", gm, method="DELETE", status=204)
    call(materials + "/" + right + "?base=1", gm, method="DELETE", status=204)


def exercise_gallery(call, materials, share, png, gm, token, viewer):
    import base64
    import struct
    import zlib

    def chunk(name, payload):
        return (struct.pack(">I", len(payload)) + name + payload
                + struct.pack(">I", zlib.crc32(name + payload)))

    # A valid PNG above the ordinary JSON request limit after base64 encoding.
    pixels = (b"\x00" + b"\x10\x20\x30" * 320) * 256
    large = base64.b64encode(b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", 320, 256, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(pixels, 0)) + chunk(b"IEND", b"")).decode()
    mid = uid()
    path = materials + "/" + mid
    first, second = uid(), uid()
    a = dict(id=first, alt="Harbour", png=large)
    b = dict(id=second, alt="Dock", png=png)

    broken = base64.b64decode(png)
    bad_crc = base64.b64encode(broken[:-16] + bytes(4) + broken[-12:]).decode()
    trailing = base64.b64encode(broken + b"unexpected").decode()
    for bad in [[dict(b, png=bad_crc)], [dict(b, png=trailing)], [a, a], [dict(a, alt=" ")], [dict(b, png="invalid")],
                [dict(b, id=uid()) for _ in range(5)]]:
        call(path, gm, dict(share, images=bad), method="PUT", status=400)
    call(path + "/illustrated", gm, dict(share, images=[a, b], png=png), method="PUT")
    labels = [dict(id=first, alt="Harbour"), dict(id=second, alt="Dock")]
    for user in [gm, token]:
        note = next(m for m in call(materials, user) if m["id"] == mid)
        assert note["images"] == labels and note["has_image"]
        assert "image_data" not in note and large not in str(note) and png not in str(note)
    image = path + "/images/" + first + "?base="
    other = path + "/images/" + second + "?base="
    assert call(image + "1", token) == large and call(other + "1", token) == png
    call(image + "1", viewer, status=404)
    call(path, gm, dict(share, base=1), method="PUT")  # legacy text-only update
    call(image + "1", token, status=404)
    assert call(image + "2", token) == large
    # An unaware client cannot widen access to invisible attachments.
    call(path, gm, dict(share, base=2, visibility="campaign", recipients=[]), method="PUT", status=409)
    call(path, gm, dict(share, base=2, images=[dict(id=uid(), alt="Missing")]), method="PUT", status=400)
    call(path, gm, dict(share, base=2, images=[dict(labels[0], alt="Old harbour")]), method="PUT")
    call(other + "3", token, status=404)
    assert call(image + "3", token) == large
    call(path+"/unshare", gm, dict(base=3), method="PUT")
    call(image + "4", token, status=404)
    assert call(image + "4", gm) == large
    call(path, gm, dict(share, base=4, images=[]), method="PUT")
    call(image + "5", gm, status=404)
    call(path + "?base=5", gm, method="DELETE", status=204)


def exercise_combination(call, materials, item, player, gm, editor):
    note = materials + "/" + uid()
    path = note + "/review"
    current = dict(item, visibility="campaign", title="Journey", text="岸\nStay\nSet sail",
                   secrets=[dict(id=uid(), text="Concealed", revealed=False)])
    call(note, gm, current, method="PUT")
    patch = dict(action="propose", base=1, text="港\nStay\nSet sail")
    call(path, player, patch, method="PUT")
    call(path, editor, dict(patch, text="門\nStay\nSet sail"), method="PUT")
    def pair():
        return {p["name"]:p["id"] for p in call(path+"?base=1", gm)["proposals"]}
    def preview(ids):
        return path+"?base=1&proposal="+ids["player"]+"&alongside="+ids["editor"]
    ids = pair()
    call(preview(ids), player, status=403)
    call(preview(ids), gm, status=409)
    call(path, gm, dict(action="combine",base=1,pair=list(ids.values())), method="PUT",status=409)
    assert ids == pair()
    call(path, editor, dict(action="withdraw",base=1,proposal=ids["editor"]), method="PUT")
    call(preview(ids), gm, status=404)
    call(path, editor, dict(patch,title="Departure",text="岸\nStay\nDepart"),method="PUT")
    ids = pair()
    both = [ids["player"],ids["editor"]]
    assert call(preview(ids), gm) == dict(title="Departure",text="港\nStay\nDepart",pair=both)
    decide = dict(action="combine",base=1,pair=both)
    call(path, editor, decide, method="PUT", status=403)
    call(path, gm, dict(decide,pair=[both[0],both[0]]),method="PUT",status=400)
    call(path, gm, dict(decide, text="Not reviewed"),method="PUT",status=422)
    assert call(path, gm, decide, method="PUT") == {"version":2}
    call(path, gm, decide, method="PUT", status=409)
    info=call(path+"?base=2",gm)
    assert not info["proposals"]
    assert (info["history"][0]["name"],info["history"][0]["also"]) == ("player","editor")
    assert call(path+"?base=2&revision=2",gm) == dict(title="Departure",text="港\nStay\nDepart")
    copy=next(m for m in call(materials,gm) if m["id"]==note.split("/")[-1])
    assert copy["secrets"]==current["secrets"]
    call(note+"?base=2",gm,method="DELETE",status=204)


def exercise_review(call, materials, item, player, gm, viewer, editor):
    token = player["token"]
    note = materials + "/" + uid()
    path = note + "/review"
    shared = dict(item, visibility="campaign", tags=["voyage"],
                  secrets=[dict(id=uid(), text="Concealed", revealed=False)])
    call(note, gm, shared, method="PUT")
    presence = path + "/presence"
    join = dict(base=1, active=True, lease=uid())
    call(presence, viewer, join, method="PUT", status=403)
    call(presence, token, dict(join, text="private draft"), method="PUT", status=422)
    assert call(presence, token, join, method="PUT") == {"others": 0}
    assert call(presence, gm, join, method="PUT") == {"others": 1}
    patch = dict(action="propose", base=1, title="Harbour", text="New body")
    call(path, viewer, patch, method="PUT", status=403)
    call(path, gm, patch, method="PUT", status=403)
    call(path, token, dict(patch, visibility="private"), method="PUT", status=422)
    call(path, token, patch, method="PUT")
    call(path, token, patch, method="PUT", status=409)
    assert any(m["pending_edits"] == 1 for m in call(materials, gm))
    assert all(not m["pending_edits"] for m in call(materials, editor))
    info = call(path + "?base=1", gm)
    proposal = info["proposals"][0]["id"]
    assert info["proposals"][0]["name"] == "player" and "Concealed" not in str(info)
    assert not call(path + "?base=1", token)["history"]
    call(path + "?base=1&revision=1", token, status=403)
    call(path + "?base=1&proposal=" + proposal, editor, status=404)
    decision = dict(base=1, action="decide", title=True, text=False, proposal=proposal)
    call(path, editor, decision, method="PUT", status=403)
    call(path, gm, dict(decision, base=2), method="PUT", status=409)
    assert call(path, gm, decision, method="PUT") == dict(version=2)
    call(path, gm, decision, method="PUT", status=409)
    call(presence, token, join, method="PUT", status=409)
    assert call(presence, gm, dict(join, base=2), method="PUT") == {"others": 0}
    info = call(path + "?base=2", gm)
    assert not info["proposals"] and info["history"][0]["name"] == "player"
    assert call(path + "?base=2&revision=2", gm) == dict(title="Harbour", text=item["text"])
    current = next(m for m in call(materials, gm) if m["id"] == note.split("/")[-1])
    assert current["tags"] == shared["tags"] and current["secrets"] == shared["secrets"]
    restore = dict(base=2, action="restore", revision=1, title=True, text=True)
    call(path, token, restore, method="PUT", status=403)
    assert call(path, gm, restore, method="PUT") == dict(version=3)
    assert call(path + "?base=3", gm)["history"][0]["restored_from"] == 1
    call(path, token, dict(patch, base=3), method="PUT")
    second = call(path + "?base=3", gm)["proposals"][0]["id"]
    call(path, gm, dict(decision, base=3, proposal=second, title=False), method="PUT")
    call(path, token, dict(patch, base=3), method="PUT")
    call(note + "/unshare", gm, dict(base=3), method="PUT")
    call(path + "?base=4", token, status=404)
    call(presence, token, dict(join, base=4), method="PUT", status=404)
    assert not call(path + "?base=4", gm)["proposals"]
    call(note + "?base=4", gm, method="DELETE", status=204)
    call(note, gm, dict(shared,create_only=True), method="PUT",status=409)
    call(note, gm, shared, method="PUT")
    call(path + "?base=5&revision=1", gm, status=404)
    call(note + "?base=5", gm, method="DELETE", status=204)


def exercise_alerts(call, materials, item, player, gm, viewer):
    note = uid()
    path = materials + "/" + note
    thread = path + "/discussion"
    preferences = thread + "/preferences"
    post = dict(item, visibility="campaign")
    call(path, gm, post, method="PUT")
    token = player["token"]
    follow = dict(base=1, following=True)
    call(preferences, viewer, dict(base=1), method="PUT", status=400)
    call(preferences, viewer, dict(follow, base=2), method="PUT", status=409)
    call(preferences, viewer, follow, method="PUT")
    call(preferences, gm, follow, method="PUT")
    assert call(thread + "?base=1", viewer)["following"]
    assert not call(thread + "?base=1", token)["following"]

    def inbox(user):
        return next(m for m in call(materials, user) if m["id"] == note)

    first, second = uid(), uid()
    message = dict(base=1, text="Check the tide chart", mention=player["user_id"])
    entry = thread + "/comments/" + first
    for _ in range(2):
        call(entry, gm, message, method="PUT")
    call(entry, gm, dict(message, mention=uid()), method="PUT", status=409)
    assert not inbox(gm)["unread"]
    assert inbox(viewer)["mentions"] == 0 and inbox(viewer)["first_mention"] is None
    assert inbox(token)["mentions"] == 1
    assert inbox(token)["alerts"] == [dict(id=first, seq=1, mention=True)]
    assert inbox(viewer)["alerts"] == [dict(id=first, seq=1, mention=False)]
    marked = call(thread + "?base=1", token)["comments"][0]
    assert marked["unread"] and marked["mentioned"]
    assert not call(thread + "?base=1", viewer)["comments"][0]["mentioned"]
    call(preferences, token, follow, method="PUT")
    call(thread + "/comments/" + second, gm, message, method="PUT")
    assert inbox(token)["unread"] == 2  # follow and mention deduplicate
    call(preferences, token, dict(base=1, through=first), method="PUT")
    assert inbox(token)["alerts"] == [dict(id=second, seq=2, mention=True)]
    assert inbox(viewer)["unread"] == 2
    call(preferences, viewer, dict(base=1, following=False, through=uid()), method="PUT", status=404)
    assert call(thread + "?base=1", viewer)["following"]
    call(preferences, viewer, dict(base=1, following=False, through=second), method="PUT")
    call(thread + "/comments/" + uid(), gm, message, method="PUT")
    assert not inbox(viewer)["alerts"]
    call(path, gm, dict(post, base=1, text="Revised"), method="PUT")
    call(preferences, token, dict(base=1, through=second), method="PUT", status=409)
    assert inbox(token)["unread"] == 2
    assert call(thread + "?base=2", token)["following"]
    # The recipient can open a mention even beyond the twelve oldest alerts.
    call(preferences, token, dict(base=2, through=inbox(token)["alerts"][-1]["id"]), method="PUT")
    for n in range(12):
        call(thread + "/comments/" + uid(), gm, dict(base=2, text=f"Update {n}"), method="PUT")
    latest = uid()
    call(thread + "/comments/" + latest, gm, dict(message, base=2), method="PUT")
    unseen = inbox(token)
    assert unseen["unread"] == 13 and unseen["mentions"] == 1
    assert len(unseen["alerts"]) == 12 and not any(a["mention"] for a in unseen["alerts"])
    assert unseen["first_mention"] == dict(id=latest, seq=16, mention=True)
    call(path + "/unshare", gm, dict(base=2), method="PUT")
    call(preferences, token, dict(base=3, following=True), method="PUT", status=404)
    assert all(m["id"] != note for m in call(materials, token))
    call(thread + "/comments/" + uid(), gm, dict(message, base=3), method="PUT")
    call(path, gm, dict(post, base=3), method="PUT")
    assert not inbox(token)["alerts"] and not call(thread + "?base=4", token)["following"]
    assert inbox(token)["first_mention"] is None and inbox(token)["mentions"] == 0
    call(path + "?base=4", gm, method="DELETE", status=204)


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
    empty = dict(following=False, comments=[], total=0, reactions=[], more=False)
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
    emojis = materials.removesuffix("/materials") + "/emojis"
    upload = dict(png="iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGP4/58BAAT/Af9dfQKHAAAAAElFTkSuQmCC")
    call(emojis+"/sun", token, upload, method="PUT", status=403)
    call(emojis+"/sun", gm, dict(png="wrong"), method="PUT", status=400)
    call(emojis+"/sun", gm, upload, method="PUT")
    call(emojis+"/sun", gm, upload, method="PUT", status=409)
    assert call(emojis, token)[0]["name"] == "sun"
    call(reaction, gm, dict(like, comment_id=uid()), method="PUT", status=404)
    call(reaction, gm, dict(like, emoji="🤝🤝"), method="PUT", status=400)
    call(reaction, gm, dict(like, emoji="🧑🏽‍🚀"), method="PUT")
    for symbol in ["👍", ":sun:", ":sun:"]:
        call(reaction, gm, dict(like, comment_id=first, emoji=symbol), method="PUT")
    page = call(thread+"?base=1", token)
    assert page["extra_reactions"] == [dict(emoji="🧑🏽‍🚀", mine=False, count=1)]
    assert page["comments"][0]["reactions"] == [dict(emoji=s, mine=False, count=1) for s in [":sun:", "👍"]]
    call(emojis+"/sun", token, method="DELETE", status=403)
    call(emojis+"/sun", gm, method="DELETE")
    call(reaction, gm, dict(like, emoji=":sun:"), method="PUT", status=404)
    call(reaction, gm, dict(like, comment_id=first, active=False), method="PUT")
    assert call(thread+"?base=1", gm)["comments"][0]["reactions"] == []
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


def test(base, env):
    password = env["PWQ_ADMIN_PASSWORD"]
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
            if content and status != 422:
                return json.loads(content)

    call("/workspaces", status=401)
    call("/login", data=dict(username="admin", password="not the password"), status=401)
    login = call("/login", data=dict(username="admin", password=password))
    admin = login["token"]
    device = call("/devices", admin, {"label": "Desktop"})
    pub = device["token"]
    call("/devices", pub, {"label": "Unexpected"}, status=403)
    settings = "/account/settings"
    change = dict(base=0, display_name="Lantern Keeper", default_visibility="selected")
    assert call(settings, pub)["default_visibility"] == "private"
    call(settings, admin, dict(change, default_visibility="everyone"), method="PUT", status=400)
    call(settings, admin, dict(change, preferences={"forward": 999}), method="PUT", status=400)
    assert call(settings, pub, dict(change, preferences={"theme":"Moonmint","backward":5}), method="PUT")["version"] == 1
    assert call(settings, admin)["preferences"]["theme"] == "Moonmint"
    assert call("/workspaces", pub)[0]["preferences"]["backward"] == 5
    call(settings, admin, change, method="PUT", status=409)
    assert call(settings, admin)["display_name"] == "Lantern Keeper"
    assert call("/workspaces", pub)[0]["default_visibility"] == "selected"
    email = dict(current=password, email="keeper@example.org")
    call("/account/email", pub, status=403)
    call("/account/email", pub, email, status=403)
    call("/account/email", admin, dict(email, current="incorrect"), status=403)
    call("/account/email", admin, email, status=204)
    assert call("/account/email", admin)["email"] == email["email"]
    assert email["email"] not in str(call(settings, pub))
    call(settings, admin, dict(change, base=1, display_name="", default_visibility="private"), method="PUT")
    assert call(settings, pub)["preferences"]["backward"] == 5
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
    foundry = dict(entry, id=uid(), foundry=True, source="Foundry",
                   event_details=dict(kind="check", d20=13, total=43, die_style=dict(body=123456)))
    for invalid in [dict(d20=21), dict(world_document="private"), dict(die_style=dict(body=0, url="private"))]:
        malformed = dict(foundry, event_details=dict(foundry["event_details"], **invalid))
        publish(dict(initial, prefix=1, suffix=0, base=1, lines=[malformed], operation_id=uid()), 400)
    publish(dict(initial, prefix=1, suffix=1, base=1, operation_id=uid()), 400)
    splice = dict(initial, prefix=1, suffix=0, base=1, lines=[foundry], operation_id=uid())
    assert publish(splice) == publish(splice) == {"version": 2}
    assert publish(initial) == {"version": 1}
    assert publish(dict(splice, operation_id=uid()), 409)["version"] == 2
    publish(dict(splice, prefix=0), 409)  # same operation ID, different request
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
    heads = ws + "/catalog?revisions="
    expected = {"sessions": [{"id": cid + "/" + sid, "campaign_id": cid, "revision": "2"}]}
    assert call(heads + cid, viewer) == expected
    assert call(heads + cid, pub) == expected
    call(heads + other, viewer, status=404)
    for mode in ["recordings", "view"]:
        call(heads + cid + "&" + mode + "=true", admin, status=400)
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
    assert call(session, pub)["lines"] == [entry]
    assert publish(splice) == {"version": 2}  # replay cannot restore replaced rows
    assert call(session, pub)["version"] == 4

    materials = ws + "/campaigns/" + cid + "/materials"
    item = dict(base=0, title="Ferry", kind="note", text="Investigate", visibility="private")
    call(materials + "/" + uid(), viewer, item, method="PUT", status=403)
    call(materials + "/" + uid(), player["token"], item, method="PUT")
    call(materials + "/" + uid(), gm, dict(item, visibility="gm"), method="PUT")
    handout = materials + "/" + uid()
    share = dict(item, kind="handout", visibility="selected", recipients=[player["user_id"]])
    png = ("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8"
           "/x8AAwMCAO+ip1sAAAAASUVORK5CYII=")
    exercise_private_sync(call, materials, item, png, gm, player["token"])
    exercise_gallery(call, materials, share, png, gm, player["token"], viewer)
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
    # Knowledge shares the safe tag, relation and cover routes. Older clients
    # may edit a title but may not publish a cover unseen to a broader audience.
    rich = dict(knowledge, base=1, tags=["port"], related=[handout.split("/")[-1]], png=png)
    call(standalone, gm, dict(rich, secrets=[]), method="PUT", status=400)
    call(standalone, gm, dict(rich, related=[uid()]), method="PUT", status=400)
    call(standalone, gm, dict(rich, png="invalid"), method="PUT", status=400)
    call(standalone, gm, rich, method="PUT")
    call(standalone, gm, dict(knowledge, base=2, title="Updated"), method="PUT")
    cover = standalone + "/image?base="
    call(cover+"3", viewer, status=404)
    assert call(cover+"3", gm) == png
    update = dict(rich, base=3, visibility="campaign")
    del update["png"]
    call(standalone, gm, update, method="PUT", status=409)
    call(standalone, gm, dict(update, reviewed_cover=True), method="PUT")
    public = next(m for m in call(materials, viewer) if m["id"] == standalone.split("/")[-1])
    assert public["related"] == [] and public["tags"] == ["port"] and public["has_image"]
    assert "png" not in public and call(cover+"4", viewer) == png
    allowed = next(m for m in call(materials, player["token"]) if m["id"] == public["id"])
    assert allowed["related"] == rich["related"]
    call(standalone + "/unshare", gm, dict(base=4), method="PUT")
    call(cover+"5", viewer, status=404)

    standalone = materials + "/" + uid()
    call(standalone, gm, knowledge, method="PUT")
    for invalid in [dict(event_date="1900-02-29"), dict(event_end="2027-12-05"),
                    dict(event_date="2027-10-05", event_end="2027-10-04"),
                    dict(progress="blocked"), dict(category="Quest", progress="invented")]:
        call(standalone, gm, dict(knowledge, base=1, **invalid), method="PUT", status=400)
    story = dict(event_date="2000-02-29", event_end="2000-03-01", progress="active")
    call(standalone, gm, dict(knowledge, base=1, category="Quest", **story), method="PUT")
    # Legacy clients omit story fields on edit. Explicit nulls clear dates.
    call(standalone, gm, dict(knowledge, base=2, category="Quest", title="Revised"), method="PUT")
    shared_id = standalone.split("/")[-1]
    revised = next(m for m in call(materials, gm) if m["id"] == shared_id)
    assert story.items() <= revised.items()
    assert all(m["id"] != shared_id for m in call(materials, viewer))
    call(standalone, gm, dict(knowledge, base=3, event_date=None, event_end=None), method="PUT")
    reverted = next(m for m in call(materials, gm) if m["id"] == shared_id)
    assert not story.keys() & reverted.keys()
    exercise_combination(call, materials, item, player["token"], gm, editor)
    exercise_review(call, materials, item, player, gm, viewer, editor)
    exercise_alerts(call, materials, item, player, gm, viewer)
    exercise_discussion(call, materials, item, player, gm, viewer, admin, editor)
    # Notebook secrets are withheld on the wire, even if a save forges a reveal.
    note_id, block_id = uid(), uid()
    note_path = materials + "/" + note_id
    toggle = note_path + "/secrets/" + block_id
    block = dict(id=block_id, text="Lantern code", revealed=True)
    draft = dict(item, visibility="campaign", tags=["coast"], png=png,
                 related=[handout.split("/")[-1]], secrets=[block])
    call(note_path, player["token"], draft, method="PUT", status=403)
    call(note_path, gm, draft, method="PUT")
    def read_note(token):
        return next(v for v in call(materials, token) if v["id"] == note_id)
    first_change = read_note(gm)["changed_at"]
    assert first_change and first_change == read_note(viewer)["changed_at"]
    assert read_note(gm)["secrets"][0]["revealed"] is False
    assert read_note(viewer)["related"] == [] and read_note(viewer)["secrets"] == []
    assert read_note(player["token"])["related"] == draft["related"]
    assert "Lantern code" not in json.dumps(call(materials, admin))
    call(toggle, editor, dict(base=1, revealed=True), method="PUT", status=403)
    call(toggle, gm, dict(base=1, revealed=True), method="PUT")
    assert read_note(viewer)["changed_at"] != first_change
    assert read_note(viewer)["secrets"] == [block]
    call(toggle, gm, dict(base=1, revealed=False), method="PUT", status=409)
    call(toggle, gm, dict(base=2, revealed=False), method="PUT")
    assert not read_note(viewer)["secrets"]
    call(toggle, gm, dict(base=3, revealed=True), method="PUT")
    call(note_path, gm, dict(draft,base=4,secrets=[dict(block,text="Second code")]), method="PUT")
    assert not read_note(viewer)["secrets"]
    call(note_path+"?base=5",gm,method="DELETE",status=204)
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
    # Removing the last session no longer deletes the campaign library.
    assert call(thread + "?base=5", gm) == after_revocation
    call(thread + "?base=5", player["token"], status=404)
    assert not call(ws + "/catalog", viewer)["sessions"]
    call("/devices/" + device["id"], admin, method="DELETE", status=204)
    call("/workspaces", pub, status=401)
    exercise_departures(base, env, call, login, password, dict(initial, live=False))
    print("Session sync, CAS, revocation, private materials and discussion passed")


def exercise_departures(base, env, call, login, password, initial):
    admin = login["token"]
    ws = "/workspaces/" + call("/workspaces", admin, {"name": "Island"})["id"]
    cid, other = uid(), uid()
    publish = ws + "/publish"
    for ident in [cid, other]:
        call(publish, admin, dict(initial, campaign_id=ident), method="PUT")
    session = ws + "/sessions/" + cid + "/" + initial["id"]
    members = ws + "/members?campaign_id=" + cid
    endpoint = ws + "/campaigns/" + cid + "/leave"
    leave = dict(action="leave")
    delete = dict(action="delete", confirmation="DELETE")

    def member(name, scope=None):
        code = call(ws + "/invitations", admin, dict(role="viewer", campaign_id=scope))
        return call("/register", data=dict(code, username=name, password=password))

    invited = member("casey", cid)
    outside = member("taylor", other)
    broad = member("alex")
    promoted = member("blair")
    temporary = member("pax", cid)
    chosen = dict(action="transfer", successor=promoted["user_id"])
    native = call("/devices", admin, {"label": "Mobile"})["token"]
    call(endpoint, native, delete, status=403)
    call(endpoint, admin, leave, status=403)
    call(endpoint, admin, dict(delete, confirmation=""), status=400)
    call(endpoint, admin, dict(chosen, successor=login["user_id"]), status=400)
    call(endpoint, admin, dict(chosen, successor=outside["user_id"]), status=404)
    call(endpoint, outside["token"], leave, status=404)
    call(endpoint, broad["token"], delete, status=403)
    call(endpoint, broad["token"], chosen, status=403)
    # A workspace-wide reader leaves one campaign, later rejoins,
    # and may read the public thread again but loses old personal alerts.
    public = ws + "/campaigns/" + cid + "/materials"
    note = public + "/" + uid()
    thread = note + "/discussion"
    call(note, admin, dict(base=0, kind="note", title="Map", text="Voyage",
                           visibility="campaign"), method="PUT")
    call(thread + "/preferences", broad["token"], dict(base=1, following=True), method="PUT")
    call(thread + "/comments/" + uid(), admin, dict(base=1, text="The ferry"), method="PUT")
    assert call(public, broad["token"])[0]["unread"] == 1
    call(endpoint, broad["token"], leave, status=204)
    call(thread + "?base=1", broad["token"], status=404)
    call(thread + "/comments/" + uid(), admin,
         dict(base=1, text="New route", mention=broad["user_id"]), method="PUT")
    call(endpoint, temporary["token"], leave, status=204)
    assert call("/workspaces", temporary["token"]) == []
    assert call("/account", temporary["token"])["username"] == "pax"
    assert call("/workspaces", broad["token"])[0]["departed_campaigns"] == [cid]
    call(session, broad["token"], status=404)
    call(members, broad["token"], status=404)
    assert len(call(ws + "/catalog", broad["token"])["sessions"]) == 1
    call(endpoint, admin, dict(chosen, successor=broad["user_id"]), status=404)
    assert {m["name"] for m in call(members, admin)} == {"admin", "blair", "casey"}
    call(ws + "/campaigns/" + cid + "/materials/" + uid(), admin,
         dict(base=0, kind="handout", title="Ferry", text="Test",
              visibility="selected", recipients=[broad["user_id"]]), method="PUT", status=400)
    # Start from the delegated in-place grant left by an older release.
    # The next transfer must take this campaign out of the old workspace.
    seed_legacy_transfer(env, ws, cid, promoted["user_id"])
    call(session, native, status=404)
    call(endpoint, admin, delete, status=404)
    call(ws + "/invitations", admin, dict(role="editor", campaign_id=cid), status=404)
    call(ws + "/members/" + promoted["user_id"], admin, method="DELETE", status=404)
    assert len(call(ws + "/catalog", admin)["sessions"]) == 1

    # Ownership changes for this campaign only. No workspace escalation.
    first = promoted["token"]
    info = call("/workspaces", first)[0]
    assert info["role"] == "viewer" and info["username"] == "blair" and info["owned_campaigns"] == [cid]
    assert [m["name"] for m in call(members, first) if m["campaign_owner"]] == ["blair"]
    call(ws + "/invitations", first, dict(role="editor"), status=403)
    # A new targeted invitation does not restore former ownership or grant
    # the same role to the other campaigns in this workspace.
    come_back = call(ws + "/invitations", first, dict(role="player", campaign_id=cid))
    call("/join", admin, come_back)
    rejoin = call(ws + "/invitations", first, dict(role="viewer", campaign_id=cid))
    call("/join", broad["token"], rejoin)
    assert not call(public, broad["token"])[0]["alerts"]
    restored = call(thread + "?base=1", broad["token"])
    assert restored["total"] == 2 and not restored["following"]
    returned = next(w for w in call("/workspaces", admin) if w["id"] == ws.split("/")[-1])
    assert returned["role"] == "owner" and returned["campaign_roles"] == {cid: "player"}
    assert returned["departed_campaigns"] == []
    assert call(session, admin)["id"] == initial["id"]
    assert [m["name"] for m in call(members, admin) if m["campaign_owner"]] == ["blair"]
    call(endpoint, admin, delete, status=403)
    call(publish, admin, dict(initial, campaign_id=cid, id=uid()), method="PUT", status=403)
    call(ws + "/invitations", admin, dict(role="gm", campaign_id=cid), status=403)
    call(endpoint, admin, leave, status=204)
    call(publish, first, dict(initial, campaign_id=other), method="PUT", status=403)
    call(publish, first, dict(initial, campaign_id=cid, id=uid(), operation_id=uid()), method="PUT")
    stale = call(ws + "/invitations", first, dict(role="editor", campaign_id=cid))
    call(endpoint, first, dict(chosen, successor=invited["user_id"]), status=204)
    call("/join", broad["token"], stale, status=403)
    call(session, first, status=404)
    second = invited["token"]
    call(session, second, status=404)
    destination = accept_handoff(base, second, cid, name="Casey's library")
    new_session = destination + "/sessions/" + cid + "/" + initial["id"]
    assert call(new_session, second)["id"] == initial["id"]
    for former in [admin, first, broad["token"]]:
        call(new_session, former, status=404)
    roster = call(destination + "/members?campaign_id=" + cid, second)
    assert [m["name"] for m in roster if m["campaign_owner"]] == ["casey"]
    call(destination + "/campaigns/" + cid + "/leave", second, delete, status=204)
    assert not call(destination + "/campaigns", second)
    call(new_session, second, status=404)
    call(publish, admin, dict(initial, campaign_id=cid), method="PUT", status=404)
    assert len(call(ws + "/catalog", admin)["sessions"]) == 1


if __name__ == "__main__":
    with database() as instance, server(instance) as host:
        test(host, instance)
