"""Offline operator CLI against a disposable cluster and two loopback servers."""
from concurrent.futures import ThreadPoolExecutor
import json
import secrets
import subprocess
import urllib.request

from accounts import api
from media import wav_header, database, server, uid


def run(env, *args, body=None, success=True):
    payload = json.dumps(body) if isinstance(body, dict) else body
    result = subprocess.run(["quill_server", *args], input=payload, text=True, capture_output=True,
                            env=env, timeout=20)
    output = result.stdout + result.stderr
    if isinstance(body, dict):
        for key in ("password", "owner", "name"):
            if key in body:
                assert body[key] not in output
    assert (result.returncode == 0) == success, args
    if success:
        return json.loads(result.stdout)


def sql(env, statement):
    return subprocess.check_output(["psql", "-XAtqw", "-v", "ON_ERROR_STOP=1", env["PWQ_DATABASE_URL"],
                                    "-c", statement], text=True, timeout=15).strip()


confirm = ("--confirm-database", "postgres")
provision = ("--provision-workspace", *confirm)


def report(env, east, west, owner, first, other):
    ws = "/workspaces/" + first["workspace_id"]
    cid, sid, upload = uid(), uid(), uid()
    api(east, ws + "/publish", owner, dict(campaign_id=cid, id=sid, campaign="Harbour", name="River crossing",
        live=False, revision="1", operation_id=uid(), base=0, references=[], lines=[]), "PUT")
    device = api(west, "/devices", owner, {"label": "test"})["token"]
    for host in [west, east]:
        path = host + "/api/v1" + ws + "/sessions/" + cid + "/" + sid + "/audio/waves"
        request = urllib.request.Request(path, wav_header(7000)[:32], method="PUT", headers={
            "Content-Type": "audio/wav", "Upload-Id": upload, "Authorization": "Bearer " + device,
            "Content-Range": "bytes 0-31/7000"})
        with urllib.request.urlopen(request, timeout=10) as reply:
            assert reply.status == 200
    prior = None
    for ceiling, pressure, available in [(None, "high", 1192), (7000, "full", 0), (0, "full", 0)]:
        if ceiling is not None:
            api(west, ws + "/usage", owner, dict(expected=prior, bytes=ceiling), "PUT", 204)
        prior = ceiling
        usage = api(east, ws + "/usage", owner)
        snapshot = run(env, "--usage-report")
        assert snapshot["version"] == 1 and snapshot["as_of_unix"] > 0
        for private in [device, owner, cid, sid, upload, "Harbour", "River crossing", "waves",
                        first["name"], first["owner"], other["name"], other["owner"]]:
            assert private not in json.dumps(snapshot)
        assert len(snapshot["workspaces"]) == 2
        by_id = {row.pop("workspace_id"): row for row in snapshot["workspaces"]}
        assert by_id[first["workspace_id"]] == usage
        assert usage["pressure"] == pressure and usage["available"] == available
        assert usage["reserved"] == 7000 and usage["received"] == 32 and usage["pending"] == 1
        empty = by_id[other["workspace_id"]]
        assert empty["available"] is None and empty["pressure"] == "unlimited" and empty["reserved"] == 0
    print("Private usage report, cross-replica retries and storage pressure passed")


