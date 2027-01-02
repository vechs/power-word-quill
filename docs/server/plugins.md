# Server plugins

PWQ Server can host account settings, transform explicitly submitted text and deliver selected events to a service. An installation can also select one provider for account allowances and optional billing. A normal self-hosted server needs no registry, external service or billing migrations.

## What runs where

| Choice | What the operator deploys | Where code runs |
| --- | --- | --- |
| `declarative` | A YAML manifest | The installed client draws known controls |
| `wasi` | A manifest and a WebAssembly command | PWQ Server executes the transform in a bounded interpreter |
| `service` | A manifest plus a separately deployed process | The process serves versioned HTTP requests and owns its database |

**OCI is a distribution format.** Mount or copy the reviewed manifest and optional module into a read-only directory. Start a service as its own workload. PWQ never pulls images, takes a container socket or launches executables from this directory. Pin images by digest for a repeatable deployment.

### What a player sees

PWQ validates declarations at startup. Clients receive plain data from account settings or capabilities. Shared Rust converts the data into a page model. Desktop and Android draw GPUI controls with the installed theme, glyphs and text input. The hybrid browser draws equivalent accessible HTML using its own Rust WebAssembly application. A phone never downloads or runs the plugin binary.

Open **Preferences** on desktop, **Settings → PWQ Server** on Android, or **Preferences → General** in the hybrid browser. The classic fallback, standalone tour and read-only iOS prototype have no plugin editor. See [client implementation and parity tests](../development/shared-ui.md#render-plugin-account-pages).

## Reuse a component

Use the [device library](../guide/plugin-library.md) for offline, user-installed tools. Server plugins can also request existing authorised dashboards. The server expands named presets in the plugin's own manifest before checking scopes and grants. Pages, sections and controls can each reuse a preset. The client receives the expanded declarations.

```yaml
ui:
  components:
    check: {type: toggle}
    setup: {component: form, location: account, icon: book}
  pages:
    - extends: setup
      id: preparation
      title: Prepare the table
      presentation: workspace
      navigation: [navbar, knowledge, account-menu]
      controls:
        - {extends: check, key: audio, label: Check audio}
        - {extends: check, key: seats, label: Confirm attendance}
```

Choose `inline` for the usual host page (default), `workspace` for a dedicated body or `modal` for a temporary overlay. Shortcuts are optional. Use `tab` for a shorter label. The host chooses placement on compact screens and may group links in a menu. A shortcut cannot grant access. The bundled Compass example demonstrates both a workspace and a modal.

Give each preset a distinct name. Declare the base `component` or control `type` directly in the preset. A page can contain sections or controls that reference other presets, but presets cannot inherit from each other. Override presentation, titles, labels and icons at the point of use. Supply an ID or key per instance. Data sources, formats and actions remain fixed. Unknown types and unused presets fail validation. Only components in the shared plugin vocabulary are exposed. New host widgets need a binding and renderer support.

## Try a page

From the repository root, save this as `registry.yaml` in a temporary directory. Replace the directory with the absolute path to the examples in the server's filesystem.

```yaml
directory: /opt/pwq/plugins
installed:
  - id: reading
    manifest: reading/plugin.yaml
    enabled: true
```

Mount `plugins/examples` read-only at `/opt/pwq/plugins` and the registry at `/etc/pwq/registry.yaml`. Set `PWQ_PLUGIN_REGISTRY=/etc/pwq/registry.yaml` or set `plugins.registry` in the server configuration file. For Compose add both mounts to the existing server service and keep all current data volumes. Use the same registry on every replica.

Run `quill_server --check-config` with the server configuration. It checks files and grants without contacting services or PostgreSQL. Apply schema 86 following [the deployment guide](deploy.md). Start the server, sign in and save a **Session digest** preference. Reopen it from a second signed-in client. The example only stores preferences. It never sends an email.

To include the cleanup example, build the files with `podman build -t localhost/pwq-example-files:v1 -f plugins/Containerfile plugins`. Mount the image contents and use `plugins/registry.example.yaml`. The resulting image has no runnable command. To build the module directly, run the following from the repository root.

```sh
rustup target add wasm32-unknown-unknown
rustc --edition 2024 --crate-type cdylib -O -C strip=symbols \
  --target wasm32-unknown-unknown plugins/examples/cleanup/cleanup.rs \
  -o plugins/examples/cleanup/cleanup.wasm
```

## Write a manifest

```yaml
apiVersion: plugins.pwq.app/v1
kind: Plugin
metadata: {id: reading, name: Reading preferences, version: 1.0.0, publisher: PWQ examples}
runtime: {type: declarative}
ui:
  pages:
    - id: digest
      location: account
      title: Session digest
      component: form
      icon: book
      controls:
        - {key: summary, type: toggle, label: Include a summary}
        - {key: frequency, type: select, label: Frequency, options: [Weekly, Monthly]}
        - {key: signature, type: text, label: Closing line}
```

Use lowercase ASCII letters, digits and hyphens for IDs and keys, up to 48 characters. Versions have three numeric parts. Each registry accepts up to 32 installations. Limit a plugin to eight pages and each form to eight controls. The combined limit is 32 pages and 384 KiB of declarations. Selects accept up to 16 unique choices. Text values accept up to 256 characters without control characters. Use `book`, `spark`, `credit-card` or `receipt` for the icon.

Use `information` with plain `text` for read-only content. A plugin cannot set checkout destinations, inject JavaScript or supply an arbitrary window. Adding a new control type requires support in the server, shared Rust model and renderers. Older clients skip unsupported pages.

### Declare a dashboard

Use `component: dashboard` to choose sections. Each page has one location. A section can provide a plain `title` and local `icon`. Hosts supply translated default labels. Custom labels are displayed literally. The optional page `tab` is a short label of up to 32 characters.

| Location | Component | Source or action | Format |
| --- | --- | --- | --- |
| account | summary-card | `account.subscription` | Tier and status |
| account | usage-meter | `account.storage`, `account.intelligence` | `bytes` |
| account | usage-meter | `account.campaigns` | `count` |
| account | usage-meter | `account.budget` | `currency` |
| account | comparison-table | `catalogue.plans` | Local offer comparison |
| account | action | `billing.compare`, `billing.manage` | Compare locally or open management |
| workspace | summary-card | `workspace.overview` | Selected workspace |
| workspace | usage-meter | `workspace.campaigns` | `count` |
| campaign | summary-card | `campaign.overview` | Selected campaign |
| campaign | usage-meter | `campaign.sessions` | `count` |
| campaign | action | `campaign.sessions`, `campaign.notebook` | Open a permitted destination |

Use `source` for data and `action` for commands. Only meters accept `format`. Declare one to twelve distinct bindings per dashboard. PWQ rejects unknown bindings, incorrect units, cross-scope sections and a compare shortcut without a table. The host arranges the controls for the screen and preserves meter order. Status badges, meter grids and offer cards use the active theme.

Try `plugins/examples/compass/plugin.yaml` by adding the following item under `installed` alongside the reading example. Restart the server with the updated registry.

```yaml
  - id: compass
    manifest: compass/plugin.yaml
    enabled: true
```

In a signed-in browser open **Workspace settings → General** or the cloud icon in the campaign picker. On desktop and Android open server preferences with a connected campaign selected. Each count reflects the current authorised library. Empty campaigns and view-only sessions may appear differently on native clients with a smaller synced catalogue. These counts are for navigation. Account quotas come from the provider.

Only the selected billing provider can fill the managed account slot. For example, this page offers a storage meter without a subscription action.

```yaml
ui:
  pages:
    - id: storage
      title: My allowances
      tab: Limits
      location: account
      icon: book
      component: dashboard
      sections:
        - {component: usage-meter, source: account.storage, format: bytes, title: Archive}
```

Use the complete `tests/studio/fixtures/plan-page.json` example for comparison and payment controls. A direct browser session can start checkout from an available offer or open the subscription portal when authorised. Verify and confirm a purchase with the payment provider. Desktop and Android compare locally and hand management to the browser. Checkout URLs, credentials and provider price IDs stay outside plugin declarations.

Update PWQ Server before deploying dashboard manifests. Keep compatible clients installed for each supported page. Legacy `plan-comparison` and `subscription-manager` declarations are translated into the same control set. A managed server that omits plugin discovery retains its plan entry. An explicit empty inventory withdraws it. Capabilities carry page definitions only. Read saved form values from account settings.

The public `compatibility.json` advertises contract versions. An authenticated client reads `GET /api/v1/account/settings` and sends `POST /api/v1/plugins/reading/pages/digest` with all fields.

```json
{"version":"1.0.0","revision":0,"values":{"summary":true,"frequency":"Weekly","signature":"Until next time"}}
```

Settings belong to one account, plugin, page and version. They stay in PWQ. The service never receives the form or the user's credentials. After a conflict, refresh the page and review changes before saving again. Restarting with the previous version restores its own settings. A new version starts with defaults.

## Services and events

The Python example in `plugins/sdk` includes a development server, SQLite receipts, tests and TypeScript wire shapes. The separate connector's `link-check` example validates Foundry link syntax without accessing a world. Run a service with its own isolated data store. The registry supplies a service origin and a mounted `credentials_file` with a printable key of at least 32 characters. Use TLS or an authenticated encrypted service mesh. PWQ uses bearer authentication, a five-second timeout, a 256 KiB response limit and no redirects.

| Declaration | Required operator grant | Data offered |
| --- | --- | --- |
| `provides: [transform]` | `input.transform` | Submitted text only |
| `account.created.v1` | `accounts.identity.read` | Account ID |
| `campaign.created.v1` | `campaigns.metadata.read` | Workspace and campaign IDs |
| `session.published.v1` | `sessions.metadata.read` | Workspace, campaign and session IDs |

List events in `subscriptions`. Declare matching `permissions` in the manifest and `grants` in the registry. A required service must pass `GET /v1/health` returning `{"status":"ok","api":1}` before startup. Optional failures appear in [Operator](operations.md). Health is checked every 30 seconds.

PWQ commits each event alongside its originating change. It sends `POST /v1/events` with `id`, `type` and `data`. Commit the receipt and effect together before returning 204. Retries retain the event ID and delivery order can vary. After ten attempts the event remains pending and the plugin shows degraded. Repair the receiver before replay. A database owner can requeue one expired claim with the following parameterised statement, preserving the receipt ID.

```sql
UPDATE pwq_plugins.delivery SET attempts = 0, due = now()
WHERE plugin = $1 AND event = $2 AND attempts >= 10 AND due <= now();
```

For a transform, a full account posts `{"version":"1.0.0","input":"  Hello  "}` to `/api/v1/plugins/cleanup/transform`. The result is `{"output":"Hello"}`. A service receives only `{"input":"…"}` at `/v1/transform`. For WASI, specify `runtime: {type: wasi, module: cleanup.wasm}`. The Preview 1 subset supports `fd_read` on stdin, `fd_write` on stdout and `proc_exit`. Export `_start` with no arguments or results and export memory for I/O. Each invocation has 16 MiB of memory, five million fuel units and 64 KiB of UTF-8 input and output. No network, environment, filesystem or clock is provided. Arbitrary WASI applications may require additional imports.

## Separate billing and quota databases

Use a disposable writer for a trial. Schema 83 installs generic accounting functions without activating them. The application owns resource counters, ownership transfers, model reservations and settlement. An independent service owns plans, price IDs, subscription events and its own migration ledger.

1. Migrate the target PWQ database, provision a separate service database and back up both. Keep existing commercial deployments on their current path during evaluation.
2. Select the manifest ID under registry `providers.entitlements`. Set `required: true`, declare `provides: [entitlements]` and grant `accounts.identity.read`. For checkout, add `billing` to provides and set `providers.billing` to the same ID.
3. Drain managed jobs and resolve staged transfers. Stop writers. As schema owner run `SELECT public.pwq_enable_policy();` once on the target. It refuses a mixed provider. There is no live downgrade switch. Verify `SELECT public.pwq_policy_enabled();` and start matching replicas.
4. Verify one synthetic account, a denied over-limit write, a transfer and provider outage recovery. PWQ refreshes via `POST /v1/policy` with only the account ID. Revisions must increase when the snapshot changes. Expired grants block resource growth. Current permissions remain authoritative. Review `tests/server/plugin_provider.py` and `tests/server/plugin_policy.py` for complete sample responses and concurrency checks.
5. Protect `/cloud/checkout/{offer}` and `/cloud/portal` behind normal PWQ sign-in. Only a direct login can initiate payment. For managed relay checks, explicitly grant `relays.verify` and mount an independent `verification_file`. The callback checks exact assignments and returns only booleans.

For rollback, stop writes and restore the matched database pair and pinned images. Reconcile external payments before reopening. Do not run two billing writers or replay a checkout.

### Scoped access and personal backups

Migrations 85 and 86 add the grant and snapshot ledgers to the application database. Create the restricted `pwq_runtime` role before migrating. Keep the provider disabled on ordinary self-hosted installations. A complete split imports accounts, grant digests, call history, backup objects and restore receipts into the new PWQ writer while offline. Retain object keys and access to the same storage. A policy import alone cannot restore those records.

Only the required entitlement provider can declare these services. Route the following paths to PWQ under its configured base path. No plugin receives a user login or reads the campaign tables.

| Manifest declaration | Client operations |
| --- | --- |
| `billing` | Direct logins can read `GET /cloud/account` and request checkout or the portal. |
| `gateway` | Issue, list and revoke keys under `/cloud/grants`. Use API keys for `/cloud/v1/{tool}` and change queries. Use MCP keys for `POST /cloud/mcp`. PWQ checks current campaign access, scope and the shared minute allowance on each call. |
| `backups` | List snapshots at `/cloud/backups`, create at `POST /cloud/backups/{workspace}/{campaign}` and download or delete by key. Review `GET /cloud/backups/{key}/preview` before submitting a selection to `POST /cloud/backups/{key}/restore`. |

For backups, add `backups.store` in both manifest permissions and registry grants. Mount `service.backup_credentials_file` with a separate printable secret of at least 32 characters. The provider must return `"backups": true` in its authenticated health result. Its private `/v1/backups/{payer}/{id}` endpoint stores opaque compressed bytes using create-only PUT, GET and idempotent DELETE. Limit access to this service to the PWQ hosts. Compressed data still contains private content. Keep it out of logs.

PWQ reserves storage before publication, verifies readback and rechecks the source revision. Pending cleanup counts against storage until deletion completes. Restores create private copies after a second authorisation check. Preserve restore receipts to avoid duplicating a previously restored document. Stop legacy backup workers before enabling the new scheduler.

## Maintenance and checks

Operator can pause optional plugins. A pause preserves settings and queues new events. To retire a plugin, disable its registry entry across every replica before removing files. Plan a coordinated restart for registry changes. Do not run different registry versions against the same writer. Preserve event receipts for rollback.

Run the following checks on disposable databases with the server binary and PostgreSQL tools on PATH. Build the hybrid bundle before the browser check.

```sh
PWQ_SERVER="$(command -v quill_server)" python3 -B -m unittest discover -s plugins/sdk -v
python3 tests/server/plugins.py
python3 tests/server/plugin_provider.py
python3 tests/server/plugin_policy.py
python3 tests/server/plugin_gateway.py
python3 tests/server/plugin_backups.py
PWQ_SERVER="$(command -v quill_server)" node tests/studio/plugins.mjs --firefox
```

For native verification see the [shared UI guide](../development/shared-ui.md#render-plugin-account-pages).
