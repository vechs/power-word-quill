"""Exercise granular permissions against two fresh replicas and private synthetic data."""
from concurrent.futures import ThreadPoolExecutor
from urllib import request, error

from accounts import accept_handoff, api
from media import wav_header, database, server, uid


def exercise(env, base, other):
    password = env["PWQ_ADMIN_PASSWORD"]

    def call(*args, **kwargs):
        return api(base, *args, **kwargs)

    def raw(path, token=None, body=None, method=None, status=200, **headers):
        if token:
            headers["Authorization"] = "Bearer " + token
        req = request.Request(other + "/api/v1" + path, body, headers, method=method)
        try:
            result = request.urlopen(req, timeout=15)
        except error.HTTPError as exc:
            result = exc
        with result:
            assert result.status == status, (path, status, result.status)
            return result.headers, result.read()

    admin = call("/login", body=dict(username="admin", password=password))["token"]
    ws = "/workspaces/" + call("/workspaces", admin)[0]["id"]
    cid, sid, hidden = uid(), uid(), uid()
    camp = ws + "/campaigns/" + cid
    path = ws + "/sessions/" + cid + "/"
    session = path + sid
    track = session + "/audio/"
    access = camp + "/access"
    jobs = session + "/jobs"
    line = dict(id=uid(), speaker="Robin", text="The ferry", actor=None, tag="ic", time="12:01", notes=[])

    def snapshot(session_id, name):
        reference = dict(campaign_id=cid, active=True, campaign="Harbour", name=name, articles=[])
        return dict(campaign_id=cid, id=session_id, campaign="Harbour", name=name, live=False,
                    revision="1", operation_id=uid(), base=0, references=[reference], lines=[line])

    call(ws + "/publish", admin, snapshot(sid, "Voyage"), "PUT")
    assert call(session + "?version_only=true", admin) == {"version": 1}
    other_line = dict(line, id=uid(), time="12:03", text="The beacon")
    call(ws + "/publish", admin, dict(snapshot(hidden, "Other"), lines=[line, other_line]), "PUT")
    for name in ["microphone", "speaker"]:
        raw(track + name, admin, wav_header(50) + b"sound!", "PUT", **{
            "Upload-Id": uid(), "Content-Range": "bytes 0-49/50", "Content-Type": "audio/wav"})
    invitation = call(ws + "/invitations", admin, dict(role="editor"))
    account = call("/register", body=dict(invitation, username="editor", password=password))
    editor = account["token"]
    device = call("/devices", editor, dict(label="Test"))["token"]
    member = access + "/" + account["user_id"]
    call(access, editor, status=403)
    call(access, call("/devices", admin, dict(label="Test"))["token"], status=403)
    manager = call(access, admin)
    assert manager["members"][0]["role_source"] == "workspace"
    assert len(manager["members"]) == 1 and manager["members"][0]["policy"] is None
    assert sorted(t for s in manager["sessions"] for t in s["tracks"]) == ["microphone", "speaker"]

    def policy():
        return call(access, admin)["members"][0]["policy"]

    rights = dict(role="editor", revision=None, sessions=[sid], tracks=["speaker"],
                  edit=True, audio=True, copy=True, transcript=True, publish=False)
    call(member, editor, rights, "PUT", 403)
    call(member, admin, dict(rights, sessions=[uid()]), "PUT", 400)
    call(member, admin, dict(rights, tracks=["not a track"]), "PUT", 400)
    call(member, admin, {k: v for k, v in rights.items() if k != "sessions"}, "PUT", 422)
    assert len(call(ws + "/catalog", device)["sessions"]) == 2
    worker = call(ws + "/workers", admin, dict(name="CPU", capabilities=["whisper"]))["token"]
    operation = uid()
    receipt = session + "/job-receipts/" + operation
    prompt = dict(kind="llm", version=1, prompt="Review the crossing.", operation_id=operation)
    call(receipt, editor, status=404)
    call(jobs, editor, dict(prompt, operation_id="00000000-0000-0000-0000-000000000000"), status=400)
    call(jobs, editor, dict(prompt, version=None), status=400)
    # A rejected write must roll back its operation slot. Independent
    # replicas racing on a valid retry should dispatch only one job.
    call(jobs, editor, dict(prompt, version=2), status=409)
    with ThreadPoolExecutor(2) as pool:
        attempts = list(pool.map(lambda host: api(host, jobs, editor, prompt, status=None), [base, other]))
    assert sorted(attempts) == [200, 409]
    accepted = api(other, receipt, device)
    assert accepted == {"id": call(jobs, editor)[0]["id"], "version": 1, "status": "queued"}
    queue = "/jobs?summary=true&availability=true&campaign=true"
    elsewhere = path + hidden + queue
    assert call(elsewhere, editor)["other_sessions"] == [dict(session=sid, queued=1, running=0)]
    assert not api(other, elsewhere, admin)["other_sessions"]
    assert not call(session + queue, editor)["other_sessions"]
    assert "other_sessions" not in call(jobs + "?summary=true&availability=true", editor)
    handoff = dict(action="transfer", successor=account["user_id"])
    call(camp + "/leave", admin, handoff, status=409)
    assert not api(other, "/campaign-transfers", editor)
    assert len(call(jobs, editor)) == 1
    call(receipt, admin, status=404)
    call(jobs, editor, dict(prompt, prompt="Different text"), status=409)
    generator = call(ws + "/workers", admin, dict(name="Generator", capabilities=["llm"]))["token"]
    claimed = api(other, "/worker/claim", generator, method="POST")
    assert claimed["id"] == accepted["id"] and claimed["prompt"] == prompt["prompt"]
    call(jobs, editor, prompt, status=409)
    assert call("/worker/claim", generator, method="POST") is None
    assert call(receipt, editor) == dict(accepted, status="running")
    assert api(other, elsewhere, editor)["other_sessions"] == [dict(session=sid, queued=0, running=1)]
    call(jobs + "/" + accepted["id"], editor, method="DELETE", status=204)
    call(receipt, editor, status=404)
    api(other, jobs, editor, prompt, status=409)
    assert not call(jobs, editor)
    # A different principal can use an identical UUID in the same session.
    independent = call(jobs, admin, prompt)
    assert call(receipt, admin) == independent
    call(receipt, editor, status=404)
    call(jobs + "/" + independent["id"], admin, method="DELETE", status=204)

    job = dict(kind="whisper", track="microphone")
    call(jobs, editor, job)
    lease = call("/worker/claim", worker, method="POST")
    worker_path = "/worker/" + lease["id"] + "/audio"
    lease_header = {"Job-Lease": lease["lease"]}
    assert raw(worker_path, worker, **lease_header)[1] == wav_header(50) + b"sound!"
    recording = next(r for r in call(session + "/audio", editor) if r["track"] == "microphone")
    request_id = uid()
    keyed = dict(job, version=1, operation_id=request_id)
    call(jobs, editor, keyed, status=400)
    call(jobs, editor, dict(keyed, upload_id=uid()), status=409)
    accepted = call(jobs, editor, dict(keyed, upload_id=recording["upload_id"]))
    audio_receipt = session + "/job-receipts/" + request_id
    assert api(other, audio_receipt, editor) == accepted
    assert api(other, elsewhere, editor)["other_sessions"] == [dict(session=sid, queued=1, running=1)]

    with ThreadPoolExecutor(2) as pool:
        results = list(pool.map(lambda host: api(host, member, admin, rights, "PUT", None), [base, other]))
    assert sorted(results) == [204, 409]
    api(other, elsewhere, editor, status=404)
    assert not api(other, session + queue, editor)["other_sessions"]
    markers = session + "/annotations"
    mark = dict(base=1, line=line["id"], title="Landing", revision=None, kind="chapter")
    flag = dict(mark, kind="flag", title="Check name", assignee=account["user_id"])
    call(path + hidden + "/annotations", editor, status=404)
    call(path + hidden + "/annotations", editor, flag, "PUT", 404)
    call(path + hidden + "/annotations", admin, flag, "PUT", 400)
    call(markers, editor, dict(mark, line=uid()), "PUT", 404)
    call(markers, editor, dict(mark, base=2), "PUT", 409)
    call(markers, editor, dict(mark, title="a" * 161), "PUT", 400)
    call(markers, editor, dict(mark, resolved=True), "PUT", 400)
    call(markers, editor, dict(flag, assignee=uid()), "PUT", 400)
    chapter = call(markers, editor, mark, "PUT")["revision"]
    call(markers, admin, mark, "PUT", 409)
    call(markers, editor, dict(mark, kind="scene"), "PUT")
    previous = api(other, markers, editor, flag, "PUT")["revision"]
    changed = dict(flag, resolved=True, revision=previous)
    with ThreadPoolExecutor(2) as pool:
        changes = list(pool.map(lambda host: api(host, markers, editor, changed, "PUT", None), [base, other]))
    assert sorted(changes) == [200, 409]
    call(markers, editor, dict(changed, remove=True), "PUT", 409)
    call(markers, editor, dict(mark, revision=chapter, remove=True), "PUT")
    overview = api(other, markers, editor)
    assert overview["version"] == 1 and account["user_id"] in overview["reviewers"]
    assert {m["kind"] for m in overview["annotations"]} == {"scene", "flag"}
    assert any(m["resolved"] and m["assignee"] == account["user_id"] for m in overview["annotations"])
    # Desktop quick markers may only insert. A late click leaves the current
    # reviewer's assignment, title, resolution and revision unchanged.
    call(markers, editor, dict(mark, kind="flag", title="Review later · 00:00:09"), "PUT", 409)
    assert api(other, markers, editor)["annotations"] == overview["annotations"]
    api(other, audio_receipt, editor, status=404)
    raw(worker_path, worker, status=401, **lease_header)
    assert call("/worker/claim", worker, method="POST") is None
    assert not call(jobs, editor)
    call(jobs, editor, job, status=403)
    call(jobs, editor, dict(job, track="speaker"))
    catalog = api(other, ws + "/catalog", device)
    assert [s["name"] for s in catalog["sessions"]] == ["Voyage"]
    assert [r["name"] for r in catalog["references"]] == ["Voyage"]
    assert "sessions" not in catalog["sessions"][0]["access"]
    assert "recordings" not in catalog
    revisions = ws + "/catalog?revisions=" + cid
    assert api(other, revisions, device) == {"sessions": [
        {k: catalog["sessions"][0][k] for k in ("campaign_id", "id", "revision")}
    ]}
    listing = ws + "/catalog?recordings=true"
    key = cid + "/" + sid
    assert api(other, listing, device)["recordings"] == {key: call(session + "/audio", editor)}
    assert call(listing, admin)["recordings"] == {
        key: call(session + "/audio", admin), cid + "/" + hidden: []}
    call(listing + "&view=true", editor, status=400)

    for route in ["", "?view=true", "/audio", "/jobs"]:
        call(path + hidden + route, editor, status=404)
    assert [item["track"] for item in call(session + "/audio", editor)] == ["speaker"]
    raw(track + "microphone", device, status=403)
    raw(track + "microphone/listen", editor, method="POST", status=403)
    raw(track + "microphone", editor, wav_header(50) + b"sound!", "PUT", 403, **{
        "Upload-Id": uid(), "Content-Range": "bytes 0-49/50", "Content-Type": "audio/wav"})
    assert raw(track + "speaker", device)[1] == wav_header(50) + b"sound!"
    note = dict(base=0, kind="note", visibility="campaign", title="Link", text="Shared",
                session=hidden, line=line["id"], source_version=1)
    call(camp + "/materials/" + uid(), editor, note, "PUT", 404)
    material = camp + "/materials/" + uid()
    call(material, admin, note, "PUT")
    presence = material + "/review/presence"
    lease = dict(base=1, active=True, lease=uid())
    def count(host, who, **kwargs):
        return api(host, presence, who, dict(lease, **kwargs), "PUT")
    assert count(base, editor) == {"others": 0}
    assert count(other, admin) == {"others": 1}
    assert count(base, device) == {"others": 1}  # same editor, second device
    assert count(other, admin) == {"others": 1}
    assert count(base, editor, active=False) == {}
    assert count(other, admin) == {"others": 1}
    assert count(other, device, lease=uid()) == {"others": 1}
    assert count(base, device, active=False) == {}  # stale leave
    assert count(other, admin) == {"others": 1}
    assert "session" not in call(camp + "/materials", editor)[0]
    assert call(camp + "/materials", admin)[0]["session"] == hidden

    evidence = dict(note, kind="knowledge", title="Source list", citation_lines=[other_line["id"],line["id"]])
    draft = camp + "/materials/" + uid()
    call(draft, admin, dict(evidence, citation_lines=[line["id"],uid()]), "PUT", 409)
    call(draft, admin, dict(evidence, citation_lines=[line["id"],line["id"]]), "PUT", 400)
    call(draft, admin, dict(evidence, citation_lines=[other_line["id"]]), "PUT", 400)
    call(draft, admin, dict(evidence, source_version=None), "PUT", 400)
    call(draft, admin, dict(evidence, source_version=2), "PUT", 409)
    call(draft, admin, evidence, "PUT")
    def evidence_page(who):
        return next(m for m in api(other, camp + "/materials", who) if m["id"] == draft.split("/")[-1])
    expected = [dict(line=row["id"], time=row["time"]) for row in [other_line, line]]
    assert evidence_page(admin)["citations"] == expected
    # Legacy clients retain the ordered sources when editing the same primary.
    call(draft, admin, dict(note, base=1, kind="knowledge"), "PUT")
    assert evidence_page(admin)["citations"] == expected
    assert not {"session", "line", "time", "source_version", "citations"}.intersection(evidence_page(editor))

    def change(**options):
        call(member, admin, dict(policy(), role="editor", **options), "PUT", 204)

    citation = material + "/reader-citation?base=1&reader=" + account["user_id"]
    call(citation, admin, status=404)
    call(citation, editor, status=404)
    change(sessions=[sid, hidden])
    # Both sessions are visible again. The blocked microphone must not contribute.
    assert api(other, elsewhere, editor)["other_sessions"] == [dict(session=sid, queued=1, running=0)]
    assert evidence_page(editor)["citations"] == expected
    assert api(other, citation, admin) == {
        "session": hidden, "line": line["id"], "version": 1,
        "text": line["text"], "time": line["time"], "truncated": False,
    }
    call(citation.replace("base=1", "base=2"), admin, status=404)
    call(citation, editor, status=404)
    call(citation + "&session=" + sid, admin, status=400)
    owner = call("/account", admin)["user_id"]
    call(citation.replace(account["user_id"], owner), editor, status=404)
    # A second note loses its shared audience on the other replica.
    scratch = camp + "/materials/" + uid()
    check = citation.replace(material, scratch)
    call(scratch, admin, note, "PUT")
    assert call(check, admin)["text"] == line["text"]
    api(other, scratch, admin, dict(note, base=1, visibility="private"), "PUT")
    call(check, admin, status=404)
    call(check.replace("base=1", "base=2"), admin, status=404)
    call(scratch + "?base=2", admin, method="DELETE", status=204)
    change(copy=False)
    assert "citations" not in evidence_page(editor)
    call(draft + "?base=2", admin, method="DELETE", status=204)
    api(other, citation, admin, status=404)
    change(sessions=[sid], copy=True)
    call(citation, admin, status=404)

    change(audio=False)
    assert call(listing, device)["recordings"] == {key: []}
    change(audio=True, copy=False, edit=False)
    call(markers, editor, status=403)
    call(markers + "?view=true", device, status=403)
    browser_annotations = api(other, markers + "?view=true", editor)
    assert "reviewers" not in browser_annotations
    assert all(m["assignee"] is None for m in browser_annotations["annotations"])
    call(markers, editor, mark, "PUT", 403)
    assert call(listing, device)["recordings"] == {}
    assert not call(ws + "/catalog", device)["sessions"]
    assert not call(revisions, device)["sessions"]
    call(ws + "/catalog?view=true", device, status=403)
    assert len(call(ws + "/catalog?view=true", editor)["sessions"]) == 1
    call(session, editor, status=403)
    call(session + "?version_only=true", editor, status=403)
    call(session + "?view=true", device, status=403)
    assert call(session + "?view=true", editor)["lines"] == [line]
    call(session + "/edit", editor, dict(base=1, operation_id=uid(), changes=[]), status=403)
    call(jobs, editor, status=403)
    api(other, session + queue, editor, status=403)
    raw(track + "speaker", editor, status=403)
    raw(track + "speaker/listen", device, method="POST", status=403)
    headers, _ = raw(track + "speaker/listen", editor, method="POST", status=204)
    cookie = headers["Set-Cookie"].split(";")[0]
    assert raw(track + "speaker", Cookie=cookie)[1] == wav_header(50) + b"sound!"
    change(audio=False, transcript=False)
    call(markers + "?view=true", editor, status=403)
    raw(track + "speaker", Cookie=cookie, status=401)
    assert not call(session + "/audio", editor)
    assert not call(ws + "/catalog?view=true", editor)["references"]
    call(session + "?view=true", editor, status=403)
    change(sessions=[])
    browser = call(ws + "/catalog?view=true", editor)
    assert not browser["sessions"] and len(browser["notebooks"]) == 1
    assert "session" not in browser["notebooks"][0] and sid not in str(browser)

    # Explicit publication cannot grant withdrawal, invitation or a higher role.
    new = snapshot(uid(), "New")
    call(ws + "/publish", editor, new, "PUT", 404)
    change(transcript=True, copy=True, edit=True, sessions=None, tracks=None, publish=True)
    call(ws + "/publish", editor, new, "PUT")
    # Removing and restoring the same line cannot revive previously shared markers.
    extra = path + new["id"] + "/annotations"
    call(extra, editor, mark, "PUT")
    call(ws + "/publish", editor, dict(new, lines=[], base=1, operation_id=uid()), "PUT")
    call(ws + "/publish", editor, dict(new, base=2, operation_id=uid()), "PUT")
    assert not api(other, extra, editor)["annotations"]
    call(extra, editor, dict(mark, base=3), "PUT")
    call(path + new["id"] + "?base=3", admin, method="DELETE")
    call(extra, editor, status=404)
    call(ws + "/publish", admin, dict(new, base=4, operation_id=uid()), "PUT")
    assert not api(other, extra, editor)["annotations"]
    call(session + "?base=1", editor, method="DELETE", status=403)
    call(ws + "/invitations", editor, dict(role="player", campaign_id=cid), status=403)
    call(ws + "/members/" + account["user_id"], admin,
         dict(expected_role="editor", role="viewer"), "PATCH", 204)
    assert not policy()["publish"]
    call(markers, editor, mark, "PUT", 403)
    assert count(other, admin) == {"others": 0}
    call(presence, editor, lease, "PUT", 403)
    call(member, admin, dict(policy(), role="viewer", publish=True), "PUT", 400)
    call(ws + "/publish", editor, snapshot(uid(), "Denied"), "PUT", 403)
    # Both new and returning invitees can start with no sessions visible,
    # including before the campaign owner finishes configuring their policy.
    call(ws + "/invitations", admin, dict(role="viewer", hold_sessions=True), status=400)
    def limited():
        return call(ws + "/invitations", admin, dict(role="viewer", campaign_id=cid, hold_sessions=True))
    guest = call("/register", body=dict(limited(), username="guest", password=password))["token"]
    assert not api(other, ws + "/catalog?view=true", guest)["sessions"]
    call(session, guest, status=404)
    call(session + "?version_only=true", guest, status=404)
    call(camp + "/leave", guest, dict(action="leave"), status=204)
    call(camp + "/leave", editor, dict(action="leave"), status=204)
    call("/join", editor, limited())
    assert not api(other, ws + "/catalog?view=true", editor)["sessions"]
    headers, _ = raw(track + "speaker/listen", admin, method="POST", status=204)
    old_playback = headers["Set-Cookie"].split(";")[0]
    assert raw(track + "speaker", Cookie=old_playback)[1] == wav_header(50) + b"sound!"
    call(camp + "/leave", admin, handoff, status=204)
    raw(track + "speaker", Cookie=old_playback, status=401)
    # Neither the sender nor the pending recipient can still use the old
    # recording URL. Accept into a workspace created after the offer.
    for who in (admin, editor):
        raw(track + "speaker", who, status=404)
    target = call("/workspaces", editor, dict(name="Harbour masters"))["id"]
    # One byte short must leave the offer pending and consume no reservation.
    usage = "/workspaces/" + target + "/usage"
    call(usage, editor, dict(expected=None, bytes=99), "PUT", 204)
    pending, = api(other, "/campaign-transfers", editor)
    call("/campaign-transfers/" + pending["id"], editor,
         dict(action="accept", workspace_id=target), status=507)
    assert api(other, usage, editor)["reserved"] == 0
    assert not call("/workspaces/" + target + "/campaigns", editor)
    call(usage, editor, dict(expected=99, bytes=100), "PUT", 204)
    destination = accept_handoff(other, editor, cid, workspace_id=target)
    assert call(usage, editor)["reserved"] == 100
    assert call(ws + "/usage", admin)["reserved"] == 0
    moved = destination + "/sessions/" + cid + "/" + sid
    assert call(moved, editor)["lines"] == [line]
    assert len(call(moved + "/audio", editor)) == 2
    assert raw(moved + "/audio/speaker", editor)[1] == wav_header(50) + b"sound!"
    assert {a["kind"] for a in call(moved + "/annotations", editor)["annotations"]} == {"scene", "flag"}
    assert not call(destination + "/campaigns/" + cid + "/access", editor)["members"]
    raw(moved + "/audio/speaker", admin, status=404)
    call(moved, admin, status=404)
    print("Campaign visibility, cross-replica revocation, copy, media, workers and publication passed")


if __name__ == "__main__":
    with database() as settings, server(settings) as primary, server(settings) as replica:
        exercise(settings, primary, replica)
