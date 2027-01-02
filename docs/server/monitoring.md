# Monitor PWQ Server

Use the same private monitoring setup for a home server or several regions behind one HTTPS origin. The server, clients and optional inference workers operate without Prometheus. These examples do not install a service or send notifications.

## Check a rollout

Run the [smoke check](examples/smoke.py){ download="smoke.py" } from a trusted host against your configured origin. It needs Python 3.10+ and the standard library. It sends five GET requests with no credentials, follows no redirects, does not log in, and closes the WebSocket after checking the upgrade. Its JSON report contains fixed check names, outcomes and HTTP statuses. Exit codes are 0 for success, 1 for a failed check and 2 for invalid configuration.

```sh
python3 deployment/smoke.py https://quill.example.org
```

For a [subpath installation](deploy.md#hosting-under-a-subpath), add `--base-path /tools/pwq` to match `PWQ_BASE_PATH`. This prefixes the workspace and WebSocket requests. The probes stay at the root, so run the check on loopback if the public proxy forwards only the application path.

The check expects `/health` and `/ready` to return 204, anonymous workspace access to return 401 and public `/metrics` access to return 403 or 404. It checks for a valid WebSocket handshake on `/api/v1/events`. If your proxy redirects all unauthenticated users to a sign-in page, verify the native client and API routes before enabling traffic. Keep certificate checks enabled. For an internal HTTPS service, pass `--ca /private/ca.pem` with your trusted CA bundle.

You can also run it inside a replica's network namespace over numeric loopback HTTP. The following example requires private gauges at 127.0.0.1:8701. Use `--require-bucket` only for a bound S3 deployment and `--require-sampler` only on the designated sampler. Wait for its first successful reading.

```sh
python3 deployment/smoke.py http://127.0.0.1:8700 --metrics-port 8701 \
    --require-bucket --require-sampler
```

The optional checks verify that the local replica is accepting traffic and listening for database events. A failed configured bucket probe or aggregate sample also fails the check. Local gauges describe that replica alone, even if the origin is load-balanced. Check each region independently and test an authenticated publish, recording and playback with synthetic data before wider rollout. The smoke check cannot prove that users have the right grants or that all replicas serve the same media.

## Collect metrics

1. Set `PWQ_METRICS_LISTEN=127.0.0.1:8701` on each replica. The endpoint has no authentication. Run the collector on the same host or in the same network namespace. In Kubernetes use a local collector sidecar. Keep port 8701 off the public Service and Ingress.
2. On one designated replica per writer, optionally set `PWQ_CLUSTER_METRICS_SECONDS=60`. Give only this scrape target the label `pwq_sampler="true"`. Remove that label if sampling is disabled. Duplicate samplers report the same database totals and add load.
3. Save the [Prometheus configuration](examples/prometheus.yaml){ download="prometheus.yaml" } and [alert rules](examples/pwq.rules.yaml){ download="pwq.rules.yaml" } together. Merge them into your existing private configuration if applicable. The example targets one local process. Keep `job_name: pwq`, choose an opaque `installation` per PostgreSQL writer, and give each replica a distinct `instance` and a `region`. Keep campaign names, user identifiers, object keys and tokens out of labels.
4. Validate the configuration before reloading your collector. Verify that the target is healthy and `pwq_event_listener_up` is 1. When enabled, verify that `pwq_cluster_sample_up` becomes 1. Wire the alerts to your own private notification channel. The sample rules assume a 30-second scrape interval and a 60-second cluster sampler.

```sh
promtool check config prometheus.yaml
promtool check rules pwq.rules.yaml
```

Each metric family includes a help line in the private response. Check the actual output locally with `curl -fsS http://127.0.0.1:8701/metrics | promtool check metrics` from the replica namespace.

The [metric catalogue](deploy.md#health-probes-and-monitoring) explains the readings and their scope. Keep the load balancer probing `/ready` independently. A successful metrics scrape alone cannot establish readiness or playback integrity.

## Use the Compose collector

For a single Compose host, the optional [monitoring override](examples/monitoring.yaml){ download="monitoring.yaml" } starts a Prometheus container inside the PWQ server's network namespace. PWQ metrics and the collector both listen on **container loopback**. No extra ports are exposed on the host. The collector has its own data volume and no database credentials or recording mount.

1. Place `monitoring.yaml` beside your [base Compose file](deploy.md#compose-reference). Keep the [configuration](examples/prometheus.yaml) and [rule file](examples/pwq.rules.yaml) in a directory containing no secrets. The checkout uses `../monitoring` relative to the Compose directory. For downloaded files, set `PWQ_MONITOR_CONFIG` in your private `.env` to the absolute directory containing the two files.
2. Set `PWQ_PROMETHEUS_IMAGE` in `.env` to a trusted, pinned `prom/prometheus` image including promtool. Leave the target as `127.0.0.1:8701`. The override enables 60-second cluster samples. Set retention and disk alerts for the collector's own volume as well.
3. Include the monitoring override in subsequent Compose commands. Starting it recreates the server to apply its listener settings. Schedule a maintenance window and preserve any existing editor or worker overrides.

```sh
docker compose -f compose.yaml -f monitoring.yaml config --quiet
docker compose -f compose.yaml -f monitoring.yaml up -d
docker compose -f compose.yaml -f monitoring.yaml exec monitor \
    /bin/promtool query instant http://127.0.0.1:9090 'up{job="pwq"}'
```

After the first scrape, expect one target with a value of 1. A host browser cannot reach this collector directly. Use a trusted private collector integration if sharing metrics with another system. The optional host textfile collector runs in the host namespace, so its loopback example requires a collector there too. Keep both services private.

## Respond to alerts

| Alert | What to check |
| --- | --- |
| Metrics unavailable | A scrape failed for three minutes or the entire job disappeared. Check your collector and the private listener. When using dynamic discovery, also compare discovered targets to the expected replica count per region. |
| Listener disconnected or readiness failing | Look for `pwq_replica` state changes and the first failing check. Confirm one writable PostgreSQL endpoint, compatible migrations and a persistent LISTEN session. Planned drain failures are excluded. |
| Database pool full | Check slow queries and the connection budget for **all** replicas, including rollout surge, before scaling out. |
| Media probe down | Check the S3 endpoint, credentials, expected bucket and [identity marker](media.md#bind-a-shared-recording-store). Never replace the marker to clear an alert. A disabled probe raises no alert. |
| Media failures | Inspect the operation. A read may fail after response headers have been sent. Check storage and run a [media audit](media.md#audit-and-clean-up-recordings) during maintenance. Repeated purge failures can also indicate a database problem. |
| Cluster sampler unavailable | The designated replica is reachable but its aggregate readings are missing or failed. Confirm opt-in, writer availability and query latency. Adjust the three-minute hold if you chose a longer interval. |
| Recording pressure | Check the [private usage report](operations.md#monitor-recording-reservations). A workspace has reached at least 80% of its limit. A deliberate zero limit is also full. Monitor physical space and object version retention separately. |
| Recording maintenance | Incomplete uploads and uncommitted writes can survive an interruption. Run the [offline media audit](media.md#audit-and-clean-up-recordings) to review work idle for seven days. A recently staged chunk protects its upload. The sampler reads only PostgreSQL and cannot find untracked files. |
| Deletion backlog | The durable deletion queue has remained nonempty for ten minutes. Check whether the count is falling and inspect purge errors and bucket access. A large active deletion can also trigger this warning. Do not clear intents manually. |
| Inference backlog or expired leases | Check job demand, configured models, permissions and workers assigned to the affected installation. A future scheduled job or the absence of workers alone does not trigger an alert. |
| Campaign intelligence backlog | An intelligence step has waited over ten minutes for three consecutive minutes. Verify worker compatibility, prompt capacity, regional routing and permissions. |
| Interrupted campaign intelligence | A run has had an expired lease or passed its deadline for at least five minutes. Check worker connectivity and renewal. Review progress and current access before asking the requester to retry. |

All thresholds are starting points. Verify them against normal load and your own recovery goals. Keep monitoring outside the failure domain of the service where practical.

## Monitor campaign intelligence

Enable [cluster sampling](deploy.md#monitor-shared-recording-and-worker-capacity) on a trusted replica. The private dashboard separates campaign reviews and questions from individual speech and language jobs. Each intelligence run counts once, even when it takes many model calls.

| Gauge | Interpretation |
| --- | --- |
| `pwq_cluster_intelligence_runs` | Counts by `state`. Runs waiting for their next step are `queued`. A current lease is `running`, a missing or lapsed lease on a running task is `expired`. Once the overall deadline passes, outstanding runs count only as `overdue` until retired. |
| `pwq_cluster_intelligence_oldest_queue_seconds` | Wait for the oldest queued step since submission, the last successful step or a manual retry. Zero when no steps are queued. |
| `pwq_cluster_intelligence_leases` | Current leases by `pool`. The `managed` pool includes sponsored runs. The `workspace` pool covers registered workspace workers. Several workers may share a managed credential, so this measures busy slots only. |

The existing recent-worker gauge includes registered workspace workers with a current intelligence lease. Managed workers are outside the workspace registry. An idle managed pool can have zero leases while healthy. No account, workspace, model, provider, prompt, answer, source, token or billing details appear in these gauges. The scrape target’s region identifies the reporting replica. Review execution can happen in a different region. The supplied dashboard takes the maximum across replicas for one installation to avoid double-counting the shared queue.

## Measure filesystem capacity

Logical reservations can be healthy even when a volume is full. For local media, PostgreSQL or backup storage, schedule `deployment/host_metrics.py` from the checkout once a minute on the relevant host. It uses Python 3.10+ on Unix and the textfile collector in an existing private node_exporter. No PWQ credentials or database query are needed.

1. Give the check account permission to inspect the relevant directories. Choose a separate, trusted textfile directory writable only by that account. Arrange for the collector to read files owned by its group, for example with a setgid directory. The script publishes `pwq-volumes.prom` atomically with mode 0640.
2. Point node_exporter's `--collector.textfile.directory` at the same directory. Keep its listener private. Enable the commented `pwq-host` scrape job in the [configuration](examples/prometheus.yaml). Its filter retains only PWQ metrics. Do not add paths as labels.
3. Pass at least one of `--media`, `--database` and `--backups`. Use actual directory paths. Omit any stores elsewhere. Schedule just one volume command on each host with all its targets.

```sh
python3 deployment/host_metrics.py --collector /srv/pwq-monitor volumes \
    --media /srv/pwq/media --backups /mnt/private-backups
```

The script reads filesystem statistics without walking the contents. It returns a nonzero exit code and reports `pwq_volume_up 0` when a directory is missing, inaccessible or a symlink. A missing mount can expose an ordinary directory on the parent filesystem. Check mount identity separately before relying on the readings.

The rules warn below 10% available space or file slots, when a check is missing or stale, and when a target cannot be measured or is mounted read-only. Adjust thresholds for recording size and delivery time. Multiple paths can share the same filesystem. Never add their capacities together. For S3 and hosted databases, monitor capacity, retention and quotas with the storage provider directly.

## Alert on missed or failed backups

For [private filesystem backups](deploy.md#automate-an-offline-filesystem-backup), enable `pwq_backups: "true"` on the appropriate `pwq-host` target. You can omit `pwq_volumes` when the backup host does no volume checks. Use one trusted snapshot schedule per collector directory. Run the following in place of the separate verification command after a completed backup. Keep the collector directory outside the snapshot.

```sh
python3 deployment/host_metrics.py --collector /srv/pwq-monitor backup "$snapshot"
```

This performs the complete offline verification, including every file checksum and the dump catalogue, and also checks that the recorded creation time is valid. It writes only the outcome and Unix timestamps to `pwq-backup.prom`. A nonzero exit requires investigation. Monitor scheduler errors independently in case the collector directory becomes unwritable.

The rules flag an unavailable host collector, a missing or failed verification, or a snapshot older than 26 hours. Adjust the age for your schedule. Rechecking an old snapshot updates the check time but preserves its age. A successful check establishes consistency with the supplied manifest. Protect that manifest independently and [rehearse restoration](deploy.md#rehearse-recovery) on an isolated host. Use separate checks for S3 snapshots.

## Inspect one installation in Grafana

Import the [PWQ server dashboard](examples/pwq-dashboard.json){ download="pwq-dashboard.json" } into your private Grafana and map the Prometheus input to the collector above. The dashboard needs only the built-in time series and stat panels. Choose the `installation` associated with one writer.

- Start with reachable replicas, current drains and event subscriptions. Compare latency by region with readiness failures and connection use on each replica.
- Compare physical disk space with recording reservations. The latter come from PostgreSQL and are counted once across regions. Check the verification result alongside the oldest successful backup age. A failed check removes that host's age.
- Inspect inference demand, oldest due work and worker activity together. No worker is required for basic recording storage and collaboration.

An empty panel can mean the optional collector is off or currently unavailable. Check scrape health and sample age before acting on an apparent gap. Keep access to the dashboard and data source restricted to trusted operators. The installation selector filters the view only and does not grant or restrict access.

### Service configuration snapshot

Run `quill_server --print-config` in the application environment and atomically
replace a private JSON snapshot after each deployment. Give the dashboard
read-only access to that file with `PWQ_OPERATOR_CONFIG_REPORT`. Open
**Service configuration** to see configured, incomplete and inactive features.
The dashboard rereads the snapshot during refresh. It checks required setting
names and presence, without connecting to providers or exposing values.
Keep the dashboard's database login separate from application credentials.

### Campaign review cleanup

Each server checks expired intelligence leases every minute. Monitor `pwq_review_cleanup_last_success_seconds` per replica. Allow startup time, then investigate zero or a timestamp more than three minutes old. Inspect `pwq_review_cleanup_failures_total` by stage (begin, expire, commit or observe). An observation failure can follow a successful commit. The previous backlog gauge remains unchanged until the next successful reading.

`pwq_review_oldest_expired_lease_seconds` reports the oldest still-running expired lease after cleanup. Zero means none remained at that reading. Check the success timestamp first. Investigate sustained growth before taking action on a worker. Do not replay a submission based on a failed cleanup sample.
