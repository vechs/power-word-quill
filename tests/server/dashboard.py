"""Operator isolation using a disposable PostgreSQL role, writer and two listeners."""
import hashlib
import json
from pathlib import Path
import secrets
import subprocess
from urllib.error import HTTPError
from urllib.request import Request, urlopen

from media import database, server, uid
from operations import sql


def test(browser=False):
    with database() as db, server(db) as public:
        w, c, other, sid = uid(), uid(), uid(), uid()
        user = sql(db, "SELECT id FROM users LIMIT 1")
        sql(db, f"""
            CREATE ROLE pwq_operator LOGIN;
            CREATE ROLE pwq_observer LOGIN;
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
        """)
        subprocess.run(["psql","-Xq","-v","ON_ERROR_STOP=1",db["PWQ_DATABASE_URL"],"-f",
                        Path(__file__).resolve().parents[2]/"deployment/operator.sql"],check=True)
        token=secrets.token_hex(32)
        env=dict(db,PWQ_OPERATOR_BIND="127.0.0.1:0",PWQ_OPERATOR_POOLS="east="+public,
                 PWQ_OPERATOR_KEY_SHA256=hashlib.sha256(token.encode()).hexdigest())
        assert subprocess.run(["quill_server","--dashboard"],env=env,timeout=5,capture_output=True).returncode!=0
        env["PWQ_DATABASE_URL"]=db["PWQ_DATABASE_URL"].replace("test@", "pwq_operator@")
        for table in ("sessions","audio_chunks","inference_jobs","users","devices","pwq_ops.audit"):
            assert sql(env, f"SELECT has_table_privilege('{table}','SELECT')")=="f"
        observer=dict(env,PWQ_DATABASE_URL=db["PWQ_DATABASE_URL"].replace("test@", "pwq_observer@"))
        assert sql(observer,"SELECT has_function_privilege('pwq_ops.support(text,uuid,uuid,bigint,bigint)','EXECUTE')")=="f"
        with server(observer,"--dashboard") as monitor:
            for op,expected in (("overview",200),("account",403),("sweep",403),("recovery",403)):
                req=Request(monitor+"/action",json.dumps({"op":op}).encode(),headers={
                    "Content-Type":"application/json","Origin":monitor,"Authorization":"Bearer "+token})
                try:
                    with urlopen(req,timeout=8) as reply:
                        assert reply.status==expected and not json.load(reply)["support"]
                except HTTPError as err:
                    assert err.code==expected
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
            overview=api("overview")
            assert overview["expired"]==3 and overview["running"]==1,overview
            assert overview["pools"]==[{"name":"east","ready":True}]
            scope=dict(workspace=w,target=c)
            api("campaign",404,workspace=uid(),target=c)
            assert api("campaign",**scope)["sessions"]==1
            api("sweep",400,**scope)
            assert api("sweep",confirm="sweep",**scope)=={"affected":3}
            assert api("sweep",confirm="sweep",**scope)=={"affected":0}
            assert api("overview")["queued"]==1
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



if __name__=="__main__":
    import sys
    test("--browser" in sys.argv)
