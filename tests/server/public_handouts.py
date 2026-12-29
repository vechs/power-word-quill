"""Synthetic revision-bound, anonymous handout reads on two disposable replicas."""
from concurrent.futures import ThreadPoolExecutor
import json
import subprocess
import sys
from urllib import request

from accounts import api
from media import database, server, uid

READ = "/public/handout"


def exercise(env, west, east):
    password = env["PWQ_ADMIN_PASSWORD"]
    owner = api(west, "/login", body=dict(username="admin", password=password))["token"]
    wid = api(west, "/workspaces", owner)[0]["id"]
    ws = "/workspaces/" + wid
    cid = api(west, ws + "/campaigns", owner, dict(name="Port"))["id"]
    campaign = ws + "/campaigns/" + cid
    materials = campaign + "/materials/"
    mid, peer, secret = uid(), uid(), uid()
    document = materials + mid
    share = document + "/public-link"

    def invite(name, role):
        code = api(west, ws + "/invitations", owner, dict(role=role, campaign_id=cid))
        return api(east, "/register", body=dict(code, username=name, password=password))

    guide = invite("guide", "gm")
    gm = guide["token"]
    other = invite("second", "gm")["token"]
    player = invite("guest", "player")["token"]
    device = api(east, "/devices", gm, dict(label="Test"))["token"]
    draft = dict(base=0, kind="handout", title="The tide <img>",
                 text="First bell\n![[image:" + uid() + "]]\n<script>hidden()</script>",
                 visibility="campaign", tags=["GM-tag"],
                 secrets=[dict(id=secret, text="Hidden text", revealed=False)])
    expected = dict(title=draft["title"], text="First bell\n\n<script>hidden()</script>")
    api(west, materials + peer, gm, dict(draft, kind="note", visibility="private"), "PUT")
    api(west, document, gm, dict(draft, related=[peer]), "PUT")
    data = dict(base=1, confirm_public=True, minutes=60)
    api(west, materials + peer + "/public-link", gm, data, status=404)
    assert not api(west, share, gm)["eligible"]
    api(east, share, gm, data, status=403)
    for token in [owner, player, device]:
        api(west, share, token, status=403)
        api(west, share, token, data, status=403)
    api(west, share, other, data, status=404)
    api(west, share, status=401)
    # Even disclosed secret blocks are never part of the public projection.
    api(east, document + "/secrets/" + secret, gm, dict(base=1, revealed=True), "PUT")
    permission = dict(workspace=wid, campaign=cid, action="permissions", policy_epoch=0,
                      base=2, id=mid, inherited=False, access="members", clone=True)
    api(west, "/collections", gm, permission)
    api(west, share, gm, data, status=409)
    data["base"] = 3
    for patch, result in [(dict(minutes=0),400), (dict(minutes=10081),400),
                          (dict(confirm_public=False),400), (dict(text="unsigned"),422)]:
        api(west, share, gm, dict(data, **patch), status=result)
    api(west, share, gm, dict(base=3, minutes=60), status=422)
    with server({k:v for k,v in env.items() if k != "PWQ_PUBLIC_HANDOUTS"}) as off:
        assert not api(off, share, gm)["enabled"]
        api(off, share, gm, data, status=404)
        api(off, READ, body=dict(code="a" * 64), status=404)
    with ThreadPoolExecutor(2) as pool:
        statuses = list(pool.map(lambda host: api(host, share, gm, data, status=None), [west,east]))
    assert sorted(statuses) == [200,409]
    link = api(east, share, gm)
    assert set(link) == {"enabled", "eligible", "version", "id", "expires"}
    assert link["enabled"] and link["eligible"] and link["version"] == 3
    api(east, share + "/" + link["id"], other, method="DELETE", status=404)
    api(east, share + "/" + link["id"], gm, method="DELETE", status=204)
    saved = api(west, share, gm, data)
    assert set(saved) == {"id", "expires", "version", "code"}
    assert len(saved["code"]) == 64
    read = dict(code=saved["code"])
    api(west, "/workspaces", saved["code"], status=401)
    api(west, READ, body=dict(code=gm), status=404)
    api(west, READ, body=dict(code=link["id"]), status=404)
    api(west, READ, body=dict(read, id=peer), status=422)
    assert api(east, READ, body=read) == expected
    with request.urlopen(east + "/handout") as response:
        assert response.headers["Cache-Control"] == "no-store"
        assert response.headers["Referrer-Policy"] == "no-referrer"
        assert "frame-ancestors 'none'" in response.headers["Content-Security-Policy"]
        assert b"handout.js" in response.read()
    req = request.Request(east + "/api/v1" + READ, json.dumps(read).encode(),
                          {"Content-Type":"application/json"})
    with request.urlopen(req) as response:
        assert response.headers["Cache-Control"] == "no-store" and "Set-Cookie" not in response.headers
        assert json.load(response) == expected
    if "--browser" in sys.argv:
        subprocess.run(["node", "tests/server/public-handouts-browser.mjs"], check=True,
                       input=json.dumps(dict(roots=[west,east], **read)), text=True)
    api(east, share + "/" + link["id"], gm, method="DELETE", status=404)
    assert api(west, READ, body=read) == expected
    api(east, share + "/" + saved["id"], gm, method="DELETE", status=204)
    api(west, READ, body=read, status=404)
    def issue():
        return dict(code=api(west, share, gm, data)["code"])
    expired = issue()
    subprocess.run(["psql", "-Xq", "-v", "ON_ERROR_STOP=1", env["PWQ_DATABASE_URL"],
                    "-c", "UPDATE public_handouts SET expires=now()-interval '1 second'"], check=True)
    api(east, READ, body=expired, status=404)
    assert not api(east, share, gm)["id"]
    stale = issue()
    api(west, document, gm, dict(draft, base=3, title="New edition"), "PUT")
    api(east, READ, body=stale, status=404)
    data["base"] = 4
    access = campaign + "/access"
    policy = dict(role="gm", revision=None, sessions=None, tracks=None, transcript=True,
                  audio=True, copy=False, edit=True, publish=False)
    revoked = issue()
    api(east, access + "/" + guide["user_id"], owner, policy, "PUT", 204)
    api(west, READ, body=revoked, status=404)
    api(west, share, gm, data, status=403)
    grant = next(x for x in api(east, access, owner)["members"] if x["user_id"] == guide["user_id"])
    api(east, access + "/" + guide["user_id"], owner,
        dict(policy, revision=grant["policy"]["revision"],copy=True), "PUT", 204)
    api(west, READ, body=revoked, status=404)
    demoted = issue()
    for old,new in [("gm","editor"),("editor","gm")]:
        api(west, ws+"/members/"+guide["user_id"], owner,
            dict(role=new, expected_role=old, campaign_id=cid), "PATCH", 204)
        api(east, READ, body=demoted, status=404)
    hidden = issue()
    api(east, document + "/unshare", gm, dict(base=4), "PUT")
    api(west, READ, body=hidden, status=404)
    api(east, share, gm, dict(data,base=5), status=403)
    api(east, "/collections", gm, dict(permission, base=5))
    data["base"] = 6
    deleted = issue()
    api(east, document+"?base=6", gm, method="DELETE", status=204)
    api(west, READ, body=deleted, status=404)


if __name__ == "__main__":
    with database() as fixture:
        fixture.update(PWQ_PUBLIC_HANDOUTS="1")
        with server(fixture) as a, server(dict(fixture,PWQ_BASE_PATH="/tools/pwq")) as b:
            exercise(fixture, a, b + "/tools/pwq")
    print("Handout projection, expiry, concurrent issuance, revocation and access checks passed")
