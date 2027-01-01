"""Staging isolation, reversible declines and one-winner acceptance across two replicas."""
from concurrent.futures import ThreadPoolExecutor
import subprocess

from accounts import api
from media import database, server, uid


def exercise(env, west, east):
    def sql(statement):
        return subprocess.check_output(
            ["psql", env["PWQ_DATABASE_URL"], "-XAtq", "-v", "ON_ERROR_STOP=1", "-c", statement],
            text=True).strip()

    password = env["PWQ_ADMIN_PASSWORD"]
    admin = api(west, "/login", body=dict(username="admin", password=password))
    owner = admin["token"]
    wid = api(west, "/workspaces", owner)[0]["id"]
    ws = "/workspaces/" + wid
    page = api(west, ws + "/campaigns", owner, dict(name="Lost at sea"))
    cid = page["id"]
    path = ws + "/campaigns/" + cid
    inbox = "/campaign-transfers"

    def join(root, name, token, **kwargs):
        inv = api(west, root + "/invitations", token, dict(role="player", **kwargs))
        return api(east, "/register", body=dict(inv, username=name, password=password))

    target = join(ws, "harbour", owner, campaign_id=cid)
    account = target["token"]
    other = join(ws, "crew", owner)["token"]
    target_wid = api(east, "/workspaces", account, dict(name="New home"))["id"]
    dest = "/workspaces/" + target_wid
    neighbour = join(dest, "neighbour", account)["token"]
    api(west, dest + "/invitations", account, dict(role="gm"), status=400)
    # Even workspace-wide editing rights must not follow the campaign.
    api(east, "/join", owner, api(west, dest + "/invitations", account, dict(role="editor")))
    accept = dict(action="accept", workspace_id=target_wid)
    offer = dict(action="transfer", successor=target["user_id"])
    note = uid()
    api(west, path + "/materials/" + note, owner,
        dict(base=0, title="Log", kind="handout", text="Beacon", visibility="campaign"), "PUT")
    prefix = f"'{wid}','{cid}','{note}'"
    comment = uid()
    sql(f"""INSERT INTO material_comments(workspace_id,campaign_id,material_id,id,author,seq,body,reply_to) VALUES
        ({prefix},'{comment}','{target["user_id"]}',1,'Hello',NULL),
        ({prefix},'{uid()}','{admin["user_id"]}',2,'Reply','{comment}');
        INSERT INTO material_reactions(workspace_id,campaign_id,material_id,author,emoji,comment_id)
        VALUES ({prefix},'{target["user_id"]}','👍','{comment}');""")

    sid, job, run = uid(), uid(), uid()
    author = admin["user_id"]
    sql(f"""INSERT INTO sessions(workspace_id,campaign_id,id,version,body)
        VALUES ('{wid}','{cid}','{sid}',1,'{{}}');
        INSERT INTO inference_jobs(id,workspace_id,campaign_id,session_id,requester,kind,version,status)
        VALUES ('{job}','{wid}','{cid}','{sid}','{author}','llm',1,'completed');
        INSERT INTO job_submissions VALUES ('{wid}','{cid}','{sid}','{author}','{uid()}','{job}');
        INSERT INTO intelligence_runs(id,workspace_id,campaign_id,session_id,requester,version,
            operation_id,fingerprint,location,question,tags,anchors,batches,total,bytes,status)
        VALUES ('{run}','{wid}','{cid}','{sid}','{author}',1,'{uid()}','test','workspace',
                'private question','{{}}','{{}}','[]',1,10,'completed');""")

    def pending():
        api(west, path + "/leave", owner, offer, status=204)
        incoming, = api(east, inbox, account)
        outgoing, = api(west, inbox, owner)
        assert incoming["direction"] == "incoming" and outgoing["direction"] == "outgoing"
        assert incoming["id"] == outgoing["id"] and "staging" not in incoming
        assert incoming["allowed_workspaces"] == [target_wid] and outgoing["allowed_workspaces"] == []
        assert api(east, inbox, other) == []
        assert sql("SELECT count(*) FROM memberships m JOIN campaign_transfers t ON t.staging=m.workspace_id") == "0"
        assert sql(f"SELECT count(*) FROM campaigns WHERE workspace_id='{wid}' AND id='{cid}'") == "0"
        for token in (owner, other, account):
            api(east, path + "/materials", token, status=404)
        return inbox + "/" + incoming["id"]

    for action, actor in [("cancel",owner), ("decline",account)]:
        decision = pending()
        api(east, decision, other, accept, status=404)
        api(east, decision, owner, accept, status=403)
        api(east, decision, account, dict(action="cancel"), status=403)
        api(east, decision, account, dict(accept, name="Conflict"), status=400)
        api(west, decision, account, dict(accept, workspace_id=wid), status=400)
        api(east, decision, actor, dict(action=action), status=204)
        assert api(west, inbox, account) == []
        assert sql(f"SELECT question FROM intelligence_runs WHERE id='{run}'") == "private question"
        assert sql(f"SELECT workspace_id FROM job_submissions WHERE job_id='{job}'") == wid
        assert api(east, path + "/materials", account)[0]["title"] == "Log"
        assert api(west, path + "/wizard", owner)["catalogue"]["available"]

    decision = pending()
    with ThreadPoolExecutor(2) as pool:
        statuses = list(pool.map(lambda host: api(host, decision, account, accept, status=None), [west, east]))
    assert sorted(statuses) == [200,404], statuses
    assert not api(west, inbox, owner)
    for table in ("campaign_transfer_reviews", "inference_jobs", "job_submissions", "intelligence_runs"):
        assert sql(f"SELECT count(*) FROM {table}") == "0", table
    assert page in api(east, dest + "/campaigns", account)
    assert page not in api(west, dest + "/campaigns", neighbour)
    moved = dest + "/campaigns/" + cid
    for token in (owner, other, neighbour):
        api(west, moved + "/materials", token, status=404)
    api(east, path + "/wizard", owner, status=404)
    assert api(east, moved + "/wizard", account)["catalogue"]["available"]
    assert sql(f"SELECT count(*) FROM material_comments WHERE workspace_id='{target_wid}' AND campaign_id='{cid}'") == "2"
    assert sql(f"SELECT count(*) FROM material_reactions WHERE workspace_id='{target_wid}' AND campaign_id='{cid}'") == "1"
    assert sql("SELECT count(*) FROM campaign_owners") == "0"
    print("Staged campaign isolation, rollback, discussion integrity and racing acceptance passed")


if __name__ == "__main__":
    with database() as fixture, server(fixture) as first, server(fixture) as second:
        exercise(fixture, first, second)
