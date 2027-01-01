"""Secret-free invitation review, individual revocation and racing registration."""
from concurrent.futures import ThreadPoolExecutor
import base64
import hashlib
import json
import secrets
import subprocess

from accounts import accept_handoff, api, seed_legacy_transfer
from media import database, server, uid


def campaign_lifecycle(owner, password, west, east):
    # Two replicas must agree on an empty campaign without a fake session.
    ws = "/workspaces/" + api(west, "/workspaces", owner, dict(name="Journeys"))["id"]
    path = ws + "/campaigns"
    for invalid in ("  ", "é" * 81, "one\ntwo"):
        api(west, path, owner, dict(name=invalid), status=400)
    device = api(west, "/devices", owner, dict(label="Device"))["token"]
    api(west, path, device, dict(name="Denied"), status=403)
    page = api(west, path, owner, dict(name="  First story  "))
    cid = page["id"]
    camp = path + "/" + cid
    assert page["name"] == "First story"
    api(west, path, owner, dict(name="Hidden"))
    assert len(api(east, path, device)) == 2
    assert api(east, camp + "/access", owner)["sessions"] == []
    note = dict(base=0, title="Opening", kind="handout", text="At the pier", visibility="campaign")
    api(west, camp + "/materials/" + uid(), owner, note, "PUT")
    invite = api(west, ws + "/invitations", owner, dict(role="player", campaign_id=cid, hold_sessions=True))
    member = api(east, "/register", body=dict(invite, username="firstmate", password=password))
    player = member["token"]
    assert api(east, path, player) == [page]
    api(west, path, player, dict(name="Denied"), status=403)
    assert api(east, camp + "/materials", player)[0]["title"] == note["title"]
    access = api(east, camp + "/access", owner)["members"][0]
    assert access["role_source"] == "campaign"
    rights = dict(role="player", revision=access["policy"]["revision"], sessions=[], tracks=[],
                  edit=False, audio=False, copy=False, transcript=False, publish=False)
    api(west, camp + "/access/" + member["user_id"], owner, rights, "PUT", 204)
    assert api(east, ws + "/catalog?view=true", player)["notebooks"][0]["campaign_id"] == cid
    publish = dict(campaign_id=cid, id=uid(), campaign="First story", name="One", live=False,
                   revision="1", operation_id=uid(), base=0, references=[], lines=[])
    api(west, ws + "/publish", owner, dict(publish, campaign_id="00000000-0000-0000-0000-000000000000"), "PUT", 400)
    api(west, ws + "/publish", owner, publish, "PUT")
    assert not api(east, ws + "/catalog?view=true", player)["sessions"]
    api(west, ws + "/sessions/" + cid + "/" + publish["id"] + "?base=1", owner, method="DELETE")
    assert api(east, camp + "/materials", player)[0]["title"] == note["title"]
    api(west, camp + "/leave", owner, dict(action="transfer", successor=member["user_id"]), status=204)
    assert page not in api(east, path, owner)
    api(east, camp + "/materials", player, status=404)
    destination = accept_handoff(east, player, cid, name="Firstmate's tables")
    moved = destination + "/campaigns/" + cid
    assert api(west, destination + "/campaigns", player) == [page]
    assert api(west, moved + "/materials", player)[0]["title"] == note["title"]
    api(west, moved + "/materials", owner, status=404)
    api(east, moved + "/leave", player, dict(action="delete", confirmation="DELETE"), status=204)
    assert [item["name"] for item in api(west, path, owner)] == ["Hidden"]
    api(west, camp + "/materials", owner, status=404)


