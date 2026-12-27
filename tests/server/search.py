"""Synthetic campaign search, account boundaries, incremental updates and revocation."""
from accounts import api
from media import database, server, uid


def exercise(env, base):
    def call(*args, **kwargs):
        return api(base, *args, **kwargs)

    password = env["PWQ_ADMIN_PASSWORD"]
    owner = call("/login", body=dict(username="admin", password=password))["token"]
    workspace = "/workspaces/" + call("/workspaces", owner)[0]["id"]
    cid, sid, hidden = uid(), uid(), uid()
    campaign = workspace + "/campaigns/" + cid
    path = campaign + "/search"
    saved = path + "es"

    def publish(key, title, text, count, version=0):
        lines = [dict(id=uid(), speaker="River Stone", actor="Skipper", tag="ic",
                      time="12:02", text=text, notes=[dict(id=uid(), text="Private marker", colour=3)])
                 for _ in range(count)]
        call(workspace + "/publish", owner, dict(campaign_id=cid, id=key, live=False,
             name=title, campaign="Harbour", lines=lines, references=[], base=version,
             revision=str(version + 1), operation_id=uid()), "PUT")
        return lines

    lines = publish(sid, "Ferry Ride", "We found the token under the pier", 51)
    publish(hidden, "Unseen", "The other token", 1)
    invite = call(workspace + "/invitations", owner, dict(role="player"))
    account = call("/register", body=dict(username="visitor", password=password, **invite))
    player = account["token"]
    access = campaign + "/access"
    member = access + "/" + account["user_id"]
    policy = dict(role="player", revision=None, sessions=[sid], tracks=[], edit=False, audio=False,
                  copy=False, transcript=True, publish=False)
    call(member, owner, policy, "PUT", 204)
    device = call("/devices", player, dict(label="Reader"))["token"]
    call(path, device, dict(query="token"), status=403)
    call(path, player, dict(query="x" * 513), status=400)
    call(path, player, dict(query="tag:bad"), status=400)
    first = call(path, player, dict(query="token"))
    assert first["more"] and len(first["rows"]) == 50
    assert [row["line"] for row in first["rows"]] == [line["id"] for line in lines[:50]]
    assert not any("notes" in row for row in first["rows"])
    second = call(path, player, dict(query="token", after=[sid, 50]))
    assert not second["more"] and [row["line"] for row in second["rows"]] == [lines[-1]["id"]]
    query = 'speaker:"River Stone" actor:skipper session:"Ferry Ride" tag:ic has:highlight colour:3 "the pier"'
    assert call(path, player, dict(query=query)) == first
    assert len(call(path, owner, dict(query="other"))["rows"]) == 1
    assert not call(path, player, dict(query="other"))["rows"]
    assert not call(path, owner, dict(query="Private marker"))["rows"]
    identifier = call(saved, player, dict(query=query))["id"]
    assert call(saved, player, dict(query=query))["id"] == identifier
    assert not call(saved, owner)
    call(saved + "/" + identifier, owner, method="DELETE", status=404)
    assert call(saved, player) == [dict(id=identifier, query=query)]
    publish(sid, "Ferry Ride", "A different passage", 1, 1)
    assert not call(path, player, dict(query="token"))["rows"]
    assert len(call(path, player, dict(query="passage"))["rows"]) == 1
    call(saved + "/" + identifier, player, method="DELETE")
    assert not call(saved, player)
    policy.update(revision=call(access, owner)["members"][0]["policy"]["revision"], transcript=False)
    call(member, owner, policy, "PUT", 204)
    call(path, player, dict(query="passage"), status=403)
    call(saved, player, status=403)
    print("Search scope, paging, saved queries, updates and revocation passed")


if __name__ == "__main__":
    with database() as settings, server(settings) as origin:
        exercise(settings, origin)
