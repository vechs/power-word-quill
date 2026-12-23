# Protocol and module distribution

These details apply to the [separate connector repository](https://github.com/vechs/power-word-quill-connector). Run packaging commands from its root.

## Protocol 1

- GM and player browsers use `POST /v1/ticket` with a bearer header and the configured Foundry Origin. The body includes integer `protocol: 1` with the world, role and user. The client verifies the returned protocol before opening its socket. An opaque one-use ticket expires after 15 seconds. The first frame on `/v1/module` consumes it, keeping credentials out of URLs.
- The GM’s authenticated socket sends the active roster, with each player's Foundry name, default character token and a user-specific SHA-256 verifier of `cn-v1:<world>:<userId>:<playerKey>`. Only the verifier is stored on the user's Foundry flag. The public relay URL is a world setting. A copied verifier cannot serve as a bearer token. The authenticated GM connection mirrors server-side registrations automatically.
- The desktop opens `wss://<relay>/v1/events` with `Authorization: Bearer <playerKey>` and `X-Call-Notes-Protocol: 1` during the upgrade. Preserve the custom header in both directions. The client checks the echoed version before accepting data. Use a separate player token for every campaign. The relay matches the token against active world and user registrations. Unknown or ambiguous matches receive HTTP 403 and duplicate subscriptions receive 409. A registered player whose browser module is disconnected receives 502. If no GM is online the relay returns 503. The relay routes only the corresponding player's stream. Player publishers cannot broadcast to the table. The relay validates the narrow schema and never forwards a raw ChatMessage. A compromised publisher could fabricate messages in its own feed.
- The desktop receives text frames like the following.

```json
{"id":"6VbcMqp1WdMr4kQ1","kind":"hero_point","user":"Alex","token":"Mara","text":"Reroll with Hero Point · 17","total":17}
```

## Publish a new version

1. Increase `version` in `module/module.json` and push the tested commit to `main`. The [module workflow](https://github.com/vechs/power-word-quill-connector/actions/workflows/module-release.yml) checks changes on pull requests and on `main`.
2. Wait for both the module tests and the relay image publication on `main` to pass. Tag that commit with the matching `vX.Y.Z` and push the tag. For example, for version `0.2.4` run `git tag v0.2.4` and `git push origin v0.2.4`. The tag also publishes the corresponding relay image.
3. The workflow tests and packages the connector, checks the version and publishes the GitHub Release with both `module.json` and `power-word-quill-connector-X.Y.Z.zip`. The stable URL follows GitHub’s Latest release, so keep unrelated releases out of Latest. No personal token is needed.

To inspect the installer locally, derive the tag from the checked-out source.

```sh
version=$(python3 -c 'import json; print(json.load(open("module/module.json"))["version"])')
python3 package.py --github-tag "v$version"
```

Only `module-release/module.json` and the matching `power-word-quill-connector-X.Y.Z.zip` are release assets. Older versioned ZIPs can remain in the output directory. The stable manifest changes when a GitHub Release becomes Latest. The GitHub-generated source archives are unsuitable for Foundry installation.

## Optional self-hosting

On the host, from the companion checkout or the extracted relay ZIP, generate release files for a directory on your HTTPS server. Replace the example hostname with your own.

```sh
python3 package.py --module-base-url https://relay.example.org/connector
```

Publish only the contents of `module-release/` to a dedicated directory such as `/srv/power-word-quill-connector/` readable by Caddy. For containerized Caddy, mount that public directory read-only in Caddy. Keep the configuration, private keys and relay sources outside this directory. Packaging creates files locally and performs no uploads. To use the same host for the relay and installer, use this Caddyfile in place of the proxy-only example.

```caddyfile
relay.example.org {
    handle_path /connector/* {
        root * /srv/power-word-quill-connector
        file_server
    }
    handle {
        reverse_proxy 127.0.0.1:8080
    }
}
```

In [Foundry Setup](https://foundryvtt.com/article/modules/) open **Add-on Modules → Install Module**. Paste `https://relay.example.org/connector/module.json` into **Manifest URL** and install. Use the relay base URL without `/connector` when pairing. For subsequent releases, increment the version in `module/module.json`, regenerate and publish the versioned ZIP before replacing the stable [manifest](https://foundryvtt.com/article/module-development/). The installer ZIP has the manifest at its root and embeds the same update URLs.

For manual installation, run `python3 package.py` and extract `power-word-quill-connector.zip` into `Data/modules/`. This archive includes the enclosing module directory. Check that `Data/modules/power-word-quill-connector/module.json` exists, then restart Foundry.

For installation from the official release see [Install and pair](pairing.md).
