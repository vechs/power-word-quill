#!/usr/bin/env python3
"""Check one PWQ origin and optional local gauges without signing in or changing data."""

import argparse
import base64
import hashlib
import http.client
import ipaddress
import json
import re
import secrets
import ssl
from urllib.parse import urlsplit


def origin_url(value):
    if (not value.isascii() or not value.isprintable()
            or any(c in value for c in " @?#%\\") or value.endswith(":")):
        raise ValueError
    url = urlsplit(value)
    if not url.hostname or url.path not in ("", "/") or url.port == 0:
        raise ValueError
    if url.scheme != "https" and (url.scheme != "http" or not ipaddress.ip_address(url.hostname).is_loopback):
        raise ValueError
    return url


def probe(url, context, path, check, headers=None):
    # No automatic redirects, ambient proxies, cookies or authentication.
    client = (http.client.HTTPSConnection(url.hostname, url.port, timeout=5, context=context)
              if url.scheme == "https" else http.client.HTTPConnection(url.hostname, url.port, timeout=5))
    try:
        client.request("GET", path, headers=headers or {})
        response = client.getresponse()
        if check(response):
            return "ok"
        return f"unexpected_http_{response.status}"
    except ssl.SSLError:
        return "tls_error"
    except (OSError, http.client.HTTPException, UnicodeError):
        return "unavailable"
    finally:
        client.close()


def websocket(url, context, base):
    # Validate the HTTP upgrade only. Never submit credentials or subscribe.
    key = base64.b64encode(secrets.token_bytes(16)).decode()
    message = (key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode()
    expected = base64.b64encode(hashlib.sha1(message, usedforsecurity=False).digest()).decode()

    def accepted(response):
        return (response.status == 101 and response.getheader("Upgrade", "").lower() == "websocket"
                and "upgrade" in [s.strip().lower() for s in response.getheader("Connection", "").split(",")]
                and response.getheader("Sec-WebSocket-Accept") == expected)
    return probe(url, context, base + "/api/v1/events", accepted, {
        "Connection": "Upgrade", "Upgrade": "websocket", "Sec-WebSocket-Version": "13",
        "Sec-WebSocket-Key": key,
    })


def read_gauges(response, results, args):
    if response.status != 200 or response.headers.get_content_type() != "text/plain":
        return False
    raw = response.read(65537)
    if len(raw) > 65536:
        return False
    gauges = {}
    for row in raw.decode().splitlines():
        parts = row.split()
        if len(parts) == 2 and parts[0].startswith("pwq_"):
            if parts[0] in gauges:
                return False
            gauges[parts[0]] = parts[1]
    results["listener"] = "ok" if gauges.get("pwq_event_listener_up") == "1" else "disconnected"
    results["traffic"] = "ok" if gauges.get("pwq_draining") == "0" else "draining_or_unknown"
    if args.require_bucket or gauges.get("pwq_media_probe_enabled") != "0":
        healthy = gauges.get("pwq_media_probe_enabled") == "1" and gauges.get("pwq_media_probe_up") == "1"
        results["bucket"] = "ok" if healthy else "missing_or_unhealthy"
    if args.require_sampler or "pwq_cluster_sample_up" in gauges:
        results["sampler"] = "ok" if gauges.get("pwq_cluster_sample_up") == "1" else "missing_or_unhealthy"
    return True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("origin", help="One HTTPS origin or numeric loopback HTTP endpoint")
    parser.add_argument("--base-path", default="", help="PWQ_BASE_PATH, e.g. /games/pwq")
    parser.add_argument("--ca", help="Optional trusted CA file for the HTTPS origin")
    parser.add_argument("--metrics-port", type=int, help="Check private metrics on 127.0.0.1")
    parser.add_argument("--require-bucket", action="store_true", help="Require the optional S3 identity check")
    parser.add_argument("--require-sampler", action="store_true", help="Require a fresh aggregate sample")
    args = parser.parse_args()
    base = args.base_path.removesuffix("/")
    if (len(base) > 512 or base in ("/health", "/ready")
            or not re.fullmatch(r"(?:/[a-zA-Z0-9_.~-]+)*", base)
            or any(segment in (".", "..") for segment in base.split("/"))):
        parser.error("Invalid PWQ base path.")
    try:
        url = origin_url(args.origin)
        context = ssl.create_default_context(cafile=args.ca) if url.scheme == "https" else None
    except (ValueError, OSError):
        parser.error("Expected a valid HTTPS origin and trusted CA, or a numeric HTTP loopback origin.")
    if args.ca and context is None:
        parser.error("Use --ca with HTTPS only.")
    if args.metrics_port is not None and not 1 <= args.metrics_port <= 65535:
        parser.error("Invalid metrics port.")
    if (args.require_bucket or args.require_sampler) and not args.metrics_port:
        parser.error("Use --metrics-port for private checks.")
    results = {
        "liveness": probe(url, context, "/health", lambda r: r.status == 204),
        "readiness": probe(url, context, "/ready", lambda r: r.status == 204),
        "authentication": probe(url, context, base + "/api/v1/workspaces", lambda r: r.status == 401),
        "metrics_private": probe(url, context, "/metrics", lambda r: r.status in (403, 404)),
        "websocket": websocket(url, context, base),
    }
    if args.metrics_port:
        local = origin_url(f"http://127.0.0.1:{args.metrics_port}")
        results["metrics"] = probe(local, None, "/metrics", lambda r: read_gauges(r, results, args))
    passed = all(value == "ok" for value in results.values())
    print(json.dumps({"passed": passed, "checks": results}, sort_keys=True))
    return 0 if passed else 1


if __name__ == "__main__":
    raise SystemExit(main())
