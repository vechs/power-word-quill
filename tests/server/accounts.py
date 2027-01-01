"""Check account and workspace administration using only disposable servers."""
from concurrent.futures import ThreadPoolExecutor
import json
import secrets
import subprocess
import urllib.error
import urllib.request
from uuid import UUID

from media import wav_header, database, server, uid


def api(base, path, token=None, body=None, method=None, status=200):
    headers = {"Content-Type": "application/json"}
    if token:
        headers["Authorization"] = "Bearer " + token
    data = json.dumps(body).encode() if body is not None else None
    request = urllib.request.Request(base + "/api/v1" + path, data, headers, method=method)
    try:
        response = urllib.request.urlopen(request, timeout=15)
    except urllib.error.HTTPError as error:
        response = error
    with response:
        if status is None:
            return response.status
        assert response.status == status, (path, response.status, status)
        if response.status == 200:
            return json.load(response)


def seed_legacy_transfer(env, workspace, campaign, successor):
    """Reproduce an old in-place transfer in a disposable pre-existing workspace."""
    wid, cid, user = map(UUID, (workspace.rsplit("/", 1)[-1], campaign, successor))
    sql = f"""
        INSERT INTO campaign_owners(workspace_id,campaign_id,user_id)
        VALUES ('{wid}','{cid}','{user}');
        INSERT INTO campaign_departures(workspace_id,campaign_id,user_id)
        SELECT workspace_id,'{cid}',user_id FROM memberships
        WHERE workspace_id='{wid}' AND role='owner';
        DELETE FROM invitations WHERE workspace_id='{wid}' AND campaign_id='{cid}';
    """
    subprocess.run(["psql", "-Xq", "-v", "ON_ERROR_STOP=1", env["PWQ_DATABASE_URL"], "-c", sql],
                   check=True, timeout=10)


def cancel_handoff(base, replica, campaign, owner, successor):
    """Offer then recall a campaign to check revoked approvals do not return."""
    api(base, campaign + "/leave", owner, dict(action="transfer", successor=successor), status=204)
    cid = campaign.rsplit("/", 1)[1]
    pending, = [row for row in api(replica, "/campaign-transfers", owner) if row["campaign_id"] == cid]
    assert pending["direction"] == "outgoing"
    api(replica, "/campaign-transfers/" + pending["id"], owner, dict(action="cancel"), status=204)


def accept_handoff(base, recipient, cid, **destination):
    """Accept only the matching pending campaign into a recipient-owned workspace."""
    path = "/campaign-transfers"
    pending, = [row for row in api(base, path, recipient) if row["campaign_id"] == cid]
    assert pending["direction"] == "incoming"
    assert pending["workspace_id"] not in pending["allowed_workspaces"]
    if "workspace_id" in destination:
        assert destination["workspace_id"] in pending["allowed_workspaces"]
    result = api(base, path + "/" + pending["id"], recipient, dict(action="accept", **destination))
    assert result["id"] != pending["workspace_id"]
    if "workspace_id" in destination:
        assert result["id"] == destination["workspace_id"]
    assert not any(row["id"] == pending["id"] for row in api(base, path, recipient))
    return "/workspaces/" + result["id"]


