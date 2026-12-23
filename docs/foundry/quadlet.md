# Rootless Podman with Quadlet

Use a Linux host with rootless Podman, cgroup v2 and the [Quadlet systemd generator](https://docs.podman.io/en/latest/markdown/podman-systemd.unit.5.html). As the service account, download the unit below into the directory with your [private config.yaml](relay.md). Set `foundry_url` to an address reachable from Podman, such as `http://host.containers.internal:30000` if Foundry accepts connections on that interface.

The user mapping gives UID 65532 inside the container access to the owner’s private file. The host port is for a [local reverse proxy](relay.md#https-and-websockets).

[Download quill-relay.container](examples/quill-relay.container)

```ini
[Unit]
Description=Power Word Quill Foundry relay
Wants=network-online.target
After=network-online.target

[Container]
Image=ghcr.io/vechs/call-notes-relay:latest
ContainerName=quill-relay
UserNS=keep-id:uid=65532,gid=65532
User=65532:65532
ReadOnly=true
DropCapability=all
NoNewPrivileges=true
Volume=%h/.config/quill-relay/config.yaml:/config/config.yaml:ro,Z
PublishPort=127.0.0.1:8080:8080

[Service]
Restart=on-failure
RestartSec=10
TimeoutStartSec=300

[Install]
WantedBy=default.target
```

## Install and start

```sh
install -d -m 700 ~/.config/quill-relay ~/.config/containers/systemd
install -m 600 config.yaml ~/.config/quill-relay/config.yaml
install -m 644 quill-relay.container ~/.config/containers/systemd/quill-relay.container
systemctl --user daemon-reload
systemctl --user start quill-relay.service
systemctl --user status quill-relay.service
journalctl --user -u quill-relay.service -n 30
```

Quadlet processes `WantedBy=default.target` when it generates the service. If the service should survive logout and start at boot, have the host administrator enable lingering for this dedicated account with `loginctl enable-linger <account>`. Finish [pairing](pairing.md).

## Update between sessions

Replace the installed configuration or pull the chosen image with `podman pull ghcr.io/vechs/call-notes-relay:latest`. For a unit change, reinstall the unit and run `systemctl --user daemon-reload`. Restart with `systemctl --user restart quill-relay.service`. If the unit is missing, check the generator’s [dry-run diagnostics](https://docs.podman.io/en/latest/markdown/podman-systemd.unit.5.html#debugging-unit-files).
