"""One verified HTTPS origin, two interchangeable processes, three client roles.

Use the public HTTP contracts, without starting any personal PWQ client or
depending on a pre-existing Keychain, trust store, campaign or login.
"""
from concurrent.futures import ThreadPoolExecutor
import http.client
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import itertools
import json
import secrets
import ssl
import tempfile
import threading
from urllib.parse import urlparse

from media import wav_header, database, server, uid
from signin import challenge, enable_test_tls


class Gateway(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def relay(self):
        # Round-robin deliberately, even within a login, edit or upload.
        address = next(self.server.replicas)
        upstream = http.client.HTTPConnection(address, timeout=10)
        try:
            request = self.rfile.read(int(self.headers.get("Content-Length", "0")))
            headers = {key: self.headers[key] for key in (
                "Content-Type", "Authorization", "Upload-Id", "Content-Range"
            ) if key in self.headers}
            upstream.request(self.command, self.path, request, headers)
            response = upstream.getresponse()
            body = response.read()
            self.send_response(response.status)
            self.send_header("Content-Type", response.getheader("Content-Type", ""))
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
        finally:
            upstream.close()

    do_GET = do_POST = do_PUT = do_PATCH = do_DELETE = relay


def exercise(port, context, password):
    def call(path, token=None, body=None, method=None, status=200, **headers):
        client = http.client.HTTPSConnection("127.0.0.1", port, context=context, timeout=15)
        if token:
            headers["Authorization"] = "Bearer " + token
        if body is not None and not isinstance(body, bytes):
            headers["Content-Type"] = "application/json"
            body = json.dumps(body).encode()
        try:
            client.request(method or ("POST" if body is not None else "GET"), "/api/v1" + path,
                           body=body, headers=headers)
            response = client.getresponse()
            result = response.read()
            if status is None:
                return response.status
            assert response.status == status, (path, response.status, status)
            if result and response.headers.get_content_type() == "application/json":
                return json.loads(result)
            return result
        finally:
            client.close()

    owner = call("/login", body=dict(username="admin", password=password))["token"]
    ws = "/workspaces/" + call("/workspaces", owner)[0]["id"]
    cid, sid, line = uid(), uid(), uid()
    session = ws + "/sessions/" + cid + "/" + sid
    campaign = ws + "/campaigns/" + cid
    row = dict(id=line, text="Ferry", tag="ic", speaker="Robin", actor=None, notes=[], time="18:05:00")
    snapshot = dict(campaign_id=cid, campaign="Harbour", id=sid, name="Dawn", live=False,
                    revision="r1", operation_id=uid(), base=0, references=[], lines=[row])
    assert call(ws + "/publish", owner, snapshot, "PUT") == {"version": 1}
    invite = call(ws + "/invitations", owner, dict(role="editor"))
    login = dict(username="reader", password=secrets.token_hex(24))
    user = call("/register", body=dict(invite, **login))
    browser = user["token"]
    phone = call("/native/password", body=dict(login, platform="android"))
    verifier = secrets.token_urlsafe(32)
    qr = call("/native/qr", body=dict(challenge=challenge(verifier)))
    exchange = dict(method="qr", id=qr["id"], verifier=verifier)
    assert call("/native/exchange", body=exchange)["pending"]
    call("/native/approve", phone["token"], qr, status=204)
    desktop = call("/native/exchange", body=exchange)["token"]
    call("/native/exchange", body=exchange, status=401)
    clients = [phone["token"], desktop, browser]
    with ThreadPoolExecutor(3) as group:
        cached = list(group.map(lambda bearer: call(session, bearer), clients))
        assert all(copy["lines"] == [row] for copy in cached)

        def edit(text, version):
            return dict(base=version, operation_id=uid(), changes=[dict(id=line, text=text)])

        attempts = [edit(value, 1) for value in ("Dawn", "Sunrise", "Morning")]
        def submit(bearer, change):
            return call(session + "/edit", bearer, change, status=None)
        results = list(group.map(submit, clients, attempts))
        assert sorted(results) == [200, 409, 409], results
        winner = results.index(200)
        assert call(session + "/edit", clients[winner], attempts[winner]) == {"version": 2}
        accepted = attempts[winner]["changes"][0]["text"]
        assert all(copy["lines"][0]["text"] == accepted
                   for copy in group.map(lambda bearer: call(session, bearer), clients))

    # Resuming the same upload from a different process must not append twice.
    track = session + "/audio/microphone"
    upload = uid()
    def part(start, payload):
        return call(track, owner, payload, "PUT", **{
            "Upload-Id": upload, "Content-Type": "audio/wav",
            "Content-Range": f"bytes {start}-{start + len(payload) - 1}/52"})
    assert part(0, wav_header(52) + b"test")["offset"] == 48
    assert part(0, wav_header(52) + b"test")["offset"] == 48
    assert call(track + "/uploads/" + upload, owner)["offset"] == 48
    assert part(48, b"data")["complete"]
    assert call(track, phone["token"]) == wav_header(52) + b"testdata"

    call(ws + "/members/" + user["user_id"], owner, dict(expected_role="editor", role="viewer"), "PATCH", 204)
    for bearer in clients:
        call(session + "/edit", bearer, edit("Stale editor", 2), status=403)
    call("/devices/" + phone["id"], browser, method="DELETE", status=204)
    for bearer in clients[:2]:
        call(session, bearer, status=401)
        call(track, bearer, status=401)
    # Revocation stops a reconnect. It cannot erase a prior offline download.
    assert cached[0]["lines"][0]["text"] == "Ferry"
    assert call(session, browser)["lines"][0]["text"] == accepted
    call(campaign + "/leave", owner, dict(action="delete", confirmation="DELETE"), status=204)
    call(session, browser, status=404)
    call(track, browser, status=404)
    call("/logout", browser, {}, status=204)
    call("/workspaces", browser, status=401)


def main():
    with database() as env, tempfile.TemporaryDirectory() as tmp, ThreadingHTTPServer(("127.0.0.1", 0), Gateway) as gateway:
        ca = enable_test_tls(tmp, gateway)
        client = ssl.create_default_context(cafile=str(ca))
        env["PWQ_PUBLIC_ORIGIN"] = f"https://127.0.0.1:{gateway.server_port}"
        with server(env) as first, server(env) as second:
            gateway.replicas = itertools.cycle([urlparse(first).netloc, urlparse(second).netloc])
            thread = threading.Thread(target=gateway.serve_forever, daemon=True)
            thread.start()
            try:
                exercise(gateway.server_port, client, env["PWQ_ADMIN_PASSWORD"])
            finally:
                gateway.shutdown()
                thread.join()
    print("Verified HTTPS lifecycle with browser, phone and delegated desktop credentials across two replicas")


if __name__ == "__main__":
    main()
