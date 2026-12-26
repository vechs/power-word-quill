"""Disposable microphone rooms on two replicas. No physical capture."""
import io
import json
from urllib import request, error
import wave

from accounts import api
from media import database, server, uid


def exercise(env, first, second):
    password = env["PWQ_ADMIN_PASSWORD"]
    admin = api(first, "/login", body=dict(username="admin", password=password))["token"]
    ws = "/workspaces/" + api(first, "/workspaces", admin)[0]["id"]
    cid, sid = uid(), uid()
    session = ws + "/sessions/" + cid + "/" + sid
    base = session + "/microphone"
    snapshot = dict(campaign_id=cid, campaign="Harbour", id=sid, name="Dawn", live=False,
                    revision="r1", operation_id=uid(), base=0, references=[], lines=[])
    api(first, ws + "/publish", admin, snapshot, "PUT")
    invite = api(first, ws + "/invitations", admin, dict(role="editor"))
    account = api(first, "/register", body=dict(invite, username="guest", password=password))
    guest = account["token"]
    device = api(second, "/devices", guest, dict(label="Test"))["token"]
    api(first, base, status=401)
    api(first, base, device, status=403)
    api(second, base, guest, {}, status=403)
    assert api(first, base, admin) == {"host": True, "room": None}
    room = api(first, base, admin, {})["room"]
    url = base + "/" + room
    api(second, base, admin, {}, status=409)
    info = api(second, base, guest)
    assert info["room"] == room and info["now"] >= info["opened"] and not info["host"]
    consent = dict(action="consent", label="River", consent=True)
    api(first, url, guest, dict(consent, consent=False), status=400)
    api(first, url, guest, dict(consent, label="../private"), status=400)
    take = api(second, url, guest, consent)
    api(first, url, guest, consent, status=409)
    api(first, url, guest, dict(action="tick", id=take["id"]))
    public = api(first, base, admin)["participants"][0]
    assert public["state"] == "recording" and public["id"] is None and "key" not in public
    assert take["id"] not in public["track"]
    api(first, url, admin, dict(action="stop", id=take["id"]), status=404)
    api(first, url, guest, method="DELETE", status=403)

    out = io.BytesIO()
    with wave.open(out, "wb") as wav:
        wav.setparams((1, 2, 16000, 3200, "NONE", "NONE"))
        wav.writeframes(bytes(3200) + b"\x08\x02" * 1600)
    audio = out.getvalue()

    def chunk(origin, user, take, start=0, expected=200):
        track = session + "/audio/" + take["track"]
        end = len(audio) if start else 2048
        req = request.Request(origin + "/api/v1" + track, audio[start:end], method="PUT", headers={
            "Authorization": "Bearer " + user, "Content-Type": "audio/wav", "Upload-Id": take["id"],
            "Content-Range": f"bytes {start}-{end-1}/{len(audio)}"})
        try:
            result = request.urlopen(req, timeout=10)
        except error.HTTPError as exc:
            result = exc
        with result:
            assert result.status == expected, (result.status, expected)
            if expected == 200:
                return json.load(result)

    chunk(first, guest, take, expected=404)
    assert api(first, url, guest, dict(action="stop", id=take["id"]))["key"] == take["key"]
    chunk(second, guest, take, expected=404)
    api(second, url, guest, dict(action="approve", id=take["id"]))
    chunk(first, admin, take, expected=404)
    assert chunk(first, guest, take)["offset"] == 2048
    assert chunk(second, guest, take)["offset"] == 2048
    assert api(first, session + "/audio", admin) == []
    progress = session + "/audio/" + take["track"] + "/uploads/" + take["id"]
    assert api(second, progress, guest)["offset"] == 2048
    assert chunk(second, guest, take, 2048)["complete"]
    assert api(first, base, guest)["participants"][0]["state"] == "uploaded"
    api(second, url, guest, dict(action="stop", id=take["id"]), status=404)
    assert api(first, session + "/audio", guest)[0]["upload_id"] == take["id"]

    cancel = api(first, url, admin, consent)
    api(second, url, admin, dict(action="discard", id=cancel["id"]))
    api(first, url, admin, dict(action="tick", id=cancel["id"]), status=404)
    pending = api(first, url, admin, consent)
    for action in ["stop", "approve"]:
        api(second, url, admin, dict(action=action, id=pending["id"]))
    chunk(second, admin, pending)
    api(first, url, admin, method="DELETE", status=204)
    chunk(first, admin, pending, 2048, 404)
    tracks = api(second, session + "/audio", admin)
    assert len(tracks) == 1 and tracks[0]["room"] == room and tracks[0]["opened_ms"] == info["opened"]
    assert api(second, ws + "/usage", admin)["pending"] == 0
    assert api(second, base, guest)["room"] is None
    assert api(second, base, admin, {})["room"] != room
    api(first, url, guest, consent, status=404)
    api(first, ws + "/members/" + account["user_id"], admin,
        dict(expected_role="editor", role="viewer"), "PATCH", 204)
    api(second, base, guest, status=403)


if __name__ == "__main__":
    with database() as env, server(env) as first, server(env) as second:
        exercise(env, first, second)
    print("Microphone consent, cross-replica retry, partial visibility and revocation passed")
