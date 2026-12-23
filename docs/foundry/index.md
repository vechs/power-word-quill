# Foundry VTT 14

The optional [power-word-quill-connector](https://github.com/vechs/power-word-quill-connector) adds public chat, dice rolls and supported system events to the transcript. The module runs in Foundry. The relay is a separate service that forwards live events to the right recorder. Your group hosts the relay. GitHub hosts the installer.

[![Foundry timeline. A public Perception check and Hero Point reroll appear between lines of dialogue.](../images/foundry.png)](../images/foundry.png)

## Choose your role

| Role | First session | Each game |
| --- | --- | --- |
| Host | [Configure the relay and HTTPS](relay.md), then choose one deployment below | Check the service and proxy |
| Active GM | [Install and enable the module](pairing.md) and enter the world key | Sign into the world and keep the tab open |
| Player | [Register a campaign token](pairing.md#connect-the-table) in your own browser | Start a transcript, choose **Connect Foundry**, keep your player tab open |

## Choose one deployment

- [Docker run](docker.md) for a standalone container on a Linux host.
- [Compose](compose.md) for a repeatable Docker or Podman installation with Caddy.
- [Quadlet](quadlet.md) for a rootless Podman service managed by systemd.
- [Kubernetes](kubernetes.md) for an existing cluster with an HTTPS Ingress.
- [Python](relay.md#run-directly-with-python) for a native service or local development.

## Verify the first connection

With the GM and a registered player online, start a test recording and connect Foundry. Send a harmless public text message from the player with chat enabled in both filters. Confirm one timestamped Foundry row appears and that its play button seeks to the right audio. Disconnect Foundry and check that subsequent messages stay out of the timeline. There is no backfill.

[Event visibility and filters](events.md) · [Connection diagnostics](operations.md) · [Wire protocol and packaging](protocol.md)
