"""PWQ v1 service helpers for a local WSGI plugin, standard library only."""
from contextlib import closing
from hashlib import sha256
from http import HTTPStatus
import json
from pathlib import Path
import secrets
import sqlite3
from uuid import UUID


EVENTS = {
    "account.created.v1": {"account"},
    "campaign.created.v1": {"workspace", "campaign"},
    "session.published.v1": {"workspace", "campaign", "session"},
}


def uuid_string(value):
    return isinstance(value, str) and str(UUID(value)) == value


def receive(database, handlers, event):
    """Apply the event effect and its receipt together or roll both back."""
    if set(event) != {"id", "type", "data"} or not uuid_string(event["id"]):
        return 400
    kind, data = event["type"], event["data"]
    if not isinstance(kind, str) or kind not in handlers or kind not in EVENTS:
        return 400
    if not isinstance(data, dict) or set(data) != EVENTS[kind] or not all(map(uuid_string, data.values())):
        return 400
    digest = sha256(json.dumps(event, sort_keys=True).encode()).digest()
    with closing(sqlite3.connect(database, timeout=2)) as db, db:
        db.execute("CREATE TABLE IF NOT EXISTS receipts(id TEXT PRIMARY KEY, digest BLOB NOT NULL)")
        inserted = db.execute("INSERT INTO receipts VALUES (?, ?) ON CONFLICT(id) DO NOTHING",
                              (event["id"], digest))
        if not inserted.rowcount:
            prior, = db.execute("SELECT digest FROM receipts WHERE id=?", (event["id"],)).fetchone()
            return 204 if prior == digest else 409
        handlers[kind](db, data)
    return 204


def service(token_file, database, transform, handlers):
    """Make an authenticated application. Supply handlers only for declared events."""
    key = Path(token_file).read_bytes()
    if len(key) > 4096 or len(key.strip()) < 32 or any(c < 33 or c > 126 for c in key.strip()):
        raise ValueError("Invalid PWQ service credential")
    expected = b"Bearer " + key.strip()

    def request(env):
        if not secrets.compare_digest(expected, env.get("HTTP_AUTHORIZATION", "").encode()):
            return 401, None
        path = env["PATH_INFO"]
        if path == "/v1/health" and env["REQUEST_METHOD"] == "GET":
            return 200, {"status": "ok", "api": 1}
        if path not in ("/v1/events", "/v1/transform") or env["REQUEST_METHOD"] != "POST":
            return 404, None
        if env.get("CONTENT_TYPE", "").partition(";")[0].strip() != "application/json":
            return 415, None
        length = int(env.get("CONTENT_LENGTH") or "0")
        # Up to six JSON bytes per escaped input byte.
        if not 0 < length <= 6 * 65536 + 64:
            return 413, None
        raw = env["wsgi.input"].read(length)
        if len(raw) != length:
            return 400, None
        body = json.loads(raw.decode())
        if not isinstance(body, dict):
            return 400, None
        if path == "/v1/events":
            return receive(database, handlers, body), None
        text = body.get("input")
        if set(body) != {"input"} or not isinstance(text, str) or len(text.encode()) > 65536:
            return 400, None
        result = transform(text)
        if not isinstance(result, str) or len(result.encode()) > 65536:
            return 400, None
        return 200, {"output": result}

    def application(env, start_response):
        try:
            status, response = request(env)
            data = json.dumps(response, ensure_ascii=False).encode() if response else b""
            if len(data) > 256 * 1024:
                status, data = 400, b""
        except (ValueError, RecursionError):
            status, data = 400, b""
        except Exception:
            # Do not leak handler exceptions, credentials or payloads to the host.
            status, data = 503, b""
        headers = [("Content-Type", "application/json")] if data else []
        start_response(f"{status} {HTTPStatus(status).phrase}", headers)
        return [data]

    return application
