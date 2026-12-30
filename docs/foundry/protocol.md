# Protocol and module distribution

These details apply to the [separate connector repository](https://github.com/vechs/power-word-quill-connector). Run packaging commands from its root.

## Protocol 1

- GM and player browsers use `POST /v1/ticket` with a bearer header and the configured Foundry Origin. The body includes integer `protocol: 1` with the world, role and user. The client verifies the returned protocol before opening its socket. An opaque one-use ticket expires after 15 seconds. The first frame on `/v1/module` consumes it, keeping credentials out of URLs.
- The GM’s authenticated socket sends the active roster, with each player's Foundry name, default character token and a user-specific SHA-256 verifier of `cn-v1:<world>:<userId>:<playerKey>`. Only the verifier is stored on the user's Foundry flag. The public relay URL is a world setting. A copied verifier cannot serve as a bearer token. The authenticated GM connection mirrors server-side registrations automatically.
- The desktop opens `wss://<relay>/v1/events` with `Authorization: Bearer <desktopKey>` and `X-Call-Notes-Protocol: 1` during the upgrade. Preserve the custom header in both directions. The client checks the echoed version before accepting data. Use a separate player token for every campaign. The relay matches the token against active world and user registrations. Unknown or ambiguous matches receive HTTP 403 and duplicate subscriptions receive 409. A registered player whose browser module is disconnected receives 502. If no GM is online the relay returns 503. The relay routes only the corresponding browser’s stream. Player publishers cannot broadcast to the table. The relay validates the narrow schema and never forwards a raw ChatMessage. A compromised publisher could fabricate messages in its own feed.
- A relay advertising `gmEvents: 1` accepts a separate `recorder` registration on the authenticated active GM socket. It uses the GM desktop verifier described below. Event and library grants are independent. The GM relay secret is never a desktop credential.
- When the relay advertises `rolls: 1`, the browser can supply a single public `d20` face from 1 through 20 alongside `total`. The relay forwards that optional field only to desktops requesting `X-PWQ-Rolls: 1`. Older clients still receive a plain description and total.
- For additive results, `X-PWQ-Dice: 1` alongside `X-PWQ-Rolls: 1` enables `dice: 1` in this recorder’s listening message. The optional event object `dice` requires `total`. Its `faces` array holds 2–16 [public results](https://foundryvtt.com/api/v14/interfaces/foundry.dice.DiceTermResult.html) in order. Each contains `sides` (2–20), `value` (1 through sides) and `state` (`kept`, `dropped` or `rerolled`). Only kept results contribute to the sum. An optional `keep` value (`highest` or `lowest`) requires a matching single kept d20 and a dropped d20. The connector checks evaluated [roll terms](https://foundryvtt.com/api/v14/classes/foundry.dice.Roll.html) locally. Unnegotiated receivers get no `dice` field.
- For optional die colours, a desktop also sends `X-PWQ-Die-Style: 1` with `X-PWQ-Rolls: 1`. The relay advertises `dieStyle: 1` in that recorder’s listening notification. Only a public event with `d20` can include a `dieStyle` object containing `body` and optionally `label` and `edge`, each an integer from 0 to 16777215 (packed RGB). The relay strips this object for older desktops.
- The desktop receives text frames like the following.

```json
{"id":"6VbcMqp1WdMr4kQ1","kind":"hero_point","user":"Alex","token":"Mara","text":"Reroll with Hero Point · 12 + 5 = 17","total":17,"d20":12}
```

## Protocol 2 document library

The desktop opens a separate WebSocket at `/v2/library` with the campaign desktop bearer token and `X-Call-Notes-Protocol: 2`. The relay must echo version 2. The desktop sends no browser Origin and follows no redirects. The active full GM uses a separate desktop verifier. The browser stays on the authenticated module socket and explicitly opts into library traffic. Credentials, requests, replies and private identifiers must stay out of logs.

Each connection has one outstanding request. The desktop sends `list`, `read` by full document UUID or GM-only `publish` with the proposed text, audience, target and revision. The paired module projects readable fields and checks access on each request. The relay limits desktop requests to 256 KiB and responses to 4 MiB. A full `invalidate` evicts the open page and schedules a new list. On a disconnection the client clears visible documents and never automatically retries a write.

The relay adds `rich: 1` to browser-bound read envelopes only. The request itself stays unchanged. An updated module may return structured `blocks` alongside the plain `text` of a journal or identified item, plus public item `details`. The relay validates block kinds, inline formatting, table sizes and link targets. No descriptions travel in list responses. Without the capability the module uses the original projection. Old modules ignore the capability. Oversized layouts fall back to plain text within the message limit.

With `sync1`, advertise `X-PWQ-Directory-Cursor: 1` for live world and pack continuation. A truncated response may include a single-use `next`. Repeat the request on that connection with the same pack and that `cursor`, omitting the revision. Replace previous grants. Restart on invalidation. In the browser, wait for `directory: 1` and opt in with `{"op":"list","cursor":1}`.

Add `X-PWQ-Book-Pages: 1` alongside `X-PWQ-Documents: 1` for paged compendium journals. A live book with more than 64 readable pages or over 262,144 UTF-16 source units can return `page`, `pageName` and `pageCount`. Read the same UUID with a one-based `page`. Discard the selection on revision or access changes. Keep single pages out of whole-book imports.

A live desktop can also send `X-PWQ-Documents: 1` on upgrade. The relay adds `layout: 1` to live read envelopes for that client. The optional response fields include actor `details` for the owner or active GM, pack journal `pages` as ordered heading indexes, and a base64 PNG `map` for the active GM only. The client decodes a static image of at most 512 KiB and 2048 × 2048 pixels and strips metadata before use. These fields are excluded from snapshots. Invalid pack details are discarded without closing the event stream.

Desktop scene browsing also advertises `X-PWQ-Scene-Levels: 1`. The relay sends `levels: 1` only on live GM scene reads with layout support. The browser can return `levels` (at most 64 IDs and names) and the current `level`. A subsequent `read` with an explicit `level` must return that ID. Each request uses Foundry’s current level permissions and loads one thumbnail. Player reads and offline copies never include level metadata or artwork.

The browser observes document updates only while a desktop reader is attached. It batches player map visibility checks and reuses revision hashes for unchanged read-only data. It rechecks access for every list and read. A managed handout always gets a fresh revision check before publication.

The desktop requests incremental updates with `X-PWQ-Library: sync1`. An upgraded relay adds `sync: 1` to browser-bound envelopes. A `list` reply with a sequence and pack directory enables the new commands. Without negotiation the original request and response formats still work.

- A scoped `invalidate` with `delta: true` prompts `sync` with the last sequence as `since`. Apply one consecutive `delta` with disjoint `remove` and `upsert` lists. Missing history, uncertain visibility, truncation or permission changes require a full list. Each connection starts fresh.
- `pack` requests one permitted [Foundry pack index](https://foundryvtt.com/api/v14/classes/foundry.documents.collections.CompendiumCollection.html#getindex). The desktop keeps up to 16 indexes in `.callnotes/.foundry-packs.sqlite3`, scoped to registration, world, user and GM status. Each includes names, UUIDs and projected metadata. Delete the file with PWQ closed to clear it. A cached entry is usable only after live confirmation of its SHA-256 revision. A `read` loads the selected document and rechecks visibility. Neither document bodies nor access tokens go into this cache.
- When configured, the relay advertises `snapshots: true`. A `snapshot` request triggers another live read. A separate connection with both `X-PWQ-Library: sync1` and `X-PWQ-Offline: 1` accepts only `list`, `read` and `clear`. The desktop requires an offline list and expiry before displaying any saved pages. See [retention and revocation](relay.md#optional-offline-copies).
- A sequenced live list with `autoSync: true` enables [automatic copies](index.md#reading-without-foundry). The opted-in desktop sends `autosync` with selected pack IDs. The relay returns a `plan` with available revisions, expiries, reserved slots and limits. A background `pack` request with `snapshot: true` checks the selected index without changing the open pack. Each automatic `snapshot` carries the directory UUID and revision. The relay compares them against the current directory and the new browser read before saving. No desktop-supplied document body can be saved through this path.

Standard journals omit `subtype`. For [enhanced descriptions](index.md#standard-and-enhanced-journals), the list and read operations carry the same `subtype` from `journalentry`, `person`, `place`, `poi`, `organization`, `quest` or `event`. These records cannot be managed handouts and have empty secret and audience fields. The module reads supported types without changing Foundry flags.

Device-local `.callnotes/.foundry-links.json` stores private link UUIDs and managed page revisions scoped by registration, world and user. It contains no page bodies. A GM’s explicit Notebook copy is stored separately.

Run `python tests/foundry/relay.py` from the desktop checkout with the relay test dependencies, Rust and OpenSSL available. Set `PWQ_CONNECTOR_DIR` to use a companion checkout outside `FoundryVTT/`. The loopback tests use a temporary certificate and synthetic messages for both transports.

## Publish a new version

1. Increase `version` in `module/module.json` and push the tested commit to `main`. Wait for the [connector and relay workflow](https://github.com/vechs/power-word-quill-connector/actions/workflows/relay-image.yml) to pass and publish the branch image.
2. Tag that exact commit with the matching `vX.Y.Z` and push the tag. The tag run rechecks the module, packaging, TLS relay, connector-to-relay integration and both native Linux images. A failed check blocks both publishers.
3. The workflow checks the tag and manifest, publishes the versioned AMD64 and ARM64 relay image and verifies the registry index. Only then can it promote the tested `module.json` and `power-word-quill-connector-X.Y.Z.zip` together on GitHub. The stable installer follows the latest release. Keep unrelated releases out of Latest.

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