def check_guest(env, west, east):
    password = env["PWQ_ADMIN_PASSWORD"]
    owner = api(west, "/login", body=dict(username="admin", password=password))["token"]
    wid = api(west, "/workspaces", owner, dict(name="Outreach"))["id"]
    ws = "/workspaces/" + wid
    cid = api(west, ws + "/campaigns", owner, dict(name="Guest table"))["id"]
    camp = ws + "/campaigns/" + cid
    invite = ws + "/invitations"
    seed = dict(role="viewer", campaign_id=cid, guest_hours=6)
    for invalid in [dict(seed,role="gm"), dict(seed,guest_hours=1), dict(seed,campaign_id=None)]:
        api(west, invite, owner, invalid, status=400)
    note = dict(base=0, title="Handout", kind="handout", text="The pier", visibility="campaign")
    api(west, camp + "/materials/" + uid(), owner, note, "PUT")
    endpoint = ws + "/guest-invitations"
    api(west, endpoint, owner, dict(role="viewer", campaign_id=cid),status=400)
    link = api(east, endpoint, owner, seed)
    member = api(west, "/register", body=dict(link, username="visitor", password=password))
    token, user = member["token"], member["user_id"]
    assert api(east, camp + "/materials", token)[0]["title"] == "Handout"
    private = dict(note,title="Do not expose",visibility="private")
    api(west, camp+"/materials/"+uid(), owner, private,"PUT")
    preview = api(east, camp+"/access", owner)
    assert preview["writing"] == {"total":2,"campaign":1,"gm":0,"selected":{}}
    assert "Do not expose" not in json.dumps(preview)
    access = preview["members"][0]
    assert access["guest_until"] and access["policy"]["transcript"]
    targeted = dict(note, visibility="selected", recipients=[user], title="Guest only")
    api(west, camp + "/materials/" + uid(), owner, targeted, "PUT")
    before = api(east, camp + "/access", owner)
    assert before["writing"]["selected"] == {user: 1}
    assert targeted["title"] not in json.dumps(before)
    assert api(west, "/workspaces", token)[0]["guest_until"] == access["guest_until"]
    assert any(m["guest_until"] == access["guest_until"] for m in api(east, ws+"/members", owner))
    assert not any(m["guest_until"] for m in api(east, ws+"/members", token))
    assert not any(access["policy"][key] for key in ("copy", "edit", "audio", "publish"))
    api(east, camp + "/leave", owner, dict(action="transfer",successor=user), status=404)
    new_link = api(west, invite, owner, dict(role="player",campaign_id=cid))
    api(east, "/join", token, new_link, status=409)
    subprocess.run(["psql", "-Xq", "-v", "ON_ERROR_STOP=1", env["PWQ_DATABASE_URL"],
                    "-c", f"UPDATE memberships SET guest_until=now() WHERE workspace_id='{wid}' AND guest_until IS NOT NULL"], check=True)
    assert not api(west, "/workspaces", token)
    assert not api(east, camp + "/access", owner)["members"]
    api(east, camp + "/materials", token, status=404)
    api(west, ws + "/catalog?view=true", token, status=404)
    expired = api(east, camp + "/access", owner)
    assert not expired["members"] and expired["writing"]["selected"] == {}
    assert user not in json.dumps(expired)
    api(east, "/join", token, new_link)
    assert api(west, "/workspaces", token)[0]["role"] == "player"
    print("Guest scope, expiry and explicit re-invitation passed")


def check_links(env, west, east):
    password = env["PWQ_ADMIN_PASSWORD"]
    owner = api(west, "/login", body=dict(username="admin", password=password))["token"]
    wid = api(west, "/workspaces", owner, dict(name="Links"))["id"]
    ws = "/workspaces/" + wid
    cid = api(west, ws + "/campaigns", owner, dict(name="Harbour"))["id"]
    path = ws + "/invitations"
    link = api(west, path, owner, dict(role="player", campaign_id=cid, hold_sessions=True))
    api(west, "/join/preview", body=link, status=401)
    def signup(name):
        return dict(username=name, password=password, defer_join=True, invitation=link["invitation"])
    token = api(east, "/register", body=signup("linkuser"))["token"]
    assert api(west, "/workspaces", token) == []
    api(west, "/register", body=signup("duplicate"), status=403)
    api(west, "/join/decline", owner, link, status=404)
    api(east, "/join", owner, link, status=403)
    preview = api(west, "/join/preview", token, link)
    assert preview["campaign"] == "Harbour" and preview["workspace"] == "Links"
    assert preview["role"] == "player" and preview["hold_sessions"]
    assert link["invitation"] not in json.dumps(preview)
    assert api(east, "/join", token, link) == {"id":wid,"campaign":cid}
    api(east, "/join/preview", token, link, status=404)
    invite = api(west, path, owner, dict(role="viewer",campaign_id="00000000-0000-0000-0000-000000000000"))
    assert api(west, "/join/preview", token, invite)["campaign"] is None
    api(east, "/join/decline", token, invite, status=204)
    api(west, "/join", token, invite, status=403)
    invite = api(west, path, owner, dict(role="viewer",campaign_id="00000000-0000-0000-0000-000000000000"))
    with ThreadPoolExecutor(2) as pool:
        yes=pool.submit(api,west,"/join",token,invite,status=None)
        no=pool.submit(api,east,"/join/decline",token,invite,status=None)
        assert (yes.result(),no.result()) in [(200,404),(403,204)]
    print("Link preview, registration reservation, scoped acceptance and racing decline passed")


