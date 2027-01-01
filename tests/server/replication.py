"""Two replicas, replay after a lost reply, stale writes and scoped revocation."""
from concurrent.futures import ThreadPoolExecutor
from uuid import UUID
from accounts import api
from media import database, server, uid
from operations import sql


def native_projection(env, a, b, ws, owner):
    """Exercise both app platforms on the six projections a desktop can send at once."""
    password = env["PWQ_ADMIN_PASSWORD"]
    credentials = dict(username="admin", password=password)
    desktop, android = [
        api(a, "/native/password", body=dict(credentials, platform=platform))
        for platform in ("desktop", "android")
    ]
    campaign, session, reference = uid(), uid(), uid()
    path = f"{ws}/campaigns/{campaign}"
    sync = path + "/sync"
    line = dict(id=uid(), speaker="Jo", text="The lighthouse", actor=None, tag="ic",
                time="12:01", notes=[])
    api(a, ws + "/publish", desktop["token"], dict(
        campaign_id=campaign, id=session, campaign="Harbour", name="Landing", live=False,
        revision="1", operation_id=uid(), base=0, references=[], lines=[line]), "PUT")
    projections = {
        "roster": dict(members=["Jo"], gm=None, defaults={}),
        "actors": dict(actors=["Finch"], groups={}, stages={session: ["Finch"]}),
        "chapters": {session: [dict(id=uid(), lineID=line["id"], title="Pier", kind="scene")]},
        "references": {reference: dict(title="Beacon", active=True, sections=[])},
        "views": dict(colours=dict(identities=False, names=[""] * 10), calendar=None,
                      saved=[], graphs=[], arrangements=[]),
        "pins": dict(order=[dict(id=reference, active=True)]),
    }
    for base, device in enumerate((desktop, android)):
        token = device["token"]
        api(a, "/devices", token, status=403)
        before = api(a, sync, token)
        for kind, body in projections.items():
            change = dict(account=owner["user_id"], operation=uid(), base=base, body=body)
            route = f"{sync}/{kind}"
            for host in (a, b):
                assert api(host, route, token, change, "PUT") == {"version": base + 1}
            assert api(b, route, token)["body"] == body
            assert api(a, route, owner["token"])["version"] == base + 1
        after = api(b, sync + "?cursor=" + before["cursor"], token)
        assert after["metadata_allowed"] and not after["unchanged"]
        assert after["access"] and after["access"] == before["access"]
        assert all(after["resources"][k] == str(base + 1) for k in projections)
        cached = api(a, sync + "?cursor=" + after["cursor"], token)
        assert cached["unchanged"] and cached["access"] == after["access"]

    # A desktop-shaped label must never upgrade a device from before migration 82.
    sql(env, f"UPDATE devices SET native_sync=false WHERE id='{UUID(android['id'])}'")
    old = android["token"]
    limited = api(a, sync + "?cursor=" + after["cursor"], old)
    assert not limited["unchanged"] and not limited["metadata_allowed"]
    assert limited["access"] != after["access"]
    assert list(limited["resources"]) == ["session/" + session]
    api(b, sync + "/actors", old, status=403)
    rejected = dict(account=owner["user_id"], operation=uid(), base=2, body=dict(order=[]))
    api(a, sync + "/pins", old, rejected, "PUT", 403)
    fresh = api(b, "/native/password", body=dict(credentials, platform="android"))
    assert api(a, sync, fresh["token"])["resources"] == after["resources"]

    # Editors may sync their own preferences, never another account's private data.
    player = api(b, "/native/password", body=dict(
        username="guest", password=password, platform="desktop"))
    member = player["token"]
    assert list(api(a, sync, member)["resources"]) == ["session/" + session]
    mine = dict(account=player["user_id"], operation=uid(), base=0, body=dict(order=[]))
    api(a, sync + "/roster", member, status=403)
    api(a, sync + "/roster", member, dict(mine, body=projections["roster"]), "PUT", 403)
    api(b, sync + "/pins", member, status=404)
    api(b, sync + "/pins", member, mine, "PUT")
    assert api(a, sync + "/pins", member)["body"] == mine["body"]
    assert api(a, sync + "/pins", desktop["token"])["body"] == projections["pins"]
    rights = dict(role="editor", revision=None, sessions=None, tracks=None,
                  edit=False, audio=False, copy=False, transcript=True, publish=False)
    api(a, path + "/access/" + player["user_id"], owner["token"], rights, "PUT", 204)
    api(b, sync, member, status=403)
    api(b, sync + "/pins", member, status=403)
    api(b, sync + "/pins", member, mine, "PUT", 403)


