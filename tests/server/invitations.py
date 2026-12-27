"""Secret-free invitation review, individual revocation and racing registration."""
from concurrent.futures import ThreadPoolExecutor
import json

from accounts import api
from media import database, server, uid


def check(env, west, east):
    password = env["PWQ_ADMIN_PASSWORD"]
    owner = api(west, "/login", body=dict(username="admin", password=password))["token"]
    workspace = "/workspaces/" + api(west, "/workspaces", owner)[0]["id"]
    path = workspace + "/invitations"
    cid = uid()
    scope = "?campaign_id=" + cid
    api(west, workspace + "/publish", owner, dict(campaign_id=cid, id=uid(), campaign="Seaside", name="One",
        live=False, revision="1", operation_id=uid(), base=0, references=[], lines=[]), "PUT")
    app = api(west, "/devices", owner, dict(label="Synthetic device"))["token"]
    member = api(west, "/register", body=dict(username="crew", password=password,
        **api(west, path, owner, dict(role="viewer", campaign_id=cid))))
    guest = member["token"]
    full = api(east, path, owner, dict(role="editor"))
    book = api(west, path, owner, dict(role="viewer", campaign_id=cid, hold_sessions=True))
    for token in [app, guest]:
        api(west, path, token, status=403)
        api(east, path + scope, token, status=403)
        api(east, path + "/" + book["id"] + scope, token, method="DELETE", status=403)
    assert api(west, path, owner)[0]["id"] == full["id"]
    row, = api(east, path + scope, owner)
    assert set(row) == {"id", "role", "expires", "hold_sessions"}
    assert row["id"] == book["id"] and row["hold_sessions"] and row["role"] == "viewer"
    api(east, path + "/" + book["id"], owner, method="DELETE", status=404)
    api(east, path + "/" + full["id"] + scope, owner, method="DELETE", status=404)
    api(east, path + "/" + book["id"] + scope, owner, method="DELETE", status=204)
    api(west, path + "/" + book["id"] + scope, owner, method="DELETE", status=404)
    api(west, "/register", body=dict(username="tide", password=password, **book), status=403)
    assert not api(west, path + scope, owner)
    audit = api(west, workspace + "/audit", owner)
    assert audit[0]["action"] == "Revoked invitation"
    assert all(invite["invitation"] not in json.dumps(audit) for invite in (book, full))

    other = api(west, "/workspaces", owner, dict(name="Fleet"))["id"]
    api(east, "/workspaces/" + other + "/invitations/" + full["id"], owner, method="DELETE", status=404)
    contender = api(west, "/register", body=dict(username="tide", password=password, **full))
    invite = api(west, path, owner, dict(role="player"))
    separate = api(west, "/workspaces", contender["token"], dict(name="Separate"))["id"]
    # An independent account can redeem the code only if revocation loses.
    independent = api(east, "/register", body=dict(username="jetty", password=password,
        **api(west, "/workspaces/" + separate + "/invitations", contender["token"], dict(role="viewer"))))
    with ThreadPoolExecutor(2) as group:
        redeem = group.submit(api, east, "/join", independent["token"], invite, status=None)
        revoke = group.submit(api, west, path + "/" + invite["id"], owner, method="DELETE", status=None)
        result = redeem.result(), revoke.result()
    assert result in ((200, 404), (403, 204)), result
    joined = any(m["user_id"] == independent["user_id"] for m in api(east, workspace + "/members", owner))
    assert joined == (result[0] == 200)
    assert not api(west, path, owner)

    api(west, workspace + "/campaigns/" + cid + "/leave", owner,
        dict(action="transfer", successor=member["user_id"]), status=204)
    delegated = api(east, path, guest, dict(role="editor", campaign_id=cid))
    api(west, path + scope, owner, status=404)
    api(west, path, guest, status=403)
    api(west, path + "/" + delegated["id"] + scope, guest, method="DELETE", status=204)
    issued = {api(west, path, owner, dict(role="player"))["id"] for _ in range(51)}
    page = api(east, path, owner)
    assert len(page) == 50
    api(west, path + "/" + page[-1]["id"], owner, method="DELETE", status=204)
    rest = api(east, path + "?after=" + page[-1]["id"], owner)
    assert len(rest) == 1 and issued == {x["id"] for x in page + rest}
    print("Scoped invitations, secret-free review, racing revocation, delegation and paging passed")


def registration(env):
    credentials = dict(username="mariner", password=env["PWQ_ADMIN_PASSWORD"])
    with server(env) as closed:
        assert api(closed, "/registration") == {"require_invitation": True}
        for extra in [{}, {"invitation": "  "}]:
            api(closed, "/register", body=dict(credentials, **extra), status=403)
    with server(dict(env, PWQ_REQUIRE_INVITATION="false")) as opened:
        assert api(opened, "/registration") == {"require_invitation": False}
        owner = api(opened, "/login", body=dict(credentials, username="admin"))["token"]
        original = "/workspaces/" + api(opened, "/workspaces", owner)[0]["id"]
        # Invalid codes must never silently create an uninvited account.
        api(opened, "/register", body=dict(credentials, invitation="invalid"), status=403)
        token = api(opened, "/register", body=credentials)["token"]
        assert not api(opened, "/workspaces", token)
        api(opened, original + "/catalog", token, status=404)
        fresh = api(opened, "/workspaces", token, dict(name="My charts"))["id"]
        assert [w["id"] for w in api(opened, "/workspaces", token)] == [fresh]
        code = api(opened, original + "/invitations", owner, dict(role="viewer"))
        member = api(opened, "/register", body=dict(credentials, username="helmsman", **code))
        space, = api(opened, "/workspaces", member["token"])
        assert original.endswith(space["id"]) and space["role"] == "viewer"
        api(opened, "/register", body=dict(credentials, username="deckhand", **code), status=403)
        blank = api(opened, "/register", body=dict(credentials, username="deckhand", invitation=" "))
        assert not api(opened, "/workspaces", blank["token"])
    with server(dict(env, PWQ_REQUIRE_INVITATION="true")) as closed:
        api(closed, "/register", body=dict(credentials, username="newcomer"), status=403)
        assert api(closed, "/login", body=credentials)["token"]


if __name__ == "__main__":
    with database() as fixture:
        with server(fixture) as first, server(fixture) as second:
            check(fixture, first, second)
        registration(fixture)