def passwords(env):
    first = env["PWQ_ADMIN_PASSWORD"]
    next_password = secrets.token_hex(20)
    with server(env) as base:
        login = {"username": "admin", "password": first}
        admin = api(base, "/login", body=login)["token"]
        other = api(base, "/login", body=login)["token"]
        device = api(base, "/devices", admin, {"label": "Test"})["token"]
        path = "/account/password"
        change = {"current": first, "replacement": next_password}
        api(base, path, device, change, status=403)
        api(base, path, admin, dict(change, current="wrong"), status=403)
        api(base, path, admin, dict(change, replacement="short"), status=400)
        with ThreadPoolExecutor(2) as pool:
            statuses = list(pool.map(lambda t: api(base, path, t, change, status=None), [admin, other]))
            assert statuses.count(204) == 1 and set(statuses) <= {204, 401, 403}
        for token in [admin, other, device]:
            api(base, "/account", token, status=401)
        api(base, "/login", body=login, status=401)
        session = api(base, "/login", body=dict(login, password=next_password))["token"]
    reset = ["quill_server", "--reset-password"]
    recovered = secrets.token_hex(20)
    for name, data, ok in [("admin", "short", False), ("admin", recovered+"\nextra", False),
                           ("nobody", recovered, False), ("admin", recovered+"\n", True)]:
        result = subprocess.run([*reset, name], env=env, input=data, text=True, capture_output=True)
        assert (result.returncode == 0) == ok
        assert recovered not in result.stdout + result.stderr
    with server(env) as base:
        api(base, "/account", session, status=401)
        api(base, "/login", body=dict(login, password=next_password), status=401)
        recovered_session = api(base, "/login", body=dict(login, password=recovered))
        records = api(base, "/account/activity", recovered_session["token"])
        assert [r["action"] for r in records[:4]] == ["Browser sign-in", "Operator reset password",
                                                      "Browser sign-in", "Changed password"]
    print("Account rotation race, revocation and private recovery passed")


def sign_out(env):
    with server(env) as north, server(env) as south:
        credentials = dict(username="admin", password=env["PWQ_ADMIN_PASSWORD"])
        sessions = [api(host, "/login", body=credentials) for host in (north, south)]
        admin = sessions[0]["token"]
        device = api(north, "/devices", admin, {"label": "Tablet"})["token"]
        ws = "/workspaces/" + api(south, "/workspaces", admin)[0]["id"]
        invite = api(north, ws + "/invitations", admin, {"role": "viewer"})
        viewer = api(north, "/register", body=dict(invite, username="member", password=secrets.token_hex(20)))
        path = "/account/logout-others"
        payload = {"current": credentials["password"]}
        api(north, path, device, payload, status=403)
        api(south, path, admin, {"current": "incorrect"}, status=403)
        api(north, path, admin, dict(payload, keep=viewer["id"]), status=422)
        assert len(api(south, "/devices", admin)) == 3

        def close(index):
            return api([north, south][index], path, sessions[index]["token"], payload, status=None)
        with ThreadPoolExecutor(2) as group:
            statuses = list(group.map(close, [0, 1]))
        assert sorted(statuses) == [204, 401], statuses
        kept = sessions[statuses.index(204)]
        row, = api(south, "/devices", kept["token"])
        assert row["current"] and row["kind"] == "browser" and row["id"] == kept["id"]
        api(south, "/account", sessions[statuses.index(401)]["token"], status=401)
        api(north, "/account", device, status=401)
        api(north, "/account", viewer["token"])
        api(south, "/login", body=credentials)
    print("Reauthenticated sign-out kept one browser across replicas and preserved other accounts")


def activity(env):
    with server(env) as west, server(env) as east:
        password = env["PWQ_ADMIN_PASSWORD"]
        auth = api(west, "/login", body=dict(username="admin", password=password))
        token = auth["token"]
        path = "/account/activity"
        workspace = api(east, "/workspaces", token)[0]["id"]
        code = api(west, "/workspaces/" + workspace + "/invitations", token, dict(role="viewer"))
        visitor = api(west, "/register", body=dict(code, username="visitor", password=password))
        assert [e["action"] for e in api(east, path, visitor["token"])] == ["Account registered"]
        label = "Private device label"
        def issue(i):
            return api([west, east][i % 2], "/devices", token, dict(label=label))
        with ThreadPoolExecutor(6) as pool:
            devices = list(pool.map(issue, range(55)))
        current = devices[-1]
        api(west, path, current["token"], status=403)
        events = api(east, path, token)
        assert len(events) == 50 and all(set(e) == {"at", "action"} for e in events)
        assert all(e["action"] == "Created device token" for e in events)
        for private in [password, workspace, "admin", token, auth["id"], auth["user_id"], label,
                        current["id"], current["token"], code["invitation"]]:
            assert private not in json.dumps(events)
        api(east, "/devices/" + visitor["id"], token, method="DELETE", status=204)
        assert api(west, path, token) == events
        api(west, "/devices/" + current["id"], token, method="DELETE", status=204)
        assert api(east, path, token)[0]["action"] == "Revoked device"
        assert len(api(west, path, visitor["token"])) == 1
        count = subprocess.check_output(["psql", "-XAtqw", "-v", "ON_ERROR_STOP=1", env["PWQ_DATABASE_URL"],
            "-c", "SELECT max(n) FROM (SELECT count(*) n FROM account_activity GROUP BY user_id) records"],
            text=True, timeout=10).strip()
        assert count == "50"
    print("Private, bounded, cross-replica account activity passed")


