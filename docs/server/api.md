# Server development

The server and worker are separate Rust 1.100 builds with independent Cargo lockfiles. This keeps server dependencies and PostgreSQL out of the desktop, mobile and WebAssembly builds. Run the following from the repository root with PostgreSQL binaries including `initdb` and `pg_ctl` on the path. Use an unprivileged account. The integration tests start isolated databases and use synthetic data.

```sh
export CARGO_TARGET_DIR="$PWD/target/server"
for component in quill_server quill_worker; do
  manifest="crates/$component/Cargo.toml"
  cargo build --locked --manifest-path "$manifest"
  cargo test --locked --manifest-path "$manifest"
  cargo clippy --locked --all-targets --manifest-path "$manifest" -- -D warnings
done
export PATH="$CARGO_TARGET_DIR/debug:$PATH"
python3 tests/server/signin.py  # Requires the Python cryptography package
python3 tests/server/library.py
python3 tests/server/media.py
python3 tests/server/consistency.py
node --test tests/web/*.test.mjs tests/server/*.test.mjs
```

See [desktop integration testing](desktop.md#test-with-a-disposable-server) and the [worker fixture](media.md#test-in-isolation) for optional checks. Apply new database migrations in order inside the server startup transaction. Keep existing migrations immutable.

## HTTP interface

Use the same HTTPS origin for the browser and API. The version prefix is `/api/v1`. `GET /health` outside the prefix is a process health check. Use JSON request bodies and send credentials as `Authorization: Bearer <token>`. Never put a token in a URL. Login sessions expire after 12 hours. Device tokens expire after 180 days and cannot administer accounts or issue independent tokens. A QR approval creates a dependent desktop credential whose expiry and revocation follow the parent.

| Routes relative to the prefix | Purpose |
| --- | --- |
| `POST /login`, `POST /register`, `POST /logout` | Password login, invited registration and revocation of the current login |
| `POST /native/password` | Exchange username, password and platform for an app credential |
| `POST /native/qr`, `/native/approve`, `/native/exchange` | Create a short-lived request, approve with a device, redeem QR or browser grants with the original verifier |
| `/oauth/providers`, `/oauth/link/{provider}` | Browser account controls for [linked providers](signin.md) |
| `/oauth/choose`, `/oauth/start/{provider}`, `/oauth/callback/{provider}` | System browser sign-in and provider callbacks |
| `/devices`, `/devices/{id}` | List or create a token, revoke a device |
| `/workspaces`, `POST /join` | List or create workspaces, accept an invitation |
| `/workspaces/{w}/invitations`, `/workspaces/{w}/members` | Create or expire invitations, list members and remove a member by ID |
| `GET /workspaces/{w}/catalog` | Scope-filtered session summaries and revision identifiers |
| `PUT /workspaces/{w}/publish` | Owner submits a snapshot or replaces a range of rows |
| `/workspaces/{w}/sessions/{c}/{s}` | Fetch the session or withdraw it with DELETE and a base revision |
| `POST /workspaces/{w}/sessions/{c}/{s}/edit` | Update existing rows by ID |
| `/workspaces/{w}/campaigns/{c}/materials` | List visible items, PUT or DELETE by item ID |
| `GET /workspaces/{w}/campaigns/{c}/materials/{id}/image?base={version}` | Read a visible handout’s PNG as a base64 JSON string after checking access and revision |
| `PUT /workspaces/{w}/campaigns/{c}/materials/{id}/unshare` | Author sends `{"base":version}` to withdraw access without changing cited sources |
| `GET /workspaces/{w}/campaigns/{c}/materials/{id}/discussion?base={version}&after={seq}` | Read up to 50 comments, reply links and the current reaction counts |
| `PUT /workspaces/{w}/campaigns/{c}/materials/{id}/discussion/comments/{comment_id}` | Post a comment or a reply with a client-generated UUID |
| `PUT /workspaces/{w}/campaigns/{c}/materials/{id}/discussion/reactions` | Set or remove one of your emoji reactions |
| `/workspaces/{w}/sessions/{c}/{s}/audio`, `/workspaces/{w}/sessions/{c}/{s}/jobs` | [Track uploads, range playback and requests](media.md) |

Connect to `/api/v1/events` over WSS. Send a first JSON message containing `token` and `wid` within five seconds. Treat change notifications as hints. Refetch the authorised catalogue after a notification or reconnect. The server does not stream private payloads on the event channel.

Publish and edit requests include a base version and a fresh operation UUID. Retry an identical request with its original ID. On HTTP 409, fetch the latest state before reconciling. A publish can provide `prefix` and `suffix` counts of unchanged rows plus replacement `lines`. Server revisions retain operations. The desktop still owns the local journal, public feed ordering and playback offsets. The executable examples in `tests/server/library.py` cover retries, competing writes, invitations and isolation.


## Campaign materials

A material write uses `base: 0` on creation and the current material version on updates. All types can stand alone. For a transcript citation, supply both `session` and `line` along with the published `source_version` to detect changes. The server looks up the timestamp. Optional knowledge categories are `Session`, `Character`, `Monster`, `Lore`, `Location`, `Faction`, `Item`, `Quest` and `Event` (Timeline). Claims default to unverified.

An optional handout `png` is base64 with limits of 512 KiB decoded and 2048 pixels per side. Omit it to retain the current image or send an empty string to clear it. Lists return `has_image` only. Readers must validate the image before rendering it.

### Discussion

Readers can view a discussion whenever they have access to its material. Players, editors, GMs and owners can post. The server checks the current membership, campaign, material audience and exact material version in the same transaction. All requests require the material version as `base`. HTTP 409 means the material changed or a comment ID was reused with different content. Reload and review the current audience before retrying.

Start at `after=0` (the default). The response contains `comments` in ascending sequence order, `total`, `more` and `reactions`. Each comment has `id`, `seq`, `author`, `created_at`, `text`, and nullable `reply_to` and `reply_to_seq`. Use the final `seq` as the next page's `after` value. Each reaction has `emoji`, `count` and `mine`. Absent reactions have count zero.

Send a comment with `{"base":3,"text":"Who drew this map?"}`. To reply, include the parent comment UUID as `reply_to`. Parents must belong to the same material. Text must be nonblank and fit in 4,096 UTF-8 bytes. Retry a lost response using the same comment UUID and payload.

Send a reaction with `{"base":3,"emoji":"👍","active":true}`. Use `false` to withdraw it. The supported emoji are 👍 ❤️ 😂 😮 😢 🎉 👀 🔥. Each account can react once per emoji on a material.

Both writes return `{"ok":true,"version":3}` for a material at version 3. Discussion activity leaves this version unchanged. Visibility changes, changes to the selected recipient set and deletion clear the discussion. Reordering the same recipients or editing the material text preserves it. Warn authors about losing discussions before changing audiences.

Deletion keeps the last material version keyed by workspace, campaign and material UUID. Sharing the same local UUID again advances that version so a delayed reply cannot enter the new discussion. Always read the returned version after creating a material.
