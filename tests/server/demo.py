"""Check the compiled public tour against a disposable PWQ server."""
import json
import subprocess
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


with database() as env:
    with server(env) as base:
        for path in ("/demo", "/demo/app.js", "/demo/chart.png"):
            expect(base + path, 404)
    with server(dict(env, PWQ_DEMO="1")) as base:
        html = expect(base + "/demo", 200)
        assert b"connect-src 'none'" in html and b"form-action 'none'" in html
        assert expect(base + "/demo/", 200) == html
        assert b"const lanternCoast =" not in expect(base + "/app.js", 200)
        expect(base + "/demo/api/v1/workspaces", 404)
        expect(base + "/api/v1/workspaces", 401)
        expect(Request(base + "/api/v1/login",
                       data=json.dumps(dict(username="demo", password="demo")).encode(),
                       headers={"Content-Type": "application/json"}), 401)
        subprocess.run(["node", "tests/server/demo-browser.mjs", base], check=True)
