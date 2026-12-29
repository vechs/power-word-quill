"""Exercise invitation email on two replicas with a loopback-only SMTP sink."""
from concurrent.futures import ThreadPoolExecutor
from email import policy
from email.parser import BytesParser
import base64
import hmac
import json
import secrets
import tempfile
import time
from socketserver import StreamRequestHandler, ThreadingTCPServer
from threading import Thread

from accounts import api
from media import database, server

RECIPIENT = "player+one@example.org"
ORIGIN = "https://pwq.example"


class Sink(StreamRequestHandler):
    def handle(self):
        self.request.settimeout(10)
        self.wfile.write(b"220 localhost\r\n")
        while line := self.rfile.readline(2048):
            if line.startswith(b"EHLO "):
                self.wfile.write(b"250 localhost\r\n")
            elif line.startswith(b"MAIL FROM:<quill@example.org>"):
                self.wfile.write(b"250 ok\r\n")
            elif line.startswith(b"RCPT TO:<" + RECIPIENT.encode() + b">"):
                self.wfile.write(b"250 ok\r\n")
            elif line == b"DATA\r\n":
                self.wfile.write(b"354 go ahead\r\n")
                rows = []
                while row := self.rfile.readline(2048):
                    if row == b".\r\n":
                        break
                    rows.append(row)
                msg = BytesParser(policy=policy.default).parsebytes(b"".join(rows))
                self.server.received.append(msg)
                if self.server.inspect:
                    self.server.inspect(msg)
                if self.server.reject:
                    self.wfile.write(b"550 synthetic rejection\r\n")
                else:
                    self.wfile.write(b"250 accepted\r\n")
            elif line == b"QUIT\r\n":
                self.wfile.write(b"221 bye\r\n")
                return
            else:
                self.wfile.write(b"500 unsupported\r\n")
                return


def check(env, sink, west, east, disabled, secure):
    password = env["PWQ_ADMIN_PASSWORD"]
    owner = api(west, "/login", body=dict(username="admin", password=password))["token"]
    workspace, = api(west, "/workspaces", owner)
    assert workspace["smtp_enabled"] is True
    assert api(disabled, "/workspaces", owner)[0]["smtp_enabled"] is False
    ws = "/workspaces/" + workspace["id"]
    path = ws + "/invitations"
    request = dict(role="viewer", email=RECIPIENT)
    manual = api(west, path, owner, dict(role="viewer"))
    assert "email_sent" not in manual
    guest = api(west, "/register", body=dict(username="guest", password=password, **manual))["token"]
    device = api(west, "/devices", owner, dict(label="Synthetic device"))["token"]
    for token in [guest, device]:
        api(west, path, token, request, status=403)
    for bad in ["", "player", "a@example.org,b@example.org", "a@example.org\r\nBcc: b@example.org"]:
        api(west, path, owner, dict(request, email=bad), status=400)
    assert not api(west, path, owner)
    offline = api(disabled, path, owner, request)
    assert offline["email_sent"] is False
    # This sink has no STARTTLS extension. The default relay must never send an
    # invitation over plaintext after receiving its greeting.
    assert api(secure, path, owner, request)["email_sent"] is False
    assert not sink.received

    cid = api(west, ws + "/campaigns", owner, dict(name="Private campaign"))["id"]
    committed = []

    def inspect(message):
        # The invitation must already be available on another replica before
        # the relay acknowledges the message. Keep the secret out of stdout.
        code = message.get_content().split(ORIGIN + "/#invite=")[1].split()[0]
        preview = api(east, "/join/preview", guest, dict(invitation=code))
        committed.append(preview["campaign_id"])

    sink.inspect = inspect
    invite = api(west, path, owner, dict(request, campaign_id=cid, hold_sessions=True))
    sink.inspect = None
    assert invite["email_sent"] and committed == [cid]
    msg, = sink.received
    assert str(msg["To"]) == RECIPIENT and str(msg["From"]) == "quill@example.org"
    assert ORIGIN + "/#invite=" + invite["invitation"] in msg.get_content()
    assert "Private campaign" not in msg.get_content()
    assert "127.0.0.1" not in msg.get_content()
    sink.reject = True
    refused = api(east, path, owner, request)
    assert refused["email_sent"] is False
    assert api(west, "/join/preview", guest, refused)["role"] == "viewer"
    sink.reject = False

    # Failures count too. Race two replicas for the last slot.
    for _ in range(6):
        assert api(west, path, owner, request)["email_sent"]
    with ThreadPoolExecutor(2) as pool:
        final = list(pool.map(lambda base: api(base, path, owner, request), (west, east)))
    assert sorted(row["email_sent"] for row in final) == [False, True]
    assert len(sink.received) == 9
    assert "email_sent" not in api(east, path, owner, dict(role="viewer"))
    public = json.dumps([api(west, ws + "/audit", owner), api(west, path, owner)])
    assert RECIPIENT not in public and refused["invitation"] not in public
    print("Invitation SMTP delivery, manual fallback and cross-replica quotas passed")


