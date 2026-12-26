# Kubernetes, Quadlet and NixOS

These deployments run PWQ Server and its optional inference worker. The [Foundry relay](../foundry/relay.md) is a separate application with different scaling rules. For a single machine with a bundled database and local recordings, start with [Compose](deploy.md).

## Prepare a shared service

For a shared S3 deployment, [bind the recording store](media.md#bind-a-shared-recording-store) before starting replicas to catch regional bucket mismatches.

All three examples use one PostgreSQL writer, a private S3-compatible bucket and one stable HTTPS origin. Users sign in once. For multiple regions, route that hostname to the nearest healthy proxy or ingress. Use the same release, sign-in providers, database, bucket and public origin in every region. Use TLS for cross-host traffic. Limit administrative access to the database and object store to trusted operators.

1. Configure [replica routing and PostgreSQL failover](deploy.md#run-multiple-server-replicas). Reserve capacity for the rollout surge and draining replicas. Supply an external database and backups. Keep your application database role separate from the database administrator. For separately provisioned accounts and migrations, use [verify mode](deploy.md#run-replicas-without-migration-privileges) and omit bootstrap credentials in the remaining steps.
2. Save [replica.env.example](examples/replica.env.example){ download="replica.env.example" } as a private `server.env` outside the checkout. Set mode 0600. Replace **every** placeholder, including the random initial password. URL-encode the PostgreSQL credentials. Use the writer hostname and a trusted certificate matching that name. Set the [object store credentials](media.md#choose-where-to-store-audio), public origin and any [identity providers](signin.md). Use literal values without shell quotation or variable expansion.
3. Choose a published server image containing the readiness and drain changes. Replace `latest` with your validated version or digest everywhere. For a first installation, start one replica in one region, sign in, then remove the bootstrap password from the private file and runtime settings. Restart that replica before adding others.
4. For optional inference, register a worker from the browser. Prepare a separate [worker.env](examples/worker.env.example){ download="worker.env.example" } with that worker’s token, HTTPS origin and supported model settings. Give each worker its own credential. Workers need outbound network access and private scratch space for recordings. They do not need inbound ports, server secrets, PostgreSQL or bucket access.

The server runs as UID 10001 with a read-only root filesystem. Supply the bucket even if you rarely upload recordings. Run the [deployment smoke check](monitoring.md#check-a-rollout) from each region. Test a small upload and playback through different replicas before sharing real data. The [readiness probe](deploy.md#health-probes-and-monitoring) checks PostgreSQL, event delivery and the S3 marker when configured.

## Kubernetes

Save these public templates together in `deployment/kubernetes/`. Keep private files outside that directory.

| File | Purpose |
| --- | --- |
| [kustomization.yaml](examples/kustomization.yaml){ download="kustomization.yaml" } | Select resources and pin images |
| [server.yaml](examples/server.yaml){ download="server.yaml" } | Two replicas, internal Service and disruption budget |
| [autoscale.yaml](examples/autoscale.yaml){ download="autoscale.yaml" } | Optional per-region scaling policy for server pods |
| [ingress.yaml](examples/ingress.yaml){ download="ingress.yaml" } | Optional TLS ingress |
| [worker-kubernetes.yaml](examples/worker-kubernetes.yaml){ download="worker-kubernetes.yaml" } | Optional worker with a read-only model claim |

Edit the image tags in the Kustomization. For bootstrap set `spec.replicas` on the Deployment to 1. Start with an existing private namespace named `pwq` and prepare the server secret there. Limit RBAC for Secrets and pod creation. Use a secret manager or a private file. Disable shell tracing, command-output collection and verbose request logging when handling secrets.

```sh
kubectl -n pwq create secret generic pwq-server --from-env-file=/secure/server.env
kubectl kustomize deployment/kubernetes
kubectl -n pwq apply -k deployment/kubernetes
kubectl -n pwq rollout status deployment/pwq-server
```

Connect the Service to your existing proxy or enable the Ingress resource in the Kustomization. Change both example hostnames to the host in `PWQ_PUBLIC_ORIGIN`. Configure the ingress class and provision TLS Secret `pwq-tls`. Configure the controller for 64 MiB bodies, unbuffered audio responses and WebSocket upgrades. Restrict internal HTTP to trusted infrastructure.

After bootstrap, omit `PWQ_ADMIN_PASSWORD` from the private file. Replace the dedicated Secret and restart to pick up the changed environment. Repeat when rotating keys.

```sh
kubectl -n pwq create secret generic pwq-server --from-env-file=/secure/server.env --dry-run=client -o yaml |
  kubectl -n pwq apply --server-side -f -
kubectl -n pwq rollout restart deployment/pwq-server
kubectl -n pwq rollout status deployment/pwq-server
```

If a field manager retains the old bootstrap key, remove it explicitly with `kubectl -n pwq patch secret pwq-server --type=merge -p '{"data":{"PWQ_ADMIN_PASSWORD":null}}'` and restart again. Restore the desired replica count in the manifest and reapply it. With only one replica, the disruption budget can prevent a voluntary eviction.

To add inference, create Secret `pwq-worker` from the private worker file. Provide a pre-populated `pwq-models` PersistentVolumeClaim readable by UID 10001. Enable `worker-kubernetes.yaml` in the Kustomization and reapply. For a language-model-only worker remove the model volume and matching mount. Adjust CPU, memory and ephemeral storage requests for the largest model and recording you expect. Keep scratch storage encrypted and restrict pod access.

### Add a second region

Deploy the same server release in each regional cluster. Use the same public hostname and shared PostgreSQL writer and recording store. Route the hostname through a geographic or latency-based traffic manager to the regional ingress endpoints. Verify the host header and certificate at each origin. Use direct checks of each region’s `/ready` path so the traffic manager cannot accidentally probe a different region through its own public DNS name. Keep session affinity disabled. Use a single writer during normal operation and failover.

The server Deployment requests placement across zones and hosts where the cluster can do so. The Service can route each request independently. A healthy region must have capacity to take traffic from a failed region. Before using live data, take one region out of rotation. Resume a synthetic recording upload, check a byte range through the surviving region and verify that existing logins and session permissions still work. Check the shared store before restoring traffic.

### Autoscale a regional deployment

After bootstrap, check the cluster has CPU resource metrics. Remove `spec.replicas` from the server Deployment so subsequent applies do not override the autoscaler. Enable `autoscale.yaml` in the Kustomization and inspect the rendered configuration before applying it. The example targets 70% of the requested CPU. It scales between two and six pods, adds at most two per minute and waits five minutes for sustained lower demand before removing at most one pod every two minutes. It never scales workers.

```sh
kubectl kustomize deployment/kubernetes
kubectl -n pwq apply -k deployment/kubernetes
kubectl -n pwq get hpa pwq-server
kubectl -n pwq get pods -l app.kubernetes.io/name=pwq-server -o wide
```

Budget database connections **across regions**. Two regions at six pods each plus one surge pod per region can use 224 connections at the default limit of 16 per pod. Reserve additional capacity for terminating pods, backups, migrations and operator access. Reduce the maximum pod count or `PWQ_DB_MAX_CONNECTIONS` if necessary. Measure [regional API latency and pool use](deploy.md#health-probes-and-monitoring) before adjusting CPU targets. During a database or storage outage, resolve the failed readiness dependency first.

## Podman Quadlet

Install [pwq-server.container](examples/pwq-server.container){ download="pwq-server.container" } under `/etc/containers/systemd/` on a Linux system with Podman Quadlet. Place the private settings at `/etc/pwq/server.env`. Run as a system service. The container publishes only `127.0.0.1:8700` for a [host reverse proxy](deploy.md#put-caddy-in-front).

```sh
sudo systemctl daemon-reload
sudo systemctl start pwq-server.service
curl -fsS http://127.0.0.1:8700/ready
```

The unit's Install section handles boot activation. After changing credentials, use `sudo systemctl restart pwq-server.service`. For an optional worker, install [pwq-worker.container](examples/pwq-worker.container){ download="pwq-worker.container" } alongside the server unit on this host or independently on a worker machine. Put the token and settings in `/etc/pwq/worker.env`. Prepare a dedicated `/srv/pwq/models` directory with readable model files. The supplied volume options allow SELinux to relabel those directories, so use only dedicated paths.

```sh
sudo install -d -o 10001 -g 10001 -m 0700 /srv/pwq/scratch
sudo systemctl daemon-reload
sudo systemctl start pwq-worker.service
```

A forced shutdown can leave temporary files on the worker host. Inspect the dedicated scratch directory while the worker is stopped and protect it like the original recordings.

## NixOS

Save [pwq.nix](examples/pwq.nix){ download="pwq.nix" } alongside `configuration.nix`. This module uses Podman and the same runtime files and model paths as Quadlet. Keep private keys out of the Nix store. Supply the environment files from your host secret manager before starting the corresponding service.

```nix
{
  imports = [ ./pwq.nix ];
  services.powerWordQuill = {
    enable = true;
    worker = false;
    imageTag = "latest"; # Replace with the pinned release.
  };
}
```

Set `enable = false;` and `worker = true;` on a worker-only machine. Evaluate the system configuration before switching. Check `podman-pwq-server.service` or `podman-pwq-worker.service` and the same loopback readiness URL as Quadlet. Restart services after changing the runtime environment files.