def check(env, west, east):
    password = env["PWQ_ADMIN_PASSWORD"]
    owner = api(west, "/login", body=dict(username="admin", password=password))["token"]
    workspace = "/workspaces/" + api(west, "/workspaces", owner)[0]["id"]
    path = workspace + "/invitations"
    cid = uid()
    scope = "?campaign_id=" + cid
    api(west, workspace + "/publish", owner, dict(campaign_id=cid, id=uid(), campaign="Seaside", name="One",
        live=False, revision="1", operation_id=uid(), base=0, references=[], lines=[]), "PUT")
    app = api(west, "/devices", owner, dict(label="Synthetic device"))["token"]
    member = api(west, "/register", body=dict(username="crew", password=password,
        **api(west, path, owner, dict(role="viewer", campaign_id=cid))))
    guest = member["token"]
    full = api(east, path, owner, dict(role="editor"))
    book = api(west, path, owner, dict(role="viewer", campaign_id=cid, hold_sessions=True))
    for token in [app, guest]:
        api(west, path, token, status=403)
        api(east, path + scope, token, status=403)
        api(east, path + "/" + book["id"] + scope, token, method="DELETE", status=403)
    assert api(west, path, owner)[0]["id"] == full["id"]
    row, = api(east, path + scope, owner)
    assert set(row) == {"id", "role", "expires", "hold_sessions"}
    assert row["id"] == book["id"] and row["hold_sessions"] and row["role"] == "viewer"
    api(east, path + "/" + book["id"], owner, method="DELETE", status=404)
    api(east, path + "/" + full["id"] + scope, owner, method="DELETE", status=404)
    api(east, path + "/" + book["id"] + scope, owner, method="DELETE", status=204)
    api(west, path + "/" + book["id"] + scope, owner, method="DELETE", status=404)
    api(west, "/register", body=dict(username="tide", password=password, **book), status=403)
    assert not api(west, path + scope, owner)
    audit = api(west, workspace + "/audit", owner)
    assert audit[0]["action"] == "Revoked invitation"
    assert all(invite["invitation"] not in json.dumps(audit) for invite in (book, full))

    other = api(west, "/workspaces", owner, dict(name="Fleet"))["id"]
    api(east, "/workspaces/" + other + "/invitations/" + full["id"], owner, method="DELETE", status=404)
    contender = api(west, "/register", body=dict(username="tide", password=password, **full))
    invite = api(west, path, owner, dict(role="player"))
    separate = api(west, "/workspaces", contender["token"], dict(name="Separate"))["id"]
    # An independent account can redeem the code only if revocation loses.
    independent = api(east, "/register", body=dict(username="jetty", password=password,
        **api(west, "/workspaces/" + separate + "/invitations", contender["token"], dict(role="viewer"))))
    with ThreadPoolExecutor(2) as group:
        redeem = group.submit(api, east, "/join", independent["token"], invite, status=None)
        revoke = group.submit(api, west, path + "/" + invite["id"], owner, method="DELETE", status=None)
        result = redeem.result(), revoke.result()
    assert result in ((200, 404), (403, 204)), result
    joined = any(m["user_id"] == independent["user_id"] for m in api(east, workspace + "/members", owner))
    assert joined == (result[0] == 200)
    assert not api(west, path, owner)

    # Delegated legacy owners still manage campaign-scoped invitations only.
    seed_legacy_transfer(env, workspace, cid, member["user_id"])
    delegated = api(east, path, guest, dict(role="editor", campaign_id=cid))
    api(west, path + scope, owner, status=404)
    api(west, path, guest, status=403)
    api(west, path + "/" + delegated["id"] + scope, guest, method="DELETE", status=204)
    issued = {api(west, path, owner, dict(role="player"))["id"] for _ in range(51)}
    page = api(east, path, owner)
    assert len(page) == 50
    api(west, path + "/" + page[-1]["id"], owner, method="DELETE", status=204)
    rest = api(east, path + "?after=" + page[-1]["id"], owner)
    assert len(rest) == 1 and issued == {x["id"] for x in page + rest}
    summary = workspace + "/invitation-summary"
    api(west, summary, guest, status=403)
    preview = api(west, summary, owner)
    assert set(preview) == {"count", "revision"} and preview["count"] == 50
    # Replacing one link leaves the count unchanged and invalidates the preview.
    api(west, path + "/" + rest[0]["id"], owner, method="DELETE", status=204)
    api(east, path, owner, dict(role="viewer"))
    api(east, path + "?revision=" + preview["revision"], owner, method="DELETE", status=409)
    updated = api(west, summary, owner)
    assert updated["count"] == 50 and updated["revision"] != preview["revision"]
    api(west, path + "?revision=" + updated["revision"], owner, method="DELETE", status=204)
    assert not api(east, path, owner)
    campaign_lifecycle(owner, password, west, east)
    print("Scoped invitations, secret-free review, racing revocation, delegation and paging passed")