def account_security(settings, sink, disabled):
    with tempfile.NamedTemporaryFile() as key:
        key.write(secrets.token_bytes(32))
        key.flush()
        settings = dict(settings, PWQ_MFA_KEY_FILE=key.name)
        with server(settings) as a, server(settings) as b:
            account_flows(settings, sink, a, b, disabled)


def account_flows(settings, sink, a, b, disabled):
    old = settings["PWQ_ADMIN_PASSWORD"]
    login = dict(username="admin", password=old)
    user = api(a, "/login", body=login)["token"]
    assert api(a, "/registration")["recovery"]
    assert api(a, "/registration")["factor"]
    assert not api(disabled, "/account/factor", user)["available"]
    api(a, "/account/email", user, dict(email=RECIPIENT, current=old), status=204)
    assert not api(b, "/account/email", user)["verified"]
    sink.received.clear()
    query = dict(username="admin")
    api(a, "/recovery", body=dict(username="unknown"), status=204)
    api(b, "/recovery", body=query, status=204)
    api(a, "/account/email/request", user, {}, status=204)
    api(b, "/account/email/request", user, {}, status=429)
    message, = sink.received
    code = next(word for word in message.get_content().split() if len(word) == 64)
    assert len(code) == 64
    api(a, "/recovery/reset", body=dict(code=code, replacement=old), status=400)
    api(b, "/account/email/verify", user, dict(code=code), status=204)
    api(a, "/account/email/verify", user, dict(code=code), status=400)
    assert api(a, "/account/email", user)["verified"]
    api(a, "/recovery", body=query, status=204)
    for _ in range(100):
        if len(sink.received) == 2:
            break
        time.sleep(0.05)
    assert len(sink.received) == 2
    message = sink.received[-1]
    reset = next(word for word in message.get_content().split() if len(word) == 64)
    new = secrets.token_hex(24)
    body = dict(code=reset, replacement=new)
    with ThreadPoolExecutor(2) as pool:
        statuses = list(pool.map(lambda base: api(base, "/recovery/reset", body=body, status=None), (a,b)))
    assert sorted(statuses) == [204,400]
    api(a, "/account", user, status=401)
    api(a, "/login", body=login, status=401)
    login.update(password=new)
    user = api(a, "/login", body=login)["token"]
    second = api(b, "/login", body=login)["token"]
    setup = api(a, "/account/factor", user, dict(current=new))
    assert len(setup["recovery"]) == 8
    seed = base64.b32decode(setup["setup"])
    mac = hmac.digest(seed, (int(time.time())//30).to_bytes(8, 'big'), 'sha1')
    idx = mac[-1] & 15
    code = f"{(int.from_bytes(mac[idx:idx+4], 'big') & 0x7fffffff)%1000000:06d}"
    proof = dict(current=new, factor=code)
    api(b, "/account/factor/confirm", user, proof, status=204)
    api(a, "/account", second, status=401)
    api(b, "/login", body=login, status=403)
    api(a, "/login", body=dict(login, factor=code), status=403)
    api(disabled, "/login", body=login, status=403)
    api(disabled, "/login", body=dict(login, factor=code), status=503)
    token = setup["recovery"][0]
    with ThreadPoolExecutor(2) as pool:
        statuses = list(pool.map(lambda base: api(base, "/native/password",
            body=dict(login, factor=token, platform="desktop"), status=None), (a,b)))
    assert sorted(statuses) == [200,403]
    assert api(a, "/account/factor", user)["remaining"] == 7
    api(a, "/account/factor/disable", user, dict(proof, factor=setup["recovery"][1]), status=204)
    api(b, "/login", body=login)
    # Changing an address invalidates verification but cannot bypass the
    # rolling mail budget on another replica.
    api(a, "/account/email", user, dict(email=RECIPIENT, current=new), status=204)
    assert not api(b, "/account/email", user)["verified"]
    api(b, "/account/email/request", user, {}, status=429)
    print("Verified mail recovery, factor enrollment and cross-replica replay checks passed")


if __name__ == "__main__":
    with database() as env, ThreadingTCPServer(("127.0.0.1", 0), Sink) as sink:
        sink.received = []
        sink.reject = False
        sink.inspect = None
        Thread(target=sink.serve_forever, daemon=True).start()
        settings = dict(env, PWQ_PUBLIC_ORIGIN=ORIGIN, PWQ_SMTP_HOST="127.0.0.1",
                        PWQ_SMTP_FROM="quill@example.org", PWQ_SMTP_SECURITY="loopback",
                        PWQ_SMTP_PORT=str(sink.server_address[1]))
        try:
            with (server(settings) as west, server(settings) as east, server(env) as disabled,
                  server(dict(settings, PWQ_SMTP_SECURITY="starttls")) as secure):
                check(env, sink, west, east, disabled, secure)
                account_security(settings, sink, disabled)
        finally:
            sink.shutdown()
