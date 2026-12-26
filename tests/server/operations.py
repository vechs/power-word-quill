"""Offline operator CLI against a disposable cluster and two loopback servers."""
from concurrent.futures import ThreadPoolExecutor
import json
import secrets
import subprocess
import urllib.request

from accounts import api
from media import database, server, uid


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
        request = urllib.request.Request(path, bytes(32), method="PUT", headers={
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


def exercise(env):
    del env["PWQ_ADMIN_PASSWORD"]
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
        report(env, east, west, owner, first, other)
        api(west, "/account/password", owner, dict(current=first["password"], replacement=secrets.token_hex(24)),
            status=204)
        run(env, *provision, body=first, success=False)
        api(east, "/login", body=dict(username=first["owner"], password=first["password"]), status=401)
    print("Isolated provisioning, concurrent retries, owner rotation and workspace isolation passed")


if __name__ == "__main__":
    with database() as instance:
        exercise(instance)
