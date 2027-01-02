"""Full-session review with synthetic dialogue, two server replicas and stubbed model replies."""
import json
import secrets
import subprocess
import urllib.request
import urllib.error
from concurrent.futures import ThreadPoolExecutor
from accounts import api, seed_legacy_transfer
from media import database, server, uid


def test(env, base, replica):
    admin = api(base, '/login', body=dict(username='admin', password=env['PWQ_ADMIN_PASSWORD']))['token']
    w = '/workspaces/' + api(base, '/workspaces', admin)[0]['id']
    cid, sid = uid(), uid()
    lines = [dict(id=uid(), speaker='A', actor=None, time='10:00', tag='ic',
                  text=f'Ferry to the lighthouse {i}', notes=[dict(id=uid(), text='HIDDEN', colour=1)])
             for i in range(2564)]
    data = dict(campaign_id=cid, id=sid, campaign='Cove', name='Ferry', live=False, revision='1',
                operation_id=uid(), base=0, references=[], lines=lines)
    api(base, w+'/publish', admin, data, 'PUT')
    path = w+'/sessions/'+cid+'/'+sid+'/intelligence'
    token = api(base,w+'/workers',admin,dict(name='Local',capabilities=['llm']))['token']
    managed = env['PWQ_MANAGED_WORKER_TOKEN']

    def sql(statement):
        return subprocess.check_output(['psql', '-XAtq', '-v', 'ON_ERROR_STOP=1', env['PWQ_DATABASE_URL'],
                                        '-c', statement], text=True).strip()

    def worker(task=None, result=None, key=token, status=None, host=base, model=None):
        headers = {'Authorization': 'Bearer '+key, 'PWQ-Intelligence':'1','Content-Type':'application/json'}
        if model:
            headers['PWQ-Model-Alias']=model
        if task:
            headers['Job-Lease'] = task['lease']
        suffix = task['id']+'/complete' if task else 'claim'
        body = dict(result=result,usage=dict(input_tokens=4,output_tokens=5,model='mock')) if task else {}
        req = urllib.request.Request(host+'/api/v1/worker/'+suffix,json.dumps(body).encode(),headers)
        try:
            response = urllib.request.urlopen(req,timeout=10)
        except urllib.error.HTTPError as error:
            response = error
        with response:
            assert response.status == (status or (204 if task else 200)), (suffix,response.status)
            if response.status == 200:
                return json.load(response)

    def submit(location='workspace', **kw):
        return dict(operation_id=uid(), version=1, tags=['ic'], question='', location=location, **kw)

    spec = submit()
    api(base,path,admin,submit('managed'),status=403)
    first = api(base,path,admin,spec)
    assert first['total']==21 and first['id']==api(replica,path,admin,spec)['id']
    api(base,path,admin,dict(spec,question='Changed'),status=409)
    assert worker(key=managed) is None
    run = path+'/'+first['id']
    task = worker()
    assert worker() is None
    worker(task,'{"claims":[{"category":"Session","text":"No","title":"No","status":"confirmed","sources":[999]}]}')
    assert api(base,path,admin)['runs'][0]['status']=='failed'
    api(base,run,admin,dict(action='retry'))
    count = 0
    while task := worker(host=replica):
        assert task['id']==first['id'] and 'HIDDEN' not in task['prompt']
        title = 'Whole voyage' if count>=21 else f'Step {count}'
        result = json.dumps(dict(claims=[dict(title=title,category='Session',status='unverified',text='Ferry.',sources=[1])]))
        worker(task,result)
        count += 1
        assert count<=23
    current = api(replica,path,admin)['runs'][0]
    assert count==22 and current['status']=='completed' and current['completed']==22
    assert current['drafts'][0]['title']=='Whole voyage' and current['drafts'][0]['sources']==[lines[0]['id']]
    assert current['input_tokens']==23*4
    action = dict(action='approve',index=0,title='Checked voyage')
    api(replica,run,admin,action)
    api(base,run,admin,action,status=409)
    assert sql("SELECT count(*) FROM materials WHERE visibility='private' AND body->>'title'='Checked voyage' AND body->>'status'='unverified'")=='1'
    api(base,run,admin,dict(action='reject',index=1))
    size = first['bytes']
    sql(f"INSERT INTO intelligence_plans SELECT id,{size},now()+interval '1 day','east' FROM users WHERE username='admin'")
    api(base,w+'/intelligence-sponsor',admin,dict(roles=['owner']),'PUT',204)
    with ThreadPoolExecutor(2) as pool:
        results=list(pool.map(lambda loc:api(base,path,admin,submit(loc),status=None),['sponsored','managed']))
    assert sorted(results)==[200,429], results
    pending = api(base,path,admin)['runs'][0]
    assert worker() is None
    task = worker(key=managed)
    assert task['id']==pending['id']
    api(base,path+'/'+pending['id'],admin,dict(action='cancel'))
    worker(task,'{"claims":[]}',key=managed,status=403)
    assert api(base,path,admin)['remaining_bytes']==size
    other = dict(data,id=uid(),operation_id=uid(),lines=[dict(lines[0],id=uid(),text='Historical lighthouse')])
    api(base,w+'/publish',admin,other,'PUT')
    # A character's earlier name, a duplicate line from a merge and five
    # newer sessions of unrelated / excluded dialogue.
    old=dict(other,id=uid(),operation_id=uid(),lines=[
        dict(lines[0],id=uid(),actor='Raven',text='The hidden cove')])
    api(base,w+'/publish',admin,old,'PUT')
    for i in range(5):
        recent=dict(other,id=uid(),operation_id=uid(),lines=[
            dict(lines[0],notes=[],id=uid(),tag='ooc',text='Lighthouse'),
            dict(lines[0],notes=[],id=uid(),text='Unrelated banquet'),
            dict(lines[0],text='Raven')])
        api(base,w+'/publish',admin,recent,'PUT')
    cross=api(base,path,admin,dict(submit(),question='Raven lighthouses',include_previous=True))
    assert set(cross['anchors'])=={sid,other['id'],old['id']}, cross['anchors']
    assert cross['bytes']==size+len('Raven lighthousesHistorical lighthouseThe hidden cove')
    api(base,w+'/publish',admin,dict(other,revision='2',operation_id=uid(),base=1),'PUT')
    assert api(base,path,admin)['runs'][0]['status']=='stale'
    assert worker() is None
    # A private answer spanning two sessions preserves both backlinks and
    # cannot be approved twice, including from another server replica.
    mini=dict(other,id=uid(),operation_id=uid(),lines=[
        dict(lines[0],id=uid(),text='The old account.')])
    api(base,w+'/publish',admin,mini,'PUT')
    question=w+'/sessions/'+cid+'/'+mini['id']+'/intelligence'
    pair=api(base,question,admin,dict(submit(),question='Historical',include_previous=True))
    assert pair['anchors']=={mini['id']:1,other['id']:2}
    task=worker()
    assert task['id']==pair['id']
    assert all(k not in task['prompt'] for k in ('HIDDEN',other['id'],mini['id'],other['lines'][0]['id']))
    worker(task,json.dumps(dict(claims=[dict(title='The account',category='Session',
        status='unverified',text='A lighthouse.',sources=[1,2])])))
    pair_run=question+'/'+pair['id']
    review=api(replica,question,admin)['runs'][0]
    assert review['drafts'][0]['decision']=='reconcile'
    assert review['source_sessions']=={other['lines'][0]['id']:other['id']}
    assert review['prior_excerpts']=={other['lines'][0]['id']:'Historical lighthouse'}
    save=dict(action='approve',index=0,title='Checked account')
    api(replica,pair_run,admin,save)
    api(base,pair_run,admin,save,status=409)
    api(base,pair_run,admin,dict(action='delete'))
    records=sql("""SELECT a.body::text,b.body::text FROM materials a
        JOIN materials b ON b.id=(a.body->'related'->>0)::uuid AND b.author=a.author
        WHERE a.visibility='private' AND b.visibility='private' AND a.body->>'title'='Checked account'""")
    primary,linked=map(json.loads,records.split('|'))
    for card,source,version in [(primary,mini,1),(linked,other,2)]:
        assert card['session']==source['id'] and card['source_version']==version
        assert [c['line'] for c in card['citations']]==[source['lines'][0]['id']]
    # A source revised before approval invalidates the entire proposal.
    stale=api(base,question,admin,dict(submit(),question='Historical',include_previous=True))
    worker(worker(),json.dumps(dict(claims=[dict(title='Stale',category='Session',
        status='unverified',text='Stale account.',sources=[1,2])])))
    api(base,w+'/publish',admin,dict(other,revision='3',operation_id=uid(),base=2),'PUT')
    closed=api(replica,question,admin)['runs'][0]
    assert closed['status']=='stale' and not closed['drafts'] and not closed['prior_excerpts']
    assert api(replica,question+'/'+stale['id'],admin,save,status=None) in (404,409)
    assert sql("SELECT count(*) FROM materials WHERE body->>'title'='Checked account'")=='1'
    # Retrieving history must not leak restricted sessions, duplicate merged
    # lines, charge for private annotations, or let repeated names crowd out
    # a passage that matches every meaningful question term.
    invite=api(base,w+'/invitations',admin,dict(role='editor'))
    reader=api(base,'/register',body=dict(invite,username='scribe',password=secrets.token_hex(16)))
    access=w+'/campaigns/'+cid+'/access'
    member=access+'/'+reader['user_id']
    query='Raven lantern'
    complete='Raven found the lantern at Café Étoile.'
    partial='One witness.'
    candidate=dict(other,id=uid(),operation_id=uid(),lines=[
        *[dict(lines[n],actor='Raven',text='Raven lantern') for n in range(30)],
        *[dict(lines[0],id=uid(),notes=[],actor='Raven',foundry=True,source='Foundry',
               text='Raven lantern roll') for _ in range(24)],
        *[dict(lines[0],id=uid(),notes=[],actor='Raven',text=partial) for _ in range(32)],
        dict(lines[0],id=uid(),notes=[dict(id=uid(),text='HIDDEN',colour=1)],text=complete)])
    api(base,w+'/publish',admin,candidate,'PUT')
    rights=dict(role='editor',revision=None,sessions=[sid,candidate['id']],tracks=None,
                edit=True,audio=False,copy=True,transcript=True,publish=False)
    api(base,member,admin,rights,'PUT',204)
    scoped=api(replica,path,reader['token'],dict(submit(),question=query,include_previous=True))
    assert set(scoped['anchors']) == {sid, candidate['id']}
    assert scoped['bytes'] == size+len(query.encode())+len(complete.encode())+23*len(partial.encode())
    # No title, text or identifier from a denied source may reach the plan.
    planned=sql("SELECT batches::text FROM intelligence_runs WHERE id='"+scoped['id']+"'")
    assert all(word not in planned for word in ('HIDDEN', 'Raven lantern roll', 'The hidden cove', old['id']))
    assert complete in planned
    revision=api(base,access,admin)['members'][0]['policy']['revision']
    api(base,member,admin,dict(rights,revision=revision,sessions=[sid]),'PUT',204)
    assert worker() is None
    history=api(replica,path,reader['token'])['runs']
    assert not any(candidate['id'] in run['anchors'] for run in history)
    # A plan change must not route already submitted evidence to a new region.
    api(base,path,admin,submit('managed'))
    task=worker(key=managed)
    assert task
    sql("UPDATE intelligence_plans SET region='west'")
    worker(task,'{"claims":[]}',key=managed,status=403)
    assert api(base,path,admin)['remaining_bytes']==size
    assert sql("SELECT count(*) FROM intelligence_usage")=='0'
    # Explicit player funding never grants workspace worker access.
    invite=api(base,w+'/invitations',admin,dict(role='player'))
    player=api(base,'/register',body=dict(invite,username='lee',password=secrets.token_hex(16)))['token']
    recipient=sql("SELECT id FROM users WHERE username='lee'")
    api(base,path,player,submit('sponsored'),status=403)
    budget=w+'/review-budget'
    api(base,budget,admin,dict(recipient=recipient,monthly_bytes=size),'PUT',204)
    api(base,budget,player,dict(recipient=recipient,monthly_bytes=size),'PUT',403)
    api(base,path,player,submit(),status=403)
    api(base,path,player,submit('sponsored',model='unknown'),status=400)
    api(base,budget,admin,dict(recipient=recipient,campaign=cid,monthly_bytes=size-1),'PUT',204)
    api(replica,path,player,submit('sponsored'),status=429)
    api(base,budget,admin,dict(recipient=recipient,campaign=cid,monthly_bytes=size),'PUT',204)
    sql("UPDATE intelligence_plans SET region='east', monthly_bytes=monthly_bytes*4")
    with ThreadPoolExecutor(2) as pool:
        results=list(pool.map(lambda host:api(host,path,player,submit('sponsored',model='swift'),status=None),[base,replica]))
    assert sorted(results)==[200,429],results
    assert worker(key=managed) is None  # alias required
    assert worker(key=managed,model='swift')
    api(base,budget,admin,dict(recipient=recipient,campaign=cid,monthly_bytes=0),'PUT',204)
    assert api(replica,path,player)['runs'][0]['status']=='cancelled'
    # A failed model request can be resumed without resending completed batches.
    leased=api(base,path,admin,submit())
    task=worker()
    worker(task,'{"claims":[]}')
    next_task=worker()
    sql("UPDATE intelligence_runs SET expires=now()-interval '5 minutes' WHERE status='running'")
    assert api(base,path,admin)['runs'][0]['status']=='failed'
    api(base,path+'/'+leased['id'],admin,dict(action='retry'))
    resumed=worker()
    assert task['prompt']!=resumed['prompt']==next_task['prompt']
    worker(next_task,'{"claims":[]}',status=403)
    # A metered Rule Element suggestion must not inherit this session's evidence.
    campaign = w + '/campaigns/' + cid
    wizard = campaign + '/wizard'
    rules = wizard + '/rules'
    api(base, wizard, admin, dict(base=0, system='pf2e'), 'PUT')
    action = dict(name="Cold ward", description="Resistance 3 to cold.", cost=2)
    reaction = dict(action, name="Cold shield", cost="reaction", trigger="An ally steps away.",
                    requirements="Hold a shield.", frequency=dict(max=2, per="10-minutes"))
    monster = dict(system="pf2e", kind="monster", name="Secret creature", description="GM ONLY",
                   level=2, ac=14, hp=30, speed=20, fortitude=3, reflex=4, will=5, perception=6,
                   strike="Beak", damage="1d6+1", damage_type="piercing", attack=5,
                   actions=[action]*255+[reaction],
                   preserved=[dict(name="Archive", kind="item", data=dict(trait="private-trait"))])
    saved = api(base, wizard, admin, dict(base=1, draft=monster, status="saved"))
    entry = saved['drafts'][0]['id']
    selection = dict(base=2, id=entry, index=0)
    request = dict(selection=selection, location="managed", model="swift")
    api(base, rules, player, request, status=403)
    api(base, rules, admin, dict(request, prompt="arbitrary"), status=422)
    api(base, rules, admin, dict(request, model="wrong"), status=400)
    api(base, rules, admin, dict(request, selection=dict(selection, index=256)), status=400)
    assert api(base, rules+'/check', admin, selection)['run'] is None
    for host in (base, replica):
        assert api(host, rules, admin, request)["run"]["status"] == "queued"
    task = worker(key=managed, model="swift")
    assert "Cold ward" in task['prompt']
    for private in ("Secret creature", "GM ONLY", "Ferry", "HIDDEN", entry, sid, cid):
        assert private not in task["prompt"]
    assert worker(key=managed, model="swift") is None
    worker(task, '[{"key":"Script","code":"blocked"}]', key=managed)
    assert api(replica, rules+'/check', admin, selection)['run']['status'] == "failed"
    api(base, rules, admin, request)
    task = worker(key=managed, model="swift")
    result = [dict(key="Resistance", type="cold", value=3)]
    worker(task, json.dumps(result), key=managed)
    assert api(replica, rules+'/check', admin, selection)['run']['rules'] == result
    assert api(base, wizard, admin) == saved
    assert sql("SELECT settled FROM intelligence_usage WHERE run='"+task['id']+"'") == 't'
    assert all(run["id"] != task["id"] for run in api(base,path,admin)["runs"])
    # The last available reaction respects activation fields and the same six-rule limit.
    last = dict(selection, index=255)
    for candidate, expected in [(result, "failed"),
                                ([dict(result[0], predicate=["self:shield"])]*7, "failed"),
                                ([dict(result[0], predicate=["self:shield"])], "completed")]:
        api(base, rules, admin, dict(request, selection=last))
        task = worker(key=managed, model="swift")
        for required in ("Cold shield", "An ally steps away.", "Hold a shield.", "10-minutes"):
            assert required in task["prompt"]
        for private in ("Cold ward", "Archive", "private-trait", "Secret creature", entry, sid, cid):
            assert private not in task["prompt"]
        worker(task, json.dumps(candidate), key=managed)
        suggestion = api(replica, rules+"/check", admin, last)["run"]
        assert suggestion["status"] == expected
        assert suggestion["rules"] == (candidate if expected == "completed" else [])
    assert api(base, wizard, admin) == saved
    # Editing the underlying source cancels the queue entry and invalidates old results.
    api(base, wizard, admin, dict(base=2, id=entry, draft=monster))
    api(base, rules+'/check', admin, selection, status=409)
    selection['base']=3
    api(base, rules, admin, dict(location='workspace', selection=selection))
    task = worker()
    # A leased job cannot normally be transferred. Simulate an old in-place
    # owner override to prove completion also checks present ownership.
    seed_legacy_transfer(env, w, cid, recipient)
    worker(task, json.dumps(result), status=403)
    api(base, rules+'/check', admin, selection, status=404)
    print('Rule Element scope, opt-in metering, validation, revision and ownership changes passed')
    print('Full review, two replicas, typed citations, approval, retries, invalidation and monthly allowance race passed')


if __name__=='__main__':
    with database() as env:
        env.update(PWQ_MANAGED_WORKER_TOKEN='worker_'+secrets.token_hex(24),PWQ_INFERENCE_REGION='east',PWQ_MANAGED_MODELS='swift')
        with server(env) as base, server(env) as replica:
            test(env,base,replica)