def registration(env):
    credentials = dict(username="mariner", password=env["PWQ_ADMIN_PASSWORD"])
    with server(env) as closed:
        assert api(closed, "/registration") == {"require_invitation": True}
        for extra in [{}, {"invitation": "  "}]:
            api(closed, "/register", body=dict(credentials, **extra), status=403)
    with server(dict(env, PWQ_REQUIRE_INVITATION="false")) as opened:
        assert api(opened, "/registration") == {"require_invitation": False}
        owner = api(opened, "/login", body=dict(credentials, username="admin"))["token"]
        original = "/workspaces/" + api(opened, "/workspaces", owner)[0]["id"]
        # Invalid codes must never silently create an uninvited account.
        api(opened, "/register", body=dict(credentials, invitation="invalid"), status=403)
        token = api(opened, "/register", body=credentials)["token"]
        assert not api(opened, "/workspaces", token)
        api(opened, original + "/catalog", token, status=404)
        fresh = api(opened, "/workspaces", token, dict(name="My charts"))["id"]
        assert [w["id"] for w in api(opened, "/workspaces", token)] == [fresh]
        code = api(opened, original + "/invitations", owner, dict(role="viewer"))
        member = api(opened, "/register", body=dict(credentials, username="helmsman", **code))
        space, = api(opened, "/workspaces", member["token"])
        assert original.endswith(space["id"]) and space["role"] == "viewer"
        api(opened, "/register", body=dict(credentials, username="deckhand", **code), status=403)
        blank = api(opened, "/register", body=dict(credentials, username="deckhand", invitation=" "))
        assert not api(opened, "/workspaces", blank["token"])
    with server(dict(env, PWQ_REQUIRE_INVITATION="true")) as closed:
        api(closed, "/register", body=dict(credentials, username="newcomer"), status=403)
        assert api(closed, "/login", body=credentials)["token"]


