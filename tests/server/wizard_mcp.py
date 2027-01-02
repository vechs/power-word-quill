"""Model proposal boundaries with a temporary local database and two servers."""
import json
import hashlib
import subprocess
import urllib.request
from pathlib import Path
from accounts import api, seed_legacy_transfer
from media import database, server, uid


def exercise(env, west, east):
    with urllib.request.urlopen(east+"/licenses.json",timeout=5) as response:
        notices=json.load(response)
        assert any(n["name"]=="Game content · Revised bestiary" and n["license"]=="ORC" for n in notices)
        assert "Sentinel" not in json.dumps(notices)
    password=env['PWQ_ADMIN_PASSWORD']
    owner=api(west,'/login',body=dict(username='admin',password=password))['token']
    wid=api(west,'/workspaces',owner)[0]['id']
    ws='/workspaces/'+wid
    cid=api(west,ws+'/campaigns',owner,dict(name='Synthetic coast'))['id']
    invitation=api(west,ws+'/invitations',owner,dict(role='editor',campaign_id=cid))
    guide=api(west,'/register',body=dict(invitation,username='guide',password=password))
    gm=guide['token']
    # Exercise an existing campaign owned independently from its workspace.
    # Only that campaign owner is the GM, even with no workspace library access.
    seed_legacy_transfer(env, ws, cid, guide["user_id"])
    path=ws+'/campaigns/'+cid+'/wizard'
    api(west,path,gm,dict(base=0,system='pf2e'),'PUT')
    api(west,path+'/mcp',owner,dict(context=True),status=404)
    key=api(west,path+'/mcp',gm,dict(context=False))['token']
    api(east,path,key,status=401)
    def rpc(token,method='tools/list',status=200,**params):
        response=api(east,'/wizard/mcp',token,dict(id=1,jsonrpc='2.0',method=method,params=params),status=status)
        return response and response.get('result')
    def call(tool,**arguments):
        value=rpc(key,'tools/call',name=tool,arguments=arguments)
        return value and json.loads(value['content'][0]['text'])
    assert rpc(gm,status=401) is None
    assert rpc(key,'initialize')['capabilities']=={'tools':{}}
    assert call('wizard_status')['revision']==1
    assert 'session_context' not in {tool['name'] for tool in rpc(key)['tools']}
    schemas={tool["name"]:tool["inputSchema"] for tool in rpc(key)["tools"]}
    npc=schemas["suggest_monster"]
    assert "strike" not in npc["required"] and "preserved" not in npc["properties"]
    for strike in (npc, npc["properties"]["attacks"]["items"]):
        assert strike["not"] == {"required": ["range_increment", "range_max"]}
        for range_key in strike["not"]["required"]:
            assert strike["properties"][range_key]["minimum"] == 1
            assert strike["properties"][range_key]["maximum"] == 10000
    assert npc["properties"]["attacks"]["maxItems"]==10
    assert npc["then"]["properties"]["attacks"]["maxItems"]==9
    ordinary, lore = npc["properties"]["skills"]["items"]["oneOf"]
    assert ordinary["properties"]["modifier"]["maximum"] == 60
    assert lore["properties"]["kind"] == {"const":"lore"} and "kind" in lore["required"]
    assert not lore["additionalProperties"]
    assert npc["properties"]["actions"]["maxItems"]==256
    assert npc["properties"]["actions"]["items"]["properties"]["rules"]=={"$ref":"#/$defs/rules"}
    assert npc["$defs"]["rules"]==schemas["validate_draft"]["$defs"]["rules"]
    assert npc["$defs"]["rules"]["maxItems"]==32
    assert npc["$defs"]["rules"] == schemas["validate_rule_elements"]["properties"]["rules"]
    variants = npc["$defs"]["rules"]["items"]["oneOf"]
    profiles = {v["properties"]["key"]["const"]: v for v in variants if "predicate" not in v["properties"]}
    assert set(profiles) == {"Aura", "AdjustDegreeOfSuccess", "ActiveEffectLike", "Resistance"}
    assert all(not p["additionalProperties"] and set(p["required"]) == set(p["properties"])
               for p in profiles.values())
    assert "encounter_monsters" not in schemas
    assert call("encounter_monsters",scope="all",query="") is None
    assert call('session_context',session=uid(),offset=0) is None
    assert call('read_dialogue',session=uid(),offset=0) is None
    assert call('publish') is None
    assert call('wizard_templates',kind='reference',query='Signal')['templates'][0]['title']=='Signal'
    response=call('wizard_templates',kind='monster',query='Sentinel')['templates'][0]
    assert 'game_sources' not in response and 'Attribution Notice' not in json.dumps(response)
    assert response['preserved_count']==1 and 'preserved' not in response['draft']
    assert schemas["wizard_templates"]["properties"]["remaster"]["type"]=="boolean"
    url=path+"/templates?kind=monster&q=Sentinel"
    for flag in (True,False):
        for page in (0,1):
            data=api(east,url+f"&remaster={str(flag).lower()}&page={page}",gm)
            model=call("wizard_templates",kind="monster",query="Sentinel",remaster=flag,page=page)
            assert data["more"] == model["more"] == (page==0)
            assert len(data["templates"]) == len(model["templates"]) == (20 if page==0 else 1 if flag else 3)
            for row, projected in zip(data["templates"],model["templates"]):
                assert row["title"]==projected["title"]
                assert row.get("publication")==projected.get("publication")
                assert row.get("remaster")==projected.get("remaster")
                assert "publication" not in row["draft"] and "remaster" not in row["draft"]
                assert projected["preserved_count"]==1 and "preserved" not in projected["draft"]
                if flag:
                    assert row["publication"]=="Revised bestiary" and row["remaster"] is True
            if not flag and page==0:
                assert "remaster" not in data["templates"][0] and data["templates"][1]["remaster"] is False
    assert call("wizard_templates",kind="item",query="",remaster=True) is None
    assert call("wizard_templates",kind="monster",query="",remaster="true") is None
    api(east,path+"/templates?kind=encounter&remaster=true",gm,status=400)
    api(east,path+"/choices?kind=actions&remaster=true",gm,status=400)
    api(east,url+"&remaster=no",gm,status=400)
    original=api(east,path+"/templates?kind=monster&q=Sentinel",gm)['templates'][0]['draft']
    assert original['preserved']==archive
    original.pop('system')
    assert call('validate_draft',draft=original) is None
    clean=dict(original)
    clean.pop("preserved")
    clean["spellcasting"]=[dict(name="Tide",mode="ritual",dc=0,attack=0)]
    assert call("validate_draft",draft=clean)==dict(valid=True,balance=None)
    origin = dict(name="Water spirit", publication="Synthetic", text=["a"*64])
    assert call("validate_draft",draft=dict(clean,template_origin=origin)) is None
    suggested = dict(clean,template_origin=origin)
    suggested.pop("kind")
    assert call("suggest_monster",base=1,**suggested) is None
    original.pop('kind')
    assert call('suggest_monster',base=1,**original) is None
    choices={"choices":{"actions":[{"name":"Signal","cost":1}]}}
    assert call('wizard_components',kind="actions",query="SiG")==choices
    response=api(east,path+"/choices?kind=actions&q=Signal",gm)
    assert response["choices"]==choices["choices"]
    assert response["choice_sources"][0]["game_sources"][0]["license"]=="ORC"
    assert api(east,path+"/templates?kind=reference&q=Local",gm)["templates"][0]["game_sources"][0]["ai"] is False
    assert call('wizard_templates',kind='reference',query='Local')['templates']==[]
    api(east,path+"/choices?kind=actions&q=Signal",owner,status=404)
    rules=[dict(key="Resistance",type="cold",value=5)]
    assert call('validate_rule_elements',rules=rules)=={"valid":True}
    assert call('validate_rule_elements',rules=[dict(rules[0],predicate=[])]) is None
    # Reconstruct example inputs from the advertised schema, then submit them
    # through both MCP paths, including a nested monster action.
    choices = {"radius": 30, "selector": "will", "value": 5}
    profile_rules = [{k: v.get("const", choices.get(k))
                      for k, v in profile["properties"].items()} for profile in profiles.values()]
    assert call("validate_rule_elements", rules=profile_rules) == {"valid": True}
    assert call("validate_rule_elements", rules=[dict(profile_rules[0], predicate=["self:warded"])]) is None
    encounter=dict(party_level=5,party_size=4,creatures=[dict(name='Scout',level=5,count=2)])
    balance=call('balance_encounter',**encounter)
    assert balance['loot_suggestion']=='Loot · [[Healing Potion (Lesser)|Consumable]] and 96 gp (108 gp total)'
    assert balance['xp']==80 and balance['per_creature']==[40]
    assert dict(group=0,count=3,xp=120,difficulty="Severe") in balance['alternatives']
    assert call('plan_encounter',target='severe',**encounter)['matched'] is False
    plan=call('plan_encounter',target='trivial',**encounter)
    assert plan['creatures']==[dict(name='Scout',level=5,count=1)]
    draft=dict(kind='encounter',name='Gate',description='',**encounter)
    assert call('validate_draft',draft=draft)==dict(valid=True,balance=balance)
    assert call('validate_draft',draft=dict(draft,system='dnd5e')) is None
    assert call('validate_draft',draft=dict(draft,base=1)) is None
    assert call('wizard_status')['revision']==1
    proposal=dict(base=1,name='Roadblock',description='At the ferry.',**encounter)
    assert call('suggest_encounter',**proposal,citations=[]) is None
    assert call('suggest_encounter',**proposal,status="saved") is None
    assert call('suggest_encounter',**proposal,collection="a/../b") is None
    assert call('suggest_encounter',**proposal,collection="Coast/Ferry")['status']=='awaiting_gm_review'
    summary=call('wizard_status')['drafts'][0]
    assert summary['collection']=='Coast/Ferry' and summary['status']=='draft'
    assert call('suggest_encounter',**proposal) is None
    assert api(west,path,gm)['drafts'][0]['origin']=='mcp'
    assert api(west,path,gm)['drafts'][0]['game_sources'][0]['publication']=='Synthetic source'
    assert call('suggest_item',base=2,name='Key',item_type='treasure',description='',level=0,rarity='common',price_gp=3,bulk='L')['revision']==3
    monster=dict(base=3,name='Heron',description='',level=2,ac=14,hp=30,speed=20,
                 fortitude=3,reflex=4,will=5,perception=6,strike='Beak',damage='1d6+1',damage_type='piercing',attack=5)
    assert call('suggest_monster',**monster,script='no') is None
    action=dict(name='Gust',cost=2,description='A flap of wings.',rules=rules)
    assert call('suggest_monster',**monster,actions=[dict(action, rules=[])]) is None
    assert call("suggest_monster",**monster,actions=[dict(action,cost="reaction")]) is None
    conditional=dict(key="DamageDice",selector="strike-damage",diceNumber=1,
                     dieSize="d6",damageType="acid",predicate=["self:warded"])
    assert call("validate_rule_elements",rules=[conditional])=={"valid":True}
    actions=[action,dict(action,name="Sidestep",cost="reaction",trigger="An ally moves.",
                         frequency=dict(max=1,per="turn"),rules=[conditional]),
             dict(action,name="Signal",cost=0,rules=profile_rules)] + [action]*14
    skills = [dict(name="Stealth",modifier=7),dict(name="Tidal currents",kind="lore",modifier=9)]
    assert call('suggest_monster',**monster,skills=[dict(skills[1],kind="other")]) is None
    assert call('suggest_monster',**monster,actions=actions,skills=skills)['revision']==4
    drafts={e['draft']['kind']:e['draft'] for e in api(west,path,gm)['drafts']}
    assert drafts['monster']['skills'] == skills
    assert drafts['item']['item_type']=='treasure' and drafts['monster']['actions']==actions
    mid=next(r['id'] for r in call("wizard_status")["drafts"] if r["kind"]=="monster")
    assert call('read_wizard_action',id=mid,index=0,base=4) is None
    old=key
    key=api(west,path+'/mcp',gm,dict(context=True))['token']
    rpc(old,status=401)
    for index in (0,1,2,16):
        assert call('read_wizard_action',id=mid,index=index,base=4)==actions[index]
    assert call('read_wizard_action',id=mid,index=256,base=4) is None
    assert call('read_wizard_action',id=mid,index=0,base=3) is None
    sid,line=uid(),uid()
    def sql(text):
        subprocess.run(['psql','-Xq','-v','ON_ERROR_STOP=1',env['PWQ_DATABASE_URL'],'-c',text],check=True)
    sql(f"""INSERT INTO sessions(workspace_id,campaign_id,id,version,body,summary)
    VALUES ('{wid}','{cid}','{sid}',1,'{{"lines":[{{"id":"{uid()}","source":"Foundry","text":"Roll"}} ,{{"id":"{line}","text":"The pier","speaker":"Robin","utc_ms":1700000000123,"notes":["private"]}}]}}','{{"name":"Harbour"}}')""")
    assert call('campaign_context',offset=0)['sessions'][0]['name']=='Harbour'
    page=call('read_dialogue',session=sid,offset=0)
    assert page['version']==1 and line not in json.dumps(page) and page['nextOffset'] is None
    other=uid()
    many=[dict(id=uid(),text=f"Line {n}",notes=["private"]) for n in range(1,42)]
    sql(f"""INSERT INTO sessions(workspace_id,campaign_id,id,version,body,summary)
    VALUES ('{wid}','{cid}','{other}',2,'{json.dumps(dict(lines=many))}','{{"name":"Crossing"}}')""")
    first=call('read_dialogue',session=other,offset=0)
    assert first['nextOffset']==40 and first['version']==2 and len(first['entries'])==40
    assert 'Line 41' not in json.dumps(first) and 'private' not in json.dumps(first)
    last=call('read_dialogue',session=other,offset=first['nextOffset'])
    assert last['nextOffset'] is None and last['entries'][0][0]==41
    assert last['entries'][0][-1]=='Line 41' and many[-1]['id'] not in json.dumps(last)
    assert page['entries']==[[1,1700000000123,'Robin',None,'unclassified','The pier']]
    lines=call('session_context',session=sid,offset=0)['lines']
    assert lines[0]['text']=='The pier' and 'notes' not in lines[0]
    doc=uid()
    issuer=api(west,"/workspaces",gm)[0]["user_id"]
    sql(f"""INSERT INTO materials(workspace_id,campaign_id,id,author,kind,visibility,recipients,body,version,allow_clone)
        VALUES ('{wid}','{cid}','{doc}','{issuer}','note','gm','{{}}',
        '{{"title":"Tide","text":"Ebb and flow","secrets":["hidden"]}}',3,true)""")
    assert call('campaign_context',offset=0)['documents'][0]['version']==3
    evidence=[dict(kind="dialogue",id=sid,line=line,version=1),dict(kind="document",id=doc,version=3)]
    for invalid in [dict(evidence[0],line="missing"),dict(evidence[0],version=2),
                    dict(evidence[1],private=True),dict(evidence[1],id=uid())]:
        assert call('suggest_encounter',**dict(proposal,base=4),citations=[invalid]) is None
    numbered=dict(kind="dialogue_position",id=sid,position=page["entries"][0][0],version=page["version"])
    for invalid in [[dict(numbered,position=0)],[dict(numbered,position=2)],[dict(numbered,version=2)],
                    [numbered,evidence[0]]]:
        assert call('suggest_encounter',**dict(proposal,base=4),citations=invalid) is None
    result=call('suggest_encounter',**dict(proposal,base=4),citations=[numbered,evidence[1]])
    saved=subprocess.check_output(["psql","-At",env["PWQ_DATABASE_URL"],"-c",
         f"""SELECT citations->0->>'line' FROM wizard_drafts WHERE id='{result["draft_id"]}'"""],text=True)
    assert saved.strip()==line
    sql(f"UPDATE wizard_drafts SET citations=(SELECT citations FROM wizard_drafts WHERE id='{result['draft_id']}') WHERE id='{mid}'")
    assert call('read_wizard_action',id=mid,index=0,base=5) is None
    sql(f"UPDATE wizard_drafts SET citations='[]' WHERE id='{mid}'")
    body=dict(id=result["draft_id"],base=5)
    snapshot=api(west,path,gm)
    assert not any(v in json.dumps(snapshot) for v in [sid,doc,"Ebb and flow"])
    assert sum(d.get("citation_count",0) for d in snapshot["drafts"])==2
    sources=api(west,path+"/sources",gm,body)
    assert [v["excerpt"] for v in sources["sources"]]==["The pier","Ebb and flow"]
    assert "hidden" not in json.dumps(sources)
    api(east,path+"/sources",owner,body,status=404)
    sql(f"UPDATE materials SET allow_clone=false WHERE id='{doc}'")
    api(east,path+"/sources",gm,body,status=409)
    sql(f"UPDATE materials SET allow_clone=true WHERE id='{doc}'; UPDATE sessions SET version=2 WHERE id='{sid}'")
    api(west,path+"/sources",gm,body,status=409)
    from wizard_monsters import collections
    def renew():
        nonlocal key
        rpc(key,status=401)  # Workspace membership change revokes the earlier key.
        key=api(west,path+'/mcp',gm,dict(context=True))['token']
    collections(west,east,ws,owner,gm,path,call,template,renew)
    api(west,path+'/mcp',gm,method='DELETE')
    rpc(key,status=401)
    key=api(west,path+'/mcp',gm,dict(context=False))['token']
    # A client can claim only operator-approved sources. Omitted fields
    # on a later edit cannot shed the source or opt it into AI processing.
    catalogue=Path(env["PWQ_PF2E_CACHE"])
    data=json.loads(catalogue.read_bytes())
    data.update(format=7,projection="policy-mechanics-v1",notices={})
    for item in data["sources"].values():
        body=item.pop("notice")
        if item["license"]=="OGL":
            body+="X"*65000
        nid=hashlib.sha256(body.encode()).hexdigest()
        item.update(notice_id=nid)
        data["notices"][nid]=body
    # An archive is invalid even when the new format and hashes look correct.
    catalogue.write_text(json.dumps(data))
    assert not api(east,path+"/templates?kind=reference&q=Local",gm)["templates"]
    for row in data["entries"]:
        row.get("draft",{}).pop("preserved",None)
    catalogue.write_text(json.dumps(data))
    source=api(east,path+"/templates?kind=reference&q=Local",gm)["templates"][0]["game_sources"][0]
    base=api(west,path,gm)["revision"]
    entry=dict(base=base,draft=dict(template,name="Reviewed sample"))
    api(west,path,gm,dict(entry,source_ids=["f"*64]),status=409)
    api(west,path,gm,dict(entry,game_sources=[source]),status=422)
    snapshot=api(west,path,gm,dict(entry,source_ids=[source["id"]]))
    saved=next(r for r in snapshot["drafts"] if r["draft"]["name"]=="Reviewed sample")
    assert saved["game_sources"]==[source]
    assert len(snapshot["game_notices"][source["notice_id"]])>65000
    Path(env["PWQ_PF2E_CACHE"]).unlink()
    updated=api(east,path,gm,dict(entry,id=saved["id"],base=base+1))
    assert updated["game_notices"]==snapshot["game_notices"]
    assert next(r for r in updated["drafts"] if r["id"]==saved["id"])["game_sources"]==[source]
    assert all(r["id"]!=saved["id"] for r in call("wizard_status")["drafts"])
    api(west,'/logout',gm,{},status=204)
    rpc(key,status=401)


