"""Check account and workspace administration using only disposable servers."""
from concurrent.futures import ThreadPoolExecutor
import json
import secrets
import subprocess
import urllib.error
import urllib.request

from media import database, server, uid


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
        api(base, "/login", body=dict(login, password=recovered))
    print("Account rotation race, revocation and private recovery passed")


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
        call(ws+"/members/"+scoped["user_id"], admin,
             dict(transfer, expected_role="viewer", campaign_id=cid), "PATCH", 400)
        call(path, admin, update, "PATCH", 204)
        assert call(ws+"/catalog", candidate["token"])["role"] == "editor"
        call(path, admin, update, "PATCH", 409)
        # One delegated campaign must not acquire another owner during transfer.
        leave = ws+"/campaigns/"+cid+"/leave"
        call(leave, admin, dict(action="transfer", successor=scoped["user_id"]), status=204)
        unused = call(ws+"/invitations", admin, {"role":"player"})
        with ThreadPoolExecutor(2) as pool:
            results = list(pool.map(lambda _: call(path, admin, transfer, "PATCH", None), range(2)))
        assert sorted(results) == [204, 403]
        owner = candidate["token"]
        assert call(ws+"/catalog", admin)["role"] == "editor"
        assert call(ws+"/catalog", owner)["campaign_roles"][cid] == "editor"
        call(leave, owner, dict(action="delete", confirmation="DELETE"), status=403)
        call("/register", body=dict(unused, username="cove", password=password), status=403)
        call(ws+"/audit", admin, status=403)
        history = call(ws+"/audit", owner)
        assert history[0]["action"] == "Transferred ownership"
        assert history[0]["actor"] == "admin" and history[0]["subject"] == "blair"
        assert sum(e["action"] == "Changed role" for e in history) == 1
        assert call(ws+"/audit?before="+history[0]["id"], owner) == history[1:]
        assert all(value not in json.dumps(history) for value in [unused["invitation"], password, cid])
    print("Scoped grants, ownership transfer race and private workspace activity passed")


if __name__ == "__main__":
    with database() as instance:
        passwords(instance)
    with database() as instance:
        administration(instance)
