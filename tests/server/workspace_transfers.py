"""Workspace ownership and campaign retention across disposable replicas."""
from accounts import api
from media import database, server, uid


def exercise(env, west, east):
    password = env["PWQ_ADMIN_PASSWORD"]
    sender = api(west, "/login", body=dict(username="admin", password=password))
    owner = sender["token"]

    def workspace(token, title):
        return api(west, "/workspaces", token, dict(name=title))["id"]

    def join(root, name):
        invitation = api(west, root + "/invitations", owner, dict(role="editor"))
        return api(east, "/register", body=dict(invitation, username=name, password=password))

    def campaigns(root, token):
        return {row["id"] for row in api(east, root + "/campaigns", token)}

    def publish(root, cid, name):
        sid = uid()
        api(west, root + "/publish", owner, dict(campaign_id=cid, id=sid, campaign=name, name=name,
            live=False, revision="1", operation_id=uid(), base=0, references=[], lines=[]), "PUT")
        return "/sessions/" + cid + "/" + sid

    def sole_gm(root, cid, account):
        token = account["token"]
        roster = api(east, root + "/members?campaign_id=" + cid, token)
        assert [m["user_id"] for m in roster if m["campaign_owner"]] == [account["user_id"]]
        assert api(west, root + "/campaigns/" + cid + "/wizard", token)["catalogue"]["available"]

    source = workspace(owner, "Coast")
    ws = "/workspaces/" + source
    successor = join(ws, "captain")
    incoming = successor["token"]
    endpoint = ws + "/members/" + successor["user_id"]

    def patch(body, status):
        api(west, endpoint, owner, body, "PATCH", status)

    destination = workspace(owner, "Shoal")
    dest = "/workspaces/" + destination
    peer = join(dest, "neighbour")["token"]
    # Sharing membership of the destination does not imply access to retained campaigns.
    api(east, "/join", incoming, api(west, dest + "/invitations", owner, dict(role="editor")))
    first, second = sorted([uid(), uid()])
    past, current = uid(), uid()
    keep = [first, second]
    old = publish(ws, first, "Quiet beach")
    publish(ws, second, "Beacon")
    publish(ws, past, "Tide")
    original = dict(expected_role="editor", role="owner", confirmation="TRANSFER",
                    campaigns=[past, *keep], keep=keep, workspace_id=destination)
    active = publish(ws, current, "Crossing")
    patch(original, 409)  # A campaign was added after preview.
    snapshot = [current, past, *keep]
    transfer = dict(original, campaigns=snapshot)
    # The successor had previously left one campaign and rejoined another
    # with restricted access. Becoming its owner must supersede both.
    for cid in (past, current):
        api(east, ws+"/campaigns/"+cid+"/leave", incoming, dict(action="leave"), status=204)
    invitation = api(west, ws+"/invitations", owner, dict(campaign_id=current, role="viewer"))
    api(east, "/join", incoming, invitation)
    assert campaigns(ws, incoming) == {current, first, second}
    api(east, ws+"/campaigns/"+current+"/wizard", incoming, status=403)
    patch(dict(transfer, campaigns=[*snapshot, current]), 400)
    patch(dict(transfer, keep=[first, first]), 400)
    patch(dict(transfer, keep=[uid()]), 400)
    patch(dict(transfer, workspace_id=source), 400)
    patch(dict(transfer, name="Ambiguous"), 400)
    patch(dict(transfer, workspace_id=workspace(incoming, "Not mine")), 403)
    # A collision on the second retained campaign must roll back the first.
    collision = "/workspaces/" + workspace(owner, "Already here")
    publish(collision, second, "Existing copy")
    patch(dict(transfer, workspace_id=collision.rsplit("/", 1)[1]), 409)
    assert campaigns(collision, owner) == {second}
    assert campaigns(ws, owner) == set(snapshot)
    assert not campaigns(dest, owner)
    assert api(east, ws + old, owner)["version"] == 1
    assert api(east, ws + "/catalog", owner)["role"] == "owner"
    assert not api(east, "/campaign-transfers", owner)

    patch(transfer, 204)
    assert campaigns(ws, incoming) == campaigns(ws, owner) == {current, past}
    assert api(east, ws + "/catalog", owner)["role"] == "editor"
    assert api(east, ws + active, owner)["version"] == 1
    assert campaigns(dest, owner) == set(keep)
    for cid in [current, past]:
        sole_gm(ws, cid, successor)
        api(east, ws + "/campaigns/" + cid + "/wizard", owner, status=403)
    for cid in keep:
        sole_gm(dest, cid, sender)
        api(east, ws + "/campaigns/" + cid + "/wizard", incoming, status=404)
    for other in [peer, incoming]:
        assert not campaigns(dest, other)
        api(east, dest + old, other, status=404)
    assert api(east, dest + old, owner)["version"] == 1
    api(east, ws + old, owner, status=404)
    assert not api(east, "/campaign-transfers", incoming)

    # A fresh workspace can receive the retained campaigns in the same request.
    fresh = "/workspaces/" + workspace(owner, "Second coast")
    api(west, "/join", incoming, api(east, fresh + "/invitations", owner, dict(role="player")))
    keep_one, give = uid(), uid()
    publish(fresh, keep_one, "Retained")
    publish(fresh, give, "Shared")
    request = dict(expected_role="player", role="owner", confirmation="TRANSFER",
                   campaigns=[give, keep_one], keep=[keep_one], name="Private archive")
    member = fresh + "/members/" + successor["user_id"]
    api(west, member, owner, request, "PATCH", 204)
    archive, = [row for row in api(east, "/workspaces", owner) if row["name"] == request["name"]]
    root = "/workspaces/" + archive["id"]
    assert campaigns(root, owner) == {keep_one}
    assert campaigns(fresh, incoming) == {give}
    sole_gm(root, keep_one, sender)
    sole_gm(fresh, give, successor)
    api(east, root+"/campaigns", incoming, status=404)
    # A blank keep selection transfers every campaign, including those
    # with no published sessions. Selecting all leaves a valid empty workspace.
    for keep_all in (False, True):
        source = "/workspaces/" + workspace(owner, "Outpost")
        api(west, "/join", incoming, api(east, source + "/invitations", owner, dict(role="player")))
        ids = [api(west, source + "/campaigns", owner, dict(name=n))["id"] for n in ("One", "Two")]
        decision = dict(expected_role="player", role="owner", confirmation="TRANSFER", campaigns=ids)
        if keep_all:
            decision.update(keep=ids, workspace_id=destination)
        api(west, source + "/members/" + successor["user_id"], owner, decision, "PATCH", 204)
        assert campaigns(source, incoming) == (set() if keep_all else set(ids))
        for cid in ids:
            if keep_all:
                sole_gm(dest, cid, sender)
                assert cid not in campaigns(dest, incoming)
            else:
                sole_gm(source, cid, successor)
                api(east, source + "/campaigns/" + cid + "/wizard", owner, status=403)
    # An empty workspace must also be reviewed explicitly.
    blank = "/workspaces/" + workspace(owner, "Empty")
    api(west, "/join", incoming, api(east, blank + "/invitations", owner, dict(role="player")))
    member = blank + "/members/" + successor["user_id"]
    empty = dict(expected_role="player", role="owner", confirmation="TRANSFER")
    api(west, member, owner, empty, "PATCH", 409)
    api(west, member, owner, dict(empty, campaigns=[]), "PATCH", 204)
    assert api(east, blank + "/catalog", incoming)["role"] == "owner"
    print("Atomic workspace transfers, campaign retention, inherited roles and collision rollback passed")


if __name__ == "__main__":
    with database() as fixture, server(fixture) as first, server(fixture) as second:
        exercise(fixture, first, second)
