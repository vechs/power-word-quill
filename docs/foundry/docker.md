# Docker run on Linux

Start in the directory containing your [private config.yaml](relay.md). Run Docker as its non-root owner on a standard Linux Docker installation. This example reaches Foundry on the host through `http://host.docker.internal:30000`. Set that as `foundry_url` and ensure Foundry listens on a private address reachable from the bridge. A service bound only to host loopback is unreachable through this mapping.

```sh
test -s "$PWD/config.yaml" &&
docker run -d --name quill-relay --restart unless-stopped \
  --read-only --cap-drop ALL --security-opt no-new-privileges=true \
  --user "$(id -u):$(id -g)" \
  --add-host host.docker.internal:host-gateway \
  -v "$PWD/config.yaml:/config/config.yaml:ro,Z" \
  -p 127.0.0.1:8080:8080 ghcr.io/vechs/call-notes-relay:latest

docker logs --tail 30 quill-relay
```

The [bind mount](https://docs.docker.com/engine/storage/bind-mounts/) is read-only. The `Z` flag requests a private SELinux label for the dedicated file. If Foundry is another container, use its service name on a shared user-defined network with `--network` and omit the host mapping. If Caddy shares that network too, omit the published port and use `reverse_proxy quill-relay:8080`.

## Rootless Podman

Use the following alternative from the same directory. For Foundry on the host, set `foundry_url` to a reachable address such as `http://host.containers.internal:30000`.

```sh
test -s "$PWD/config.yaml" &&
podman run -d --name quill-relay \
  --read-only --cap-drop=all --security-opt=no-new-privileges \
  --userns=keep-id:uid=65532,gid=65532 \
  -v "$PWD/config.yaml:/config/config.yaml:ro,Z" \
  -p 127.0.0.1:8080:8080 ghcr.io/vechs/call-notes-relay:latest
podman logs --tail 30 quill-relay
```

For a persistent user service, see [Quadlet](quadlet.md). Finish [HTTPS setup](relay.md#https-and-websockets) and [pair the world](pairing.md). Between sessions, pull your desired image, stop and remove only this container and repeat the run command to pick up a new image or replaced file. Keep the private config.
