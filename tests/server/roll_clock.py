"""Accelerated four-hour public roll replay on two loopback PWQ replicas.

--full-audio writes a real 16 kHz mono take (about 461 MB) in bounded
chunks. The default verifies the same room clock with a short sample.
"""
import argparse
import hashlib
import json
import subprocess
import time
from urllib import request

from accounts import api
from media import database, server, uid, wav_header

HOUR = 3_600_000


def audio(west, east, session, token, take, offsets, full):
    total = 44 + 32 * (4 * HOUR if full else 1000)
    track = session + "/audio/" + take["track"]
    headers = {"Authorization": "Bearer " + token}
    marks = {44 + 32 * ms: bytes([i + 1, 0]) for i, ms in enumerate(offsets)
             if 44 + 32 * ms < total}
    chunk = 8 * 1024 * 1024
    for start in range(0, total, chunk):
        end = min(start + chunk, total)
        samples = bytearray(end - start)
        if not start:
            samples[:44] = wav_header(total)
        for position, marker in marks.items():
            if start <= position < end:
                samples[position-start:position-start+2] = marker
        host = west if (start // chunk) % 2 else east
        req = request.Request(host + "/api/v1" + track, samples, method="PUT", headers={
            **headers, "Content-Type": "audio/wav", "Upload-Id": take["id"],
            "Content-Range": f"bytes {start}-{end-1}/{total}"})
        with request.urlopen(req, timeout=30) as response:
            assert json.load(response)["complete"] == (end == total)
    for position, marker in marks.items():
        req = request.Request(east + "/api/v1" + track + "?upload_id=" + take["id"],
                              headers={**headers, "Range": f"bytes={position}-{position+1}"})
        with request.urlopen(req, timeout=20) as response:
            assert response.status == 206 and response.read() == marker
    return total


def exercise(env, west, east, full):
    owner = api(west, "/login", body=dict(username="admin", password=env["PWQ_ADMIN_PASSWORD"]))["token"]
    root = "/workspaces/" + api(east, "/workspaces", owner)[0]["id"]
    cid, sid = uid(), uid()
    session = root + "/sessions/" + cid + "/" + sid
    api(west, root + "/publish", owner, dict(campaign_id=cid, campaign="Harbour", id=sid,
        name="Long tide", live=False, revision="independent", operation_id=uid(), base=0,
        references=[], lines=[]), "PUT")
    relay = root + "/campaigns/" + cid + "/foundry-relay"
    api(west, relay, owner, dict(base=0, world="harbour", shared=True, relay_url="https://relay.example"), "PUT")
    invite = api(west, root + "/invitations", owner, dict(role="editor", campaign_id=cid))
    editor = api(east, "/register", body=dict(invite, username="guide", password=env["PWQ_ADMIN_PASSWORD"]))["token"]
    mic, path = session + "/microphone", session + "/foundry-rolls"
    room = api(west, mic, owner, {})["room"]
    url = mic + "/" + room
    take = api(east, url, editor, dict(action="consent", label="Lantern", consent=True))

    def advance(ms):
        # Move only the fixture's wall-clock epoch and matching timestamps.
        # Offsets, payloads, ordering, hashes and receipts all come from PWQ.
        subprocess.run(["psql", "-Xq", "-v", "ON_ERROR_STOP=1", env["PWQ_DATABASE_URL"], "-c",
            f"""BEGIN;
                UPDATE microphone_rooms SET opened=clock_timestamp()-interval '{ms} milliseconds' WHERE id='{room}';
                UPDATE microphone_takes SET consented=(SELECT opened FROM microphone_rooms WHERE id='{room}'),
                    heartbeat=clock_timestamp()-interval '30 seconds' WHERE room='{room}';
                UPDATE room_rolls SET opened_ms=(SELECT (extract(epoch FROM opened)*1000)::bigint
                    FROM microphone_rooms WHERE id='{room}') WHERE room='{room}';
                COMMIT;"""], check=True)
        info = api(east, mic, owner)
        assert info["participants"][0]["state"] == "offline"
        return info["opened"]

    def roll(ms, seq):
        return dict(room=room, opened_ms=opened, offset_ms=ms, revision=1,
                    fingerprint=list(hashlib.sha256(f"{room}/{seq}".encode()).digest()),
                    kind="attack", total=43, d20=18)

    def tick():
        api(west, url, editor, dict(action="tick", id=take["id"]))

    offsets = []
    opened = api(east, mic, editor)["opened"]
    assert api(west, path, owner, roll(0, 0))["saved"]
    offsets.append(0)
    # Two ordinary breaks. A room uses elapsed wall time, including silence.
    # A disconnected listener cannot append rolls while every take is idle.
    for n, ms in enumerate([HOUR, HOUR + 600_000, 2*HOUR, 3*HOUR, 3*HOUR + 300_000, 4*HOUR-250], 1):
        stale = roll(ms, n)
        opened = advance(ms)
        event = roll(ms, n)
        api(east, path, editor, event, status=404)
        tick()
        api(west, path, owner, stale, status=404)
        assert api(east, path, editor, event)["saved"]
        assert not api(west, path, owner, dict(event, offset_ms=ms+1))["saved"]
        assert not api(east, path, editor, roll(ms, 0))["saved"]
        offsets.append(ms)
    for action in ("stop", "approve"):
        api(east, url, editor, dict(action=action, id=take["id"]))
    api(west, path, owner, roll(offsets[-1], 8), status=404)
    total = audio(west, east, session, editor, take, offsets, full)
    api(west, url, owner, method="DELETE", status=204)
    assert api(east, mic, owner, {})["room"] != room
    api(west, path, owner, roll(offsets[-1], 9), status=404)
    rows = api(east, path, editor)
    assert [r["offset_ms"] for r in rows] == offsets
    assert all(r["event_details"] == dict(kind="attack", total=43, d20=18)
               and r["opened_ms"] == opened and r["room"] == room for r in rows)
    saved, = api(west, session + "/audio", owner)
    assert (saved["room"], saved["opened_ms"], saved["size"]) == (room, opened, total)
    assert api(east, session, owner)["version"] == 1
    print(f"Four hours, {len(offsets)} ordered rolls, {total} audio bytes, room clock and ranges verified")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--full-audio", action="store_true")
    args = parser.parse_args()
    start = time.monotonic()
    with database() as fixture:
        fixture["PWQ_RELAY_ORIGINS"] = "https://relay.example"
        with server(fixture) as first, server(fixture) as second:
            exercise(fixture, first, second, args.full_audio)
    print(f"Fixture including setup and teardown took {time.monotonic() - start:.2f}s")
