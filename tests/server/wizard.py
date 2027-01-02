"""Exercise GM-only authoring against disposable PostgreSQL and loopback replicas."""
from concurrent.futures import ThreadPoolExecutor
import base64
import hashlib
import hmac
import json
import time
import urllib.request
import os
from pathlib import Path
import subprocess
from uuid import uuid4

from accounts import accept_handoff, api, cancel_handoff, seed_legacy_transfer
from media import database, server


def exercise(env, west, east):
    def sql(statement, *, reject=False):
        process = subprocess.run(
            ["psql", "-XAtq", "-v", "ON_ERROR_STOP=1", env["PWQ_DATABASE_URL"], "-c", statement],
            text=True, capture_output=True,
        )
        assert (process.returncode != 0) == reject, process.stderr
        return process.stdout.strip()

    with urllib.request.urlopen(west+"/compatibility.json", timeout=5) as response:
        contract=json.load(response)
        assert response.headers.get('Cache-Control')=='no-store'
    assert contract["server"]["apis"]==[1]
    assert contract["android"]["requires_api"]==contract["desktop"]["requires_api"]==1
    with server(dict(env, PWQ_BASE_PATH="/pwq")) as prefixed:
        with urllib.request.urlopen(prefixed+"/pwq/compatibility.json", timeout=5) as response:
            assert json.load(response)==contract
            assert response.headers.get("Cache-Control")=="no-store"
        with urllib.request.urlopen(prefixed+"/pwq/api/v1/compatibility.json", timeout=5) as response:
            assert json.load(response)==contract
            assert response.headers.get('pwq-api-versions')=='1'
    password = env["PWQ_ADMIN_PASSWORD"]
    signed = api(west, "/login", body=dict(username="admin", password=password))
    owner = signed["token"]
    wid = api(west, "/workspaces", owner)[0]["id"]
    ws = "/workspaces/" + wid
    cid = api(west, ws + "/campaigns", owner, dict(name="Synthetic harbour"))["id"]
    other = api(west, ws + "/campaigns", owner, dict(name="Other campaign"))["id"]
    campaign = ws + "/campaigns/" + cid
    path = campaign + "/wizard"
    other_path = ws + "/campaigns/" + other + "/wizard"

    def member(role):
        invite = api(west, ws + "/invitations", owner, dict(role=role, campaign_id=cid))
        return api(east, "/register", body=dict(invite, username="sample-" + role, password=password))

    gm = owner
    device = api(west, "/devices", gm, dict(label="Device"))["token"]
    editor = member("editor")
    player = member("viewer")
    select = dict(base=0, system="pf2e")
    draft = dict(system="pf2e", kind="encounter", name="Vanguard", description="Watchtower",
                 party_level=3, party_size=4, creatures=[dict(name="Guard", level=3, count=2)])
    missing = str(uuid4())
    api(west, path, status=401)
    owner_device = api(west, "/devices", owner, dict(label="Owner desktop"))["token"]
    for authorised in (owner, owner_device, device):
        assert api(east, path, authorised)["catalogue"]["available"]
    for denied in [editor["token"], player["token"], api(east,"/devices",player["token"],dict(label="Player phone"))["token"]]:
        api(west, path, denied, status=403)
        api(west, path + "/templates", denied, status=403)
        api(east, path, denied, select, "PUT", 403)
        api(west, path, denied, dict(base=0, draft=draft), status=403)
        api(east, path + "/review", denied, dict(base=0, id=missing), status=403)
        api(east, path + "/" + missing + "?base=0", denied, method="DELETE", status=403)
    api(east, other_path, editor["token"], status=404)
    for data in [api(east, "/workspaces", owner)[0], api(west, ws + "/catalog", owner)]:
        assert data["role"] == "owner" and data["campaign_roles"] == {}
        assert "owner_gm_campaigns" not in data
    assert [(row["user_id"], row["role"]) for row in api(west, ws+"/members?campaign_id="+cid, owner)
            if row["campaign_owner"]] == [(signed["user_id"], "owner")]
    api(west, other_path, owner)
    assert not api(east, path+"/destinations",owner)
    # A native design lease is tied to a full reauthentication of this device's
    # own account, never a substitute for login or a library credential.
    native = "/native/wizard"
    # A linked provider may authorise only a short-lived design lease.
    proof = dict(code=uuid4().hex + uuid4().hex, verifier="a"*43)
    code = hashlib.sha256(proof["code"].encode()).hexdigest()
    challenge = base64.urlsafe_b64encode(hashlib.sha256(proof["verifier"].encode()).digest()).decode().rstrip("=")
    sql(f"""INSERT INTO oauth_identities VALUES ('oidc','guide','{signed["user_id"]}');
            INSERT INTO oauth_grants(code,challenge,platform,provider,subject,user_id)
            VALUES (decode('{code}','hex'),'{challenge}','Wizard','oidc','guide','{signed["user_id"]}')""")
    exchange = native + "/exchange"
    api(west, "/native/exchange", body=dict(method="oauth", **proof), status=401)
    api(west, exchange, gm, proof, status=403)
    wrong = api(east, "/devices", editor["token"], dict(label="Other"))["token"]
    api(west, exchange, wrong, proof, status=401)
    api(west, exchange, device, dict(proof, verifier="b"*43), status=401)
    short = api(east, exchange, device, proof)
    api(west, exchange, device, proof, status=401)
    assert 0 < short["expires_in"] <= 900
    api(west, path, short["token"])
    api(east, "/workspaces", short["token"], status=401)
    api(west, native, short["token"], method="DELETE", status=204)
    login = dict(username="admin", password=password)
    api(west, native, gm, login, status=403)
    api(west, native, device, dict(login, username="sample-editor"), status=401)
    api(east, native, device, dict(login, password="another password"), status=401)
    factor = uuid4().hex
    sql(f"""INSERT INTO password_factors(user_id,sealed,recovery)
            VALUES ('{signed['user_id']}','synthetic', ARRAY[decode('{hashlib.sha256(factor.encode()).hexdigest()}','hex')])""")
    api(west, native, device, login, status=403)
    lease = api(west, native, device, dict(login, factor=factor))
    api(east, native, device, dict(login, factor=factor), status=403)
    sql(f"DELETE FROM password_factors WHERE user_id='{signed['user_id']}'")
    assert lease["expires_in"] == 900 and len(lease["token"]) == 64
    foreground = lease["token"]
    api(east, path, foreground)
    api(east, other_path, foreground)
    api(west, "/workspaces", foreground, status=401)
    api(west, native, foreground, login, status=401)
    api(west, path + "/mcp", foreground, dict(context=True), status=401)
    for restricted in ("/review", "/sources"):
        api(west, path + restricted, foreground, dict(id=missing, base=0), status=401)
    another = api(east, native, device, login)["token"]
    api(west, path, foreground, status=401)
    api(east, native, another, method="DELETE", status=204)
    api(west, path, another, status=401)
    expired = api(west, native, device, login)["token"]
    sql("UPDATE native_wizard_sessions SET expires=now()")
    api(east, path, expired, status=401)
    initial = api(west, path, gm)
    assert initial["system"] == "" and initial["revision"] == 0 and not initial["drafts"]
    assert any(r["id"] == "pf2e" for r in initial["systems"])
    assert initial["party_levels"] == []
    roster = campaign + "/players"
    character = api(west, "/account/players", editor["token"], dict(name="Sample"))["id"]
    row = api(east, roster, editor["token"], dict(player_id=character))["id"]
    assert api(west, path, gm)["party_levels"] == [None]
    api(west, roster + "/" + row, gm, dict(expected=None, level=7), "PUT", 204)
    assert api(east, path, gm)["party_levels"] == [7]
    api(east, roster + "/" + row, editor["token"], method="DELETE", status=204)
    assert api(west, path, gm)["party_levels"] == []
    api(west, path, gm, dict(base=0, draft=draft), status=409)
    api(west, path, gm, dict(select, system="unknown"), "PUT", 400)
    assert api(west, path, gm, select, "PUT")["revision"] == 1
    api(east, path, gm, select, "PUT", 409)
    for invalid in [dict(draft, world="foreign"), dict(draft, xp=1), dict(draft, name=" Test"),
                    dict(draft, creatures=[dict(name="Bad", level=8, count=1)])]:
        api(west, path, gm, dict(base=1, draft=invalid), status=400)
    api(west, path, gm, dict(base=1, origin="mcp", draft=draft), status=422)
    api(west, path, gm, dict(base=1, id=None, draft=draft), status=422)
    with ThreadPoolExecutor(2) as pool:
        writes = [pool.submit(api, host, path, gm, dict(base=1, draft=draft), "POST", None)
                  for host in (west, east)]
        assert sorted(w.result() for w in writes) == [200, 409]
    saved = api(east, path, gm)
    assert saved["revision"] == 2 and len(saved["drafts"]) == 1
    entry = saved["drafts"][0]
    assert entry["status"] == "draft" and entry["collection"] == ""
    assert entry["draft"] == draft and entry["origin"] == "manual"
    assert entry["balance"]["xp"] == 80 and entry["balance"]["difficulty"] == "Moderate"
    key = entry["id"]
    where = f"workspace_id='{wid}' AND campaign_id='{cid}'"
    sql(f"UPDATE campaign_wizards SET system='other' WHERE {where}", reject=True)
    sql(f"UPDATE wizard_drafts SET draft=jsonb_set(draft,'{{system}}','null') WHERE {where}", reject=True)
    api(west, path, gm, dict(base=2, draft=draft, id=missing), status=404)
    assert saved["review_provider"] == "none"
    review = path + "/review"
    body = dict(base=2, id=key)
    api(west, review, gm, body, status=409)
    relay = dict(base=0, world="synthetic", shared=False, relay_url="https://relay.example")
    api(west, campaign + "/foundry-relay", owner, relay, "PUT")
    assert api(east, path, gm)["review_provider"] == "foundry"
    # The GM can use a private self-hosted preset without sharing it with players.
    assert api(east, review, gm, body)["world"] == "synthetic"
    api(east, review, player["token"], body, status=403)
    api(west, campaign + "/foundry-relay", owner, dict(relay, shared=True, base=1), "PUT")
    api(east, review, gm, dict(body, world="other"), status=422)
    seen = api(east, review, gm, body)
    assert seen == dict(draft=draft, balance=entry["balance"], world="synthetic", relay_url=relay["relay_url"])
    # The browser asks to send only to the pinned target it displayed. Signing
    # covers only the reviewed bytes. Library reads require separate credentials.
    binding = dict(workspace=wid, campaign=cid, world=relay["world"],
                   relay_url=relay["relay_url"], secret="a"*64)
    with server(dict(env, PWQ_WIZARD_BINDINGS=json.dumps([binding]))) as paired:
        target = api(paired, path, gm)["review_target"]
        assert target == dict(world=relay["world"], relay_url=relay["relay_url"], revision=2)
        provider = api(paired, path, owner_device)["catalogue"]
        assert "code" not in provider and provider == api(paired, path, gm)["catalogue"]
        assert provider["preferred"] == "operator" and provider["source"].startswith("foundry:")
        read = dict(base=2, destination=target, request={"op":"open"})
        endpoint = path+"/catalogue"
        api(paired, endpoint, player["token"], read, status=403)
        api(paired, endpoint, editor["token"], read, status=403)
        api(paired, endpoint, owner_device, dict(read, base=1), status=409)
        api(paired, endpoint, gm, dict(read, destination=dict(target,revision=1)),status=403)
        api(paired, endpoint, gm, dict(read, request={"op":"wizard"}),status=422)
        api(paired, endpoint, gm, dict(read, request={"op":"open","scope":"other"}),status=422)
        issued = api(paired, endpoint, owner_device, read)
        wire, ticket = issued["wire"], issued["ticket"]
        assert len(json.loads(wire)["scope"]) >= 32 and json.loads(wire)["op"]=="open"
        assert hashlib.sha256(wire.encode()).hexdigest()==ticket["digest"]
        message = "pwq-catalogue-v1:{world}:{expires}:{nonce}:{digest}".format(**ticket)
        assert hmac.new(binding["secret"].encode(),message.encode(),"sha256").hexdigest()==ticket["proof"]
        assert api(paired,endpoint,owner_device,dict(read,request={"op":"check"}))=={"current":True}
        api(paired,path,gm,dict(body,draft=draft,source_ids=["foundry:other:Private"]),status=403)
        request = dict(body, destination=target)
        api(paired, review, player["token"], request, status=403)
        api(paired, review, gm, dict(request, destination=dict(target, revision=1)), status=409)
        api(paired, review, gm, dict(request, draft=draft), status=422)
        api(east, review, gm, request, status=403)
        approved = api(paired, review, gm, request)
        issuance = approved.pop("approval")
        assert approved == seen
        ticket, wire = issuance["ticket"], issuance["wire"]
        assert json.loads(wire) == dict(op="wizard", draft=draft)
        assert hashlib.sha256(wire.encode()).hexdigest() == ticket["digest"]
        assert time.time()-2 < ticket["expires"] <= time.time()+31
        message = "pwq-wizard-v1:{world}:{expires}:{nonce}:{digest}".format(**ticket)
        assert hmac.new(binding["secret"].encode(), message.encode(), "sha256").hexdigest() == ticket["proof"]
        assert binding["secret"] not in json.dumps(issuance)
    # Upgraded in-place transfers exclude the original workspace owner.
    seed_legacy_transfer(env, ws, cid, editor["user_id"])
    for denied in [owner_device, owner]:
        api(east, path, denied, status=404)
    assert cid not in {row["id"] for row in api(east, ws + "/campaigns", owner)}
    assert api(west, path, editor["token"])["catalogue"]["available"]
    sql(f"DELETE FROM campaign_owners WHERE {where}; DELETE FROM campaign_departures WHERE {where}")
    assert api(east, path, owner_device)["catalogue"]["available"]
    # Exercise a separately inserted proposal and preserve its origin on edits.
    sql(f"UPDATE wizard_drafts SET origin='mcp' WHERE {where}")
    edited = api(east, path, gm, dict(body, draft=dict(draft, party_size=5)))
    assert edited["revision"] == 3 and edited["drafts"][0]["origin"] == "mcp"
    assert edited["drafts"][0]["balance"]["difficulty"] == "Low"
    api(west, review, gm, body, status=409)
    api(west, path + "/" + key + "?base=2", gm, method="DELETE", status=409)

    with server(dict(env, PWQ_WIZARD_REQUIRE_PLAN="1")) as gated:
        api(gated, path, gm, status=403)
        api(gated, review, gm, dict(base=3, id=key), status=403)
        sql(f"INSERT INTO intelligence_plans VALUES ('{player['user_id']}',100,now()+interval '1 hour','west')")
        api(gated, path, gm, status=403)
        sql(f"INSERT INTO intelligence_plans VALUES ('{signed['user_id']}',100,now()+interval '1 hour','west')")
        assert api(gated, path, gm)["revision"] == 3
        sql(f"UPDATE intelligence_plans SET valid_until=now() WHERE account='{signed['user_id']}'")
        api(gated, path + "/" + key + "?base=3", gm, method="DELETE", status=403)
        # Transfer the campaign, then prove only the successor's plan counts.
        api(west, path + "/mcp", owner, dict(context=False))
        api(west, campaign + "/leave", owner, dict(action="transfer", successor=editor["user_id"]), status=204)
        for token in [owner_device, owner, device, editor["token"]]:
            api(east, path, token, status=404)
        destination = accept_handoff(east, editor["token"], cid, name="Wizard destination")
        campaign = destination + "/campaigns/" + cid
        path = campaign + "/wizard"
        review = path + "/review"
        where = f"workspace_id='{destination.split('/')[-1]}' AND campaign_id='{cid}'"
        # Old grants, secrets, provider and credentials stay behind.
        for token in [owner_device, owner, device]:
            api(west, path, token, status=404)
        assert not sql(f"SELECT 1 FROM campaign_gm_grants WHERE campaign_id='{cid}'")
        assert not sql(f"SELECT 1 FROM wizard_keys WHERE campaign_id='{cid}'")
        gm = editor["token"]
        invitation = api(east, destination + "/invitations", gm, dict(role="editor", campaign_id=cid))
        api(west, "/join", owner, invitation)
        api(east, path, owner, status=403)
        api(east, path + "/mcp", owner, dict(context=False), status=403)
        api(gated, path, gm, status=403)
        sql(f"INSERT INTO intelligence_plans VALUES ('{editor['user_id']}',100,now()+interval '1 hour','west')")
        moved = api(gated, path, gm)
        assert moved["revision"] == 3 and moved["drafts"] == edited["drafts"]
        assert moved["review_provider"] == "none"
        assert moved["catalogue"]["available"]
        assert api(gated, path + "/mcp", gm, dict(context=False))["token"]

    fill = f"""INSERT INTO wizard_drafts(workspace_id,campaign_id,id,system,draft,origin)
        SELECT workspace_id,campaign_id,gen_random_uuid(),system,draft,origin
        FROM wizard_drafts,generate_series(1,99) WHERE {where} AND id='{key}'"""
    sql(fill)
    sql(fill, reject=True)
    api(west, path, gm, dict(base=3, draft=draft), status=409)
    removed = api(east, path + "/" + key + "?base=3", gm, method="DELETE")
    assert removed["revision"] == 4 and len(removed["drafts"]) == 99
    api(west, review, gm, dict(base=4, id=key), status=404)
    five = api(west,ws+"/campaigns",owner,dict(name="Table five"))["id"]
    wizard = ws+"/campaigns/"+five+"/wizard"
    api(west,wizard,owner,dict(base=0,system="dnd5e"),"PUT")
    item = dict(kind="item",system="dnd5e",name="Lantern",description="",price_gp=2,weight_lb=1,
                rarity="common",attunement="none")
    saved = api(east,wizard,owner,dict(base=1,draft=item))
    assert saved["drafts"][0]["draft"] == item
    api(west,wizard+"/review",owner,dict(base=2,id=saved["drafts"][0]["id"]),status=409)
    api(west,wizard,owner,dict(base=2,system="pf2e"),"PUT",409)
    api(west, destination + "/members/" + signed["user_id"], editor["token"], method="DELETE", status=204)
    api(east, path, owner, status=404)
    api(west, campaign + "/leave", editor["token"], dict(action="delete", confirmation="DELETE"), status=204)
    for table in ["campaign_wizards", "wizard_drafts"]:
        assert sql(f"SELECT count(*) FROM {table} WHERE {where}") == "0"