def retention(env, east, owner, workspace):
    # Include a parent whose stream expires earlier. It must be deferred to
    # the next batch to avoid uncounted deletes via foreign keys.
    before = run(env, "--usage-report")["workspaces"]
    sql(env, f"""
        INSERT INTO invitations(digest,workspace_id,role,expires)
            SELECT ('invite-'||n)::bytea,'{workspace}','player',now()-interval '2 days'
            FROM generate_series(1,1001) n;
        INSERT INTO invitations(digest,workspace_id,role,expires) VALUES
            ('recent','{workspace}','player',now()-interval '2 hours'),
            ('future','{workspace}','player',now()+interval '12 hours');
        INSERT INTO devices(id,user_id,digest,label,expires,is_login)
            SELECT gen_random_uuid(),id,'old-parent','Synthetic',now()-interval '3 days',false
            FROM users WHERE username='river';
        INSERT INTO streams(device,path,digest,expires)
            SELECT id,'/sample','old-stream',now()-interval '2 days' FROM devices WHERE digest='old-parent';
        INSERT INTO desktop_requests(id,challenge,expires)
            VALUES(gen_random_uuid(),'old-challenge',now()-interval '2 days');
        INSERT INTO oauth_identities(provider,subject,user_id)
            SELECT 'oidc','synthetic-subject',id FROM users WHERE username='river';
        INSERT INTO oauth_requests(state,browser,provider,verifier,native,expires)
            VALUES('state','browser','oidc','verifier','{{}}',now()-interval '2 days');
        INSERT INTO oauth_grants(code,challenge,platform,provider,subject,user_id,expires)
            SELECT 'code','challenge','android',provider,subject,user_id,now()-interval '2 days'
            FROM oauth_identities;
        INSERT INTO oidc_role_hints(workspace_id,user_id,id,policy,proposed,expires)
            SELECT '{workspace}',user_id,gen_random_uuid(),'policy','player',now()-interval '2 days'
            FROM oauth_identities;
    """)
    prune = "--prune-expired-grants"
    dry = run(env, "--expired-grants")
    assert not dry["applied"] and dry["minimum_age_hours"] == 24
    assert dry["counts"] == dict(devices=0, streams=1, invitations=1000, desktop_requests=1,
                                oauth_requests=1, oauth_grants=1, oidc_role_hints=1)
    run(env, prune, success=False)
    run(env, prune, "--confirm-database", "wrong", success=False)
    assert sql(env, "SELECT count(*) FROM invitations") == "1003"
    with ThreadPoolExecutor(2) as pool:
        batches = list(pool.map(lambda _: run(env, prune, *confirm), range(2)))
    assert all(batch["applied"] for batch in batches)
    assert dry["counts"] in [batch["counts"] for batch in batches]
    assert sum(batch["counts"]["devices"] for batch in batches) == 1
    assert not any(run(env, "--expired-grants")["counts"].values())
    assert sql(env, "SELECT count(*) FROM invitations") == "2"
    assert sql(env, "SELECT count(*) FROM oauth_identities") == "1"
    assert run(env, "--usage-report")["workspaces"] == before
    assert api(east, "/workspaces", owner)[0]["id"] == workspace
    assert api(east, "/workspaces/" + workspace + "/audit", owner)
    print("Retention preview, bounded concurrent pruning, active devices and recordings passed")


def concurrent_limits(env, east, owner, workspace):
    command = ["quill_server", "--set-recording-limit", workspace]
    def set_cap(cap, prior):
        result = subprocess.run([*command, str(cap), "--if-current", str(prior)], env=env,
                                capture_output=True, timeout=20)
        return result.returncode == 0

    with ThreadPoolExecutor(2) as group:
        outcomes = list(group.map(lambda n: set_cap(n, 8192), [9000, 10000]))
    assert sum(outcomes) == 1
    current = [9000, 10000][outcomes.index(True)]
    assert set_cap(current, 8192)
    path = "/workspaces/" + workspace
    assert api(east, path + "/usage", owner)["operator_limit"] == current
    logs = api(east, path + "/audit", owner)
    assert sum(e["action"] == "Changed operator recording limit" for e in logs) == 1
    assert set_cap("unlimited", current)
    assert not set_cap(9999, current)
    assert set_cap(8192, "unlimited")
    print("Conditional operator limit transactions and idempotent retries passed")