if __name__=='__main__':
    with database() as fixture:
        path=Path(fixture['PWQ_MEDIA_DIR']).parent/'data.json'
        archive=[dict(name='Signal',kind='action',data=dict(amount=5))]
        template=dict(system='pf2e',kind='monster',name='Sentinel',description='',level=1,ac=14,
                      hp=30,speed=20,fortitude=3,reflex=4,will=5,perception=6,preserved=archive)
        cache=dict(system='pf2e',revision='test',choices={'actions':[{'name':'Signal','cost':1},{'name':'Signal','script':'no'}]},entries=[
            dict(title='Sentinel',pack='pf2e.synthetic',draft=template),
            dict(title="Sentinel legacy",pack="pf2e.synthetic",draft=template,
                 remaster=False,publication="Early bestiary"),
            *(dict(title=f"Sentinel {i}",pack="pf2e.synthetic",draft=template,
                   remaster=True,publication="Revised bestiary") for i in range(21)),
            dict(title='Signal',pack='pf2e.actions',kind='reference',summary='action'),
            dict(title='Local only',pack='pf2e.actions',kind='reference',summary='action') ])
        cache.update(format=6,projection='reviewed-content-v1',sources={})
        for i,row in enumerate(cache['entries']):
            key=f"{i:064x}"
            row.update(source=key,license="ORC",publication=row.get("publication","Synthetic source"))
            notice="TX 9-307-067 Attribution Notice Reserved Material "+row["publication"]
            if row["title"]=="Local only":
                notice="OPEN GAME LICENSE Version 1.0a 15. COPYRIGHT NOTICE Open Game Content "
                row["license"]="OGL"
            cache["sources"][key]=dict(id=key,system="pf2e",revision="test",publication=row["publication"],
                license=row["license"],notice=notice,ai=row["title"]!="Local only",export=True)
        cache["choices"]["actions"]=[dict(value=v,source="0"*64) for v in cache["choices"]["actions"]]
        path.write_text(json.dumps(cache))
        fixture['PWQ_PF2E_CACHE']=str(path)
        with server(fixture) as first,server(fixture) as second:
            exercise(fixture,first,second)
    print('Scoped wizard tools, templates, context, proposals, rotation and logout passed')