def administration(env):
    password = env["PWQ_ADMIN_PASSWORD"]
    with server(env) as base:
        def call(*args, **kwargs):
            return api(base, *args, **kwargs)
        admin = call("/login", body={"username": "admin", "password": password})["token"]
        ws = "/workspaces/" + call("/workspaces", admin)[0]["id"]
        cid = uid()
        call(ws+"/publish", admin, dict(campaign_id=cid, id=uid(), campaign="Harbour", name="One",
            live=False, revision="1", operation_id=uid(), base=0, references=[], lines=[]), "PUT")

        def member(name, campaign=None):
            invite = call(ws+"/invitations", admin, dict(role="viewer", campaign_id=campaign))
            return call("/register", body=dict(invite, username=name, password=password))

        scoped = member("aria", cid)
        candidate = member("blair")
        path = ws+"/members/"+candidate["user_id"]
        update = dict(expected_role="viewer", role="editor")
        transfer = dict(expected_role="editor", role="owner", confirmation="TRANSFER")
        device = call("/devices", admin, {"label": "Test"})["token"]
        for who in [candidate["token"], device]:
            call(path, who, update, "PATCH", 403)
            call(ws+"/audit", who, status=403)
        call(path, admin, dict(update, role="owner"), "PATCH", 400)
        call(path, admin, dict(update, role="gm"), "PATCH", 400)
        call(ws+"/invitations", admin, dict(role="gm"), status=400)
        call(ws+"/invitations", admin, dict(role="gm", campaign_id=cid), status=400)
        call(ws+"/members/"+scoped["user_id"], admin,
             dict(transfer, expected_role="viewer", campaign_id=cid), "PATCH", 400)
        call(path, admin, update, "PATCH", 204)
        assert call(ws+"/catalog", candidate["token"])["role"] == "editor"
        call(path, admin, update, "PATCH", 409)
        # The owner must review the exact set of included campaigns.
        call(path, admin, transfer, "PATCH", 409)
        transfer["campaigns"] = []
        call(path, admin, transfer, "PATCH", 409)
        assert call(ws+"/catalog", admin)["role"] == "owner"
        # A legacy delegated campaign must not acquire another owner when
        # transferring ownership of its workspace.
        leave = ws+"/campaigns/"+cid+"/leave"
        seed_legacy_transfer(env, ws, cid, scoped["user_id"])
        # Changing the enclosing workspace owner during a pending move could
        # grant the wrong account access when a cancelled offer is restored.
        call(leave, scoped["token"], dict(action="transfer", successor=candidate["user_id"]), status=204)
        call(path, admin, transfer, "PATCH", 409)
        offer, = call("/campaign-transfers", scoped["token"])
        assert offer["direction"] == "outgoing" and offer["campaign_id"] == cid
        call("/campaign-transfers/" + offer["id"], scoped["token"], dict(action="cancel"), status=204)
        assert call(ws + "/catalog", scoped["token"])["owned_campaigns"] == [cid]
        call(leave, admin, dict(action="delete", confirmation="DELETE"), status=404)
        # The legacy campaign is not the workspace owner's to transfer.
        call(path, admin, dict(transfer, campaigns=[cid]), "PATCH", 409)
        transfer["campaigns"] = [call(ws+"/campaigns", admin, dict(name="New season"))["id"]]
        unused = call(ws+"/invitations", admin, {"role":"player"})
        with ThreadPoolExecutor(2) as pool:
            results = list(pool.map(lambda _: call(path, admin, transfer, "PATCH", None), range(2)))
        assert sorted(results) == [204, 403]
        owner = candidate["token"]
        assert call(ws+"/catalog", admin)["role"] == "editor"
        assert call(ws+"/catalog", owner)["campaign_roles"][cid] == "editor"
        call(leave, owner, dict(action="delete", confirmation="DELETE"), status=403)
        assert call(ws+"/campaigns/"+cid+"/wizard", scoped["token"])["catalogue"]["available"]
        included = ws+"/campaigns/"+transfer["campaigns"][0]+"/wizard"
        assert call(included, owner)["catalogue"]["available"]
        call(included, admin, status=403)
        call("/register", body=dict(unused, username="cove", password=password), status=403)
        call(ws+"/audit", admin, status=403)
        history = call(ws+"/audit", owner)
        assert history[0]["action"] == "Transferred ownership"
        assert history[0]["actor"] == "admin" and history[0]["subject"] == "blair"
        assert sum(e["action"] == "Changed role" for e in history) == 1
        assert call(ws+"/audit?before="+history[0]["id"], owner) == history[1:]
        assert all(value not in json.dumps(history) for value in [unused["invitation"], password, cid])
    print("Scoped grants, ownership transfer race and private workspace activity passed")


