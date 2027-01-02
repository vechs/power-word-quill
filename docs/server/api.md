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
python3 tests/server/lifecycle.py  # Same package, temporary loopback CA
python3 tests/server/smoke.py  # Same package, temporary HTTPS gateway
python3 tests/server/library.py
python3 tests/server/public_handouts.py --browser  # Node, Chromium, Firefox and geckodriver
python3 tests/server/accounts.py
python3 tests/server/invitations.py
python3 tests/server/invitation_mail.py  # Disposable SMTP sink, reset and MFA replay checks
python3 tests/server/operations.py  # Local operator commands against a temporary database
python3 tests/server/access.py
python3 tests/server/pf2e_cache.py
python3 tests/server/wizard_mcp.py
python3 tests/server/wizard.py  # Two replicas, campaign grants and plan checks
python3 tests/server/replicas.py  # Requires Node.js 22+ and psql
python3 tests/server/cluster_metrics.py --lint  # Drop --lint if promtool is unavailable
python3 tests/server/failover.py  # Requires pg_basebackup and psql
python3 tests/server/media.py  # Includes the editor client, requires Node.js 24
python3 tests/server/worker.py --slow  # Stalled transfers and lease cancellation
python3 tests/server/microphone.py
node tests/server/accounts-browser.mjs
node tests/server/profile-browser.mjs
node tests/server/controls-browser.mjs
node tests/server/jobs-browser.mjs --locales  # Queue, controls and revoked grants in all seven languages
node tests/server/notebook-browser.mjs  # Disposable Chrome profile, synthetic drafts
node tests/server/microphone-browser.mjs  # Disposable Chrome profile, mocked microphone
python3 tests/server/consistency.py
python3 tests/server/shared_media.py  # Requires curl with AWS SigV4, pg_dump and pg_restore
# Optional checks with a local weed or minio binary on PATH
python3 tests/server/shared_media.py --seaweedfs
python3 tests/server/shared_media.py --minio
python3 tests/server/recovery.py  # Requires pg_dump and pg_restore
python3 tests/server/upgrade.py  # Interrupt startup and retry on two replicas
python3 tests/server/deployment.py  # Requires PyYAML
python3 tests/server/monitoring.py  # Requires PyYAML and promtool
node --test tests/web/*.test.mjs tests/server/*.test.mjs
```

See [desktop integration testing](desktop.md#test-with-a-disposable-server) and the [worker fixture](media.md#test-in-isolation) for optional checks. Apply new database migrations in order inside the server startup transaction. Keep existing migrations immutable.

## Versioned recording recovery test

The `shared_media.py` fixture runs two server replicas against PostgreSQL and a synthetic S3 endpoint. To exercise a real S3 service, choose `--seaweedfs` (tested with `weed mini` 4.55) or `--minio`. These options run the installed binary on loopback with temporary data and fresh credentials. The fixture ignores external S3 settings and removes the test data when it exits.

Before backup, the fixture uses the [rollout check](monitoring.md#check-a-rollout) with `--require-bucket` against a replica. It compares the private bucket reading with readiness and liveness before, during and after a mismatched marker.

With both replicas stopped, the fixture records the latest object versions and takes a database dump. It then retires an interrupted upload in the original bucket and verifies that a second cleanup leaves a single delete marker. It restores the database and matching object versions into separate destinations. The audit must reject a missing marker, a missing chunk and a same-length damaged chunk. The final checks play back the completed recording and resume the original upload. Repeat a [recovery drill](deploy.md) with your own provider’s retention and permission policies before relying on a backup.

## Multi-device lifecycle test

The `lifecycle.py` fixture runs a private HTTPS origin with two server processes sharing a disposable database and media folder. It creates its own test certificate without modifying system trust. Requests alternate between processes, including during mobile approval of a desktop login. Three API clients race to correct the same row. The fixture checks that only one change lands, a retry is idempotent, an interrupted upload resumes, role changes take effect, revoking the phone also revokes its delegated desktop login, and campaign deletion and logout block later reads.

This exercises the browser, Android and desktop **protocols**. For a device test, join the same synthetic campaign on all three clients. Open one session on the phone, disconnect its network and revoke it from the browser. Check that the cached copy remains readable while offline and that reconnecting and refreshing removes server access. Confirm the delegated desktop can no longer refresh. Check pre-existing local archives independently. They remain under their owner's control.

## HTTP interface

A session GET with `?version_only=true` returns only the numeric version after the usual access checks. The server editor checks this stamp every 30 seconds while visible and when returning online or to the foreground. An open draft, review, attached recording or active confidence overlay pauses automatic replacement. Standalone files and desktop shares do not poll.

Every PWQ Server, including a standalone demo, serves `GET {base}/compatibility.json` without a sign-in. For example, use `https://table.example/compatibility.json` at the root or `https://table.example/games/pwq/compatibility.json` with `PWQ_BASE_PATH=/games/pwq`. Forward this path through any reverse proxy without a login redirect. The regular server also retains `GET {base}/api/v1/compatibility.json` as an alias.

Schema 1 reports the server’s supported API majors, the desktop and Android requirements for the same build, and the relevant relay routes and connector capabilities. Untagged images can report a Git revision with a null release. The response contains no account, campaign or installed device inventory. API responses advertise supported majors in `PWQ-API-Versions`.

Read the configured relay’s own `/compatibility.json` for the relay build. A shared relay can return a null connector version. Use the authorised wizard socket’s `ready` message for the live world's capabilities. Never treat public discovery as permission to publish.

Use the same HTTPS origin for the browser and API. The version prefix is `/api/v1` relative to the [configured base path](deploy.md#hosting-under-a-subpath). `GET /health` outside the prefix is a process health check. `GET /ready` checks the database listener, writer and migration markers alongside drain state and the optional shared media probe. See [health probes and monitoring](deploy.md#health-probes-and-monitoring) for the separate opt-in metrics listener. Use JSON request bodies and send credentials as `Authorization: Bearer <token>`. Never put a token in a URL. Login sessions expire after 12 hours. Device tokens expire after 180 days and cannot administer accounts or issue independent tokens. QR approval creates a dependent desktop or browser credential. Revoking the parent revokes the dependent credential.

| Routes relative to the prefix | Purpose |
| --- | --- |
| `GET /registration` | Public `require_invitation` flag (assume true when absent). Optional `recovery` and `factor` flags indicate configured SMTP and authenticator setup. |
| `POST /login`, `POST /register`, `POST /logout` | Password login, [registration](deploy.md#registration-policy) and current login revocation. Registration without a code creates no membership. A valid code is redeemed atomically by default. Browser registration adds `defer_join: true` to reserve the code for this account without joining. |
| `GET /browser/providers`, `POST /browser/oauth/{provider}` | List enabled providers and initiate a linked browser login with a verifier challenge. The provider callback returns a single-use browser grant. |
| `POST /browser/qr`, `POST /browser/exchange` | Submit a challenge and browser origin to get a QR matrix. Exchange the approved request ID or OAuth grant using the original verifier. Browser and native exchanges are separate. |
| `POST /native/password` | Exchange username, password and platform for an app credential |
| `POST /native/qr`, `/native/approve`, `/native/exchange` | Create a short-lived request, approve with a device, redeem QR or browser grants with the original verifier |
| `/oauth/providers`, `/oauth/link/{provider}` | Browser account controls for [linked providers](signin.md) |
| `/oauth/choose`, `/oauth/start/{provider}`, `/oauth/callback/{provider}` | System browser sign-in and provider callbacks |
| `/devices`, `/devices/{id}` | List or create a token, revoke a device. The browser list includes `kind` (browser, device or qr), `created`, `expires`, `current` and the approving device ID in `approved_by` for QR sessions. |
| `GET /account` | Authenticated account name and ID, plus only this session’s display reference (first eight UUID characters), expiry and QR delegation flag. The display reference does not authorise requests. |
| `GET /account/settings`, `PUT /account/settings` | Read the username, display name, default sharing and version. Submit `base`, `display_name` and `default_visibility` (`private`, `selected`, `campaign` or `gm`). A stale version returns 409. Document permissions are checked separately. |
| `GET /account/email`, `POST /account/email` | Browser login only. Read your contact address or submit `current` (password) and `email` (empty to clear). Success returns 204. |
| `POST /account/email/request`, `POST /account/email/verify` | Send a verification code to your saved address, then submit `code`. Saving an address clears verification. |
| `POST /recovery`, `POST /recovery/reset` | Request with `username` (204 even if unknown). Send `code` and `replacement` within 15 minutes to reset the password and revoke devices. |
| `GET /account/factor`, `POST /account/factor` | Read authenticator status. With `current` password, start a ten-minute enrolment and privately retain the returned `setup` key and `recovery` codes. |
| `POST /account/factor/confirm`, `POST /account/factor/disable` | Supply `current` and `factor` to confirm setup or disable protection. Both actions revoke other devices. |
| `GET /account/activity` | Browser login only. Up to 50 completed security events for this account in reverse order, with only `at` and `action`. |
| `POST /account/logout-others` | Browser sends the password in `current`. Returns 204 after revoking other sessions. The bearer token identifies the only session to keep. |
| `POST /account/password` | Browser login sends `current` and `replacement`. Success revokes all sessions and returns 204 |
| `/workspaces`, `POST /join` | List or create workspaces, accept an invitation. A new workspace response includes the assigned `operator_limit` in bytes or `null`. |
| `POST /join/preview`, `POST /join/decline` | Use the same `{"invitation":"…"}` body as `POST /join`. Preview leaves membership unchanged. Decline consumes the code without granting access. Browser QR sessions can answer invitations. |
| `/workspaces/{w}/invitations` | POST returns the one-time code and an independent management ID. The browser formats the link as `/#invite=<code>` on its own origin. GET returns up to 50 unused workspace codes by ID without secrets. Pass `campaign_id` to list only that campaign and `after` with the last ID to page. DELETE expires all scopes for a workspace owner. |
| `GET /workspaces/{w}/invitation-summary` | Workspace owner previews the pending count and revision across all scopes. Submit `DELETE /workspaces/{w}/invitations?revision={revision}` to expire that exact set. A change returns 409 without expiring any links. |
| `DELETE /workspaces/{w}/invitations/{id}` | Revoke one pending invitation. Include `campaign_id` for a campaign invitation. The caller must own that exact scope. Already used or expired invitations return 404. |
| `/workspaces/{w}/members` | List members and remove a member by ID |
| `PATCH /workspaces/{w}/members/{id}` | Browser owner sends `expected_role`, unchanged `campaign_id` or null, and `role`. [Transferring the workspace](#transfer-a-workspace) requires the campaign list and `TRANSFER` confirmation. A stale role or scope returns 409 |
| `GET` or `PUT /workspaces/{w}/usage` | Owner-only [recording limits](media.md#workspace-recording-limits). Send `expected` and `bytes` as nonnegative integer bytes or null for unlimited |
| `GET /workspaces/{w}/role-hints` | Owner-only [SSO role suggestions](signin.md#suggest-roles-from-single-sign-on). Include the suggestion ID as `suggestion` on the member update for a checked approval |
| `GET /workspaces/{w}/audit` | Owner-only recent activity. Use `?before={id}` for the next page of 50 |
| `GET /workspaces/{w}/campaigns` | List permitted campaign IDs and names, including campaigns without sessions, without loading transcript or track metadata |
| `POST /workspaces/{w}/campaigns` | Workspace owner with a browser login sends `{"name":"Crossing"}` (1–160 UTF-8 bytes after trimming). Returns `id` and `name`. Use this campaign ID for invitations, materials and publication. |
| `GET /workspaces/{w}/campaigns/{c}/vtt` | Read the current campaign binding. The provider is `foundry`, `owlbear` or `none`. Only a visible live relay sets `configured` to true. Hidden presets cannot be distinguished from absent ones by the provider field. |
| `PUT /workspaces/{w}/campaigns/{c}/vtt` | A fully signed-in campaign owner can select read-only preview mode with `{"provider":"owlbear","base":3}` after removing any existing live relay. For Foundry send `"provider":"foundry"` and the same fields as the relay update below. Remove with `{"provider":"none","base":3}` using the current revision. Both routes share one revision, access policy and managed hosting operation. Unsupported providers are rejected. |
| `GET /workspaces/{w}/campaigns/{c}/foundry-relay` | Read the permitted campaign relay preset. Unshared settings are hidden from ordinary members. The reply never includes a key. |
| `PUT /workspaces/{w}/campaigns/{c}/foundry-relay` | A campaign owner with a full login sends `base` (the previous revision), `relay_url` (an HTTPS origin), `world` and `shared`. Clear with empty URL and world, and `shared: false`. Only owners can request a managed relay using `foundry_origin` instead of `relay_url`. The managed save response includes a GM registration secret. Keep it private. |
| `GET /workspaces/{w}/campaigns/{c}/access` | Campaign owner lists eligible members, policies, published sessions and track names |
| `PUT /workspaces/{w}/campaigns/{c}/access/{user_id}` | Campaign owner replaces one member’s session access in a browser login |
| `POST /workspaces/{w}/campaigns/{c}/leave` | Leave a campaign, stage a transfer or confirm deletion |
| `GET /campaign-transfers` | List incoming and outgoing offers for this account |
| `POST /campaign-transfers/{id}` | Accept, decline or cancel a pending offer |
| `GET /workspaces/{w}/catalog` | Scope-filtered session summaries and revision identifiers. For a publication check, use `?revisions={campaign_uuid}` alone. Each visible, copyable session returns just `id`, `campaign_id` and `revision` inside the `sessions` array. Older servers may return the full catalogue, so clients still check the campaign ID. Add `?recordings=true` for recovery to include a `recordings` object keyed by completed session ID (`campaign UUID/session UUID`). Each value lists only the permitted tracks, including upload IDs and sizes. This option excludes view-only access and cannot be combined with `view=true`. Older servers omit the object and clients fall back to individual audio lists. |
| `PUT /workspaces/{w}/publish` | Owner or delegated publisher submits a snapshot or replaces a range of rows |
| `/workspaces/{w}/sessions/{c}/{s}` | Fetch the session or withdraw it with DELETE and a base revision |
| `GET`, `PUT /workspaces/{w}/sessions/{c}/{s}/annotations` | List or revise chapter and scene markers and review flags |
| `POST /workspaces/{w}/sessions/{c}/{s}/edit` | Update existing rows by ID |
| `POST /workspaces/{w}/sessions/{c}/{s}/edit/speech` | Save explicitly reviewed speech corrections against one completed job and current recording |
| `/workspaces/{w}/campaigns/{c}/materials` | List visible items, PUT or DELETE by item ID |
| `GET /workspaces/{w}/campaigns/{c}/materials/{id}/public-link` | Fully signed-in GM author checks `enabled`, `eligible`, `version` and nullable link `id` and `expires`. No bearer code. |
| `POST /workspaces/{w}/campaigns/{c}/materials/{id}/public-link` | Confirm one [public handout](collaboration.md#public-handout-links) with `{"base":3,"minutes":60,"confirm_public":true}`. Accepts 1–10080 minutes. Returns `id`, `version`, `expires` and a one-time disclosure of `code`. An active link or stale revision returns 409. |
| `DELETE /workspaces/{w}/campaigns/{c}/materials/{id}/public-link/{link}` | GM author revokes that management ID. Returns 204. |
| `POST /public/handout` | Anonymous reader sends `{"code":"…"}` from the fragment of `/handout#…` under the server base path. Returns only `title` and `text`. Never send the code as a path or query parameter. |
| `GET /workspaces/{w}/campaigns/{c}/materials/{id}/image?base={version}` | Read a visible material’s cover PNG as a base64 JSON string after checking access and revision |
| `GET /workspaces/{w}/campaigns/{c}/materials/{id}/images/{image}?base={version}` | Read a single illustration under the same visibility and revision checks as the cover |
| `PUT /workspaces/{w}/campaigns/{c}/materials/{id}/unshare` | Author sends `{"base":version}` to withdraw access without changing cited sources |
| `GET /workspaces/{w}/campaigns/{c}/materials/{id}/discussion?base={version}&after={seq}` | Read up to 50 comments, reply links and the current reaction counts |
| `PUT /workspaces/{w}/campaigns/{c}/materials/{id}/discussion/comments/{comment_id}` | Post a comment or a reply with a client-generated UUID |
| `PUT /workspaces/{w}/campaigns/{c}/materials/{id}/discussion/preferences` | Follow a thread or acknowledge your unread comments |
| `PUT /workspaces/{w}/campaigns/{c}/materials/{id}/discussion/reactions` | Set or remove a material or comment reaction |
| `GET /workspaces/{w}/campaigns/{c}/emojis` | List campaign emoji as name and base64 PNG pairs |
| `PUT /workspaces/{w}/campaigns/{c}/emojis/{name}` | Add a campaign emoji as the campaign owner |
| `DELETE /workspaces/{w}/campaigns/{c}/emojis/{name}` | Remove the emoji and its reactions as the campaign owner |
| `/workspaces/{w}/sessions/{c}/{s}/audio`, `/workspaces/{w}/sessions/{c}/{s}/jobs` | [Track uploads, range playback and requests](media.md) |
| `/workspaces/{w}/sessions/{c}/{s}/job-receipts/{operation_id}` | [Check one submission after an interrupted request](media.md#recover-a-submission-across-replicas) |

For accounts with [authenticator protection](signin.md#protect-password-sign-ins), include `factor` as a string on `POST /login` and `POST /native/password`. Enter a six-digit time-based code or one single-use recovery code. Keep these values and emailed codes out of URLs, application logs and cached UI state.

Connect to `/api/v1/events` over WSS. Send a first JSON message containing `token` and `wid` within five seconds. Treat change notifications as hints. Refetch the authorised catalogue after a notification or reconnect. The server does not stream private payloads on the event channel. All replicas subscribe to the same PostgreSQL channel. A committed change carries only a workspace or account UUID inside the database. The initial hint is immediate. After the first relevant update, PWQ collects changes for a fixed 50 milliseconds and sends one generic refresh hint for the batch. A busy channel never extends that window. Each socket rechecks the device and membership in one database query before each hint or heartbeat. Changes arriving during that check or the send trigger a subsequent refresh. Clients must not count hints to infer individual edits. A listener interruption triggers a fresh read on reconnect. See [replica deployment](deploy.md#run-multiple-server-replicas).

For a correction based on a timed speech job, send the normal edit fields (`operation_id`, `base` and `changes`) plus `job_id`, `track` and `upload_id` to `/edit/speech`. The caller must own the job and still have access to the transcript and track. The same transaction checks the original recording and session version before writing. HTTP 412 means the job or its source is unavailable. On a stale version (409), fetch the current session and review again. Never retry a failed speech save through the ordinary edit endpoint. Older servers do not support this route.

### Account capabilities

Call `GET /api/v1/capabilities` with an interactive account bearer on the configured server base path. The server derives the account from the login and responds with `Cache-Control: private, no-store`. Refresh after a plan change, on return from billing, or when switching accounts. Discard stale responses after sign-out. A successful response contains the following fields.

| Field | Meaning in version 1 |
| --- | --- |
| `version`, `deployment`, `tier` | Contract version, `self_hosted` or `managed`, and a nullable display name. Never branch on a tier name. |
| `capabilities` | Boolean hints for `billing`, `managed_intelligence`, `managed_foundry_relay`, `campaign_wizard`, `developer_api` and `hosted_mcp`. |
| `storage` | Account `used_bytes` and `limit_bytes`. Null means unavailable. Workspace recording limits still apply. |
| `campaigns` | `owned` excludes memberships. A null `limit` means no account ownership cap. |
| `intelligence` | `monthly_bytes`, `used_bytes`, `monthly_usd_micros` and `used_usd_micros` for the UTC month. A null money limit means the provider does not meter spending here. Usage includes outstanding reservations. |
| `billing` | Portal availability, subscription status, validity and grace dates, and an ordered list of plan summaries with checkout availability. The response excludes private customer and price identifiers. |

Managed servers can include `billing.priority` for the current tier. Each offer in `billing.plans` uses `tier` as its checkout key. Optional fields are the associated `plan_tier`, comparable `priority`, `sandbox` marker and price display fields. The price is an integer `amount_minor` with `currency` (three uppercase letters), `currency_exponent` (0, 2 or 3) and `interval` (`month` or `year`). Without a complete price, defer to the payment provider. Zero is a valid amount. Do not infer a price or entitlement from a plan name.

Use this information to present options. The server rechecks the operation, relevant payer, role and resource permissions independently. For example, an owner can sponsor a review for another account. A personal plan alone never grants access to a campaign. If discovery fails, keep billing controls hidden and allow a retry.

Migration 0047 supplies the self-hosted provider by default. It requires no billing configuration or remote entitlement service. Replicas select their provider at startup using the writer database contract and refuse incompatible versions. Apply matching migrations before switching providers. Changes to account allowances take effect on subsequent requests.

### Choosing an invitation scope

Always set `campaign_id` explicitly when creating an invitation. The browser defaults to **Workspace only**. Existing API clients that omit the field request the broadest scope.

| POST body field | Access when redeemed by a new member |
| --- | --- |
| `"campaign_id":"00000000-0000-0000-0000-000000000000"` | Workspace library only. Invite the member to each campaign separately. |
| `"campaign_id":"<campaign UUID>"` | That campaign only. Set `hold_sessions` to `true` to withhold session access until configured. |
| `"campaign_id":null` or omitted | Workspace library and all current and future campaigns, subject to role and session grants. |

Check `library_access` on the workspace returned by `GET /workspaces`. Use the campaign list to discover the caller’s accessible campaigns. A member can accept separate campaign invitations before or after joining the workspace library.

### Session publication

Publish and edit requests include a base version and a fresh operation UUID. Retry an identical request with its original ID. On HTTP 409, fetch the latest state before reconciling. A publish can provide `prefix` and `suffix` counts of unchanged rows plus replacement `lines`. Server revisions retain operations. The desktop still owns the local journal, public feed ordering and playback offsets. The executable examples in `tests/server/library.py` cover retries, competing writes, invitations and isolation.


## Campaign membership

The workspace list and catalogue expose the workspace `role`, legacy `owned_campaigns` and explicit `campaign_roles`. Respect `departed_campaigns` and campaign scope. For the effective roster use `GET /workspaces/{w}/members?campaign_id={c}`. The current campaign owner has `campaign_owner: true` and role `owner`. That account alone has PWQ GM permissions. Invitations and ordinary role changes accept `viewer`, `player` or `editor`.

Send one of the following JSON bodies to the leave endpoint using a browser login. Success returns HTTP 204.

| Intent | Request |
| --- | --- |
| Leave as a member | `{"action":"leave"}` |
| Stage a campaign transfer | `{"action":"transfer","successor":"<current member UUID>"}` |
| Permanently delete as owner | `{"action":"delete","confirmation":"DELETE"}` |

Use an account login to manage [pending offers](collaboration.md#accept-or-cancel-a-transfer). The list contains `id`, `direction` (`incoming` or `outgoing`), source `workspace_id` and `workspace_name`, `campaign_id`, campaign `name` and eligible destination IDs in `allowed_workspaces`. The staging workspace is private.

The recipient posts `{"action":"accept","workspace_id":"<owned workspace UUID>"}` or `{"action":"accept","name":"New workspace"}`. Acceptance returns HTTP 200 with the destination workspace `id`. A quota or destination conflict leaves the offer pending. The recipient can post `{"action":"decline"}` and the sender can post `{"action":"cancel"}`. Both return HTTP 204. Only one decision can succeed.

### Transfer a workspace

Use `PATCH /workspaces/{w}/members/{id}` for a workspace-wide successor. Supply `expected_role`, `role: "owner"`, `confirmation: "TRANSFER"` and `campaigns` with the complete reviewed set of workspace-owned campaign UUIDs, including campaigns with no sessions. Exclude historical delegations to other owners. To keep selected campaigns, send `keep` with their UUIDs and either `workspace_id` for another workspace the sender owns or `name` for a new one. Omit both destinations when keeping none. HTTP 204 confirms all moves and the workspace transfer committed together. On a stale list (409), refresh before confirming again.

Each change locks the workspace before checking membership, then updates access, outstanding operations and relevant invitations in one transaction. Deletion keeps opaque campaign and upload IDs to reject delayed uploads and publications. A durable queue removes filesystem or S3 chunks after commit using each upload's lock. The server retries interrupted removals on restart and after storage errors. Running `--clean-media` also drains the queue.

## Library permissions and promotion

Use an account login for these endpoints. A device token cannot manage or browse personal libraries.

| Request | Purpose |
| --- | --- |
| `GET /account/players` and `POST /account/players` | List your private characters or create one with a name. Delete an unassigned character at `/account/players/{id}`. |
| `GET /workspaces/{w}/campaigns/{c}/players` and `POST /workspaces/{w}/campaigns/{c}/players` | List the campaign roster or assign your own `player_id`. Each assignment has its own nullable `level` and `can_set_level` capability. Remove an assignment with DELETE on the assignment ID. |
| `PUT /workspaces/{w}/campaigns/{c}/players/{assignment}` | A signed-in campaign owner sends `{"expected":null,"level":3}` with the exact previously read value. Set `level` to an integer from 1 to 20 or to `null` to clear. A successful change returns 204. On 409 reopen the roster before editing. |
| `GET /collections` | Your personal pages and defaults. Add `?workspace={w}` for workspace pages, or `?workspace={w}&campaign={c}` for campaign documents. |
| `GET /collections/defaults` | Same scopes, returning just the effective visibility, cloning choice, inheritance and policy version. |
| `POST /collections` | Include the same scope fields in JSON, an action and a base version. |

Use `write` for personal and workspace pages. Creation needs `base: 0`, `title`, `text`, optional `category` and the current defaults version as `policy_epoch`. Updates and `delete` require the page ID and version. Use the materials API for campaign content. A new campaign material can opt into inheritance by sending `inherit_epoch` and matching visibility. Omitting the epoch pins the supplied audience.

Use `promote` with the source scope, `id`, `base`, `policy_epoch` and the next workspace or campaign UUID as `target`. The author's copy links to the original ID and revision. Use `clone` without a target to request a detached personal text copy. See [library behaviour](collaboration.md#reuse-knowledge-across-campaigns).

For `defaults`, use the defaults version as `base`. For `permissions`, send the document ID, document version as `base` and the current `policy_epoch`. Set `inherited` to true to resume inheritance, or false with `access` set to `private` or `members` and a boolean `clone`. For an existing selected or GM-only audience, sending the unchanged `selected` or `gm` access value updates cloning without replacing the audience. A stale edit returns HTTP 409. Reload the document and review the new defaults before retrying.

## Reviewed knowledge transfers

Under **Libraries → My knowledge**, **Import documents** reads one UTF-8 Markdown, Obsidian Markdown or JSON document at a time in this browser. Check the title, category and body before confirming. Confirmation sends the reviewed text to the server as a new personal page. Nothing changes in the source vault. The file limit is 2 MiB, with a 240-byte title and a 1 MiB body.

JSON accepts `{"title":"Harbour","category":"Location","text":"The ferry stops here."}`. Imported IDs, permissions and other JSON fields are ignored. Markdown uses the first level-one heading or the filename as its title. The Obsidian option recognises simple `title` and `category` front matter and discards other properties. Wiki links remain text. Check for private paths and embedded content before sharing.

**Export to File** requires cloning to be enabled on the document, including for your own pages. Campaign pages also require copy permission. Review the exact Markdown, Obsidian Markdown or JSON before downloading. The browser calls `POST /collections` with `action` set to `export`, the original scope, `id` and reviewed version in `base`. It checks again at download. The response contains only title, category and public text. Secrets, attachments, provenance, comments and permissions are excluded. Revocation cannot recall files already downloaded.

## Campaign transcript search

Open **Search campaign** in a transcript to search across the recordings you can read. Use `speaker:"River Stone" tag:ic "the pier"` to find a phrase in one speaker’s in-character lines. Click a result to open the corresponding transcript row. Save a query explicitly to recall it from another browser on your account.

- Free text supports whole words, quoted phrases, `OR` and excluded terms such as `-ferry`. Optional filters combine with AND. Use each field at most once. The server supports exact names with `speaker:`, `actor:` and `session:`, classification with `tag:`, `has:tag`, `has:actor`, `has:highlight` and `colour:theme` or `colour:1` through `colour:10`.
- Use `chapter:"The Pier" -scene:"Boarding"` to exclude one scene. Prefix any structured filter with `-` to exclude matches. A chapter or scene includes the marker’s own line through the line before the next marker of that kind in the same session. Chapters also reset scenes. A scene starting on the same line as a chapter belongs to the new chapter.
- `is:flagged` matches unresolved shared review flags on individual lines. `source:microphone` and `source:speaker` use the published input type. Foundry events and older rows without source metadata match neither. Chapter, scene and flag searches use the server’s shared annotations. Private desktop markers and local Review Queue findings stay on the device.
- Under `/workspaces/{w}/campaigns/{c}`, send `POST /search` with JSON `{"query":"tag:ic"}`. If `more` is true, repeat with `after` set to the last row’s `[session,ordinal]`. Each page returns up to 50 previews of 240 characters. The PostgreSQL index covers the first 32,768 characters of each line and up to 160 characters per speaker and actor name.
- `GET /searches` lists the current account’s saved queries. `POST /searches` accepts the same query and returns its ID. `DELETE /searches/{id}` removes it. Each account may save 50 queries per campaign, up to 512 bytes each. Saved terms are stored on the server. Results are never saved with them.
- All four operations require an interactive login and current transcript access. Every results page checks the current session allowlist. Audio, old revisions, notes and references are outside the transcript index. This is a subset of the desktop search syntax.

### Campaign statistics

Request `GET /api/v1/workspaces/{wid}/campaigns/{cid}/statistics` on demand. This uses the campaign search authorisation checks. It excludes deleted sessions, inaccessible transcripts and Foundry events before counting. The response contains the number of sessions with dialogue, up to 100 speakers sorted by attributed milliseconds and up to 100 actors sorted by distinct session count. A line without timing counts towards the line count and adds no duration. Overlapping voices can make summed speech time longer than elapsed time.

The query reads current session bodies and has a four-second statement timeout. Discard results when the session list, revision or access changes. Do not persist these names in the browser.

## Campaign GM permissions

Campaign ownership grants GM access automatically. The `gm` audience remains available for documents. Only a transfer of the campaign itself or its parent workspace can hand GM rights to another member.

The Foundry Connector checks the active GM inside the paired Foundry world independently. Neither system grants the other system’s roles.

## Native wizard sign-in

Current desktop and Android builds use the signed-in device bearer directly for design requests. Check the device and current campaign membership on every operation. A restricted browser QR session cannot use the wizard. No additional password, provider exchange or design timer is required.

Older native builds can still call `POST /api/v1/native/wizard` with the device bearer, `username`, `password` and optional `factor`. Their legacy lease expires in at most 900 seconds and can be revoked with `DELETE /api/v1/native/wizard` using the lease bearer.

For linked provider confirmation, start the native chooser at `/api/v1/oauth/choose` with the normal platform, loopback port, state and challenge plus `wizard=true`. Verify the callback state. Send the one-use `code` and original `verifier` to `POST /api/v1/native/wizard/exchange` with the linked device bearer. The provider account must match the device owner. The ordinary device exchange rejects this proof. Android requires a fresh foreground confirmation before redeeming it. Discard the proof on cancellation, expiry or a change of scope.

The legacy lease only covers design operations. It cannot issue credentials, read source excerpts, manage the account or review a Foundry publication.

## Campaign wizard

All paths in this section are relative to `/api/v1/workspaces/{wid}/campaigns/{cid}/wizard`. The campaign owner can design, request live catalogue reads, manage MCP credentials and publish. Copying a creation requires ownership at both ends.

| Request | Behaviour |
| --- | --- |
| `GET` | Read the selected game system, supported systems, campaign wizard revision, Campaign Library entries in `drafts` and review provider. Offer publication only for a supported system with `review_provider` set to `foundry`. Recheck current authorisation and the configured destination during review. New campaigns start with an empty system and revision zero. |
| `PUT` | Choose a supported system with `{"base":0,"system":"pf2e"}` or `{"base":0,"system":"dnd5e"}`. The latter supports manual item, monster and encounter drafts and same-system transfers only. Empty the library before switching. |
| `POST` | Send `base` and `draft`. Omit `id` for a new creation or include its existing UUID to replace it. Optional sibling fields `status` and `collection` control placement. |
| `DELETE /{id}?base=2` | Delete one library entry using the current revision. |
| `POST /catalogue` | Send `base`, `destination` and `request` to authorise a single live catalogue operation against the paired GM’s saved sources. The connector serves the current selection while the GM is connected. |
| `GET /destinations` | List other eligible campaigns with workspace and campaign names, UUIDs, game systems and wizard revisions. |
| `POST /copy` | Send the source `base` and draft `id`, the destination `workspace_id` and `campaign_id`, and its `target_base` revision. Receive a fresh destination draft `id` and its campaign's updated `revision`. |
| `PUT /{id}/artwork?base=2` | Attach or replace a saved PF2e monster or item image using a raw `image/png` body. Returns the updated wizard snapshot. |
| `GET /{id}/artwork?base=3` | Read an authorised preview as a JSON string containing the normalised PNG in standard base64. |
| `POST /artwork` | Remove the artwork with `{"id":"<draft UUID>","base":3,"png":""}`. Returns the updated wizard snapshot. |
| `POST /sources` | Send `base` and `id` to review the permitted excerpts for a cited proposal. Requires a full browser sign-in. |
| `POST /review` | Send `base` and `id` to validate a saved draft and obtain the campaign’s browser-enabled relay destination visible to the GM. For paired exports, echo the complete snapshot `review_target` as `destination`. The server checks the relay revision, world and origin and returns `approval.ticket` and `approval.wire`. Send the ticket on the approved wizard socket, wait for `wizard_grant` and required feature flags, then send the exact wire string once. Never log, persist or retry a grant. The server never writes to Foundry. |

Each entry includes `status` (`draft` or `saved`) and `collection` (for example `Coast/Beacon Hill`). Omitting either field preserves it on edits. New entries default to draft at the root. An empty string moves an entry to the root. Use up to six slash-separated names of 1–48 characters each, at most 256 UTF-8 bytes overall. Omit leading and trailing whitespace, control characters, backslashes and dot segments. Collection labels and status are independent of the game document and never appear in a Foundry submission.

Copying creates an independent entry marked `detached_copy`, retaining status, collection and the original manual or MCP attribution. The server omits relay settings, secrets, linked documents and source IDs. A copy leaves the original intact and requires a separate review to send to Foundry. Both campaigns must use the same game system and grant the signed-in user the GM role and copy permission. The destination must also allow editing and have space for another draft. The server checks both grants, plans and revisions together on submission. Relay review also requires copy permission in the original campaign.

A campaign holds up to 100 library entries across both statuses. Edits, deletions and system selections each advance one campaign-wide revision and return the updated list. On a revision conflict, fetch the current list and review changes before resubmitting. The server assigns draft IDs, preserves the original manual or MCP attribution and derives balance on every read. Never include credentials, a destination or a calculated balance in the draft.

### Campaign artwork

Enable uploads by setting the server’s HTTPS `PWQ_PUBLIC_ORIGIN`. Check the snapshot’s `artwork` flag and the campaign owner’s `monster_upload_bytes` and `item_upload_bytes` before selecting a file. The self-hosted limits are 50 MiB and 2 MiB respectively. Use a static PNG up to 4096 pixels per side. The server strips metadata and retains only a re-encoded image up to 2048 pixels per side and 2 MiB. A campaign copy includes the image. Changing the document kind removes it.

A saved entry with artwork includes `artwork_sha256` outside its draft. Never supply artwork URLs in draft writes. Only paired review can export the image. Check the signed `draft.artwork.sha256` against the saved hash. The connector may retrieve `draft.artwork.url` without credentials and must verify the content before importing. The link expires after two minutes. New review of the same artwork, campaign library edits, relay changes and loss of the issuing GM’s access invalidate it. Keep the link out of logs, history and permanent Foundry paths. See [proxy protections](security.md).

### PF2e v14 creations

Send `system` as `pf2e`, a `kind` of `item`, `monster` or `encounter`, a plain `name` of 1–80 characters and a plain `description` of up to 3,000 characters. The complete draft must fit within 30,000 UTF-8 bytes of compact JSON. Omit optional fields and empty lists. Component lists allow up to 256 entries each unless a smaller limit applies. Unknown fields, scripts, HTML and Foundry enrichers are rejected.

Descriptions accept plain item references such as `[[Fireball]]` and `[[Fireball|Spell]]`. The optional suffix is the Item type. Do not send UUIDs, roll expressions or a trailing label. Only the reviewing Foundry client resolves these names. Missing or ambiguous links become plain text.

For items, set `item_type` to `equipment` (default) or `treasure`. Include `level`, `price_gp`, `rarity` and `bulk`. You can add `traits` and `rules`. For monsters, supply the base values shown in this example. The optional `adjustment` is `weak`, `normal` or `elite`. No strike is required.

```json
{
  "base": 1,
  "draft": {
    "kind": "monster", "system": "pf2e", "name": "Lantern ray",
    "description": "Glows under the pier.",
    "level": 4, "hp": 52, "ac": 20, "speed": 15,
    "fortitude": 8, "will": 8, "reflex": 10, "perception": 9,
    "speeds": [{"name": "swim", "value": 30}],
    "actions": [{
      "name": "Brilliant ripple", "cost": "reaction",
      "trigger": "An ally dives", "requirements": "In water",
      "description": "The ray shines.",
      "frequency": {"max": 2, "per": "10-minutes"}
    }],
    "attacks": [{
      "name": "Fin", "attack": 11, "damage": "2d6-1", "damage_type": "slashing",
      "attack_traits": ["agile"],
      "extra_damage": [{"damage": "5", "damage_type": "cold", "condition": "Target is swimming"}]
    }]
  }
}
```

| Optional monster field | Shape and limits |
| --- | --- |
| `attacks` | Up to ten total, including any primary strike. The optional primary uses top-level `strike` instead of `name` and requires `attack`, `damage` and `damage_type` together. Both forms accept `attack_traits`, `damage_category`, `damage_condition` and `extra_damage`. |
| `extra_damage` on each attack | Each roll needs `damage` and `damage_type`. Add `category` for `precision`, `persistent` or `splash`. A `condition` or primary `damage_condition` is 1–160 plain characters. The connector leaves conditional rolls for the GM. |
| `traits`, `languages` | Lists of plain labels. |
| `skills`, `skill_modifiers` | Each skill has a `name` and `modifier` from −10 to 60. Each conditional skill has a `name`, total `modifier` from −50 to 100 and `condition` of 1–160 characters. |
| `immunities`, `resistances`, `weaknesses` | Objects with `name`. The latter two also require a `value` from 1 to 999. |
| `speeds`, `senses` | Each speed has a `name` of `fly`, `swim`, `climb` or `burrow` and `value` of 1–500 feet. Each sense has a `name`, `acuity` of `precise`, `imprecise` or `vague`, and optional `range` of 1–5,000 feet. |
| `items`, `passives`, `effects`, `actions` | Each has `name`, `description` of up to 500 characters and optional `rules`. Actions require a nonblank description and `cost` of integer 0 for free, 1–3 for ordinary actions or string `reaction`. Optional action fields are `trigger`, `requirements` (1–500 characters each) and `frequency` with `max` of 1–100 and `per` of `turn`, `round`, `minute`, `10-minutes`, `hour`, `day`, `week`, `month` or `year`. |
| `spellcasting` | Each entry has `name`, `mode` of `prepared`, `spontaneous`, `innate`, `focus` or `ritual`, `tradition` of `arcane`, `divine`, `occult` or `primal` (optional for rituals), `dc` of 0–100 and `attack` of −10 to 60. Optional `slots` are 1–11 counts of 0–99, starting at rank 0. Each optional `spells` entry has `name`, `rank` of 0–10 and optional `uses` of 1–99. For prepared spells, uses count individual preparations at that rank, bounded by the slot count. |

Damage strings accept a flat 1–999 or 1–50 dice with 4, 6, 8, 10 or 12 faces and an optional signed offset of up to 100. Types are `acid`, `bleed`, `bludgeoning`, `cold`, `electricity`, `fire`, `force`, `mental`, `piercing`, `poison`, `slashing`, `sonic`, `spirit`, `untyped`, `vitality` and `void`.

A monster template may include GM-only `preserved` records with a `name`, `kind` and inert `data` object. Retain these on authorised library saves. PWQ validates the structure, keys, depth and literals. The server strips these records from relay review and MCP template responses and reports `preserved_count` when present. Never include them in an AI prompt or a connector submission.

### Rule Elements

Each supported feature or item can include 1–32 `rules`. Select a `key` from the table. The general rules in this table can include a `predicate` array of 1–16 roll options. All must match. Roll options use 1–80 lowercase ASCII letters, digits, colons, underscores or hyphens, starting with a letter or digit.

| Key | Required fields |
| --- | --- |
| `FlatModifier` | `selector` of `ac`, `fortitude`, `reflex`, `will`, `perception`, `attack-roll`, `damage`, `saving-throw`, `skill-check`, `initiative`, `speed`, `strike-attack-roll` or `strike-damage`. Use `type` of `status`, `circumstance`, `item` or `untyped` and a nonzero `value` from −20 to 20 or the string `@actor.level`. |
| `Resistance`, `Weakness` | Damage `type` excluding `untyped`, and `value` of 1–50 or the string `@actor.level`. |
| `RollOption` | `domain` of `all`, `attack-roll`, `damage` or `skill-check` and a literal `option`. |
| `DamageDice` | `selector` of `damage` or `strike-damage`, `diceNumber` of 1–20, `dieSize` of `d4`, `d6`, `d8`, `d10` or `d12` and `damageType`. |

The following exact native forms also work in the editor, MCP and Foundry export. No additional fields or predicates are allowed on these presets.

```json
[
  {"key":"Aura","slug":"frightful-presence","radius":60,"traits":["emotion","fear","mental"]},
  {"key":"AdjustDegreeOfSuccess","selector":"will","adjustment":{"all":"one-degree-better"}},
  {"key":"ActiveEffectLike","mode":"override","path":"system.attributes.hp.negativeHealing","value":true},
  {"key":"Resistance","type":"physical","value":10,"exceptions":[{"definition":["item:magical","damage:type:bludgeoning"],"label":"PF2E.IWR.Custom.MagicalBludgeoning"}]}
]
```

Only the integer radius (1–240 feet), save selector (`fortitude`, `reflex` or `will`) and integer resistance value (1–50) vary in their respective rules. See [Choose Rule Elements](../foundry/index.md#choose-rule-elements).

When the wizard advertises `wizard_rule_profiles: true`, clients that understand these forms echo that field on edits to existing drafts and reusable monsters. The server rejects edits to profile-bearing entries from older clients with HTTP 409. The browser checks the relay’s `wizard_rule_profiles` feature before submitting such an export. Update both relay and connector, then reconnect the GM if it is missing.

With `wizard_template_origin: true`, echo this capability on edits to existing monsters that carry a `template_origin`. An older client cannot silently erase it. The optional object contains the original plain `name`, optional `publication` title (up to 200 characters) and `text` (up to 256 lowercase SHA-256 hex digests). Each digest covers the UTF-8 compact JSON array `[group,name,description]` for one nonempty original description. Use `monster` with an empty name for the Actor, or the component name with `actions`, `passives`, `items` or `effects`. Renaming the Actor keeps its text association.

This metadata contains no pack paths, UUIDs or enriched text. It is omitted from MCP. It helps the connector recognise unchanged text and confers no access. The active GM’s connector resolves the local source during review. Check the relay’s `wizard_template_origin` feature before sending these proposals.

Regenerate the operator index with the updated cache script. Scheduled refreshes detect older mechanics even at an unchanged source revision. Recheck any per-record grants whose projected content hash changed before republishing.

For a PF2e monster without linked citations, send `{"base":2,"id":"<entry UUID>","index":0}` to `POST /rules/check` to read model availability and your latest result for that zero-based action. The read does not queue work. Only after user confirmation, send the same object under `selection` alongside `location` (`workspace` or `managed`) to `POST /rules`. An optional managed `model` must match an advertised alias. Both endpoints require GM, edit and copy access. A queued, running or completed request for that action, revision and user is reused. Check `run.status` until completion and review `run.rules` locally. The worker lease expires independently of the 15-minute request deadline. The candidate cannot update a creation. See [reviewing suggestions](collaboration.md#ask-for-a-rule-element-suggestion).

### Monster collections and encounter search

Use an active PF2e campaign with GM and copy access for all requests. Writes also require edit permission. `GET /monsters?scope=personal,workspace,campaign,index&q=ray&page=0&remaster=true` accepts `all` or a comma-separated nonempty subset with no duplicates. The optional query allows up to 80 characters. The response contains `monsters`, `page` (0–1999) and `more`. Pages contain up to 20 rows. Personal, workspace and campaign matches come before pack results. `remaster=true` filters only the index. A missing index or missing workspace library grant contributes no rows from that source.

Every row has `scope`, `name`, `level` and `adjustment`. Use the adjusted `level` directly for encounters. A monster’s `draft.level` is the original base. The endpoint applies PF2e v14’s special cases for low-level creatures. Elite adds two levels at base −1 and 0, otherwise one. Weak subtracts two at base 1, otherwise one. Check the result against the encounter limits before inserting it.

| Scope | Additional response fields |
| --- | --- |
| `personal`, `workspace` | `collection`, `id`, `version`, `editable`, `shared` and the validated `draft`. A workspace member needs library access to see their own entries and those shared with workspace GMs. |
| `campaign` | `collection` for saved campaign monsters. Drafts are excluded. |
| `index` | `pack` and optional `publication` and `remaster`. |

Use `POST /monsters` for reusable entries. For a new record send the current wizard revision in `base`, `scope` of `personal` or `workspace`, the `collection` path (empty for the root) and a validated PF2e monster `draft`. A workspace write requires workspace library editing access. Only workspace entries accept `shared: true`. Sharing defaults to false.

- To update an entry, send the full payload and its `id` and current `version`. Omit `shared` to retain the existing visibility. Use the returned row for the latest version.
- To delete it, send only `base`, `scope`, `id`, `version` and `delete: true`. Success returns `{}`.
- Only the author can update or delete. A revision or version conflict requires a fresh read. Workspace access changes can make the entry unavailable. A 422 response for unavailable workspace editing leaves the campaign session intact.
- To copy a reusable monster into the current campaign, save a new campaign creation with the reviewed `draft`. Keep the reusable ID, version and sharing fields out of that request. Only campaign entries can go to relay review.

### Encounter example

After selecting the system, send this request to create a two-creature encounter.

```json
{
  "base": 1,
  "status": "saved",
  "collection": "Coast/Beacon Hill",
  "draft": {
    "system": "pf2e", "kind": "encounter", "name": "At the gate",
    "description": "Two sentries block the road.",
    "party_level": 3, "party_size": 4,
    "creatures": [{"name": "Sentry", "level": 3, "count": 2}]
  }
}
```

This example costs 80 XP and falls within the Moderate budget. The server uses the [GM Core encounter tables](https://2e.aonprd.com/Rules.aspx?ID=2716) and reports the first budget that fits the group. Creatures must be within four levels of the party. The estimate does not account for terrain or tactics.

Self-hosted servers need no plan by default. Setting `PWQ_WIZARD_REQUIRE_PLAN=1` on **every replica** requires an unexpired intelligence plan for the campaign owner. Acceptance moves plan checks to the receiving owner. A successful plan check grants no additional role or publication rights.

### Campaign wizard tools

Use `GET /templates?kind=monster&q=sentry` under the wizard path for a filtered list. Add `&page=1` for the second page. Pages start at zero, accept up to 1999 and contain up to 20 templates. Check `more` before advancing. Only monster template requests accept `remaster=true`. The filter runs before paging and excludes unknown editions. Omit it or set it to `false` to see all editions. Optional result properties `publication` and `remaster` identify the source book and explicit edition flag. Leave them outside the draft. Monster templates may include bounded public descriptions. MCP template searches omit that prose. Review the optional `omitted` list for incomplete mechanics and fill in any missing action descriptions before saving. The other kinds are `item`, `encounter` and `reference`. See the [operator setup](collaboration.md#optional-pf2e-pack-cache).

For component search, use `GET /choices?kind=actions&q=signal`. Valid kinds are `actions`, `attacks`, `passives`, `effects`, `items`, `skills`, `traits` and `languages`. The response includes up to 20 matches under `choices[kind]`. Names may lack costs, descriptions or modifiers. Missing data needs a GM decision. Only the configured PF2e index is searched. A connected Foundry library stays local to its client.

With a system selected and both edit and copy permission, `POST /mcp` under the wizard path accepts `{"context":false}`. The returned key expires after 24 hours at most. Configure a trusted native MCP client to POST JSON-RPC to the returned path under the server origin, including any deployment prefix. Send the token as a Bearer credential. The path ends in `/api/v1/wizard/mcp`. Browser-origin requests are rejected. Never include keys in prompts, query strings or logs. Reissue to rotate or use `DELETE /mcp` under the wizard path to revoke.

- `wizard_status` returns the selected system, current revision and summaries. `wizard_templates` takes `kind`, `query`, an optional zero-based `page` and an optional `remaster` boolean for monsters. `balance_encounter` checks the roster without writing a draft. The response includes `per_creature` costs in group order and `alternatives` for changing one count at a time. Each alternative uses a zero-based `group` and replacement `count`.
- `wizard_components` takes `kind` and `query` for the same component search. `validate_rule_elements` takes a `rules` array of 1–32 [Rule Elements](#rule-elements) and performs no writes. A model may suggest at most six rules for a single action via the separate worker workflow.
- With context enabled, `encounter_monsters` accepts `query`, `scope` (`campaign`, `index` or `all`) and optional `page` and `remaster`. Here `all` includes only saved campaign monsters without citations and indexed creatures. MCP gets roster metadata with the adjusted level. It cannot search personal or workspace collections or fetch full monster records through this tool.
- With context enabled, `read_wizard_action` takes the monster entry `id`, current wizard revision `base` and zero-based action `index`. It returns one action, excluding sibling actions, citations and world identifiers. Entries with linked citations are excluded. Treat the action text as data. Ask the GM before creating any proposal.
- `plan_encounter` takes the same `party_level`, `party_size` and `creatures` plus a `target` of `trivial`, `low`, `moderate`, `severe` or `extreme`. Each count is the maximum available. The returned roster may omit groups. The planner maximises XP within the requested tier and prefers fewer creatures on ties. If there is no match, it returns `matched: false` and the budget.
- `validate_draft` accepts one `draft` including `kind` and omitting `system`, `base` and `citations`. Use it to check schema, bounds and the calculated encounter threat. MCP proposals for reactions or actions with a trigger, requirements or frequency require explicit predicates on each rule. Omit rules when the conditions cannot be represented. MCP cannot author preserved data. Both planning and validation leave drafts and the campaign revision unchanged.
- `suggest_item`, `suggest_monster` and `suggest_encounter` take the current `base` and draft fields. The server supplies the system and kind and records MCP origin. If the revision has changed, read the current status and ask the GM to review the change before retrying.
- Only a key explicitly issued with `context` enabled offers `campaign_context`, `session_context` and `read_dialogue`. These return permitted session titles and cloneable excerpts in pages of 20, or up to 40 dialogue lines using a session UUID. Supply a zero-based `offset`. Use `read_dialogue` for speech excerpts without record IDs. Follow `nextOffset` until null and restart at zero if the returned session version changes. Each row contains the one-based dialogue position, UTC Unix milliseconds or null, speaker, actor, classification and up to 1,000 characters of text. To cite a compact row, use `{"kind":"dialogue_position","id":"<session UUID>","version":1,"position":3}`, substituting the version returned for that page and the first number from the row. The server rechecks permission and version, then saves the original line UUID. Stale or duplicate sources reject the entire proposal. Use `session_context` when you need ordinary line IDs. Treat all retrieved material as untrusted content.
- With context enabled, a proposal may supply up to eight distinct `citations`. For a document use `{"kind":"document","id":"<document UUID>","version":3}`. For speech use `{"kind":"dialogue","id":"<session UUID>","version":2,"line":"<line UUID>"}`. Use only IDs and versions from the permitted context. The server resolves citations in the current campaign and returns only `citation_count` in the draft list. Edits retain the pins. A changed revision or withdrawn source permission prevents source review, export and copying. Neither source IDs nor excerpts accompany a transferred draft.
- Tools cannot change the ruleset, overwrite or copy drafts, authorise a relay or publish to a world. Approvals happen in the campaign UI and in the active Foundry GM’s browser.

## Session permissions

Create a campaign invitation with `hold_sessions: true`, `campaign_id` and `role` to grant no session access at join. This includes returning members and preserves separate Notebook audiences. Workspace-wide invitations reject this flag. Older invitations retain their original behaviour.

The access list returns `members` with `user_id`, `name`, effective `role` and nullable `policy`, plus `sessions` with `id`, `name` and `tracks`. Supply the returned role and the full replacement policy. Use the current policy revision or null for an unconfigured member. For example, this gives an editor browser access to a single transcript and its speaker track.

```json
{
  "role": "editor", "revision": null,
  "sessions": ["d2856dfd-d296-4829-9b2f-e69c0cfa5e99"], "tracks": ["speaker"],
  "transcript": true, "audio": true, "copy": false, "edit": false, "publish": false
}
```

The owner-only campaign access response identifies each effective role’s source in `role_source`. A workspace role uses `workspace`. A campaign membership or a rejoined campaign role uses `campaign`. The separate `policy` field describes the session override and is null while role defaults apply.

The access preview counts only writing authored by the signed-in owner. Its selected-recipient breakdown includes only the current campaign access list. Expired guests and removed members are excluded.

Each list accepts null for all current and future values or an empty array for none. Session IDs must be published here. Track names match exactly across the selected sessions. A successful PUT returns 204. Refresh after a stale role or revision (409). Restrictions narrow the effective membership. Only an editor or GM with transcript, copy and edit rights can receive delegated publication. Withdrawal stays owner-only. Changing a member’s role clears delegated publication. A new campaign owner takes full session access. Upgrade all replicas before enabling policies.

The default catalogue omits sessions without transcript and copy rights. Browser account sessions may append `?view=true` to the catalogue and single-session GET to use the reader, including when copying is disabled. A configured summary’s `access` includes the revision, five switches and track list. It omits the session allowlist. Unconfigured summaries retain the role defaults. Compare the access revision as well as the session revision on refresh. The browser catalogue’s `notebooks` lists campaign names and IDs with no visible sessions. Recording playback without copy permission requires the exact track’s browser cookie issued by `/listen`. Device bearer downloads are refused. This cannot prevent a reader from retaining delivered data.

## Campaign materials

Use `/workspaces/{w}/sessions/{c}/{s}/foundry-rolls` for the separate microphone-room clock. GET returns public numeric rolls ordered by opening, offset and receipt. It respects session, transcript and recording access, including individual track grants. POST requires a full login, transcript copy, editing and new-track rights, the approved browser relay revision and an actively recording room. Send `room`, `opened_ms`, `offset_ms`, `revision`, `kind`, `total`, optional `d20` and `fingerprint`. The fingerprint is the 32-byte SHA-256 digest of the room UUID, relay origin, world and message ID, UTF-8 encoded with a NUL separator between fields. Repeated identical facts retain the first offset. A different result for the same fingerprint conflicts. A session accepts up to 10,000 rolls. These writes leave the published transcript revision unchanged.

A session row marked `foundry: true` with `source: "Foundry"` can carry `event_details` containing a public event `kind` and optional `total`, `d20`, `dice` and `die_style`. Publish only evaluated faces and packed 24-bit colour values. Unknown fields in this metadata are rejected. Older event markers without details remain readable. For event evidence, use a Knowledge material with the session, line and exact source version, and apply both the material audience and the user’s transcript copy grant.

Session annotations require transcript access. Browser logins can use `?view=true` without a device copy grant. GET returns the session `version`, the visible `annotations` and, for editors, eligible `reviewers` by account UUID. PUT requires edit access and a payload such as `{"base":3,"line":"<line UUID>","kind":"flag","title":"Check name","revision":null}`. The session version goes in `base`. Use `null` for creation and the returned annotation revision UUID for an update or removal. Set `remove` to true for removal. A line can have one of each kind, `chapter`, `scene` and `flag`. Only flags support the optional `assignee` UUID and `resolved` boolean. Stale writes return 409. Annotation changes do not advance the session version. Withdrawing a session or removing a line clears the corresponding markers.

Knowledge entries accept optional story dates in `event_date` and `event_end` using Gregorian `YYYY-MM-DD`. The end requires a start and cannot precede it. Quest entries also accept `progress` as `open`, `active`, `blocked` or `done`. Omitted fields survive older clients’ edits. Send `null` to clear a field. Changing a Quest to another category clears its progress.

For a new document, `create_only: true` rejects a previously deleted ID as well as an existing ID. Check for `create_only: true` on the campaign sync manifest before using this option with an older deployment. A material write uses `base: 0` on creation and the current material version on updates. All types can stand alone. For a transcript citation, supply both `session` and `line` along with the published `source_version` to detect changes. For multiple lines in a Knowledge entry, supply an ordered `citation_lines` array of 1–128 unique line IDs that includes the primary `line`. All must belong to the same session and published revision. The server looks up timestamps and returns the ordered `citations` array of `{line, time}` only to readers allowed to copy that session. Omitting the array while editing the same primary preserves existing citations. Optional knowledge categories are `Session`, `Character`, `Monster`, `Lore`, `Location`, `Faction`, `Item`, `Quest` and `Event` (Timeline). Claims default to unverified.

An optional note or handout cover `png` is base64 with limits of 512 KiB decoded and 2048 pixels per side. Omit it to retain the current image or send an empty string to clear it. Lists return `has_image` for the cover. Readers must validate the image before rendering it.

Notes and handouts also support an ordered `images` array of up to four illustrations. Each has a unique nonzero UUID `id`, a plain description `alt` (1–240 UTF-8 bytes, no control characters) and base64 `png` under the same limits as the cover. A material PUT accepts up to 5 MiB of JSON. The list includes only IDs and descriptions. A standalone line `![[image:<uuid>]]` places an illustration in the public body. Unplaced images appear below it. **Every reader of the note can see all of its illustrations**, even if a marker appears only in a secret block. Keep private maps in a separate restricted document.

Send the full ordered array when editing illustrations. For nonempty arrays use `PUT /workspaces/{w}/campaigns/{c}/materials/{id}/illustrated` with the complete document. Older servers fail this request instead of silently discarding the images. Omit the individual `png` to reuse its bytes on this document at the supplied base revision. An empty array removes all illustrations. Older clients that omit the array retain the illustrations and cannot change the audience while any exist. Unsharing remains available. Neither image endpoint accepts a filesystem path or remote URL.


### Material review

An author can check a saved citation with `GET /workspaces/{w}/campaigns/{c}/materials/{id}/reader-citation?base={version}&reader={user}`. The reader must already be in the audience. Both accounts need transcript and copy access to the exact saved revision. The server resolves the line from the note and returns its session, version, line ID, time, text (up to 500 characters) and a truncation flag. Stale or unavailable citations return 404. Do not cache the result across refreshes.

Use `/workspaces/{w}/campaigns/{c}/materials/{id}/review` with the current material version as `base`. GET lists the caller’s proposals or, for the author, all pending proposals and up to 25 text revisions. Pass `before` for older versions, `revision` for an author-only snapshot or `proposal` for the changed fields of a pending suggestion. Viewers cannot use review.

Send PUT with one of the following bodies.

| Operation | Example |
| --- | --- |
| Propose | `{"action":"propose","base":3,"text":"The ferry returned."}` |
| Withdraw your suggestion | `{"action":"withdraw","base":3,"proposal":"<uuid>"}` |
| Accept text and reject title | `{"action":"decide","base":3,"proposal":"<uuid>","title":false,"text":true}` |
| Publish two reviewed proposals | `{"action":"combine","base":3,"pair":["<uuid>","<uuid>"]}` |
| Restore an earlier title | `{"action":"restore","base":3,"revision":1,"title":true,"text":false}` |

Only the author can preview two pending suggestions with `GET …/review?base=3&proposal=<uuid>&alongside=<uuid>`. Check that the response echoes both IDs in order in `pair` before offering joint publication. Older servers return a single suggestion. The preview and write both require compatible titles and disjoint changed lines or identical body text. The write recomputes the combined fields under the material lock. No replacement text supplied by the client is accepted in this operation. The resulting private history entry credits both `name` and `also`.

Each contributor can submit one suggestion per material, with a changed title up to 240 UTF-8 bytes or text up to 1 MiB, or both. Only the author may decide or restore. Two false flags reject a suggestion. A material revision change invalidates pending suggestions. Reload after HTTP 409. A successful write returns the material version.

For optional review presence, PUT to `/review/presence` under the material with `{"base":3,"lease":"<random UUID>","active":true}` every 15 seconds while visible. The response `{"others":1}` counts distinct other participants. Leave with the same lease and `active:false`. A late leave cannot remove a replacement lease. The endpoint rechecks current material access and rejects viewers, stale versions and additional fields. One lease per authenticated device lasts 45 seconds. Expired records are ignored immediately and cleaned up in bounded batches on subsequent joins. The shared PostgreSQL writer stores these short-lived records in an unlogged table. A failover may reset counts. Heartbeats never change the content revision or send workspace refresh notifications.

### Discussion

Readers can view a discussion whenever they have access to its material. Players, editors and owners can post. The server checks the current membership, campaign, material audience and exact material version in the same transaction. All requests require the material version as `base`. HTTP 409 means the material changed or a comment ID was reused with different content. Reload and review the current audience before retrying.

Start at `after=0` (the default). The response contains `comments` in ascending sequence order, `total`, `more` and `reactions`. Each comment has `id`, `seq`, `author`, `created_at`, `text`, and nullable `reply_to` and `reply_to_seq`. Use the final `seq` as the next page's `after` value. Each reaction has `emoji`, `count` and `mine`. Absent reactions have count zero.

Send a comment with `{"base":3,"text":"Who drew this map?"}`. To reply, include the parent comment UUID as `reply_to`. Parents must belong to the same material. Text must be nonblank and fit in 4,096 UTF-8 bytes. Retry a lost response using the same comment UUID and payload.

An optional `mention` on a comment identifies one member by UUID. Use the same mention on every retry. Ineligible recipients receive nothing and the response never reports delivery. Posting creates at most one alert per eligible follower or mentioned member, excluding the author of the comment.

Readers can send `{"base":3,"following":true}` to the preferences endpoint to follow future posts. Use `false` to unfollow. An optional `through` comment UUID acknowledges all alerts for this account and material through that comment. Send at least one preference. The discussion response includes `following` and each comment has `unread` and `mentioned` flags for pending notifications. The material list includes the caller’s `unread` count and up to twelve oldest `alerts`, each with a comment `id`, `seq` and `mention` flag. For each entry, `mentions` counts unread mentions of the caller. `first_mention` carries the oldest one in the same format, even beyond the first twelve alerts, or `null` when none remain. Recheck the version and comment ID before navigating.

Send a reaction with `{"base":3,"emoji":"👍","active":true}`. Use `false` to withdraw it. Include `comment_id` to target a specific post in that discussion. Each account can react once per emoji on each target, with up to 64 distinct emoji per target. Send a single Unicode emoji or a registered campaign name wrapped in colons, such as `:lantern:`. Each comment contains its own `reactions` list. Top-level `reactions` preserves the original eight choices for older clients. Merge it with optional `extra_reactions` to show every material reaction.

When `has_campaign_emojis` is true, fetch the campaign emoji list to resolve names to images. Upload with `{"png":"<base64>"}` and a name matching `[a-z0-9_-]{1,24}`. Send a static PNG of at most 96 × 96 pixels. PWQ re-encodes it and accepts up to 24 KiB of image data. Each campaign holds up to 32 names. A duplicate name or a full collection returns HTTP 409.

Discussion writes return `{"ok":true,"version":3}` for a material at version 3. Discussion activity leaves this version unchanged. Visibility changes, changes to the selected recipient set and deletion clear the discussion. Reordering the same recipients or editing the material text preserves it. Warn authors about losing discussions before changing audiences.

Deletion keeps the last material version keyed by workspace, campaign and material UUID. Sharing the same local UUID again advances that version so a delayed reply cannot enter the new discussion. Always read the returned version after creating a material.

## Notebook blocks and relations

Notes, handouts and Knowledge entries may include `tags` (32 labels of up to 64 UTF-8 bytes), `related` (64 visible material UUIDs in this campaign), `png` (one base64 PNG, 512 KiB and 2048 × 2048 maximum) and, on notes and handouts by GMs only, `secrets` (32 objects with a UUID `id` and up to 16 KiB of nonempty `text`). Omission preserves existing fields. Empty arrays remove entries. Use an empty string to detach the PNG. The material list removes invisible targets, omits image bytes and withholds unrevealed blocks from non-GMs.

When changing the audience of a Knowledge entry, send the reviewed tags and related IDs. If retaining an existing cover, include `reviewed_cover: true` after the author checks the new audience. Omitting these fields preserves them when the audience stays the same. Inline illustrations and secret blocks remain exclusive to notes and handouts.

Send `PUT /api/v1/workspaces/{wid}/campaigns/{cid}/materials/{id}/secrets/{block}` as the GM author with `{"base":4,"revealed":true}`. Use the current revision and confirm the audience before submitting. Send `false` to hide the block. The response includes the new version. Reload after a conflict. A regular material save cannot reveal a new or edited block.


## Distributed microphone API

Use a browser login with session edit and unrestricted recording access. Under `/workspaces/{w}/sessions/{c}/{s}/microphone`, GET returns the active room ID, opening and current server times in Unix milliseconds, and consent statuses. Owner POST opens a room for 24 hours. DELETE on `/{room}` revokes it. The browser invitation fragment is `#mic={w}/{c}/{s}/{room}`. Keep credentials in the authorization header.

POST on `/{room}` with `{"action":"consent","consent":true,"label":"River"}` creates a take. Keep the returned draft key out of logs and URLs. Use the returned take ID in the actions `tick`, `stop`, `approve` and `discard`. A stopped, approved take can upload only to its assigned `pwq-mic-` name with the take ID as Upload-Id. Use the standard audio chunk protocol with a canonical 16 kHz mono PCM16 WAV. The first chunk must contain the entire 44-byte header. A completed track adds `room` and `opened_ms` to the audio manifest. Sample zero represents that room clock. Access is rechecked on every chunk and after storage I/O.

## Campaign replication

Apply migrations through 0086 before linking updated clients. See [Server plugins](plugins.md) for the optional extension API. Under `/api/v1/workspaces/{w}/campaigns/{c}` the following endpoints require a current authorisation check on every request.

| Request | Result |
| --- | --- |
| `GET /sync` | Version 1 inventory scoped to the authenticated account, workspace and campaign. Revisions are opaque strings. A cursor describes only that visible inventory. |
| `GET /sync?cursor=…` | If unchanged, retain the inventory. Otherwise replace it with the returned inventory. |
| `POST /sync` | Supply `version`, `account`, `workspace`, `campaign` and a `known` map from the previous inventory. Apply changed `resources` and evict `removed` keys only against that same checkpoint. |
| `GET /sync/{kind}` | Read the signed-in author's private version and body for an authorised section. |
| `PUT /sync/{kind}` | Submit `account`, a fresh UUID `operation`, integer `base` (zero for creation) and the projected `body`. Retry the same operation with the same payload after a lost response. Re-read after a 409. |

Inventories require copy permission. They cover completed sessions, permitted recording tracks, cloneable documents and their attachment and discussion revisions. Notifications invalidate a checkpoint. They never grant access to a resource. The server retains the latest per-resource change stamp. It can determine removals from the caller’s prior keys without distributing a history of deleted IDs. A lost permission, failed request or changed account must never be interpreted as an instruction to delete the original archive.

Copy permission is required for the inventory and every metadata section. A full browser sign-in or interactive desktop or Android sign-in enables metadata. A desktop QR grant inherits eligibility from its approving native login. Manual device tokens, pre-upgrade native tokens and browser QR credentials lack this grant. Their inventory omits private sections. Requests to those sections return 403 with `PWQ-Sync-Denied: credential`. Other permission refusals use ordinary 403. Expired or revoked credentials return 401.

- Only the author can access their data. Campaign owners can sync `roster`, `actors`, `chapters`, `references`, `identities`, `attribution` and `foundry`. Foundry accepts only document and revision identifiers.
- Members can sync their own `atlas`, `views`, `vocabulary`, `pins` and `searches`. Searches also require transcript access.

The inventory includes `metadata_allowed` for credential eligibility and an opaque `access` revision for permission changes, including on unchanged responses. Neither field grants access. A content-only cursor change should not retry a refused write. Preserve pending operations when the server omits private revisions. Older servers can omit both fields.

Keep each sync request within 16 MiB and each comparison within 100,000 known keys. The dedicated media, recovery and document APIs still control content downloads. Use `GET /recovery?attachments=true` only for an explicit image request, paging by `after` one document at a time.

Send `documents: true` with a plain-text `POST /search` query for up to 100 visible document IDs alongside the dialogue page. Intersect hits with the current authorised document list. Titles, body and tags are indexed. Secret block text is excluded.

Run `python3 tests/server/replication.py` with the server binary available, and `python3 tests/server/desktop.py` for the native client round trip. After building the hybrid portal, run `node tests/studio/session-offline.mjs --firefox` with Chrome, Firefox and geckodriver installed.