def transfers(env, west, east):
    password = env["PWQ_ADMIN_PASSWORD"]
    owner = api(west, "/login", body=dict(username="admin", password=password))["token"]

    def scope(label):
        wid = api(west, "/workspaces", owner, dict(name=label))["id"]
        root = "/workspaces/" + wid
        cid = api(west, root + "/campaigns", owner, dict(name=label))["id"]
        path = root + "/campaigns/" + cid
        return dict(workspace_id=wid, campaign_id=cid), path

    source, a = scope("Spring")
    target, b = scope("Winter")
    invitation = api(west, "/workspaces/"+source["workspace_id"]+"/invitations", owner,
                     dict(role="editor", campaign_id=source["campaign_id"]))
    editor = api(west, "/register", body=dict(invitation, username="cartographer", password=password))["token"]
    second = api(east, "/workspaces/"+target["workspace_id"]+"/invitations", owner,
                 dict(role="editor", campaign_id=target["campaign_id"]))
    api(east, "/join", editor, second)
    gm = owner
    select = dict(base=0, system="pf2e")
    x, y = a + "/wizard", b + "/wizard"
    native = api(east, "/devices", gm, dict(label="Native"))
    token = api(west, "/native/wizard", native["token"],
                dict(username="admin", password=password))["token"]
    selected = api(west, x, token, select, "PUT")
    assert selected["wizard_template_origin"] is True
    assert selected["strike_ranges"] is True and selected["wizard_rule_profiles"] is True
    draft = dict(system="pf2e", kind="item", name="Ferry token", level=1,
                 rarity="common", bulk="L", price_gp=5, description="A small coin.")
    for bad in [dict(status="published"), dict(collection="/Coast"), dict(collection="A//B"),
                dict(collection="A/.."), dict(collection="a/b/c/d/e/f/g")]:
        api(west, x, token, dict(draft=draft, base=1, **bad), status=400)
    api(west, x, token, dict(draft=draft, base=1, collection=None), status=422)
    location = dict(status="saved", collection="Coast/Ferry")
    entry = api(west, x, token, dict(draft=draft, base=1, **location))["drafts"][0]
    key = entry["id"]
    assert entry["status"] == "saved" and entry["collection"] == "Coast/Ferry"
    assert api(east, x, gm)["drafts"] == [entry]
    copy = dict(target, base=2, id=key, target_base=1)
    api(west, x + "/destinations", editor, status=403)
    api(west, x + "/copy", editor, copy, status=403)
    api(west, x + "/copy", gm, dict(copy, **source), status=400)
    api(west, x + "/copy", gm, dict(copy, workspace_id=str(uuid4())), status=404)
    assert not api(west, x + "/destinations", gm)
    api(east, x + "/copy", gm, dict(copy, target_base=0), status=409)
    api(west, y, gm, select, "PUT")
    assert api(east, x + "/destinations", token) == [
        dict(target, campaign="Winter", workspace="Winter", system="pf2e", revision=1)]
    api(east, x + "/copy", gm, dict(copy, base=1), status=409)
    api(east, x + "/copy", gm, dict(copy, target_base=0), status=409)
    api(east, x + "/copy", gm, dict(copy, draft=draft), status=422)
    # The expired owner plan also blocks transfers and destination discovery.
    with server(dict(env, PWQ_WIZARD_REQUIRE_PLAN="1")) as gated:
        api(gated, x + "/destinations", gm, status=403)
        api(gated, x + "/copy", gm, copy, status=403)

    # Editor access alone cannot publish or retrieve a draft.
    api(east, x, editor, dict(base=2, draft=draft), status=403)
    api(west, x, editor, dict(base=2, system="pf2e"), "PUT", 403)
    api(west, x+"/"+key+"?base=2", editor, method="DELETE", status=403)
    api(east, x + "/review", editor, dict(base=2, id=key), status=403)

    result = api(east, x + "/copy", token, copy)
    api(west, "/devices/" + native["id"], gm, method="DELETE", status=204)
    api(east, x, token, status=401)
    assert result["id"] != key and result["revision"] == 2
    assert api(west, x, gm)["revision"] == 2
    assert api(west, y, gm)["drafts"] == [dict(id=result["id"], draft=draft, origin="manual", balance=None, detached_copy=True, **location)]
    api(west, x + "/copy", gm, copy, status=409)
    # Simultaneously swap campaigns. Whichever commits first invalidates
    # the other request's source version and neither can deadlock.
    back = dict(source, base=2, id=result["id"], target_base=2)
    with ThreadPoolExecutor(2) as pool:
        writes = [pool.submit(api, west, x + "/copy", gm, dict(copy, target_base=2), "POST", None),
                  pool.submit(api, east, y + "/copy", gm, back, "POST", None)]
        assert sorted(w.result() for w in writes) == [200, 409]
    # Old native clients still round-trip the payload alone, without resetting placement.
    version = api(west, x, gm)["revision"]
    update = dict(id=key, draft=draft, base=version)
    edited = api(west, x, gm, update)
    assert entry in edited["drafts"]
    api(east, x, gm, dict(update, status="draft"), status=409)
    moved = api(east, x, gm, dict(update, status="draft", collection="", base=version+1))
    assert dict(entry, status="draft", collection="") in moved["drafts"]
    # Preserve archival data between authorised libraries but never send it to Foundry.
    relay = dict(base=0, world="synthetic", shared=False, relay_url="https://relay.example")
    api(west, a + "/foundry-relay", owner, relay, "PUT")
    npc = dict(system="pf2e", kind="monster", name="Sentinel", description="", level=1,
               hp=10, ac=14, speed=10, fortitude=4, reflex=4, will=4, perception=4,
               actions=[dict(name="Ward", cost="reaction", trigger="An ally falls.",
                            description="An ally is protected.")])
    basic = npc
    # Optional cross-repository contract test with the synthetic v14 connector fixture.
    if fixture := os.environ.get("PWQ_PF2E_ROUNDTRIP"):
        npc = json.loads(Path(fixture).read_text())
    preserved = [dict(name="Signal", kind="effect", data=dict(priority=5, traits=["secret"]))]
    npc = dict(npc, template_origin=dict(name="Seed", publication="Synthetic", text=["d"*64]))
    monster = dict(npc, preserved=preserved)
    saved = api(west, x, gm, dict(base=moved["revision"], draft=monster, **location))
    mid = next(row["id"] for row in saved["drafts"] if row["draft"] == monster)
    selected = dict(base=saved["revision"], id=mid)
    api(east, x, owner)
    api(east, x + "/review", editor, selected, status=403)
    review = api(east, x + "/review", gm, selected)
    assert review["draft"] == npc and review["preserved_count"] == 1
    dest = api(west, y, gm)["revision"]
    copied = api(east, x + "/copy", gm, dict(target, target_base=dest, **selected))
    assert any(row["id"] == copied["id"] and row["draft"] == monster
               for row in api(west, y, gm)["drafts"])
    # A profile-aware but template-unaware client must not erase source matching.
    legacy = dict(selected, draft=basic, strike_ranges=True, wizard_rule_profiles=True)
    api(east, x, gm, legacy, status=409)
    assert api(west, x, gm) == saved
    saved = api(east, x, gm, dict(legacy, wizard_template_origin=True, draft=monster))
    assert saved["revision"] == selected["base"] + 1
    # A legacy editor never sees these fields. A rejected write must preserve
    # both the saved strike and its version, including on a different replica.
    ranged = dict(basic, strike="Bow", attack=6, damage="1d6", damage_type="piercing", range_increment=60)
    existing = api(west, x, gm, dict(base=saved["revision"], draft=ranged))
    rid = next(row["id"] for row in existing["drafts"] if row["draft"] == ranged)
    edit = dict(base=existing["revision"], id=rid, draft=basic)
    api(east, x, gm, edit, status=409)
    assert api(west, x, gm) == existing
    plain = api(east, x, gm, dict(edit, strike_ranges=True))
    assert plain["revision"] == edit["base"] + 1
    # The new capability is independent of range support and applies to
    # top-level item rules even if an older client changes the draft kind.
    aura = dict(key="Aura", slug="frightful-presence", radius=30, traits=["emotion", "fear", "mental"])
    ward = dict(draft, name="Ward", rules=[aura])
    profiled = api(west, x, gm, dict(base=plain["revision"], draft=ward))
    ident = next(row["id"] for row in profiled["drafts"] if row["draft"] == ward)
    edit = dict(id=ident, base=profiled["revision"], draft=basic, strike_ranges=True)
    api(east, x, gm, edit, status=409)
    assert api(west, x, gm) == profiled
    assert api(east, x, gm, dict(edit, wizard_rule_profiles=True))["revision"] == edit["base"] + 1
    api(west, b + "/leave", gm, dict(action="delete", confirmation="DELETE"), status=204)
    assert not api(west, x + "/destinations", gm)
    api(east, x + "/copy", gm, copy, status=404)