def defaults(env, east, west, owner):
    change = "--set-default-recording-limit"
    assert run(env, "--usage-report")["default_recording_limit"] is None
    before = run(env, "--usage-report")["workspaces"]
    run(env, change, "0", "--if-current", "unlimited", "--confirm-database", "wrong", success=False)
    run(env, change, "0", *confirm, success=False)
    run(env, change, "0", "--if-current", "12", *confirm, success=False)
    run(env, change, "-1", "--if-current", "unlimited", *confirm, success=False)
    assert run(env, change, "1234", "--if-current", "unlimited", *confirm)["changed"]
    assert not run(env, change, "1234", "--if-current", "unlimited", *confirm)["changed"]
    assert run(env, "--usage-report")["workspaces"] == before
    first = api(west, "/workspaces", owner, {"name": "Quay", "operator_limit": None})
    assert first["operator_limit"] == 1234
    path = "/workspaces/" + first["id"] + "/usage"
    api(east, path, owner, dict(expected=None, bytes=2000), "PUT", 204)
    assert run(env, change, "0", "--if-current", "1234", *confirm)["changed"]
    second = api(east, "/workspaces", owner, {"name": "Wharf", "operator_limit": 2000})
    assert second["operator_limit"] == 0
    assert api(east, path, owner)["effective_limit"] == 1234
    explicit = dict(workspace_id=uid(), name="Operator exception", owner="harbourmaster",
                    password=secrets.token_hex(22), recording_limit=None)
    assert run(env, *provision, body=explicit)["created"]
    assert run(env, "--usage-report")["default_recording_limit"] == 0
    assert run(env, change, "unlimited", "--if-current", "0", *confirm)["changed"]
    assert api(west, "/workspaces/" + second["id"] + "/usage", owner)["operator_limit"] == 0
    values = {row["workspace_id"]: row["operator_limit"] for row in run(env, "--usage-report")["workspaces"]}
    assert values[explicit["workspace_id"]] is None
    print("New workspaces inherit shared defaults with explicit exceptions and unchanged older limits")


def intelligence(env):
    account = sql(env, "SELECT id FROM users WHERE username='river'")
    initial = sql(env, "SELECT * FROM memberships")
    check = ("--intelligence-plan", account)
    grant = ("--set-intelligence-plan", account, "--if-current")
    retire = ("--retire-intelligence-plan", account, "--if-current")
    plan = dict(monthly_bytes=123456, region="eu-1", valid_until="2099-01-01T00:00:00Z")
    assert run(env, *check)["revision"] == "absent"
    run(env, "--intelligence-plan", uid(), success=False)
    run(env, *grant, "absent", "--confirm-database", "wrong", body=plan, success=False)
    run(env, *grant, "absent", body=plan, success=False)
    run(env, *grant, "absent", *confirm, body=" " * 8193, success=False)
    for override in [dict(monthly_bytes=0), dict(region="EU 1"), dict(region="a" * 49),
                     dict(valid_until="2099-02-30T01:22:33Z"), dict(valid_until="2000-01-01T00:00:00Z"),
                     dict(password=secrets.token_hex(20))]:
        run(env, *grant, "absent", *confirm, body={**plan, **override}, success=False)
    created = run(env, *grant, "absent", *confirm, body=plan)
    assert created["active"] and created["changed"] and created["account"] == account
    assert all(created[k] == v for k, v in plan.items())
    assert not run(env, *grant, "absent", *confirm, body=plan)["changed"]

    def change(ceiling):
        return subprocess.run(["quill_server", *grant, created["revision"], *confirm],
                              input=json.dumps(dict(plan, monthly_bytes=ceiling)), text=True,
                              env=env, timeout=20, capture_output=True).returncode == 0

    with ThreadPoolExecutor(2) as pool:
        assert sum(pool.map(change, [777, 999])) == 1
    run(env, *retire, created["revision"], *confirm, success=False)
    sql(env, "INSERT INTO intelligence_usage(run,account,bytes,settled) SELECT gen_random_uuid(),id,42,true FROM users")
    live = run(env, *check)
    assert live["monthly_bytes"] in (777, 999) and live["settled_bytes"] == 42
    removed = run(env, *retire, live["revision"], *confirm)
    assert removed["changed"] and not removed["active"] and removed["revision"] == "absent"
    assert not run(env, *retire, live["revision"], *confirm)["changed"]
    assert run(env, *grant, "absent", *confirm, body=plan)["settled_bytes"] == 42
    assert sql(env, "SELECT * FROM memberships") == initial
    print("Managed intelligence grants guard concurrent changes and preserve usage and membership")


