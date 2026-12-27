"""Check document inheritance, isolation, explicit copying and multi-campaign assignments."""
from accounts import api
from media import database, server, uid
from urllib.parse import urlencode


def check(env, west, east):
    password = env["PWQ_ADMIN_PASSWORD"]
    admin = api(west, "/login", body=dict(username="admin", password=password))["token"]
    wid = api(west, "/workspaces", admin, dict(name="World"))["id"]
    workspace = dict(workspace=wid)
    root = "/workspaces/" + wid
    campaigns = root + "/campaigns"
    cid, second = [api(west, campaigns, admin, dict(name=name))["id"] for name in ("Summer", "Winter")]
    campaign = dict(workspace, campaign=cid)
    invitation = root + "/invitations"
    empty = "00000000-0000-0000-0000-000000000000"
    granted = api(west, invitation, admin, dict(role="player", campaign_id=empty))
    player = api(east, "/register", body=dict(username="guest", password=password, **granted))["token"]
    assert not api(west, campaigns, player)
    assert not api(west, root + "/catalog?view=true", player)["notebooks"]
    api(west, invitation, player, dict(role="player", campaign_id=empty), status=403)

    def read(scope, token=admin, status=200):
        return api(east, "/collections?" + urlencode(scope), token, status=status)

    def change(scope, action, base, token=admin, status=200, **fields):
        return api(west, "/collections", token, dict(scope, action=action, base=base, **fields), status=status)

    read(campaign, player, 404)
    api(east, "/join", player, api(west, invitation, admin, dict(role="player", campaign_id=cid)))
    assert api(west, campaigns, player) == [dict(name="Summer", id=cid)]
    read(dict(workspace, campaign=second), player, 404)
    assert not read({}, player)["pages"]
    page = change({}, "write", 0, policy_epoch=0, title="Island", text="A lighthouse.")
    mid = change({}, "promote", 1, id=page["id"], target=wid, policy_epoch=0)
    assert not read(workspace, player)["pages"]

    # Joining in the opposite order must not raise a campaign role or
    # expose any other campaign while unlocking the workspace library.
    direct = api(west, invitation, admin, dict(role="viewer", campaign_id=cid))
    late = api(east, "/register", body=dict(username="reader", password=password, **direct))["token"]
    read(workspace, late, 403)
    api(west, "/join", late, api(east, invitation, admin, dict(role="editor", campaign_id=empty)))
    joined, = api(east, "/workspaces", late)
    assert joined["library_access"] and joined["role"] == "editor"
    assert joined["campaign_roles"] == {cid: "viewer"}
    assert read(workspace, late)["pages"] == []
    assert api(west, campaigns, late) == [dict(name="Summer", id=cid)]
    read(dict(workspace, campaign=second), late, 404)
    api(east, campaigns + "/" + cid + "/leave", late, dict(action="leave"), status=204)
    read(campaign, late, 404)
    assert read(workspace, late)["pages"] == []
    change({}, "promote", 1, id=page["id"], target=cid, policy_epoch=0, status=404)
    change({}, "promote", 1, id=mid["id"], target=wid, policy_epoch=0, status=409)
    change(workspace, "defaults", 0, access="members", inherited=False, clone=False)
    change(workspace, "promote", 1, id=mid["id"], target=cid, policy_epoch=0, status=409)
    promoted = change(workspace, "promote", 2, id=mid["id"], target=cid, policy_epoch=1)
    leaf = promoted["id"]
    assert read(campaign)["pages"][0]["source"] == dict(id=mid["id"], version=2)
    entry, = read(campaign, player)["pages"]
    assert entry["id"] == leaf and "source" not in entry
    assert read({}, player)["pages"] == []
    materials = campaigns + "/" + cid + "/materials"
    assert api(east, materials, player)[0]["id"] == leaf
    change(campaign, "promote", 1, id=leaf, target=wid, policy_epoch=1, status=400)
    change(campaign, "clone", 1, player, 404, id=leaf)
    change(campaign, "export", 1, player, 404, id=leaf)
    change({}, "export", 1, id=page["id"], status=404)
    change(campaign, "defaults", 1, access="private", inherited=False, clone=False)
    assert not api(east, materials, player)
    assert read(workspace, player)["pages"]
    change(campaign, "permissions", 2, id=leaf, policy_epoch=2, inherited=False, access="members", clone=True)
    change(workspace, "defaults", 2, access="private", inherited=False, clone=False)
    assert not read(workspace, player)["pages"]
    assert read(campaign, player)["pages"][0]["version"] == 3
    change(campaign, "export", 2, player, 404, id=leaf)
    assert change(campaign, "export", 3, player, id=leaf) == dict(
        title="Island", text="A lighthouse.", category="Lore")
    assert not read({}, player)["pages"]
    copy = change(campaign, "clone", 3, player, id=leaf)
    detached, = read({}, player)["pages"]
    assert detached["id"] == copy["id"] and detached["id"] != leaf
    assert "source" not in detached and not detached["clone"] and not detached["inherited"]
    change(campaign, "permissions", 3, id=leaf, policy_epoch=3, inherited=True)
    change(campaign, "export", 3, player, 404, id=leaf)
    assert not read(campaign, player)["pages"]
    change(workspace, "defaults", 3, access="members", inherited=False, clone=False)
    assert not read(campaign, player)["pages"]
    change(campaign, "defaults", 4, inherited=True)
    assert read(campaign, player)["pages"][0]["id"] == leaf
    api(east, campaigns + "/" + cid + "/leave", player, dict(action="leave"), status=204)
    read(campaign, player, 404)
    assert read({}, player)["pages"] == [detached]
    print("Cross-replica invitation scope, inheritance, provenance and clone restrictions passed")


if __name__ == "__main__":
    with database() as fixture, server(fixture) as first, server(fixture) as second:
        check(fixture, first, second)
