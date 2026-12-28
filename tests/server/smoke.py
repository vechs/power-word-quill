"""Exercise the read-only deployment check on a disposable HTTPS gateway and server."""

import http.client
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import subprocess
import sys
import tempfile
import threading
import time

from media import database
from signin import enable_test_tls


class Gateway(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *args):
        pass

    def do_GET(self):
        self.server.paths.append(self.path)
        assert not self.headers.get("Authorization") and not self.headers.get("Cookie")
        assert self.path in ["/health", "/ready", "/api/v1/workspaces", "/metrics", "/api/v1/events"]
        self.close_connection = True
        if self.server.fault:
            self.send_response({"/ready": 503, "/health": 302, "/api/v1/events": 101}.get(self.path, 200))
            self.send_header("Location", "/private-example")
            self.send_header("Content-Length", "0")
            self.end_headers()
            return
        client = http.client.HTTPConnection(self.server.address, timeout=5)
        try:
            headers = {name: self.headers[name] for name in (
                "Connection", "Upgrade", "Sec-WebSocket-Version", "Sec-WebSocket-Key"
            ) if self.headers.get(name)}
            client.request("GET", self.path, headers=headers)
            result = client.getresponse()
            self.send_response(result.status)
            for name in ("Connection", "Upgrade", "Sec-WebSocket-Accept"):
                if result.getheader(name):
                    self.send_header(name, result.getheader(name))
            self.send_header("Content-Length", "0")
            self.end_headers()
        finally:
            client.close()


def run(origin, *extra, status=0):
    result = subprocess.run([sys.executable, "deployment/smoke.py", origin, *extra],
                            capture_output=True, text=True, timeout=25)
    assert result.returncode == status, (result.stdout, result.stderr)
    assert "private-example" not in result.stdout + result.stderr
    assert origin not in result.stdout + result.stderr
    if status == 2:
        return
    report = json.loads(result.stdout)
    assert report["passed"] == (status == 0)
    return report["checks"]


def exercise(env, gateway, ca):
    env.update(PWQ_METRICS_LISTEN="127.0.0.1:0", PWQ_CLUSTER_METRICS_SECONDS="15",
               PWQ_DRAIN_SECONDS="4")
    with subprocess.Popen(["quill_server"], env=env, stdout=subprocess.PIPE, text=True) as server:
        try:
            gateway.address = server.stdout.readline().strip().split()[-1]
            metrics = server.stdout.readline().strip().split()[-1]
            assert all(address.startswith("127.0.0.1:") for address in (gateway.address, metrics))
            origin = f"https://127.0.0.1:{gateway.server_port}"
            local = "http://" + gateway.address
            flags = ["--metrics-port", metrics.split(":")[1], "--require-sampler"]
            gateway.paths = []
            gateway.fault = False
            for invalid in [origin + "/private-example", origin + "?private-example",
                            "https://private-example@127.0.0.1", "http://private-example.invalid"]:
                run(invalid, status=2)
            run(origin, "--base-path", "/../private-example", status=2)
            assert not gateway.paths
            assert set(run(origin, status=1).values()) == {"tls_error"}
            assert not gateway.paths
            run(local)
            checks = run(origin, "--ca", ca, *flags)
            assert checks["sampler"] == checks["websocket"] == "ok"
            assert len(gateway.paths) == 5
            assert run(local, *flags, "--require-bucket", status=1)["bucket"] == "missing_or_unhealthy"
            gateway.fault = True
            assert run(origin, "--ca", ca, status=1) == {
                "authentication": "unexpected_http_200", "websocket": "unexpected_http_101",
                "readiness": "unexpected_http_503", "liveness": "unexpected_http_302",
                "metrics_private": "unexpected_http_200",
            }
            assert len(gateway.paths) == 10
            server.terminate()
            time.sleep(0.2)
            checks = run(local, *flags, status=1)
            assert checks["traffic"] == "draining_or_unknown" and checks["readiness"] == "unexpected_http_503"
            assert checks["liveness"] == "ok"
        finally:
            server.terminate()
            server.wait(timeout=10)


if __name__ == "__main__":
    with database() as env, tempfile.TemporaryDirectory() as directory, ThreadingHTTPServer(
            ("127.0.0.1", 0), Gateway) as gateway:
        ca = enable_test_tls(directory, gateway)
        threading.Thread(target=gateway.serve_forever, daemon=True).start()
        try:
            exercise(env, gateway, ca)
            with subprocess.Popen(["quill_server"], env={**env, "PWQ_BASE_PATH": "/tools/pwq"},
                                  stdout=subprocess.PIPE, text=True) as mounted:
                try:
                    address = mounted.stdout.readline().strip().split()[-1]
                    assert address.startswith("127.0.0.1:")
                    run("http://" + address, "--base-path", "/tools/pwq/")
                finally:
                    mounted.terminate()
        finally:
            gateway.shutdown()
    print("Deployment checks passed for loopback, HTTPS, proxy errors and drain")
