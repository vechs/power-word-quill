# Workspace operations

Self-hosted and managed deployments use the same server executable and commands. Run them from a trusted operator environment with `PWQ_DATABASE_URL` pointing at the PostgreSQL writer. The one-shot database commands do not open a public port. The optional dashboard runs in a separate loopback process. Run [schema checks and migrations](deploy.md#check-and-apply-schema-updates-separately) first.

Run `quill_server --help` locally to list operator commands without database access.

## Provision a separate workspace

Use this for a new owner with an independent workspace on the same server. For an existing account, use [invitations and membership controls](collaboration.md). Normal installations can still use [first-run setup](deploy.md).

1. Generate a fresh workspace UUID. Use a password manager to generate a unique random owner password. Store the request outside the checkout in a private temporary file readable only by the operator (mode `0600`) or use a secret manager to pipe it directly.
2. Provide all five fields below. Replace the example ID, name and username. The placeholder password is deliberately too short.
3. Check the writer host and database name. Replace `pwq` with the database name to confirm. Never pass the request in a command argument.
4. Verify the workspace ID and `created` flag. Deliver the password privately, have the owner [change it](signin.md) and securely discard the temporary request. The password remains usable until changed.

```json
{
  "workspace_id": "5d0fe9e0-64a6-458f-bd80-8a19a5d09f42",
  "name": "Example guild",
  "owner": "guild-owner",
  "password": "REPLACE",
  "recording_limit": 10737418240
}
```

```sh
quill_server --provision-workspace --confirm-database pwq < /secure/request.json
```

The request accepts at most 8 KiB. Passwords must be 12 to 512 UTF-8 bytes without line breaks or NUL. The operator recording limit is measured in bytes per workspace. Use `null` for unlimited storage or `0` to block new reservations. A lower owner limit still applies. Other workspaces, including those created later by the same person, have independent limits.

A single transaction creates the workspace, owner, limit and audit event. Replaying the same request after a lost response returns `created: false` while the original workspace, ownership, owner credentials and operator limit still match. A conflicting retry fails without attaching an existing account or resetting a password. On a newly migrated empty database, creating this first owner before starting the web process also satisfies initial account setup.

## Managed intelligence allowances

Check an existing account by user UUID. The report contains the plan, a short-lived revision for changes, and settled and reserved source bytes for the current UTC calendar month. Keep the report private.

```sh
account=be5c63ba-63a3-456c-8261-9d63e274cb04
quill_server --intelligence-plan "$account"
```

For a grant or renewal, prepare a private JSON file (maximum 8 KiB). Choose a positive monthly allowance in source bytes, the managed worker region (1–48 lowercase ASCII letters, digits or hyphens) and a future UTC expiry in whole seconds.

```json
{"monthly_bytes":104857600,"region":"eu-1","valid_until":"2030-01-01T00:00:00Z"}
```

Replace `REVISION` with the reported revision (`absent` for a first grant) and confirm the writer database name. Run only the intended operation.

```sh
quill_server --set-intelligence-plan "$account" --if-current REVISION --confirm-database pwq < /secure/plan.json
```

To withdraw the allowance, check the plan again and use its latest revision.

```sh
quill_server --retire-intelligence-plan "$account" --if-current REVISION --confirm-database pwq
```

An exact retry returns `changed: false`. If another operator changed the plan, review a fresh report before retrying. Retirement and renewal preserve settled usage. The commands leave workspace and campaign access unchanged and do not process payments.

## Default recording limit for new workspaces

By default, new workspaces have unlimited logical recording storage. Operators can set a starting limit for future workspaces created through the browser or on first launch. All replicas use the same PostgreSQL policy. Existing workspaces keep their own limits, even if they had no limit before upgrading. The explicit `recording_limit` on private operator provisioning takes precedence over this default.

1. Run `quill_server --usage-report` and read `default_recording_limit`. A JSON `null` corresponds to `unlimited`.
2. Verify the target database, then replace the database name, desired number of bytes and expected prior value below. This sets 10 GiB for each new workspace.

    ```sh
    quill_server --set-default-recording-limit 10737418240 --if-current unlimited --confirm-database pwq
    ```

3. Check the returned `default_recording_limit`. The command refuses a conflicting change and reports `changed: false` if the requested value already applies. To return to unlimited storage for future workspaces, use `unlimited` as the new limit with the current number of bytes after `--if-current`.

Each workspace receives its own ceiling when created. This policy does not cap the combined usage of multiple workspaces or enforce a volume-wide maximum. Use [per-workspace limits](media.md#workspace-recording-limits) for existing workspaces.

## Monitor recording reservations

Run the read-only snapshot against the writer once per installation, even when serving multiple regions. It uses the same accounting as [Workspace usage](media.md#workspace-recording-limits). It counts each upload only once, including retries through other replicas.

```sh
quill_server --usage-report
```

The JSON document includes `version` (currently `1`), `as_of_unix` (UTC seconds from PostgreSQL), `default_recording_limit` and `workspaces`, sorted by UUID. Process only complete JSON from a successful command. Treat these reports as private administrative records. They omit names, credentials, item IDs and content.

| Field | Meaning |
| --- | --- |
| `workspace_id` | Workspace UUID shown to the owner in Settings |
| `members`, `sessions`, `tracks` | Current membership, visible sessions excluding deleted sessions, and stored tracks |
| `received`, `retired_bytes` | Bytes recorded in the manifest, including the reported subset for retired uploads |
| `reserved`, `pending` | Logical bytes charged including unfinished reservations, and count of those unfinished uploads |
| `owner_limit`, `operator_limit`, `effective_limit` | Limits in bytes. The lower configured limit applies. A missing ceiling is `null`. |
| `available` | Remaining bytes, zero when exhausted and `null` when unlimited |
| `pressure` | `unlimited`, `normal`, `high` at 80% reserved or `full` at the limit, including a zero cap |

For ongoing alerts without workspace identifiers, enable the [private cluster gauges](deploy.md#monitor-shared-recording-and-worker-capacity) and watch for `high` and `full`. These are instantaneous logical counts. They exclude database, staging, backup and object version storage. Keep separate disk and bucket monitoring. The report makes no billing decisions and retains no usage history.

## Remove expired sign-in records

Expired grants already fail authentication. To limit metadata retention, preview a batch from the writer. The optional maintenance command leaves current and recently expired grants alone. Some sign-in flows already discard their own expired requests sooner.

```sh
quill_server --expired-grants
```

Review the per-table `counts`. Verify the writer and replace `pwq` with the expected database name before applying a batch.

```sh
quill_server --prune-expired-grants --confirm-database pwq
```

Both commands return JSON. `applied` is true only after a successful commit. Counts cover at most 1,000 rows per type that expired more than 24 hours ago. The command checks invitations, sign-in and device tokens, playback grants, QR and OAuth requests, OAuth grants and pending role hints. It skips devices with dependent records to prevent cascading removal. Run another preview after each batch. A device may become eligible once its dependent grants have been removed. Activity during cleanup can change the figures.

A lock timeout rolls back the entire batch. Schedule one maintenance runner for the installation, outside upgrades. Keep identity links, memberships, credentials for active sessions, audit history, recordings and worker data under their own policies. For an active lost device, [revoke it](signin.md) immediately. Pruning only affects expired records.

## Operator dashboard

For a health check, look at the available pools and queue before opening support tools. Compare consecutive readings before intervening. The screenshots use a disposable operator database.

[![Operator view with health checks, server pools, worker queues and support tools](../images/operator.png)](../images/operator.png)

[![Recent health showing writer utilisation, ready pools and waiting jobs](../images/operator-history.png)](../images/operator-history.png)

Open **Plugins** to review the installed versions, runtime, availability and
pending event counts. This section stays hidden on installations without plugins.
Observers have read-only access. Operators can confirm **Pause** or **Resume**
for an optional plugin across the entire instance. Required plugins remain under
deployment control. Refresh the dashboard after a lost response before deciding
whether a change is still needed. Reapply `deployment/operator.sql` after migrating
an existing writer to grant the two restricted functions. The anonymous trend
export excludes the plugin inventory.

**Recent health** compares writer utilisation, ready pools and waiting jobs across the last 20 successful checks since unlock. The latest check appears first. Flags mark writer use at or above 90% and unavailable pools. Focus the history table and use Page Down to inspect older readings without scrolling past Support tools. Locking the dashboard clears this history. Exports contain only the current snapshot.

The visible console rechecks aggregate health every 30 seconds and when it returns to the foreground. The refresh icon checks immediately. Background reads never submit a support action or keep an idle login alive. Look up records again for updated details.

Run a separate `quill_server --dashboard` process on the administration host.
Use one dedicated database login and one private listener per operator. Keep
these off the application ingress. A campaign owner or application administrator
cannot unlock this console using an application token.

1. On the migrated writer, create NOLOGIN roles `pwq_observer` and `pwq_operator`. Run
   `psql -X -v ON_ERROR_STOP=1 -f deployment/operator.sql` as the trusted
   schema owner. Reapply the script when upgrading the console. Grant only `pwq_observer` for health monitoring or
   `pwq_operator` for support to an otherwise unprivileged login. Do not grant table privileges,
   schema creation, ownership, or membership of the application roles.
2. From an isolated terminal supply that login's writer URL in
   `PWQ_DATABASE_URL`. Set a short lock and statement timeout on the login.
   Generate a random 32-byte key in a password manager, encoded as 64 hex
   characters. Set `PWQ_OPERATOR_KEY_SHA256` to the hexadecimal SHA-256 digest
   of that exact text without a trailing newline. Keep the original key on
   the operator's device. Do not use the bootstrap password.
3. Optionally set `PWQ_OPERATOR_POOLS=east=https://east.example.org,west=https://west.example.org`.
   Each named entry should serve this installation. Health probes use the
   host's root `/ready`. Password recovery uses the **first** pool's base
   path and the existing rate-limited verified email flow. Without a pool,
   recovery is unavailable. A successful request does not confirm delivery.
4. Start the command without media, object store or provider secrets. The
   default address is `127.0.0.1:8810`. Override with `PWQ_OPERATOR_BIND` using
   a loopback address. For remote use forward the same port through SSH
   (`ssh -N -L 8810:127.0.0.1:8810 operator@example.org`). Open
   `http://127.0.0.1:8810/` and enter the key. Lock the page after use.
   Rotate the key by changing its digest and restarting this process.

Read the health figures together before deciding on a support action.

The **operational checks** panel points to unavailable probes, writer pressure, jobs waiting without recent workers, waits over ten minutes, expired leases and overdue intelligence runs. These checks use the current sample only. They do not restart work or change permissions.

Use **Export anonymous health counts** to save a JSON snapshot for troubleshooting. It includes the observation time and numeric pool, connection, worker and queue totals. It omits endpoint names, identifiers, support lookups and credentials. A delayed update disables export until a fresh overview arrives.

- **Server pools** probe each configured endpoint. A successful response from a load balancer can hide a failed replica. Check the [private gauges and smoke tests](monitoring.md#check-a-rollout) for the individual replica, event listener and optional bucket probe.
- **PostgreSQL** compares the writer's [connections across all databases](https://www.postgresql.org/docs/17/monitoring-stats.html#MONITORING-PG-STAT-DATABASE-VIEW) with its [ordinary connection capacity](https://www.postgresql.org/docs/17/runtime-config-connection.html#GUC-MAX-CONNECTIONS). Reserved slots are excluded from capacity. The dashboard warns at 90% of ordinary capacity. The count includes other clients and privileged connections, so it can exceed that threshold. Inspect each application pool separately before scaling.
- **Workers** counts registered workspace workers seen within five minutes or holding a live lease. A busy worker can count as recent. A worker without the requested model cannot serve that request.
- **Worker queues** measure wait from eligibility, or from the current intelligence step. Scheduled jobs are waiting for their start time. Expired leases and intelligence runs past their deadline are separate. Campaign cleanup applies only to expired inference jobs. It does not restart intelligence runs.

Lookups require an exact account, workspace or workspace/campaign ID.
Use a support ticket to obtain the IDs. Operators can revoke devices, revoke
open campaign invites, set a workspace recording ceiling and resolve up to
50 expired jobs per confirmation. Model calls never replay. The dashboard
does not read content or grant membership. Recovery accepts a username but
does not return addresses or reset codes.

The schema owner should restrict and periodically prune `pwq_ops.audit`
according to local retention policy. It records the database principal,
timestamp, action, target IDs where applicable and affected count. It contains
no message bodies or usernames. Run `python3 tests/server/dashboard.py --browser`
with the built server on PATH for the disposable integration test. Add
`--bench` to time the overview on a synthetic history with a quiet and a busy
queue. After changing the sampler's queue definitions, regenerate the
standalone SQL with `python3 tests/server/dashboard.py --write-queues` and
review the schema-qualified table names before deployment.

The console embeds its own copy of the shared SVGs so it works without the
portal. Regenerate them with
`PWQ_WRITE_OPERATOR_ICONS=1 cargo test --locked -p quill_design --test operator_icons`
and run the same test without the variable to check for drift.
