"""Authorised reusable PF2e monsters. Called by the two-replica wizard_mcp fixture."""
from concurrent.futures import ThreadPoolExecutor

from accounts import api


def collections(west, east, ws, owner, gm, path, call, template, renew):
    route = path + "/monsters"
    base = api(west, path, gm)["revision"]

    def search(scope="all", user=gm, suffix="", target=route):
        return api(east, target + "?scope=" + scope + suffix, user)["monsters"]

    def new_campaign(root, system="pf2e"):
        other = api(west, root + "/campaigns", owner, dict(name="Other"))["id"]
        wizard = root + "/campaigns/" + other + "/wizard"
        api(west, wizard, owner, dict(system=system, base=0), "PUT")
        return wizard + "/monsters"

    private = dict(base=base, scope="personal", collection="Coast/Creatures",
                   draft=dict(template, name="Tide watcher", level=0, adjustment="elite"))
    workspace = dict(private, scope="workspace", draft=dict(template, name="Night watch"))
    api(west, route + "?scope=all", owner, status=404)
    api(west, route, owner, private, status=404)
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
    # The workspace owner authors in their own sibling campaign.
    sibling = new_campaign(ws)
    mine = api(west, sibling, owner, dict(private,base=1))
    assert mine["id"] != row["id"] and search("personal",owner,target=sibling) == [mine]
    hidden = api(west, sibling, owner, dict(workspace,base=1))
    shared = api(west, sibling, owner, dict(workspace,base=1,shared=True))
    assert search("workspace") == []  # Campaign-only role cannot read shared workspace monsters.
    invite = api(west,ws + "/invitations",owner,dict(role="editor",campaign_id="00000000-0000-0000-0000-000000000000"))
    api(east, "/join", gm, invite)
    assert search("workspace") == [dict(shared,editable=False)]
    assert hidden["id"] not in {m.get("id") for m in search()}
    edit = dict(workspace,id=shared["id"],version=1)
    api(west, route, gm, edit, status=409)
    edit["base"] = 1
    api(west, sibling, owner, dict(edit,scope="personal"), status=409)
    with ThreadPoolExecutor(2) as pool:
        writes = [pool.submit(api, host, sibling, owner, edit, "POST", None) for host in (west,east)]
        assert sorted(r.result() for r in writes) == [200,409]
    assert search("workspace") == [dict(shared,editable=False,version=2)]
    # The library is visible in its own workspace only. Personal creations
    # follow their author across workspaces. Only campaign IDs can be reviewed.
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
    api(west, sibling, owner, dict(edit,version=2,shared=False))
    assert not search("workspace")
    delete = dict(base=base+1,id=row["id"],scope="personal",version=1,delete=True)
    api(west,sibling,owner,dict(delete,base=1),status=409)
    assert api(west,route,gm,delete) == {}
    api(east,route,gm,delete,status=409)
    assert not search("personal")
    arc = dict(name="Arc", attack=5, damage="2", damage_type="fire", range_max=30)
    for source in [private, workspace]:
        created = api(west, sibling, owner, dict(source, base=1, draft=dict(template, attacks=[arc])))
        legacy = dict(source, base=1, id=created["id"], version=1)
        api(east, sibling, owner, legacy, status=409)
        assert api(west, sibling, owner, dict(legacy, strike_ranges=True))["version"] == 2
        aura = dict(key="Aura", radius=30, slug="frightful-presence", traits=["emotion", "fear", "mental"])
        passive = dict(name="Dread", description="A chilling presence.", rules=[aura])
        newer = dict(template, passives=[passive])
        created = api(west, sibling, owner, dict(source, base=1, draft=newer))
        legacy = dict(source, base=1, id=created["id"], version=1, strike_ranges=True)
        api(east, sibling, owner, legacy, status=409)
        assert api(west, sibling, owner, dict(legacy, wizard_rule_profiles=True))["version"] == 2
        seeded = dict(template, template_origin=dict(name="Tide", text=[]))
        created = api(west, sibling, owner, dict(source, base=1, draft=seeded))
        legacy = dict(source, base=1, id=created["id"], version=1, strike_ranges=True, wizard_rule_profiles=True)
        api(east, sibling, owner, legacy, status=409)
        assert api(west, sibling, owner, dict(legacy, wizard_template_origin=True, draft=seeded))["version"] == 2
