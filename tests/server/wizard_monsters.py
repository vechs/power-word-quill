"""Authorised reusable PF2e monsters. Called by the two-replica wizard_mcp fixture."""
from concurrent.futures import ThreadPoolExecutor

from accounts import api


def collections(west, east, ws, cid, owner, gm, path, call, template, renew):
    route = path + "/monsters"
    base = api(west, path, gm)["revision"]

    def search(scope="all", user=gm, suffix="", target=route):
        return api(east, target + "?scope=" + scope + suffix, user)["monsters"]

    def activate(root, campaign):
        campaign_path = root + "/campaigns/" + campaign
        body = dict(enabled=True, expected=False, confirmation="GM")
        api(west, campaign_path + "/owner-gm", owner, body, "PUT", 204)
        return campaign_path + "/wizard"

    def new_campaign(root, system="pf2e"):
        other = api(west, root + "/campaigns", owner, dict(name="Other"))["id"]
        wizard = activate(root, other)
        api(west, wizard, owner, dict(system=system, base=0), "PUT")
        return wizard + "/monsters"

    private = dict(base=base, scope="personal", collection="Coast/Creatures",
                   draft=dict(template, name="Tide watcher", level=0, adjustment="elite"))
    workspace = dict(private, scope="workspace", draft=dict(template, name="Night watch"))
    api(west, route + "?scope=all", owner, status=403)
    api(west, route, owner, private, status=403)
    for invalid in ("", "all,index", "campaign,campaign", "other", "workspace,"):
        api(west, route + "?scope=" + invalid, gm, status=400)
    for invalid in [dict(shared=True), dict(collection=".."), dict(scope="campaign"),
                    dict(draft=dict(template,kind="item")), dict(draft=dict(template,script="bad"))]:
        api(west, route, gm, dict(private, **invalid), status=400)
    api(west, route, gm, dict(private,base=base-1), status=409)
    api(west, route, gm, workspace, status=422)
    row = api(west, route, gm, private)
    assert row["editable"] and not row["shared"] and row["version"] == 1
    assert row["level"] == 2 and row["draft"]["level"] == 0
    assert search("personal,workspace") == [row]
    assert search("workspace") == []
    assert search("all", suffix="&q=Tide%20watcher&remaster=true") == [row]
    assert not search("campaign")  # MCP proposal is not a saved campaign monster.
    activate(ws, cid)
    mine = api(west, route, owner, private)
    assert mine["id"] != row["id"] and search("personal",owner) == [mine]
    hidden = api(west, route, owner, workspace)
    shared = api(west, route, owner, dict(workspace,shared=True))
    assert search("workspace") == []  # Campaign-only role cannot read shared workspace monsters.
    invite = api(west,ws + "/invitations",owner,dict(role="editor",campaign_id="00000000-0000-0000-0000-000000000000"))
    api(east, "/join", gm, invite)
    assert search("workspace") == [dict(shared,editable=False)]
    assert hidden["id"] not in {m.get("id") for m in search()}
    edit = dict(workspace,id=shared["id"],version=1)
    api(west, route, gm, edit, status=409)
    api(west, route, owner, dict(edit,scope="personal"), status=409)
    with ThreadPoolExecutor(2) as pool:
        writes = [pool.submit(api, host, route, owner, edit, "POST", None) for host in (west,east)]
        assert sorted(r.result() for r in writes) == [200,409]
    assert search("workspace") == [dict(shared,editable=False,version=2)]
    # The library is visible in its own workspace only. Personal creations
    # follow their author across workspaces. Only campaign IDs can be reviewed.
    sibling = new_campaign(ws)
    assert search("workspace",owner,target=sibling)
    elsewhere = "/workspaces/" + api(west, "/workspaces", owner, dict(name="Distant coast"))["id"]
    other = new_campaign(elsewhere)
    assert search("personal,workspace",owner,target=other) == [mine]
    fifth = new_campaign(elsewhere,"dnd5e")
    api(west, fifth + "?scope=all", owner, status=409)
    api(west, fifth, owner, dict(private,base=1), status=409)
    api(west, path + "/review", gm, dict(base=base,id=row["id"]), status=404)
    assert api(west,path,gm)["revision"] == base
    # A campaign save is visible as a minimal roster snapshot. It neither
    # publishes its prose nor promotes anything to a parent collection.
    npc = dict(template,name="Dusk scout",level=1,adjustment="weak")
    api(west,path,gm,dict(base=base,status="saved",collection="Ferry",draft=npc))
    summary = dict(scope="campaign",name="Dusk scout",level=-1,adjustment="weak")
    assert search("campaign") == [dict(summary,collection="Ferry")]
    assert not search("campaign",owner,target=sibling)
    renew()
    model = call("encounter_monsters",scope="all",query="")["monsters"]
    assert model[0] == summary and model[1]["scope"] == "index"
    assert not any(set(r) & {"draft","id","collection","preserved"} for r in model)
    assert call("encounter_monsters",scope="personal",query="") is None
    assert call("encounter_monsters",scope="workspace",query="") is None
    # Check query escaping and a partial index page after three custom rows.
    assert not search(suffix="&q=%25")
    first = search("index,workspace,personal,campaign",suffix="&remaster=true")
    last = search("all",suffix="&remaster=true&page=1")
    assert [m["scope"] for m in first[:3]] == ["personal","workspace","campaign"]
    assert len(first) == 20 and len(last) == 4
    assert [m["name"] for m in first[3:]+last] == [f"Sentinel {i}" for i in range(21)]
    assert all(m["remaster"] and "draft" not in m for m in first[3:]+last)
    api(west, route, owner, dict(edit,base=base+1,version=2,shared=False))
    assert not search("workspace")
    delete = dict(base=base+1,id=row["id"],scope="personal",version=1,delete=True)
    api(west,route,owner,delete,status=409)
    assert api(west,route,gm,delete) == {}
    api(east,route,gm,delete,status=409)
    assert not search("personal")
    arc = dict(name="Arc", attack=5, damage="2", damage_type="fire", range_max=30)
    for source in [private, workspace]:
        created = api(west, route, owner, dict(source, base=base+1, draft=dict(template, attacks=[arc])))
        legacy = dict(source, base=base+1, id=created["id"], version=1)
        api(east, route, owner, legacy, status=409)
        assert api(west, route, owner, dict(legacy, strike_ranges=True))["version"] == 2
