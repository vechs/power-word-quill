# Monitor PWQ Server

Use the same private monitoring setup for a home server or several regions behind one HTTPS origin. The server, clients and optional inference workers operate without Prometheus. These examples do not install a service or send notifications.

## Collect metrics

1. Set `PWQ_METRICS_LISTEN=127.0.0.1:8701` on each replica. The endpoint has no authentication. Run the collector on the same host or in the same network namespace. In Kubernetes use a local collector sidecar. Keep port 8701 off the public Service and Ingress.
2. On one designated replica per writer, optionally set `PWQ_CLUSTER_METRICS_SECONDS=60`. Give only this scrape target the label `pwq_sampler="true"`. Remove that label if sampling is disabled. Duplicate samplers report the same database totals and add load.
3. Save the [Prometheus configuration](examples/prometheus.yaml){ download="prometheus.yaml" } and [alert rules](examples/pwq.rules.yaml){ download="pwq.rules.yaml" } together. Merge them into your existing private configuration if applicable. The example targets one local process. Keep `job_name: pwq`, choose an opaque `installation` per PostgreSQL writer, and give each replica a distinct `instance` and a `region`. Keep campaign names, user identifiers, object keys and tokens out of labels.
4. Validate the configuration before reloading your collector. Verify that the target is healthy and `pwq_event_listener_up` is 1. When enabled, verify that `pwq_cluster_sample_up` becomes 1. Wire the alerts to your own private notification channel. The sample rules assume a 30-second scrape interval and a 60-second cluster sampler.

```sh
promtool check config prometheus.yaml
promtool check rules pwq.rules.yaml
```

The [metric catalogue](deploy.md#health-probes-and-monitoring) explains the readings and their scope. Keep the load balancer probing `/ready` independently. A successful metrics scrape alone cannot establish readiness or playback integrity.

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
| Inference backlog or expired leases | Check job demand, configured models, permissions and workers assigned to the affected installation. A future scheduled job or the absence of workers alone does not trigger an alert. |

All thresholds are starting points. Verify them against normal load and your own recovery goals. Keep monitoring outside the failure domain of the service where practical.
