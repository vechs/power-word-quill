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
    inventory = root + "/catalog?recordings=true&recovery=true"
    recovery = campaigns + "/" + cid + "/recovery"
    assert api(west, inventory, player)["recovery"]["campaigns"] == []
    api(east, recovery, player, status=404)
    assert {entry["id"] for entry in api(west, inventory, admin)["recovery"]["campaigns"]} == {cid, second}
    assert not api(west, root + "/catalog?view=true", player)["notebooks"]
    api(west, invitation, player, dict(role="player", campaign_id=empty), status=403)

    def read(scope, token=admin, status=200):
        return api(east, "/collections?" + urlencode(scope), token, status=status)

    def change(scope, action, base, token=admin, status=200, **fields):
        return api(west, "/collections", token, dict(scope, action=action, base=base, **fields), status=status)

    device = api(west, "/devices", admin, dict(label="Publisher"))["token"]
    read({}, device, 403)
    api(east, "/collections/defaults", device, status=403)
    change({}, "write", 0, device, 403, policy_epoch=0, title="No", text="No")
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
    target = "/collections/defaults?" + urlencode(dict(campaign, origin=mid["id"]))
    assert api(east, target, admin)["promotions"] == 1
    assert api(east, target, player)["promotions"] == 0
    assert read(campaign)["pages"][0]["source"] == dict(id=mid["id"], version=2)
    entry, = read(campaign, player)["pages"]
    assert entry["id"] == leaf and "source" not in entry
    assert read({}, player)["pages"] == []
    materials = campaigns + "/" + cid + "/materials"
    assert api(east, materials, player)[0]["id"] == leaf
    assert not api(west, recovery, player)  # readable but not cloneable
    assert not api(west, campaigns + "/" + cid + "/sync", player)["resources"]
    assert not api(west, recovery, device)  # same rule for the author
    assert "recovery" not in api(east, root + "/catalog", admin)
    api(east, inventory + "&view=true", player, status=400)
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
    manifest = api(east, inventory, player)["recovery"]
    assert manifest["version"] == 1
    assert manifest["campaigns"] == [dict(id=cid, name="Summer", grant=None, documents={leaf: 3}, image_count=0,
                                          document_counts=dict(notes=0, handouts=0, knowledge=1))]
    recovered, = api(west, recovery, player)
    assert api(east, campaigns + "/" + cid + "/sync", player)["resources"]["document/" + leaf].startswith("3:")
    assert recovered["id"] == leaf and recovered["text"] == "A lighthouse."
    assert recovered["version"] == 3 and not {"recipients", "author", "secrets", "source"} & recovered.keys()
    assert api(west, recovery + "?after=" + leaf, player) == []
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
    # A stale composer cannot share a draft using defaults the author
    # has since replaced from a second client.
    policy = api(east, "/collections/defaults?" + urlencode(campaign), admin)
    assert policy == dict(version=5, inherited=True, visibility="campaign", clone=False)
    generated = materials + "/" + uid()
    draft = dict(kind="note", visibility="campaign", title="Crew", text="Watch list", base=0, inherit_epoch=5)
    api(west, generated, admin, dict(draft, inherit_epoch=4), "PUT", 409)
    api(east, generated, admin, draft, "PUT")
    assert "Crew" in [item["title"] for item in api(west, materials, player)]

    # Restricted Notebook audiences cannot be manufactured or lost
    # through library permissions. Preserve exactly the chosen recipients.
    guest = api(west, "/workspaces", player)[0]["user_id"]
    note, picture = uid(), uid()
    png = ("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8"
           "/x8AAwMCAO+ip1sAAAAASUVORK5CYII=")
    images = [dict(id=picture, alt="Harbour", png=png)]
    body = f"An invitation\n![[image:{picture}]]"
    api(east, materials + "/" + note, admin, dict(kind="note", title="Private briefing", text=body,
        base=0, visibility="selected", recipients=[guest], png=png, images=images), "PUT")
    sync = campaigns + "/" + cid + "/sync"
    assert "document/"+note not in api(west,sync,player)["resources"]
    illustrated = recovery + "?attachments=true"
    assert api(west, illustrated, player) == []  # clone permission still off
    denied = api(west, inventory, player)["recovery"]["campaigns"][0]
    assert not denied["image_count"]
    assert denied["document_counts"] == dict(notes=0, handouts=0, knowledge=0)
    change(campaign, "permissions", 1, id=note, policy_epoch=5, inherited=False, access="gm", clone=True, status=409)
    change(campaign, "permissions", 1, id=note, policy_epoch=5, inherited=False, access="selected", clone=True)
    briefing = next(item for item in api(east, materials, admin) if item["id"] == note)
    assert briefing["visibility"] == "selected" and briefing["recipients"] == [guest]
    assert change(campaign, "clone", 2, player, id=note)["version"] == 1
    heads = api(west,sync,player)
    keys = heads["resources"]
    assert keys["attachment/"+note] == keys["document/"+note]
    thread = materials+"/"+note+"/discussion"
    api(east,thread+"/comments/"+uid(),admin,dict(base=2,text="Tide at dawn"),"PUT")
    delta = dict(version=1,account=guest,workspace=heads["workspace"],campaign=cid,known=keys)
    changed=api(west,sync,player,delta)
    assert list(changed["resources"]) == ["discussion/"+note] and not changed["removed"]
    assert "Tide at dawn" not in str(changed)
    plain, = api(east, recovery, player)
    assert plain["id"] == note and plain["text"] == "An invitation\n[Image omitted]"
    assert "attachments" not in plain and png not in str(plain)
    copied, = api(west, illustrated, player)
    assert copied["id"] == note and copied["version"] == 2 and copied["text"] == body
    assert copied["attachments"] == dict(cover=png, images=images)
    assert not {"secrets", "recipients", "image_data", "author"} & copied.keys()
    available = api(east, inventory, player)["recovery"]["campaigns"][0]
    assert available["documents"] == {note: 2} and available["image_count"] == 2
    assert available["document_counts"] == dict(notes=1, handouts=0, knowledge=0)
    change(campaign, "defaults", 5, access="private", inherited=False, clone=False)
    assert [item["id"] for item in api(west, materials, player)] == [note]
    # Clients may list the same readers in a different order. This should
    # preserve cloning. Removing a reader must still reset it.
    grant = api(east, invitation, admin, dict(role="player", campaign_id=cid))
    visitor = api(west, "/register", body=dict(username="visitor", password=password, **grant))["token"]
    other = api(east, "/workspaces", visitor)[0]["user_id"]
    another = uid()
    chart = dict(kind="note", title="Map", text="Tide", visibility="selected")
    api(west, materials + "/" + another, admin, dict(chart, base=0, recipients=[guest, other]), "PUT")
    change(campaign, "permissions", 1, id=another, policy_epoch=6, inherited=False, access="selected", clone=True)
    api(east, materials + "/" + another, admin, dict(chart, base=2, recipients=[other, guest]), "PUT")
    first, = api(east, illustrated, player)
    following, = api(west, illustrated + "&after=" + first["id"], player)
    assert [first["id"], following["id"]] == sorted([note, another])
    assert next(row for row in (first, following) if row["id"] == another)["attachments"] == {}
    api(west, materials + "/" + another, admin, dict(chart, base=3, recipients=[guest]), "PUT")
    assert [entry["id"] for entry in api(east, recovery, player)] == [note]
    assert not api(east, recovery, visitor)
    api(east, campaigns + "/" + cid + "/leave", player, dict(action="leave"), status=204)
    api(west, illustrated, player, status=404)
    api(west,sync,player,delta,status=404)
    read(campaign, player, 404)
    api(west, recovery, player, status=404)
    assert not api(east, inventory, player)["recovery"]["campaigns"]
    assert detached in read({}, player)["pages"]
    print("Cross-replica invitation scope, inheritance, provenance and clone restrictions passed")


if __name__ == "__main__":
    with database() as fixture, server(fixture) as first, server(fixture) as second:
        check(fixture, first, second)