def reservations(env):
    with server(env) as first, server(env) as second:
        login = {"username": "admin", "password": env["PWQ_ADMIN_PASSWORD"]}
        admin = api(first, "/login", body=login)["token"]
        wid = api(first, "/workspaces", admin)[0]["id"]
        ws = "/workspaces/" + wid
        path = ws + "/usage"
        cid, sid = uid(), uid()
        api(first, ws+"/publish", admin, dict(campaign_id=cid, id=sid, campaign="Port", name="One",
            live=False, revision="1", operation_id=uid(), base=0, references=[], lines=[]), "PUT")
        device = api(first, "/devices", admin, {"label":"test"})["token"]
        api(first, path, device, status=403)
        api(first, path, device, dict(expected=None, bytes=100), "PUT", 403)
        api(first, path, admin, dict(expected=None, bytes=-1), "PUT", 400)
        api(first, path, admin, dict(expected=None, bytes=100), "PUT", 204)
        api(second, path, admin, dict(expected=None, bytes=100), "PUT", 409)
        subprocess.run(["quill_server", "--set-recording-limit", wid, "64"], env=env, check=True)
        urls = [base + "/api/v1" + ws + "/sessions/" + cid + "/" + sid + "/audio/test" + str(n)
                for n, base in enumerate([first, second])]
        uploads = [uid(), uid()]

        def chunk(i, offset=0):
            request = urllib.request.Request(urls[i], (wav_header(64) + bytes(20))[offset:offset+32], method="PUT", headers={
                "Content-Type":"audio/wav", "Upload-Id": uploads[i], "Authorization":"Bearer "+device,
                "Content-Range": f"bytes {offset}-{offset+31}/64"})
            try:
                with urllib.request.urlopen(request, timeout=10) as response:
                    return response.status
            except urllib.error.HTTPError as exc:
                return exc.code
        with ThreadPoolExecutor(2) as pool:
            results = list(pool.map(chunk, range(2)))
        assert sorted(results) == [200, 507], results
        i = results.index(200)
        assert chunk(i) == 200
        data = api(second, path, admin)
        assert data["operator_limit"] == 64 and data["owner_limit"] == 100
        assert data["reserved"] == 64 and data["received"] == 32 and data["pending"] == 1
        api(first, path, admin, dict(expected=100, bytes=0), "PUT", 204)
        assert chunk(i, 32) == 200
        assert api(second, path, admin)["tracks"] == 1
        api(second, path, admin, dict(expected=0, bytes=None), "PUT", 204)
        assert chunk(1-i) == 507
        subprocess.run(["quill_server", "--set-recording-limit", wid, "unlimited"], env=env, check=True)
        assert chunk(1-i) == 200
        assert api(first, path, admin)["reserved"] == 128
        assert api(first, ws+"/audit", admin)[0]["actor"] == "Server operator"
    print("Concurrent replica reservations, retries, zero cap and operator limits passed")


if __name__ == "__main__":
    with database() as instance:
        passwords(instance)
    with database() as instance:
        sign_out(instance)
    with database() as instance:
        activity(instance)
    with database() as instance:
        administration(instance)
    with database() as instance:
        reservations(instance)
