# Docker Compose and Podman Compose

Use the [connector repository](https://github.com/vechs/power-word-quill-connector) or its relay archive. In the directory containing `relay/compose.yaml` place the [private configuration](relay.md) beside it as `config.yaml`. Run only the block for your runtime.

The [Compose file](https://github.com/vechs/power-word-quill-connector/blob/main/relay/compose.yaml) defaults to the published relay. It mounts `relay/config.yaml` read-only, restarts the relay unless stopped and checks that the listener accepts connections. The health check works with no GM online. Keep `port: 8080` in the config and omit both TLS paths. Leave certificates and the public HTTPS endpoint with Caddy.

Create and edit the config **before** starting Compose. Set `foundry_url` to a reachable address from the container. For Foundry on the host, try `http://host.containers.internal:30000` with Podman or `http://host.docker.internal:30000` with Docker. On Linux Docker you may need [an extra host mapping](https://docs.docker.com/compose/how-tos/networking/#custom-dns-with-extra_hosts) under `call-notes-relay`. Foundry must accept connections on that private interface.

From `relay/`, use the commands for your runtime. For an image-only deployment without a checkout, [download compose.yaml](examples/compose.yaml) beside your private `config.yaml` and run the same commands from that directory. Both examples assume the current non-root user owns the private config file. Save the corresponding variable in `relay/.env` for subsequent deployments if desired.

## Rootless Podman Compose

```sh
export RELAY_USERNS=keep-id:uid=65532,gid=65532
podman compose pull
podman compose up -d --no-build
```

## Docker Compose on Linux

```sh
export RELAY_USER="$(id -u):$(id -g)"
docker compose pull
docker compose up -d --no-build
```

## Optional offline copies

Use a relay build with [snapshot support](relay.md#optional-offline-copies). For an image-only deployment, download [compose.snapshots.yaml](examples/compose.snapshots.yaml) beside `compose.yaml`. Follow the storage setup instructions and use both `-f compose.yaml -f compose.snapshots.yaml` options for every Compose command. Keep the same user mapping so the relay can open its private directory.

## Updates and proxy networking

Set only the variable for your runtime. In `.env` use literal values such as `RELAY_USER=1000:1000`. The image defaults to UID and GID 65532. The configuration and `.env` are excluded from the build context and distribution ZIP.

To pin a release, set `RELAY_IMAGE=ghcr.io/vechs/call-notes-relay@sha256:<digest>` in `relay/.env`. For a local build from the full checkout, set `RELAY_IMAGE=localhost/call-notes-relay:local` and run `podman compose up -d --build` or `docker compose up -d --build` from the source tree or extracted ZIP. Skip the pull for local builds.

- **Host Caddy** — use the [host Caddyfile](relay.md#https-and-websockets). Only `127.0.0.1:8080` is published. To use another host port, set `RELAY_PORT` before starting Compose and update the Caddy upstream to match.
- **Containerized Caddy** — remove the `ports` block and add the following top-level block to `compose.yaml`, replacing `caddy_private` with the [existing private network](https://docs.docker.com/compose/how-tos/networking/) shared with Caddy. Use `reverse_proxy call-notes-relay:8080` in Caddy. If Foundry also shares that network, use its service name for `foundry_url`.

```yaml
networks:
  default:
    external: true
    name: caddy_private
```

Check status with `podman compose ps` or `docker compose ps`. After replacing the mounted config, run `podman compose up -d --force-recreate` or `docker compose up -d --force-recreate` so the mount points to the new file. This disconnects active sessions, so schedule changes between games.

For Linux Docker with Foundry on the host, merge this setting into the existing service if the host alias is missing.

```yaml
services:
  call-notes-relay:
    extra_hosts:
      - "host.docker.internal:host-gateway"
```

Run `docker compose config --quiet` to check the resolved Compose file. Then [verify the connection](index.md#verify-the-first-connection).
