"""Operator isolation using a disposable PostgreSQL role, writer and two listeners."""
import hashlib
import json
from pathlib import Path
import secrets
import subprocess
from textwrap import indent
from urllib.error import HTTPError
from urllib.request import Request, urlopen

from media import database, server, uid
from operations import sql


ROOT = Path(__file__).resolve().parents[2]
OPERATOR = ROOT / "deployment/operator.sql"


def shared_queues(write=False):
    """Keep the standalone support installer in sync with the server sampler."""
    src = (ROOT / "crates/quill_server/src/operations/cluster.sql").read_text()
    query = "WITH active AS (" + src.split("), active AS (")[1].split("SELECT * FROM space CROSS JOIN")[0]
    # The security definer cannot use the application's search path.
    for table in ("inference_jobs", "intelligence_runs", "inference_workers"):
        query = query.replace("FROM " + table, "FROM public." + table)
    start = "   -- Begin shared queue definitions\n"
    end = "   -- End shared queue definitions\n"
    before, body = OPERATOR.read_text().split(start)
    old, after = body.split(end)
    expected = indent(query, "   ")
    if write:
        OPERATOR.write_text(before + start + expected + end + after)
    else:
        assert old == expected, "Run python3 tests/server/dashboard.py --write-queues"


def benchmark(db, observer):
    # Keep the hot set small among a large history, then add a busy queue.
    sql(db, """
        INSERT INTO inference_jobs(id,workspace_id,campaign_id,session_id,requester,kind,version,status)
          SELECT gen_random_uuid(),workspace_id,campaign_id,session_id,requester,kind,version,'completed'
          FROM (SELECT * FROM inference_jobs LIMIT 1) j CROSS JOIN generate_series(1,50000);
        INSERT INTO intelligence_runs(id,workspace_id,campaign_id,session_id,requester,version,
            operation_id,fingerprint,location,question,tags,anchors,batches,total,bytes,status)
          SELECT gen_random_uuid(),workspace_id,campaign_id,session_id,requester,version,
            gen_random_uuid(),fingerprint,location,question,tags,anchors,batches,total,bytes,'completed'
          FROM (SELECT * FROM intelligence_runs LIMIT 1) r CROSS JOIN generate_series(1,10000);
        ANALYZE inference_jobs;
        ANALYZE intelligence_runs;
    """)
    for queued in [0, 5000]:
        if queued:
            sql(db, f"""
                INSERT INTO inference_jobs(id,workspace_id,campaign_id,session_id,requester,kind,version)
                  SELECT gen_random_uuid(),workspace_id,campaign_id,session_id,requester,kind,version
                  FROM (SELECT * FROM inference_jobs LIMIT 1) j CROSS JOIN generate_series(1,{queued});
                ANALYZE inference_jobs;
            """)
        timings=sql(observer, """
            CREATE FUNCTION pg_temp.measure() RETURNS SETOF float8 LANGUAGE plpgsql AS $$
            DECLARE started timestamptz;
            BEGIN
              FOR n IN 1..55 LOOP
                started:=clock_timestamp();
                PERFORM pwq_ops.overview();
                IF n>5 THEN RETURN NEXT extract(epoch FROM clock_timestamp()-started)*1000; END IF;
              END LOOP;
            END $$;
            SELECT percentile_disc(0.50) WITHIN GROUP (ORDER BY ms),
                   percentile_disc(0.95) WITHIN GROUP (ORDER BY ms)
              FROM pg_temp.measure() ms;
        """)
        print(f"Operator SQL, 60000 historical, {queued} additional queued, 50 warm reads, p50|p95 ms {timings}")


