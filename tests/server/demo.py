"""Check the compiled public tour against a disposable PWQ server."""
import json
import os
import subprocess
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import Request, urlopen

from media import database, server


def expect(request, code):
    try:
        with urlopen(request, timeout=10) as response:
            assert response.status == code
            return response.read()
    except HTTPError as error:
        assert error.code == code, (error.url, error.code, code)


# Start before creating even the disposable database. No inherited PWQ settings.
standalone = {k: v for k, v in os.environ.items() if not k.startswith("PWQ_")}
standalone["PWQ_LISTEN"] = "127.0.0.1:0"
logo = Path("crates/quill/assets/power-word-quill.svg").read_bytes()
with server(standalone, "--demo-only") as base:
    contract = json.loads(expect(base + "/demo/compatibility.json", 200))
    assert contract["server"]["apis"] == [1]
    expect(base + "/compatibility.json", 404)
    endpoint = base + "/demo/api/v1/native/snapshot"
    def login(**fields):
        return Request(endpoint, data=json.dumps(fields).encode(), headers={"Content-Type":"application/json"})
    expect(login(username="demo",password="wrong"),401)
    expect(login(username="demo",password="demo",campaign="private"),422)
    expect(login(username="demo",password="x"*1500),413)
    request = login(username="demo",password="demo")
    sample = json.loads(expect(request,200))
    assert set(sample) == {"format", "sample"} and sample["format"] == 1
    assert len(sample["sample"]["lines"]) == 12 and len(sample["sample"]["items"]) == 13
    assert sum(bool(item.get("png")) for item in sample["sample"]["items"]) == 2
    assert json.loads(expect(request,200)) == sample
    expect(base + "/demo/api/v1/workspaces",404)
    for path in ("/health", "/ready"):
        expect(base + path, 204)
    for path in ("/", "/api/v1/workspaces", "/api/v1/events", "/app.js", "/editor/", "/metrics"):
        expect(base + path, 404)
    expect(Request(base + "/api/v1/login", data=b"{}"), 404)
    with urlopen(base + "/demo", timeout=10) as response:
        assert response.headers["Cache-Control"] == "no-store"
        assert "frame-ancestors 'none'" in response.headers["Content-Security-Policy"]
        standalone_html = response.read()
    assert b'src="/demo/power-word-quill.svg"' in standalone_html
    assert expect(base + "/demo/power-word-quill.svg", 200) == logo
    expect(base + "/power-word-quill.svg", 404)
    subprocess.run(["node", "tests/server/demo-browser.mjs", base], check=True)

with database() as env:
    # A full deployment must still fail closed on an empty initial password.
    demo_on_server = dict(env, PWQ_DEMO="1", PWQ_ADMIN_PASSWORD="")
    first = subprocess.run(["quill_server"], env=demo_on_server, capture_output=True, timeout=20)
    assert first.returncode and b"PWQ_ADMIN_PASSWORD" in first.stderr and b"--demo-only" in first.stderr
    with server(env) as base:
        assert b'src="/power-word-quill.svg"' in expect(base + "/", 200)
        assert expect(base + "/power-word-quill.svg", 200) == logo
        for path in ("/demo/power-word-quill.svg", "/demo", "/demo/app.js", "/demo/chart.png"):
            expect(base + path, 404)
    # Existing accounts do not require the bootstrap password again.
    with server(demo_on_server) as base:
        html = expect(base + "/demo", 200)
        assert html == standalone_html
        assert b"connect-src 'none'" in html and b"form-action 'none'" in html
        assert expect(base + "/demo/", 200) == html
        assert b"const lanternCoast =" not in expect(base + "/app.js", 200)
        expect(base + "/demo/api/v1/workspaces", 404)
        expect(base + "/api/v1/workspaces", 401)
        expect(Request(base + "/api/v1/login",
                       data=json.dumps(dict(username="demo", password="demo")).encode(),
                       headers={"Content-Type": "application/json"}), 401)
        subprocess.run(["node", "tests/server/demo-browser.mjs", base], check=True)