def exercise(env):
    del env["PWQ_ADMIN_PASSWORD"]
    private_env = dict(env)
    del private_env["PWQ_DATABASE_URL"]
    help_text = subprocess.check_output(["quill_server", "--help"], env=private_env, text=True)
    assert "--set-recording-limit" in help_text and "--provision-workspace" in help_text
    first = dict(workspace_id=uid(), name="Ferry guild", owner="river", password=secrets.token_hex(22),
                 recording_limit=8192)
    run(env, *provision, body=first, success=False)
    run(env, "--usage-report", success=False)
    run(env, "--migrate-only", *confirm)
    assert run(env, "--usage-report")["workspaces"] == []
    run(env, "--provision-workspace", "--confirm-database", "wrong", body=first, success=False)
    run(env, *provision, body=" " * 8193, success=False)
    run(env, *provision, body={k: v for k, v in first.items() if k != "recording_limit"}, success=False)
    for override in [dict(recording_limit=-1), dict(password="short!"), dict(unknown=1),
                     dict(owner="bad name"), dict(name="   ")]:
        run(env, *provision, body={**first, **override}, success=False)
    assert sql(env, "SELECT count(*) FROM workspaces") == "0"
    with ThreadPoolExecutor(2) as pool:
        replies = list(pool.map(lambda _: run(env, *provision, body=first), range(2)))
    assert sorted(r["created"] for r in replies) == [False, True]
    assert all(r["workspace_id"] == first["workspace_id"] for r in replies)
    intelligence(env)
    for override in [dict(workspace_id=uid()), dict(owner="someone-else"), dict(name="Other team"),
                     dict(recording_limit=None), dict(password=secrets.token_hex(22))]:
        run(env, *provision, body={**first, **override}, success=False)
    assert sql(env, "SELECT count(*) FROM users") == "1"
    assert sql(env, "SELECT count(*) FROM workspaces") == "1"

    def login(host, profile):
        return api(host, "/login", body=dict(username=profile["owner"], password=profile["password"]))["token"]

    with server(env) as west, server(env) as east:
        owner = login(west, first)
        ws = "/workspaces/" + first["workspace_id"]
        assert api(east, "/workspaces", owner)[0]["role"] == "owner"
        assert api(east, ws + "/usage", owner)["operator_limit"] == first["recording_limit"]
        history = api(east, ws + "/audit", owner)
        assert len(history) == 1 and history[0]["actor"] == "Server operator"
        assert history[0]["action"] == "Provisioned workspace"
        other = dict(workspace_id=uid(), name="Other guild", owner="cloud", password=secrets.token_hex(20),
                     recording_limit=None)
        assert run(env, *provision, body=other)["created"]
        visitor = login(east, other)
        assert len(api(west, "/workspaces", visitor)) == 1
        assert len(api(east, "/workspaces", owner)) == 1
        assert api(west, ws + "/usage", visitor, status=None) in (403, 404)
        concurrent_limits(env, east, owner, first["workspace_id"])
        report(env, east, west, owner, first, other)
        retention(env, east, owner, first["workspace_id"])
        defaults(env, east, west, owner)
        api(west, "/account/password", owner, dict(current=first["password"], replacement=secrets.token_hex(24)),
            status=204)
        run(env, *provision, body=first, success=False)
        api(east, "/login", body=dict(username=first["owner"], password=first["password"]), status=401)
    print("Isolated provisioning, concurrent retries, owner rotation and workspace isolation passed")


def bootstrap_default(env):
    run(env, "--migrate-only", *confirm)
    run(env, "--set-default-recording-limit", "512", "--if-current", "unlimited", *confirm)
    with server(env) as host:
        session = api(host, "/login", body=dict(username="admin", password=env["PWQ_ADMIN_PASSWORD"]))
        workspace, = api(host, "/workspaces", session["token"])
        usage = api(host, "/workspaces/" + workspace["id"] + "/usage", session["token"])
        assert usage["operator_limit"] == 512 and usage["pressure"] == "normal"
    print("First launch honours an operator recording default configured after migration")


if __name__ == "__main__":
    with database() as instance:
        bootstrap_default(instance)
    with database() as instance:
        exercise(instance)