def test(browser=False, bench=False):
    shared_queues()
    with database() as db, server(db) as public:
        w, c, other, sid = uid(), uid(), uid(), uid()
        user = sql(db, "SELECT id FROM users LIMIT 1")
        sql(db, f"""
            CREATE ROLE pwq_operator LOGIN;
            CREATE ROLE pwq_observer LOGIN;
            INSERT INTO pwq_plugins.installed(id,name,version,runtime,required,subscriptions,enabled,healthy)
              VALUES ('compass','Compass','1.0.0','declarative',false,ARRAY[]::text[],true,true),
                     ('policy','Policy','1.0.0','service',true,ARRAY[]::text[],true,true);
            INSERT INTO workspaces VALUES ('{w}','Private guild');
            INSERT INTO campaigns VALUES ('{w}','{c}','Private campaign'),('{w}','{other}','Other');
            INSERT INTO invitations(digest,workspace_id,campaign_id,role)
              VALUES ('opaque','{w}','{c}','viewer'),('other','{w}','{other}','viewer');
            INSERT INTO devices(id,user_id,digest,label,expires,is_login)
              VALUES(gen_random_uuid(),'{user}','private','private label',now()+interval '1 day',true);
            INSERT INTO sessions(workspace_id,campaign_id,id,version,body)
              VALUES('{w}','{c}','{sid}',1,'{{"text":"private transcript"}}');
            INSERT INTO inference_jobs(id,workspace_id,campaign_id,session_id,requester,kind,version,status,expires,attempts,prompt)
              SELECT gen_random_uuid(),'{w}','{c}','{sid}','{user}',kind,1,'running',now()+delay,tries,'private prompt'
              FROM (VALUES ('llm',interval '-1 minute',1),('whisper',interval '-1 minute',1),
                 ('whisper',interval '-1 minute',3),('whisper',interval '2 minutes',1)) j(kind,delay,tries);
            INSERT INTO memberships(workspace_id,user_id,role) VALUES('{w}','{user}','owner');
            INSERT INTO inference_workers(id,workspace_id,name,capabilities,token_hash,last_seen)
              SELECT gen_random_uuid(),'{w}','private label','{{llm}}',
                CASE WHEN n<=3 THEN n::text::bytea END,
                CASE WHEN n IN (1,4) THEN now() ELSE now()-interval '1 hour' END
              FROM generate_series(1,4) n;
            INSERT INTO inference_jobs(id,workspace_id,campaign_id,session_id,requester,kind,version,created_at,not_before)
              SELECT gen_random_uuid(),'{w}','{c}','{sid}','{user}','whisper',1,now()-interval '8 hours',
                CASE WHEN n=1 THEN now()-interval '2 minutes' ELSE now()+interval '1 hour' END
              FROM generate_series(1,3) n;
            INSERT INTO intelligence_runs(id,workspace_id,campaign_id,session_id,requester,version,
                operation_id,fingerprint,location,question,tags,anchors,batches,total,bytes,status,
                lease,worker_hash,expires,created,updated,deadline)
              SELECT gen_random_uuid(),'{w}','{c}','{sid}','{user}',1,gen_random_uuid(),
                'private fingerprint','workspace','private question','{{}}','{{}}','[]',1,1,
                CASE WHEN n=1 THEN 'queued' ELSE 'running' END,
                CASE WHEN n<>1 THEN gen_random_uuid() END, '2'::bytea,
                CASE WHEN n=3 THEN now()-interval '1 minute' ELSE now()+interval '1 hour' END,
                now()-interval '6 hours',now()-interval '3 minutes',
                CASE WHEN n=4 THEN now()-interval '1 minute' ELSE now()+interval '1 hour' END
              FROM generate_series(1,4) n;
        """)
        subprocess.run(["psql","-Xq","-v","ON_ERROR_STOP=1",db["PWQ_DATABASE_URL"],"-f",
                        OPERATOR],check=True)
        token=secrets.token_hex(32)
        env=dict(db,PWQ_OPERATOR_BIND="127.0.0.1:0",PWQ_OPERATOR_POOLS="east="+public,
                 PWQ_OPERATOR_KEY_SHA256=hashlib.sha256(token.encode()).hexdigest())
        assert subprocess.run(["quill_server","--dashboard"],env=env,timeout=5,capture_output=True).returncode!=0
        env["PWQ_DATABASE_URL"]=db["PWQ_DATABASE_URL"].replace("test@", "pwq_operator@")
        for table in ("sessions","audio_chunks","inference_jobs","intelligence_runs","inference_workers","users","devices","pwq_ops.audit"):
            assert sql(env, f"SELECT has_table_privilege('{table}','SELECT')")=="f"
        observer=dict(env,PWQ_DATABASE_URL=db["PWQ_DATABASE_URL"].replace("test@", "pwq_observer@"))
        assert sql(observer,"SELECT has_function_privilege('pwq_ops.support(text,uuid,uuid,bigint,bigint)','EXECUTE')")=="f"
        assert sql(observer,"SELECT has_function_privilege('public.pwq_plugin_pause(text,boolean)','EXECUTE')")=="f"
        assert sql(env,"SELECT has_schema_privilege('pwq_plugins','USAGE')")=="f"
        with server(observer,"--dashboard") as monitor:
            for op,expected in (("overview",200),("account",403),("sweep",403),("recovery",403),("pause-plugin",403),("resume-plugin",403)):
                req=Request(monitor+"/action",json.dumps({"op":op}).encode(),headers={
                    "Content-Type":"application/json","Origin":monitor,"Authorization":"Bearer "+token})
                try:
                    with urlopen(req,timeout=8) as reply:
                        assert reply.status==expected and not json.load(reply)["support"]
                except HTTPError as err:
                    assert err.code==expected
        catalogue=Path(db["PWQ_MEDIA_DIR"]).parent/"catalogue.json"
        catalogue.write_text(json.dumps(dict(system="pf2e",revision="test",format=7,
            projection="policy-mechanics-v1",entries=[],sources={},notices={},
            game_review=dict(approved=0,changes=dict(new=0),pending=[
                dict(license="ORC",publication="Synthetic volume",reasons={"labels":3},
                     private="DO_NOT_DISCLOSE")]))))
        env["PWQ_PF2E_CACHE"]=str(catalogue)
        report=catalogue.with_name("settings.json")
        report.write_text(json.dumps([dict(name="PWQ_DATABASE_URL",configured=True),
            dict(name="PWQ_SMTP_HOST",configured=True,value="DO_NOT_DISCLOSE")]))
        env["PWQ_OPERATOR_CONFIG_REPORT"]=str(report)
        with server(env,"--dashboard") as base:
            def api(op, status=200, key=token, origin=base, **args):
                req=Request(base+"/action", json.dumps(dict(op=op,**args)).encode(),headers={
                    "Content-Type":"application/json","Origin":origin,"Authorization":"Bearer "+key})
                try:
                    with urlopen(req,timeout=8) as reply:
                        assert reply.status==status and reply.headers["Cache-Control"]=="no-store"
                        raw=reply.read()
                        assert all(x not in raw for x in (b"private",b"Private",b"opaque",b"127.0.0.1"))
                        return json.loads(raw)
                except HTTPError as err:
                    assert err.code==status,(err.code,op)
            if browser:
                subprocess.run(["node","tests/server/dashboard-browser.mjs",base,w,c],input=token,text=True,check=True)
            api("overview",403,key="x"*64)
            api("overview",403,origin="https://example.invalid")
            api("transcript",400)
            api("pause-plugin",400,plugin="synthetic")
            api("resume-plugin",400,plugin="../unsafe",confirm="resume-plugin")
            api("pause-plugin",409,plugin="not-installed",confirm="pause-plugin")
            overview=api("overview")
            assert [p["id"] for p in overview["plugins"]]==["compass","policy"]
            assert all(p["state"]=="ready" for p in overview["plugins"])
            api("pause-plugin",409,plugin="policy",confirm="pause-plugin")
            assert api("pause-plugin",plugin="compass",confirm="pause-plugin")=={"affected":1}
            assert api("overview")["plugins"][0]["state"]=="paused"
            assert api("resume-plugin",plugin="compass",confirm="resume-plugin")=={"affected":1}
            assert sql(db,"SELECT count(*) FROM pwq_plugins.audit WHERE principal='pwq_operator' AND plugin='compass'") == ("4" if browser else "2")
            assert overview["catalogue"]["pending"]==[dict(license="ORC",publication="Synthetic volume",reason="labels",count=3)]
            assert "DO_NOT_DISCLOSE" not in json.dumps(overview)
            mail=next(row for row in overview["configuration"] if row["name"]=="Email")
            assert mail["status"]=="Incomplete" and "PWQ_SMTP_FROM" in mail["missing"]
            assert overview["expired"]==3 and overview["running"]==1,overview
            assert overview["pools"]==[{"name":"east","ready":True}]
            assert overview["workers"]==2 and overview["workers_registered"]==3
            assert overview["scheduled"]==2 and overview["queued"]==1
            assert 120<=overview["oldest_seconds"]<240
            intelligence=overview["intelligence"]
            assert all(intelligence[name]==1 for name in ("queued","running","expired","overdue"))
            assert 180<=intelligence["oldest_seconds"]<300
            slots=overview["database"]
            assert 0<slots["connected"]<slots["capacity"]
            assert slots["capacity"]==int(sql(db, """SELECT current_setting('max_connections')::int
              - current_setting('superuser_reserved_connections')::int
              - coalesce(current_setting('reserved_connections',true)::int,0)"""))
            scope=dict(workspace=w,target=c)
            api("campaign",404,workspace=uid(),target=c)
            campaign=api("campaign",**scope)
            assert campaign["sessions"]==1 and campaign["queued"]==1 and campaign["scheduled"]==2
            api("sweep",400,**scope)
            assert api("sweep",confirm="sweep",**scope)=={"affected":3}
            assert api("sweep",confirm="sweep",**scope)=={"affected":0}
            after=api("overview")
            assert after["queued"]==2 and after["scheduled"]==2 and after["intelligence"]["expired"]==1
            assert sql(db,"SELECT count(*) FROM inference_jobs WHERE status='failed' AND prompt IS NULL")=="2"
            assert api("invites",confirm="invites",**scope)=={"affected":1}
            assert api("campaign",workspace=w,target=other)["invites"]==1
            assert api("workspace",workspace=w)["limit"] is None
            api("limit",confirm="limit",workspace=w,cap=1024)
            api("limit",409,confirm="limit",workspace=w,cap=2048)
            assert api("account",target=user)["devices"]==1
            api("revoke",confirm="revoke",target=user)
            assert api("account",target=user)["devices"]==0
            assert api("recovery",confirm="recovery",username="synthetic")=={}
            assert sql(db,"SELECT count(*) FROM pwq_ops.audit WHERE principal='pwq_operator' AND action='revoke'")=="1"
        if bench:
            benchmark(db, observer)


if __name__=="__main__":
    import sys
    if "--write-queues" in sys.argv:
        shared_queues(write=True)
    else:
        test("--browser" in sys.argv, "--bench" in sys.argv)