def artwork(env, host):
    import struct
    import zlib

    def chunk(key, payload):
        return struct.pack(">I",len(payload))+key+payload+struct.pack(">I",zlib.crc32(key+payload))

    def sample(side):
        return (b"\x89PNG\r\n\x1a\n"+chunk(b"IHDR",struct.pack(">IIBBBBB",side,side,8,2,0,0,0))
                +chunk(b"tEXt",b"Comment\0private metadata")
                +chunk(b"IDAT",zlib.compress((b"\x00"+b"\x10\x20\x30"*side)*side,0))+chunk(b"IEND",b""))

    owner=api(host,"/login",body=dict(username="admin",password=env["PWQ_ADMIN_PASSWORD"]))["token"]
    wid=api(host,"/workspaces",owner,dict(name="Gallery"))["id"]
    path="/workspaces/"+wid+"/campaigns"
    cid=api(host,path,owner,dict(name="Gallery"))["id"]
    path+="/"+cid
    relay=dict(world="gallery",relay_url="https://relay.example")
    api(host,path+"/foundry-relay",owner,dict(relay,base=0,shared=False),"PUT")
    cfg=dict(env,PWQ_BASE_PATH="/prefix",PWQ_PUBLIC_ORIGIN="https://wizard.example",
             PWQ_WIZARD_BINDINGS=json.dumps([dict(relay,workspace=wid,campaign=cid,secret="a"*64)]))
    path+="/wizard"
    with server(cfg) as base, server(cfg) as replica:
        west,east=base+"/prefix",replica+"/prefix"
        initial=api(west,path,owner,dict(base=0,system="pf2e"),"PUT")
        assert initial["artwork"] and initial["item_upload_bytes"]==2097152 and initial["monster_upload_bytes"]==52428800
        gear=dict(system="pf2e",kind="item",name="Lantern",description="Light",rarity="common",level=1,price_gp=1,bulk="L")
        api(west,path,owner,dict(base=1,draft=dict(gear,artwork={"url":"https://bad.invalid"})),status=400)
        saved=api(west,path,owner,dict(base=1,draft=gear))
        key=saved["drafts"][0]["id"]
        endpoint=path+"/"+key+"/artwork"

        def put(image,status,version=2):
            req=urllib.request.Request(west+"/api/v1"+endpoint+"?base="+str(version),image,
                    {"Content-Type":"image/png","Authorization":"Bearer "+owner},method="PUT")
            try:
                response=urllib.request.urlopen(req,timeout=15)
            except urllib.error.HTTPError as error:
                response=error
            with response:
                assert response.status==status,response.status
                if status==200:
                    return json.load(response)

        def fetch(url,status):
            assert url.startswith("https://wizard.example/prefix/api/v1/wizard/artwork/")
            req=urllib.request.Request(replica+urllib.parse.urlparse(url).path,headers={"Origin":"https://foundry.example"})
            try:
                response=urllib.request.urlopen(req,timeout=10)
            except urllib.error.HTTPError as error:
                response=error
            with response:
                assert response.status==status,response.status
                if status==200:
                    assert response.headers["Content-Type"]=="image/png"
                    assert response.headers["Cache-Control"]=="no-store"
                    assert response.headers["Access-Control-Allow-Origin"]=="*"
                    assert response.headers["Cross-Origin-Resource-Policy"]=="cross-origin"
                    assert response.read()==preview
                else:
                    assert response.headers.get("Access-Control-Allow-Origin") is None

        put(b"invalid",400)
        put(sample(5)+b"other data",400)
        put(sample(850),413)
        state=put(sample(340),200)
        put(sample(5),409)
        preview=base64.b64decode(api(east,endpoint+"?base=3",owner))
        assert b"private metadata" not in preview
        assert state["revision"]==3 and state["drafts"][0]["draft"]==gear
        digest=hashlib.sha256(preview).hexdigest()
        assert state["drafts"][0]["artwork_sha256"]==digest
        api(east,path+"/review",owner,dict(base=3,id=key),status=409)
        body=dict(base=3,id=key,destination=state["review_target"])
        signed=api(west,path+"/review",owner,body)
        image=signed["draft"]["artwork"]
        assert image["sha256"]==digest and json.loads(signed["approval"]["wire"])["draft"]["artwork"]==image
        fetch(image["url"],200)
        replacement=api(west,path+"/review",owner,body)["draft"]["artwork"]
        fetch(image["url"],404)
        fetch(replacement["url"],200)
        clear=api(east,path+"/artwork",owner,dict(base=3,id=key,png=""))
        assert "artwork_sha256" not in clear["drafts"][0]
        fetch(replacement["url"],404)
        api(west,endpoint+"?base=4",owner,status=404)
        monster=dict(system="pf2e",kind="monster",name="Owl",description="Bird",level=1,hp=20,ac=13,
                     speed=25,fortitude=1,will=1,reflex=1,perception=2)
        api(west,path,owner,dict(base=4,id=key,draft=monster))
        # Cross the Advanced threshold with an odd-sized, uncompressed RGB
        # portrait. Self-hosted accepts up to 50 MiB but the transfer stays small.
        portrait=sample(2049)
        assert 10 * 2**20 < len(portrait) < 50 * 2**20
        assert put(portrait,200,5)["revision"]==6
        preview=base64.b64decode(api(east,endpoint+"?base=6",owner))
        assert len(preview)<=2**21 and b"private metadata" not in preview
        assert struct.unpack(">II",preview[16:24])==(1025,1025)
        final=api(west,path+"/review",owner,dict(body,base=6))["draft"]["artwork"]
        api(west,path,owner,dict(base=6,id=key,draft=dict(monster,name="Changed")))
        fetch(final["url"],404)
        # A library revision invalidates transfers but preserves the image.
        assert api(west,endpoint+"?base=7",owner)
        signed=api(west,path+"/review",owner,dict(body,base=7))
        invite=api(host,"/workspaces/"+wid+"/invitations",owner,dict(role="editor",campaign_id=cid))
        recipient=api(host,"/register",body=dict(invite,username="gallery",password=env["PWQ_ADMIN_PASSWORD"]))
        cancel_handoff(west, east, path.removesuffix("/wizard"), owner, recipient["user_id"])
        fetch(signed["draft"]["artwork"]["url"],404)
        assert api(east,endpoint+"?base=7",owner)


if __name__ == "__main__":
    with database() as fixture:
        fixture.update(PWQ_RELAY_ORIGINS="https://relay.example")
        with server(fixture) as first, server(fixture) as second:
            exercise(fixture, first, second)
            transfers(fixture, first, second)
            artwork(fixture, first)
    print("Wizard ownership, typed drafts, concurrent transfers, entitlement, relay review and deletion passed")