def check(env, a, b):
    password = env["PWQ_ADMIN_PASSWORD"]
    owner = api(a, "/login", body=dict(username="admin", password=password))
    token = owner["token"]
    wid = api(a, "/workspaces", token)[0]["id"]
    ws = "/workspaces/"+wid
    cid, sid = uid(), uid()
    path = ws+"/campaigns/"+cid
    sync = path+"/sync"
    line = dict(id=uid(),speaker="Jo",text="The lighthouse",actor=None,tag="ic",time="12:01",notes=[])
    api(a, ws+"/publish", token, dict(campaign_id=cid,id=sid,campaign="Port",name="Gate",
        live=False,revision="1",operation_id=uid(),base=0,references=[],lines=[line]),"PUT")
    invitation = api(a, ws+"/invitations", token, dict(role="editor"))
    guest = api(b, "/register", body=dict(invitation,username="guest",password=password))
    player = guest["token"]
    native_projection(env, a, b, ws, owner)
    before = api(a,sync,player)
    assert list(before["resources"]) == ["session/"+sid]
    unchanged = api(b,sync+"?cursor="+before["cursor"],player)
    assert unchanged["unchanged"] and unchanged["resources"] == {}
    body = dict(members=["Robin"],gm=None,defaults={})
    upload = dict(account=owner["user_id"],operation=uid(),base=0,body=body)
    route = sync+"/roster"
    api(a,route,player,upload,"PUT",403)
    api(a,route,token,dict(upload,body=dict(body,path="private")),"PUT",400)
    for values in ({"Other": 3},{"Robin": 0},{"Robin":21},{"Robin":"10"},{"Robin":True},None):
        api(a,route,token,dict(upload,body=dict(body,character_levels=values)),"PUT",400)
    body["character_levels"]={"Robin":20}
    for host in (a,b):
        assert api(host,route,token,upload,"PUT")=={"version":1}
    assert api(b,route,token)["body"] == body
    api(b,route,player,status=403)
    assert api(b,sync,player)==before
    with ThreadPoolExecutor(2) as pool:
        def update(host):
            return api(host,route,token,dict(upload,operation=uid(),base=1),"PUT",None)
        assert sorted(pool.map(update,(a,b))) == [200,409]
    assert api(a,sync,token)["resources"]["roster"]=="2"
    api(a,route,token,upload,"PUT",409)
    # An owner-private resource never enters a member's manifest.
    private = sync+"/identities"
    first,second=uid(),uid()
    bindings={first:dict(name="Robin",bindings=[dict(kind="alias",value="123456789012345678")]),
              second:dict(name="Casey",bindings=[dict(kind="discord_id",value="123456789012345678")])}
    req=dict(upload,body=bindings)
    assert api(a,private,token)["version"]==0
    api(a,private,player,status=403)
    api(a,private,player,req,"PUT",403)
    api(a,private,token,dict(req,body={first:dict(name="Robin",bindings=[dict(kind="alias",value="ROBIN")])}),"PUT",400)
    for host in (a,b):
        assert api(host,private,token,req,"PUT")=={"version":1}
    assert api(b,private,token)["body"]==bindings
    assert sql(env,"SELECT count(*) FROM private_speaker_bindings WHERE revision=1")== "4"
    assert sql(env,"SELECT count(DISTINCT kind) FROM private_speaker_bindings WHERE slot=1")== "2"
    assert api(b,sync,player)==before
    api(b,private,token,dict(req,operation=uid(),body={}),"PUT",409)
    assert api(b,private,token,dict(req,operation=uid(),base=1,body={}),"PUT")=={"version":2}
    assert api(a,private,token)["body"]=={}
    assert sql(env,"SELECT count(*) FROM private_speaker_bindings")== "0"
    prev = dict(account=guest["user_id"],version=1,workspace=wid,campaign=cid,known=before["resources"])
    api(a,sync,token,prev,status=400)
    rights = dict(role="editor",revision=None,sessions=[],tracks=[],edit=True,audio=False,
                  copy=True,transcript=True,publish=False)
    api(b,path+"/access/"+guest["user_id"],token,rights,"PUT",204)
    delta = api(a,sync,player,prev)
    assert delta["access"] != before["access"]
    assert delta["removed"] == ["session/"+sid] and delta["resources"] == {}
    assert not api(b,sync+"?cursor="+before["cursor"],player)["unchanged"]
    api(a,ws+"/sessions/"+cid+"/"+sid,player,status=404)
    pref={"id":uid(),"active":False}
    def save_pins(order,status):
        api(a,sync+"/pins",player,dict(account=guest["user_id"],base=0,operation=uid(),body={"order":order}),"PUT",status)
    save_pins([dict(pref,text="not permitted")],400)
    save_pins([pref,pref],400)
    save_pins([pref],200)
    assert api(b,sync+"/pins",player)["body"]=={"order":[pref]}
    api(b,sync+"/pins",token,status=404)
    atlas=sync+"/atlas"
    edge=uid()+"/"+uid()
    pin=dict(cover="e"*64,relation="appearsIn",pin=dict(x=0,y=65535))
    assert api(b,atlas,player)["version"]==0
    atlas_write=dict(account=guest["user_id"],base=0,operation=uid(),body={edge:pin})
    api(a,atlas,player,dict(atlas_write,body={edge:dict(pin,title="private")}),"PUT",400)
    for host in (a,b):
        assert api(host,atlas,player,atlas_write,"PUT")=={"version":1}
    assert api(b,atlas,player)["body"]=={edge:pin}
    assert api(b,atlas,token)["body"] is None
    assert "atlas" not in api(b,sync,token)["resources"]
    # Personal searches work without ownership. Preserve unknown expressions
    # without offering them as weaker browser filters.
    searches=sync+"/searches"
    mine=dict(account=guest["user_id"],base=0,operation=uid(),
              body={"source:speaker":True,"speaker:@gm OR tag:ic":True})
    for host in (a,b):
        assert api(host,searches,player,mine,"PUT")=={"version":1}
    assert "searches" not in api(b,sync,token)["resources"]
    api(a,searches,token,status=404)
    assert api(b,searches,player)["body"]==mine["body"]
    assert [row["query"] for row in api(a,path+"/searches",player)]==["source:speaker"]
    saved=api(a,path+"/searches",player,dict(query="tag:ooc"))
    assert api(b,searches,player)["body"]["tag:ooc"]
    api(a,searches,player,mine,"PUT",409)
    api(b,path+"/searches/"+saved["id"],player,method="DELETE")
    assert api(a,searches,player)["body"]==mine["body"]
    for kind,content in [("vocabulary",{'["gate","Gait"]':True}),
                         ("attribution",{sid:dict(guests=["Lee"],tracks={uid():"Ash"})})]:
        if kind=="vocabulary":
            api(a,sync+"/"+kind,player,dict(mine,body={}),"PUT")
            assert api(b,sync+"/"+kind,player)["body"]=={}
        else:
            api(a,sync+"/"+kind,player,dict(mine,body=content),"PUT",403)
        api(a,sync+"/"+kind,token,dict(upload,body=content),"PUT")
        assert api(b,sync+"/"+kind,token)["body"]==content
    return sync,token,api(b,sync,token)


with database() as env:
    with server(env) as a,server(env) as b:
        path,key,checkpoint=check(env,a,b)
    with server(env) as restart:
        assert api(restart,path,key)==checkpoint
print("Permission-filtered replication, replay, conflict, withdrawal and restart passed")
