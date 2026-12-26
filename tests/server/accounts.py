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


if __name__ == "__main__":
    with database() as instance:
        passwords(instance)
