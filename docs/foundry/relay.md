# Configure one relay per Foundry instance

The Foundry browser origin, private Foundry address and public relay URL serve different purposes. This example uses `https://foundry.example.org` for browser sessions, `http://foundry:30000` for the internal reachability check and `https://relay.example.org` for public HTTPS and WSS. Reserve a hostname for the relay and point it to your proxy.

## Create the private configuration

Download the template to a private directory **outside** the Foundry data directory and any source checkout. From that directory, run the following once. Keep the resulting key out of shell history, screenshots, Git and web-accessible directories.

```sh
umask 077
cp -n config.example.yaml config.yaml
openssl rand -hex 32
```

Replace the world ID and the placeholder in `config.yaml`. Quote the generated value. Repeat the command that generates the key for each additional world and append another mapping under `worlds`. Share each key only with that world’s GM.

[Download config.example.yaml](examples/config.example.yaml)

```yaml
foundry_origin: https://foundry.example.org
foundry_url: http://foundry:30000
listen: 127.0.0.1
port: 8080
auth_attempts_per_minute: 120
auth_global_per_minute: 600
trusted_proxies: []
worlds:
  - world: lantern-coast
    gm_secret: "replace-with-64-random-lowercase-hex-characters"
```

- `foundry_origin` is the exact browser origin of the Foundry site. Include any nonstandard port and omit the path and trailing slash.
- `foundry_url` must be reachable **from the relay**. Use the Foundry service name on a shared container network, a reachable host address such as `host.containers.internal` on Podman, or `http://localhost:30000` when sharing Foundry's network namespace. Inside a standalone container, localhost refers to the container itself. The relay checks reachability once when a GM authenticates. It sends no credentials or cookies, follows no redirects and never polls for events.
- Each `world` is a Foundry world ID (`game.world.id`). World IDs and GM keys must be unique. Keep only the entries you need. The old top-level `world` and `gm_secret` pair still works in place of `worlds`. Restart the relay after editing the configuration.

The four container guides use port 8080 and the image’s listener override. Native Python defaults to 8443 if the port is omitted. Assistant MCP runs independently on the desktop, normally at port 8800. See [rate limits and trusted proxies](operations.md) before changing the defaults.

## Choose the relay image

The [connector and relay workflow](https://github.com/vechs/power-word-quill-connector/actions/workflows/relay-image.yml) tests the runtime image and publishes `ghcr.io/vechs/call-notes-relay` for Linux AMD64 and ARM64. Native runners test each architecture before the workflow publishes the shared image tags. Docker and Podman select the matching platform automatically, including on Oracle Ampere instances. The image contains the relay and its dependencies. Supply the private configuration at runtime.

- Changes to the module, relay, packaging, tests or workflows on `main` publish `latest` after all required checks pass. To rebuild manually, run **Actions → PW: Quill (Connector and Relay) → Run workflow** on `main`.
- A Git tag such as `v0.2.5` publishes the corresponding image tag and leaves `latest` unchanged. The tag job reuses the two-platform `sha-<full Git commit ID>` image when available. Uploads retry twice on failure. For a fixed deployment use the multi-platform image digest. The older `v0.2.1` tag is AMD64-only.
- Pull requests run the tests without publishing. Only the publishing job has `packages: write`. It uses the repository's automatic `GITHUB_TOKEN`.

[GitHub defaults new packages to private](https://docs.github.com/en/packages/working-with-a-github-packages-registry/working-with-the-container-registry). To allow anonymous pulls, the owner can change the **package** visibility to public. For private pulls use `podman login ghcr.io` or `docker login ghcr.io` with a GitHub username and a classic personal access token with `read:packages` and access to the package. Keep registry credentials out of the relay config and Compose files.

## HTTPS and WebSockets

Use a trusted public **HTTPS** URL for both Foundry module settings and Power Word Quill. With both TLS paths omitted, the relay accepts HTTP and WS on its private listener. Keep that listener accessible only to the proxy. A [Caddy reverse proxy](https://caddyserver.com/docs/caddyfile/directives/reverse_proxy) on the host can use this Caddyfile.

```caddyfile
relay.example.org {
    reverse_proxy 127.0.0.1:8080
}
```

Any proxy supporting WebSocket upgrades can serve this endpoint. Preserve `Authorization`, `Origin`, `X-Call-Notes-Protocol`, `X-PWQ-Library` and `X-PWQ-Offline`, forward `/v1/*` and `/v2/library` after stripping any external path prefix and keep this API separate from interactive browser login. Avoid logging headers, request bodies and WebSocket data. Set appropriate request and connection limits.

For **direct TLS**, configure a trusted chain and key together. Paths are absolute or relative to `config.yaml`. Mount both files read-only when using a container, readable by the service user. Bind or publish the chosen port on the intended interface. Incomplete or unreadable certificate settings prevent startup.

```yaml
tls_certificate: fullchain.pem
tls_key: privkey.pem
```

Forward the desktop’s `X-Call-Notes-Protocol` header and its echo on the WebSocket upgrade. Review [Caddy’s WebSocket behaviour](https://caddyserver.com/docs/caddyfile/directives/reverse_proxy#streaming) before reloading during a call. Choose [Docker](docker.md), [Compose](compose.md), [Quadlet](quadlet.md) or [Kubernetes](kubernetes.md).

## Run directly with Python

From a [connector checkout](https://github.com/vechs/power-word-quill-connector), place the private configuration at `relay/config.yaml`. Use Python 3.11+ under a dedicated service account. The native listener defaults to loopback and uses port 8443 if `port` is omitted. The example explicitly selects 8080.

```sh
python3 -m venv .venv
.venv/bin/python -m pip install -r relay/requirements.txt
.venv/bin/python relay/server.py relay/config.yaml
```

After startup, [pair the module and desktop](pairing.md).

## Optional offline copies

The relay keeps no library content on disk by default. To allow [manual or automatic offline copies](index.md#reading-without-foundry), use a private directory on an encrypted local disk. The directory must be owned by the relay user, mode `0700`. Do not mount Foundry's data directory. The SQLite database stores readable copies and scoped registration verifiers. Keep it away from web roots, source control and shared volumes.

In the [Compose directory](compose.md#optional-offline-copies) run `mkdir -m 700 snapshots` as the service account. Add this top-level section to the relay’s private `config.yaml`.

```yaml
snapshots:
  path: /snapshots/library.sqlite3
  ttl_seconds: 86400
  max_pages: 128
  max_bytes: 8388608
```

In `relay/`, run `docker compose -f compose.yaml -f compose.snapshots.yaml up -d` or the equivalent Podman Compose command. For a native service use the actual absolute path and restart the relay. The default lifetime is one day, with a maximum of seven days. Use a single relay process per database.

The last two settings are optional in builds with automatic sync. They limit each user in each world to 128 copies and 8 MiB by default. Increase them up to 1,024 copies and 33,554,432 bytes (32 MiB) for larger collections. Lowering a limit can remove older copies at restart. The relay-wide caps are 4,096 copies and 128 MiB. Each document must fit in 512 KiB.

Changes suspend offline reads until the browser confirms which documents changed. The relay discards affected copies. Automatic sync can replace them after a fresh permission check. A full invalidation, an interrupted check or an observed revocation can clear all copies for that user and world. A relay cannot see changes while disconnected from Foundry. For immediate operator revocation, see the [snapshot administration guide](https://github.com/vechs/power-word-quill-connector/blob/main/SNAPSHOTS.md) in the connector package.