def check_players(env, west, east):
    password = env["PWQ_ADMIN_PASSWORD"]
    admin = api(west, "/login", body=dict(username="admin", password=password))["token"]
    ws = "/workspaces/" + api(west, "/workspaces", admin, dict(name="Maps"))["id"]
    invite = ws + "/invitations"
    first, second, excluded = [uid() for _ in range(3)]
    session = uid()
    line = dict(id=uid(), speaker="Morgan", text="The key", actor="Fern", tag="ic", time="12:01", notes=[])
    for cid in (first, second, excluded):
        api(west, ws + "/publish", admin, dict(campaign_id=cid, id=session if cid == second else uid(),
            campaign="Map", name="One", live=False, revision="1", operation_id=uid(), base=0,
            references=[], lines=[line] if cid == second else []), "PUT")
    account = api(west, "/register", body=dict(username="morgan", password=password,
        **api(west, invite, admin, dict(role="player", campaign_id=first))))
    token = account["token"]
    people = "/account/players"
    a, b = [api(west, people, token, dict(name=name))["id"] for name in ("Fern", "Willow")]
    assert len(api(east, people, token)) == 2 and not api(east, people, admin)
    path = ws + "/campaigns/"
    roster = path + second + "/players"
    api(west, roster, token, status=404)
    code = api(west, invite, admin, dict(role="player", campaign_id=second))
    api(east, "/join", token, code)
    assert {s["campaign_id"] for s in api(west, ws + "/catalog", token)["sessions"]} == {first, second}
    api(west, path + excluded + "/players", token, dict(player_id=a), status=404)
    api(west, roster, admin, dict(player_id=a), status=404)
    api(west, roster, token, dict(player_id=a))
    row, = api(east, roster, admin)
    assert row["mine"] is None and row["name"] == "Fern" and a not in json.dumps(row)
    mine, = api(west, roster, token)
    assert mine["mine"] == a and not mine["can_set_level"]
    assert row["level"] is None and row["can_set_level"]
    level = roster + "/" + row["id"]
    update = dict(expected=None, level=1)
    api(west, level, token, update, "PUT", status=403)
    # A signed-in phone can edit just levels. It cannot manage account
    # assignments, perform stale edits, or pass this grant to a QR browser.
    phone = api(west, "/native/password", body=dict(username="admin", password=password, platform="android"))
    native = phone["token"]
    assert api(east, roster, native)[0]["can_set_level"]
    api(east, roster, native, dict(player_id=a), status=403)
    api(east, level, native, update, "PUT", status=204)
    api(west, level, native, update, "PUT", status=409)
    api(west, level, native, dict(expected=1, level=None), "PUT", status=204)
    verifier = secrets.token_urlsafe(32)
    challenge = base64.urlsafe_b64encode(hashlib.sha256(verifier.encode()).digest()).decode().rstrip("=")
    qr = api(west, "/browser/qr", body=dict(challenge=challenge, origin="https://pwq.invalid"))
    api(east, "/native/approve", native, dict(id=qr["id"]), status=204)
    proof = dict(method="qr", id=qr["id"], verifier=verifier)
    browser = api(west, "/browser/exchange", body=proof)["token"]
    assert not api(east, roster, browser)[0]["can_set_level"]
    api(east, level, browser, update, "PUT", status=403)
    api(west, "/devices/" + phone["id"], admin, method="DELETE", status=204)
    api(east, level, native, update, "PUT", status=401)
    assert api(west, level, admin, dict(expected=None), "PUT", status=None) in (400, 422)
    for invalid in (0, 21):
        api(west, level, admin, dict(update, level=invalid), "PUT", status=400)
    api(west, level, admin, update, "PUT", status=204)
    assert api(east, roster, token)[0]["level"] == 1
    api(east, level, admin, dict(update, level=20), "PUT", status=409)
    api(east, level, admin, dict(expected=1, level=20), "PUT", status=204)
    assert api(west, roster, token)[0]["level"] == 20
    api(west, level, admin, dict(expected=20, level=None), "PUT", status=204)
    assert api(east, roster, token)[0]["level"] is None
    api(west, people + "/" + a, token, method="DELETE", status=409)
    # Two characters on one account and an identically named character on a
    # different account must not change the scope of a Knowledge recipient.
    second_role = api(east, roster, token, dict(player_id=b))["id"]
    other = api(west, "/register", body=dict(username="birch", password=password,
        **api(west, invite, admin, dict(role="player", campaign_id=second))))
    fern = api(west, people, other["token"], dict(name="Fern"))["id"]
    lookalike = api(east, roster, other["token"], dict(player_id=fern))["id"]
    assert len(api(west, roster, admin)) == 3
    pages = path + second + "/materials"
    claim = pages + "/" + uid()
    reader = account["user_id"]
    entry = dict(base=0, kind="knowledge", category="Character", title="Fern", text="The vault",
                 visibility="selected", recipients=[reader], session=session, line=line["id"], source_version=1)
    for recipients in ([a], [row["id"]], [reader, second_role], [reader, reader], [lookalike]):
        api(west, claim, admin, dict(entry, recipients=recipients), "PUT", status=400)
    api(east, claim, admin, entry, "PUT")
    disclosed, = api(west, pages, token)
    assert disclosed["text"] == "The vault" and not disclosed["recipients"]
    assert not api(east, pages, other["token"])
    assert not api(west, path + first + "/materials", token)
    writing = api(east, path + second + "/access", admin)["writing"]
    assert writing["selected"] == {reader: 1}
    preview = claim + "/reader-citation?base=1&reader="
    assert api(west, preview + reader, admin)["text"] == line["text"]
    for denied in (a, row["id"], second_role, lookalike, other["user_id"]):
        api(east, preview + denied, admin, status=404)
    api(west, roster + "/" + second_role, token, method="DELETE", status=204)
    api(east, roster + "/" + lookalike, other["token"], method="DELETE", status=204)
    assert api(west, preview + reader, admin)["text"] == line["text"]
    api(east, path + first + "/players", token, dict(player_id=b))
    api(west, path + first + "/leave", token, dict(action="leave"), status=204)
    assert {s["campaign_id"] for s in api(east, ws + "/catalog", token)["sessions"]} == {second}
    assert not api(west, path + first + "/players", admin)
    api(west, people + "/" + b, token, method="DELETE", status=204)
    assert len(api(east, roster, token)) == 1
    api(west, ws + "/members/" + account["user_id"], admin, method="DELETE", status=204)
    assert not api(east, roster, admin)
    api(west, roster, token, status=404)
    api(east, pages, token, status=404)
    api(east, preview + reader, admin, status=404)
    api(west, people + "/" + a, token, method="DELETE", status=204)
    print("Private players, scoped campaign joins and cross-replica revocation passed")

if __name__ == "__main__":
    with database() as fixture:
        with server(fixture) as first, server(fixture) as second:
            check(fixture, first, second)
            check_players(fixture, first, second)
            check_links(fixture, first, second)
    with database() as fixture:
        with server(fixture) as first, server(fixture) as second:
            check_guest(fixture, first, second)
        registration(fixture)
