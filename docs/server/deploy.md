# Deploy PWQ Server

Use a Linux AMD64 or ARM64 host with Docker Compose or Podman Compose. The base deployment needs no GPU, worker or Rust toolchain. It runs PWQ Server and PostgreSQL 17 with separate persistent volumes for recordings and the database. Only the HTTP service is published, on `127.0.0.1:8700`. Terminate HTTPS at your reverse proxy.

For other deployment options see [Kubernetes, Quadlet and NixOS](replicas.md).

The server image includes the hybrid browser interface for both the library and the demo. Open your initials and choose [Preferences](signin.md#appearance-and-preferences) for General, Theme, Hotkeys and Playback. No extra volume or Compose setting is needed. To use the classic interface, open `/?classic=1` or `/demo?classic=1`. Remove the query parameter to return to hybrid.

## Compose reference

Save the files you need in one new directory on the host. If you already have a checkout, use [`deployment/compose/`](https://github.com/vechs/power-word-quill/tree/main/deployment/compose) instead. Run the Compose commands below from that directory.

| Deployment | Download | Configuration |
| --- | --- | --- |
| Server and PostgreSQL | [compose.yaml](examples/compose.yaml){ download="compose.yaml" } | Generate `.env` below or copy [server.env.example](examples/server.env.example){ download="server.env.example" } to `.env` |
| Optional [inference worker](#optional-inference-worker) | [worker.yaml](examples/worker.yaml){ download="worker.yaml" } | Copy [worker.env.example](examples/worker.env.example){ download="worker.env.example" } to `worker.env` and set the worker token and model settings |
| Optional [private Prometheus collector](monitoring.md#use-the-compose-collector) | [monitoring.yaml](examples/monitoring.yaml){ download="monitoring.yaml" } | Pin the collector image and provide its configuration and rules |
| [Standalone demo](#optional-lantern-coast-demo) | [demo.yaml](examples/demo.yaml){ download="demo.yaml" } | Run as a separate project without PostgreSQL, an admin account or a worker |
| Optional [GPUI editor](#optional-gpui-editor) | [editor.yaml](examples/editor.yaml){ download="editor.yaml" } | Set the host directory containing the built editor |

The base file includes the browser library, collaboration, recording uploads and playback. Only `POSTGRES_PASSWORD` and a first-run `PWQ_ADMIN_PASSWORD` are needed in `.env`. Compose constructs `PWQ_DATABASE_URL` for the server. Set `PWQ_PUBLIC_ORIGIN` only for [provider sign-in](signin.md), using a root HTTPS address such as `https://quill.example.org`. See [audio storage](media.md#choose-where-to-store-audio) for optional S3 configuration. Add the [worker](media.md#when-do-i-need-a-worker) only to process jobs submitted through the browser or API.

## Choose an image

| Service | Image | When to run it |
| --- | --- | --- |
| Server | `ghcr.io/vechs/pwq-server` | For the campaign library, browser interface and API |
| Worker | `ghcr.io/vechs/pwq-worker` | Only for delegated inference jobs |

Compose pulls prebuilt images from GitHub Container Registry (GHCR) and defaults to `latest` for both services. In `.env`, set `PWQ_IMAGE_TAG` to a published numeric release such as `X.Y.Z` to pin both images. **Before the first tagged container release**, use `PWQ_IMAGE_TAG=main` for the latest successful preview build. Older desktop releases have no matching images. See [CI and releases](../development/release.md#server-images) for publication and registry access.

## Start with Compose

Create a private `.env` beside `compose.yaml`. The following commands generate two independent passwords if the file does not exist. If you copied the template (`.env.example` in the checkout), fill in `POSTGRES_PASSWORD` and `PWQ_ADMIN_PASSWORD` with separate values from `openssl rand -hex 32`. Hexadecimal avoids special characters in the database URL. Keep credentials out of source control.

```sh
umask 077
if [ ! -e .env ]; then
  printf 'POSTGRES_PASSWORD=%s\nPWQ_ADMIN_USER=admin\nPWQ_ADMIN_PASSWORD=%s\n' \
    "$(openssl rand -hex 32)" "$(openssl rand -hex 32)" > .env
fi
chmod 600 .env
```

Check the image tag in `.env`, then validate and start the stack. For Podman, substitute `podman-compose` for `docker compose`.

```sh
docker compose config --quiet
docker compose pull
docker compose up -d
curl --retry 12 --retry-connrefused --retry-delay 2 -fsS -o /dev/null http://127.0.0.1:8700/health
```

A healthy server returns HTTP 204. Open the server in a browser and choose **Sign in** with `admin` (or your chosen `PWQ_ADMIN_USER`) and the original bootstrap password. For additional accounts, the owner can [invite a member](collaboration.md#invite-someone). Check `docker compose logs server` if the service is unavailable. Keep the generated administrator password in a password manager. After signing in successfully, clear `PWQ_ADMIN_PASSWORD` in `.env` and recreate the server with `docker compose up -d --force-recreate server`. Keep `POSTGRES_PASSWORD` unchanged.

The first launch creates an administrator account and workspace. Changing the bootstrap password later will not change the existing account. To use a mounted secret instead of `PWQ_ADMIN_PASSWORD`, add the mount to the `server` service and set `PWQ_ADMIN_PASSWORD_FILE` in its `environment` block to the path inside the container. Restrict the mount to the server's UID 10001.

### Hosting under a subpath

By default the library opens at the domain root. To serve it at `https://games.example.org/tools/pwq`, set these values on every replica and recreate the server.

```ini
PWQ_PUBLIC_ORIGIN=https://games.example.org
PWQ_BASE_PATH=/tools/pwq
```

Keep the origin free of paths. The optional base path starts with a slash and can contain several segments. Use letters, digits, dots, hyphens, underscores or tildes. Empty segments, dot segments, encoded characters, queries, fragments and the two probe routes are invalid. Leave the variable unset for the usual root deployment.

Forward the entire path, including WebSocket upgrades. In Caddy, place this inside the existing site block and keep the [security and trusted proxy settings](security.md). Avoid `handle_path` and prefix stripping.

```caddyfile
@pwq path /tools/pwq /tools/pwq/*
handle @pwq {
    reverse_proxy 127.0.0.1:8700 {
        header_up X-Real-IP {remote_host}
    }
}
```

Use the full base URL in **Self-hosted** and in the worker's `PWQ_SERVER_URL`. The API is now at `/tools/pwq/api/v1`. Include the prefix in provider callbacks and any proxy log exclusions, for example `/tools/pwq/api/v1/oauth/*`. Rebuild the optional [recording editor](#compose-reference) when upgrading its static files. Health probes stay at `/health` and `/ready` on the upstream. Use a dedicated origin if other applications on the same host are untrusted. Browser paths do not isolate origins.

With `PWQ_DEMO=1` on the full server, the demo lives at `/tools/pwq/demo`. A standalone `--demo-only` server defaults to `/demo` and uses `PWQ_BASE_PATH` as its entire mount point. For example, set it to `/tour` to serve `/tour/graph`. Keep the existing standalone demo configuration to continue serving `/demo/graph`.

### Public handout links

[Public handout links](collaboration.md#public-handout-links) are off by default. Set `PWQ_PUBLIC_HANDOUTS=true` on every HTTP replica and restart to enable the read-only page at `/handout` under the configured base path. Use HTTPS and exclude request and response bodies from proxy logs and analytics. Treat each link as a credential.

Disabling the feature stops new links and anonymous reads. Campaign owners can still check and revoke links they issued. An unexpired link can work again if you re-enable sharing before it expires.

### Registration policy

By default, new accounts require a valid invitation. For public sign-up, set `PWQ_REQUIRE_INVITATION=false` in the Compose `.env` and run `docker compose up -d server`. With other deployments set the same variable on **every replica** and restart each one. Values are `true` or `1` for invitation-only and `false` or `0` for open registration. Invalid values prevent startup. To close registration again, restore `true` and recreate the service. Existing accounts remain active.

[New accounts without an invitation](signin.md#username-and-password) start without access to any workspace. They can create workspaces and consume server resources. Consider [recording limits](operations.md#default-recording-limit-for-new-workspaces) and proxy rate limiting before opening sign-up. Bootstrap credentials and the disposable demo are independent of this setting.

### Optional SMTP relay

To enable [verified recovery email](signin.md#verify-your-recovery-email) and let workspace and campaign owners email [invitation links](collaboration.md#invite-someone), configure the server on every replica. For Compose, add these settings to the private `.env` beside `compose.yaml` and run `docker compose up -d server`. Keep the file out of version control.

```dotenv
PWQ_PUBLIC_ORIGIN=https://quill.example.org
PWQ_SMTP_HOST=smtp.example.org
PWQ_SMTP_FROM=invitations@example.org
PWQ_SMTP_PORT=587
PWQ_SMTP_SECURITY=starttls
PWQ_SMTP_USERNAME=quill
PWQ_SMTP_PASSWORD=replace-with-relay-secret
```

Set the host to a bare hostname or IP address. Choose a sender address accepted by the relay. Leave both authentication variables empty for a relay that authorises the server without a password. The default transport requires STARTTLS on port 587. For implicit TLS, set `PWQ_SMTP_SECURITY=tls` and specify the relay port, usually 465. Only a local test sink on a literal loopback IP can use unauthenticated `loopback` mode. An empty host disables mail. Demo-only servers never send email.

PWQ uses the configured public origin for links. A single message goes to one address after the invitation commits. Requests are limited to ten per sender and 120 per installation over a rolling hour, including failed attempts. Each replica allows four simultaneous sends and waits up to eight seconds. If delivery is unconfirmed, the same invitation remains available to copy. No automatic retries occur. Relay acceptance does not guarantee inbox delivery.

Account verification and password reset emails include the public server address and a separate one-time code. Only a digest of the code is stored in PostgreSQL. Account email has a separate rolling hourly budget of ten attempts per account and 120 across all replicas, with two minutes between requests of the same kind. Keep mail previews, relay debug logs and request bodies out of public logs. Limit public requests on the proxy, particularly for the `/api/v1/recovery` endpoint.

### Optional campaign announcements and reminders

Leave `PWQ_EXTENSIONS_FILE` unset to disable outbound announcements. To opt in, mount a private, read-only JSON file outside the public web root and set this variable to its path on every replica. Restart the replicas with identical settings. The file contains webhook credentials. Keep it out of source control, diagnostics and client applications.

Each destination belongs to one workspace and campaign. Use a unique, recognisable label that describes the audience. A synthetic configuration looks like this.

```json
[
  {
    "workspace": "00000000-0000-4000-8000-000000000001",
    "campaign": "00000000-0000-4000-8000-000000000002",
    "kind": "webhook",
    "label": "Session notices for all players",
    "url": "https://hooks.example.org/session-notices"
  }
]
```

- For `webhook`, supply a public HTTPS endpoint on port 443 without URL user information, a query or fragment. The receiver gets a JSON POST with `version`, `event` and `message`. It should treat the message as informational. It carries no signed authority to perform actions.
- For `discord`, supply the exact channel webhook URL under `https://discord.com/api/webhooks/` in the private file. The fixed message disables mentions. Check who can read the channel before approving a notice.
- The `loopback` test receiver accepts only `http://127.0.0.1` on an explicit port above 1023 with path `/pwq-extension-test`. Reserve this for the disposable fixture in `tests/server/extensions.py`.

PWQ checks DNS answers before connecting to a public host and pins the addresses for the request. Restrict outbound traffic to the intended endpoints at the network boundary too. The client disables redirects, proxies and automatic retries.

#### Extension API

Use an authenticated request to `/api/v1/workspaces/{wid}/campaigns/{cid}/extensions` under the configured base path. Only the fully signed-in campaign owner can list, schedule or cancel deliveries.

1. **GET** returns the API version, destinations, exact message previews and up to 100 delivery records, with pending approvals first. A destination ID changes if its label, endpoint or message templates change.
2. Review the destination audience and payload for `session_reminder`, `session_start`, `session_cancelled` or `recap_ready`. **POST** one approval with a new UUID in `id`, the returned destination UUID in `destination`, the selected `event` and `confirm` set to `true`. Omit `at` for immediate delivery or set it to UTC Unix seconds up to 31 days ahead. PWQ sends only the fixed preview. Clients cannot supply text, campaign names, mentions or URLs. There are no automatic announcements on recording or publication.
3. **DELETE** at `…/extensions/{id}` cancels a queued approval. An approval survives server restarts and signing out. Offering a campaign transfer clears scheduled deliveries. Review and schedule them again if the campaign returns. Use at most 32 pending approvals per campaign and 64 new approvals per day.

The scheduler checks membership again and claims a delivery once across replicas. A notice more than 15 minutes late expires. A successful HTTP response marks it delivered. For an unconfirmed attempt check the receiving service before scheduling another notice. PWQ cannot recall a sent message. With extensions enabled the server removes delivery records more than 31 days past their due time.

Before disabling the feature or changing destinations, cancel pending deliveries on every affected campaign. Keep outbound integrations off during backup recovery and [invalidate credentials on the isolated restore](#invalidate-credentials-on-an-isolated-restore) to cancel queued approvals before reopening it.

### Optional authenticator key

Set `PWQ_MFA_KEY_FILE` on each replica to offer [second factors for password sign-in](signin.md#protect-password-sign-ins). This variable names a file containing **exactly 32 random bytes**, in binary. Generate it once in a protected folder outside the checkout. The following subshell refuses to overwrite an existing key.

```sh
(umask 077 && set -C && openssl rand 32 > pwq-mfa.key)
```

Provision the same key read-only to every replica, readable only by the service account (UID 10001 in the container) and the operator. Back it up separately from PostgreSQL. Keep server clocks synchronised. For example, add the following to `compose.override.yaml` alongside the supplied Compose file, adapting the host path to your private key.

```yaml
services:
  server:
    environment:
      PWQ_MFA_KEY_FILE: /run/secrets/pwq-mfa
    volumes:
      - /secure/pwq-mfa.key:/run/secrets/pwq-mfa:ro
```

Restart the server after provisioning. A missing configuration disables new enrolments. An unreadable configured file or invalid length prevents startup. The key protects enrolled authenticator secrets in the database. Replacing or losing it prevents authenticator validation and **does not** remove the second-factor requirement. Restore the original key, use an unused recovery code or follow [operator recovery](signin.md#recover-a-self-hosted-account).

### Optional inference worker

Set up HTTPS first. [Register a worker](media.md#register-a-worker) with the tasks it can run. In your Compose directory, copy `worker.env.example` to `worker.env` with mode 600. Set `PWQ_SERVER_URL` to the externally reachable HTTPS origin and `PWQ_WORKER_TOKEN` to that worker's own token. Keep worker credentials separate from database and administrator credentials.

- **Whisper and Rewhisper** run on the CPU with the included whisper.cpp and FFmpeg. Supply the model files in `./models/` or set `PWQ_MODELS_DIR` in `.env` to their host directory. Use paths inside the read-only mount in `worker.env`, for example `PWQ_WHISPER_MODEL=/models/ggml-small.en-q5_1.bin`.
- **Language model** jobs require a separate model endpoint. Choose one backend per worker. The worker sends the prompt and selected evidence to that endpoint. Confirm where the model runs and which data the operator keeps before enabling jobs. A language-only worker needs no Whisper model files.
    - For [Ollama](https://docs.ollama.com/api/generate), set `PWQ_OLLAMA_MODEL` and a reachable HTTPS `PWQ_OLLAMA_URL` ending in `/api/generate`. This is the default provider.
    - For a service implementing [Chat Completions](https://developers.openai.com/api/reference/resources/chat), set `PWQ_LLM_PROVIDER=openai-compatible`, `PWQ_OPENAI_MODEL` and the full `PWQ_OPENAI_URL`, for example `https://model.example.org/v1/chat/completions`. It must accept `max_completion_tokens` and return one completed assistant message. Set `PWQ_OPENAI_API_KEY` on the worker only if that endpoint uses bearer authentication. There is no automatic fallback to another service.

Use HTTPS without embedded credentials, query parameters or redirects. Plain HTTP is limited to loopback, which points to the worker itself inside a container.

Set `PWQ_LLM_CONTEXT_TOKENS` (default 32,768) and `PWQ_LLM_OUTPUT_TOKENS` (default 4,096) to fit the deployed model. The worker advertises a conservative UTF-8 prompt budget of one byte per remaining token after reserving the output limit and 256 template tokens, capped at 128 KiB. These are planning limits. Providers may tokenize differently. Ollama receives both limits as [model parameters](https://docs.ollama.com/modelfile). Chat endpoints must configure their context window separately. The worker rejects oversized prompts and replies marked incomplete.

If the provider reports both input and output token counts, the worker returns those counts with a public model label. Set `PWQ_LLM_MODEL_LABEL` to use an alias. Otherwise the worker uses the configured model name when it contains only ASCII letters, digits, periods, underscores, colons and dashes, up to 160 bytes with no leading period. It falls back to the provider name for complex names or paths.

```sh
docker compose -f compose.yaml -f worker.yaml pull
docker compose -f compose.yaml -f worker.yaml up -d
```

Include `-f worker.yaml` in subsequent commands for this deployment. For a worker on a different machine, use the [standalone command](#build-and-run-individual-images).

### Optional GPUI editor

The server includes the management interface. To serve the GPUI WebAssembly editor as well, supply the complete matching editor distribution. In a checkout, run `./scripts/build.sh web` at the repository root. The override mounts `../../dist/web` relative to the Compose directory. For a standalone download, replace that path in `editor.yaml` with the host directory containing `index.html` and the WASM binary. Keep the mount read-only.

```sh
docker compose -f compose.yaml -f editor.yaml up -d
```

Use the same files for subsequent Compose operations. For both options, pass `-f compose.yaml -f worker.yaml -f editor.yaml`. The editor runs under `/editor/`. Keep the directory limited to public static assets. Never mount a transcript root, credential directory or recording volume there.

### Optional Lantern Coast demo

There are two ways to serve the [sample campaign](../gallery.md). Both use the same browser assets.

**Dedicated demo host or container.** Save [demo.yaml](examples/demo.yaml){ download="demo.yaml" } in a separate directory. This standalone Compose file runs the server image with `--demo-only`. It needs no `.env`, PostgreSQL, password, media volume or worker. It serves only `/demo`, its assets and the `/health` and `/ready` probes. The normal library, API, metrics and sign-in routes are absent. Use a build that lists `--demo-only` in `quill_server --help`. The example defaults to the `main` image.

```sh
podman compose -p pwq-demo -f demo.yaml pull
podman compose -p pwq-demo -f demo.yaml up -d
curl -fsS http://127.0.0.1:8701/demo -o /dev/null
```

The mapping `127.0.0.1:8701:8700` leaves the regular server on host port 8700. If Caddy can reach the host loopback interface, put this handler inside its existing site block. Preserve your existing socket activation bindings and other site handlers. The upstream expects the full path, including `/demo`.

```caddyfile
@demo path /demo /demo/*
handle @demo {
    reverse_proxy 127.0.0.1:8701
}
```

If Caddy shares a private container network with the demo, use `demo:8700` on that network instead. Keep the standalone Compose project separate from the full stack. Adding the flag to the full Compose file would still start its database dependency and require its environment variables.

**Existing full server.** Set `PWQ_DEMO=1` in its Compose `.env` and recreate the server with `docker compose up -d server`. For other deployments set the variable on every replica. This adds the demo routes to the regular server on its usual port, which defaults to 8700. It still requires PostgreSQL and a first administrator on a new database. An existing database with users needs no bootstrap password. The demo is off by default on the full server.

Open `/demo` on your server’s HTTPS origin, for example `https://cloud.pwq.app/demo`. Enter **demo** for both fields. This public sign-in opens a synthetic campaign inside the tab. **Do not create a demo account** or set any administrator passwords to these values. The tour uses no account token, database writes, worker, external services or microphone. Anyone who can reach the route can read the sample content.

**Native demo support.** Update the server image and recreate the demo container when upgrading from the browser-only tour. The same proxy rule for `/demo` and `/demo/*` must pass `POST /demo/api/v1/native/snapshot` through unchanged. The endpoint checks the two public demo fields, then returns the synthetic campaign and illustrations. It cannot write data, issue device credentials or list real workspaces. Desktop edits are isolated in temporary local storage. No database, worker, Caddy header change or additional environment variable is required for standalone mode.

Try editing Finch’s line in **Transcript**, following a source from **Notebook** or opening **The harbour chart**. Choose a card in **Board** to inspect its evidence. Follow incoming and outgoing links in **Graph** or change an event date and check **Timeline**. Sharing and discussion are simulated inside the tab.

Changes survive a refresh in the same tab. The browser clock resets the campaign on the hour and half hour, including open drafts. A suspended tab checks again on return. **Reset now** restores the original immediately. **Sign out** clears the demo copy without ending a regular PWQ login. Use synthetic data only. To remove the route on the full server, unset `PWQ_DEMO` and recreate the server. To stop the standalone demo, run `podman compose -p pwq-demo -f demo.yaml stop`.

## Public hostname and port

Use a separate hostname such as `cloud.pwq.app` for the library, app API, authentication and secure WebSockets. A website at `pwq.app` can use the same IP and HTTPS port 443. The proxy chooses an upstream by hostname and may redirect HTTP on port 80. The container port 8700 stays private. Keep the server at the root of its hostname. See [sign-in and SSO](signin.md) for provider configuration.

## Put Caddy in front

See [Security and Caddy](security.md) for the socket-activated configuration, browser headers, trusted proxies, limits and OWASP checks.

For an existing Caddy service running directly on the host, add the following site to the Caddyfile and reload it. Replace the example domain with your own DNS name.

```caddyfile
quill.example.org {
    reverse_proxy 127.0.0.1:8700
}
```

If Caddy itself is containerised, attach Caddy and the server to a shared private network and target `server:8700` there. Keep PostgreSQL on the private Compose network. Other proxies must forward WebSocket upgrades and accommodate uploads of up to 8 MiB per audio chunk and 64 MiB per session publication. Avoid request body or authorisation header logging. Use `https://quill.example.org` in PWQ clients.

## Build and run individual images

Run these commands at the repository root with the [browser build tools](../development/shared-ui.md#build-and-run), including Node, Binaryen and the matching wasm-bindgen CLI. Build the portal from the same revision as the server. The server build uses the repository root so it can copy `dist/hybrid/`. The worker uses its own crate directory. The image metadata script requires Bash and `jq`. The commands below bundle `/usr/share/pwq/compatibility.json` in both images.

```sh
./scripts/build-studio.sh --hybrid
export PWQ_BUILD_REVISION="$(git rev-parse HEAD)" PWQ_RELEASE_TAG=
manifest=$(bash scripts/image-compatibility.sh)
docker build --build-arg PWQ_BUILD_REVISION --build-arg PWQ_RELEASE_TAG --build-arg "PWQ_COMPATIBILITY=$manifest" -t localhost/pwq-server:local -f crates/quill_server/Containerfile .
docker build --build-arg "PWQ_COMPATIBILITY=$manifest" -t localhost/pwq-worker:local -f crates/quill_worker/Containerfile crates/quill_worker
```

To use these local images with Compose, set `PWQ_IMAGE_PREFIX=localhost` and `PWQ_IMAGE_TAG=local` in `.env` and skip the pull step. Both recipes support `podman build`. For the server, pass `--ignorefile crates/quill_server/Containerfile.dockerignore` to use the same file list as Docker. Use a native builder on each target or a configured cross-architecture builder with `--platform linux/amd64` or `--platform linux/arm64`. Reduce parallelism on memory-constrained builders with `--build-arg CARGO_BUILD_JOBS=1`.

To run the prebuilt images directly with an existing PostgreSQL database, give the server a private environment file with `PWQ_DATABASE_URL` and a first-run `PWQ_ADMIN_PASSWORD`. The optional `PWQ_ADMIN_USER` defaults to `admin`. The database role must be able to create tables and run migrations. For the worker, set `PWQ_SERVER_URL`, `PWQ_WORKER_TOKEN` and the appropriate model variables in a **separate** environment file. Use paths inside the container, for example `PWQ_WHISPER_MODEL=/models/ggml-small.en-q5_1.bin`. Run each service as needed.

```sh
docker run -d --name pwq-server --restart unless-stopped \
  --env-file /etc/pwq/server.env -p 127.0.0.1:8700:8700 \
  -v pwq-media:/var/lib/pwq ghcr.io/vechs/pwq-server:latest

docker run -d --name pwq-worker --restart unless-stopped \
  --env-file /etc/pwq/worker.env -v /srv/pwq/models:/models:ro \
  ghcr.io/vechs/pwq-worker:latest
```

The worker needs access to the HTTPS service. Its loopback address belongs to its own container. Set `PWQ_OLLAMA_URL` to a reachable HTTPS endpoint if Ollama runs elsewhere. Both images run as UID 10001. Ensure host-mounted directories and files are accessible to that user. On SELinux systems apply the appropriate volume labels for your container engine.

## Run multiple server replicas

Keep one stable HTTPS origin for your clients. A regional load balancer can send requests to any healthy PWQ Server replica, including successive chunks of a single upload. An established WebSocket stays on one replica until it reconnects. No sticky session cookie is required.

1. Use the same release, editor bundle, sign-in configuration, public origin and provider secrets on every replica. Route WebSocket upgrades and normal requests through the same hostname.
2. Point every replica at **the same PostgreSQL writer endpoint**. Use a managed or independently operated high-availability PostgreSQL cluster with failover and tested backups. Permit a persistent session for `LISTEN`. Use a direct database connection or session pooling. Transaction pooling can lose notifications. Budget 16 database connections per server by default, including the listener, plus headroom for migrations and operator access.
3. Use a dedicated [shared S3 bucket](media.md#choose-where-to-store-audio) with read-after-write consistency or a shared filesystem with atomic rename and locking semantics. Independent container volumes will make recordings unavailable when the next request reaches another replica.
4. Start one server to bootstrap the database, remove the bootstrap password and then add replicas. The bundled Compose file is a single-host example. Scale the application behind your proxy with shared storage and separate upstream addresses.
5. Route to the nearest healthy region through your traffic manager. All regions must reach the same authoritative database and media. PWQ does not promote PostgreSQL replicas, replicate objects or reconcile independent database shards. Plan for the round-trip time to the writer.

PostgreSQL delivers change hints on commit. Every 20 seconds, including during continuous traffic, PWQ checks that the dedicated connection is writable and still subscribed. It allows five seconds for the reply. Normal database checkouts also verify writability. A server that reconnects its listener asks existing clients to refresh their authorised snapshots. Campaign deletion work is durable and another replica can resume it if the original process stops. Stop **all** replicas before a consistent backup, offline media cleanup or incompatible schema upgrade.

### Test writer failover

Run `python3 tests/server/replicas.py` to check a database that keeps old connections alive while switching to read-only under continuing event traffic. The listener must disconnect and recover when the same database is writable again.

Run `python3 tests/server/failover.py` in the [server test environment](api.md) with `pg_basebackup` available. It creates its own PostgreSQL primary and streaming standby on private Unix sockets. A single loopback proxy alternates each HTTP request between two PWQ processes.

The test waits for the standby to replay acknowledged writes and shuts down the primary. Both PWQ processes must stay live but unready while the writer address reaches a read-only standby. After promotion, both must accept the existing login again. The fixture retries the original publish operation, resumes a partial upload on another replica, then drains a server and verifies playback and edits on the survivor.

For a durability comparison, run `python3 tests/server/physical_failover.py --lines 7200 --samples 10 --crash`. It pauses replay to demonstrate a stale device grant, resumes, measures HTTP publication with asynchronous and synchronous replay, then fences the temporary primary and promotes its standby. Both PWQ processes must reject the revoked credential, recognise the previous publish receipt and accept a new write. An ordered digest verifies all committed session bodies. Remove `--crash` for a fast, clean shutdown. Use `--interval 30` for spaced samples. Run this only on disposable test infrastructure. Large values consume temporary disk space and WAL.

For an order-balanced comparison, add `--balanced` with a multiple of six samples. For example, `python3 tests/server/physical_failover.py --balanced --samples 12 --lines 7200 --crash` publishes 36 sessions plus a seed. Each round publishes one session in each mode, varying the order across all six permutations. The first mode permits asynchronous replication, the second requires a standby WAL flush and the third waits for standby replay. The harness waits for prior WAL to catch up, reloads PostgreSQL settings and checks the mode outside the timed request. The three modes use the same growing database. This test measures local single-request latency. Use a separate steady concurrent workload to size a production cluster.

Run `python3 tests/server/quorum.py` for the separate three-instance case. With `ANY 1` and `synchronous_commit=on`, a remaining standby can flush WAL before its queries see the change. Losing both standbys blocks normal write acknowledgements. Cancelling the wait can leave a local commit that has yet to reach either replica. Treat a timeout as an unknown outcome. Resolve the original operation receipt on the verified writer before retrying with the same operation ID and exact payload. Never issue a new payment, publish or job solely because a response was lost. See [PostgreSQL synchronous replication](https://www.postgresql.org/docs/current/warm-standby.html#SYNCHRONOUS-REPLICATION).

These local timings include HTTP, serialisation, database work and polling. They do not measure cross-zone network latency. Require independent fencing before remote failover. An asynchronous recovery point can predate revocations, grants or payments. Before serving, reconcile those changes using an independent log or invalidate affected sessions and require reauthorisation. Read permissions, quotas and active job leases on the writer.

In production, let the database operator fence the former writer and promote a synchronised standby. Keep PWQ pointed at the stable writer endpoint. Confirm that each region recovers readiness, subscriptions and media reads before restoring traffic. The fixture tests application recovery after a controlled promotion. It does not exercise DNS propagation, measure data loss on an asynchronous standby or establish any provider’s recovery time.

### Drain a replica during a rollout

Set `PWQ_DRAIN_SECONDS=10` for a ten-second window after SIGTERM or Ctrl+C. The process responds to readiness probes with 503, rejects new event subscriptions and asks connected WebSockets to reconnect with code 1012. If a readiness check is waiting for the database when shutdown begins, it rechecks the drain state before replying. The server continues serving HTTP while the load balancer removes it. It then closes the listener and lets accepted HTTP requests finish. Keep the orchestrator’s termination grace period longer than the drain window plus the longest expected in-flight request. Clients should resume interrupted uploads using their original upload IDs.

The window defaults to zero for a single host. Valid values are 0 to 120 seconds. Set the window longer than the load balancer's readiness failure threshold if you need a graceful WebSocket handoff.

### Health probes and monitoring

See [Monitoring and alerts](monitoring.md) for downloadable Prometheus examples and response steps.

Use `GET /health` for liveness. Direct new requests to a replica only when `GET /ready` returns HTTP 204. A 503 indicates draining, a failed storage check, a disconnected change listener, incompatible migration markers or inability to verify the writer within two seconds. Configure the balancer to allow at least three seconds for a probe. By default readiness excludes S3. Enable the [shared recording store check](media.md#bind-a-shared-recording-store) to require the expected S3 bucket as well. Monitor inference workers and sign-in providers independently.

`PWQ_DB_MAX_CONNECTIONS` sets the per-process limit from 4 to 256. Size the combined budget for peak replica count and rolling upgrades. PWQ checks that a connection still goes to a writer before reusing it.

Replica state changes appear on standard error as JSON with `event` set to `pwq_replica`. Inspect `component` and `status` together. A `readiness` transition reports the first failing check (`drain`, `storage`, `listener`, `database` or `schema`) or `ready` on recovery. Repeated identical probes do not emit new messages. The `listener` reports disconnects and reconnects even without probes. A planned shutdown reports `lifecycle` transitions to `draining` and `stopped`. The optional `sampler` reports availability changes and a failed private `metrics` listener reports `stopped`. Add timestamps and replica labels in your log collector. Keep operator reports and startup output private.

To enable a private Prometheus endpoint, set `PWQ_METRICS_LISTEN=127.0.0.1:8701` and scrape `http://127.0.0.1:8701/metrics` from the same network namespace. This listener is disabled by default and has no authentication. Restrict any other bind address to your monitoring network. Never proxy it to the public application hostname. Counters reset on process restart.

| Series | What to check |
| --- | --- |
| `pwq_draining` | Whether a shutdown is in progress |
| `pwq_event_listener_up`, `pwq_event_disconnects_total` | A disconnected PostgreSQL listener or repeated interruptions |
| `pwq_db_connections`, `pwq_db_idle_connections`, `pwq_db_max_connections` | Open connections, spare capacity and per-replica limit |
| `pwq_api_in_flight` | API requests still waiting for a response, excluding probes, static files and response streaming |
| `pwq_api_dispatch_seconds` | Histogram of API dispatch time until response headers, including uploads |
| `pwq_readiness_failures_total` | Failed probes by first observed cause, one of `drain`, `storage`, `listener`, `database` or `schema` |
| `pwq_event_subscriptions` | WebSocket subscriptions on this replica |
| `pwq_http_responses_total` | Response counts by HTTP status class, including probes |
| `pwq_media_probe_enabled`, `pwq_media_probe_up`, `pwq_media_probe_failures_total` | Alert when enabled and down, or when the expected S3 marker cannot be verified |
| `pwq_media_chunks_total` | Attempted reads or writes of recording chunks |
| `pwq_media_failures_total` | Failed reads, writes or background purge passes |

To monitor regional request latency, attach the region to the **scrape target**. Keep route names, accounts and workspace identifiers out of metric labels. With a `region` label for each target, this PromQL query estimates the 95th percentile over five minutes.

```promql
histogram_quantile(0.95,
  sum by (region, le) (rate(pwq_api_dispatch_seconds_bucket[5m]))
)
```

Compare latency with the database pool and readiness signals. If the database is already at capacity, adding replicas can increase pressure on it. A failed-probe counter records unsuccessful probes, so its rate depends on how frequently probes run. A successful response does not establish that the client received the entire recording.

Alert on increases in `pwq_media_failures_total` even if HTTP requests appear successful. Playback can fail after sending a 200 or 206 response. A read or write of an individual chunk times out after 90 seconds. If a read fails, check storage connectivity and run the [media audit](media.md#audit-and-clean-up-recordings) during maintenance. A purge failure can also indicate a database issue. PWQ retries it after 60 seconds. Server logs emit a JSON event with just the operation and cumulative count on failures 1, 2, 4, 8 and so on. Monitor [filesystem capacity](monitoring.md#measure-filesystem-capacity) or bucket capacity independently.

### Monitor shared recording and worker capacity

For installation-wide readings, set `PWQ_CLUSTER_METRICS_SECONDS=60` on **one replica per PostgreSQL writer**, alongside the private `PWQ_METRICS_LISTEN` setting. Choose a sampling interval from 15 to 3600 seconds. Set it to `0` or omit it to disable. Each enabled server samples the entire installation independently. Never sum these gauges across replicas or regions.

A background task reads a single snapshot with a 1.5-second SQL timeout and a three-second overall deadline. Scraping reads memory only. After a failed query or when a reading exceeds the interval plus six seconds, PWQ omits the stale cluster readings and reports `pwq_cluster_sample_up 0` until a new sample succeeds. This does not block readiness. Monitor the scrape target itself so that removing the designated replica does not silently stop alerts.

| Gauge | What to check |
| --- | --- |
| `pwq_cluster_sample_up`, `pwq_cluster_sample_age_seconds` | Successful sample available and its age in seconds |
| `pwq_cluster_workspaces` | Counts by `pressure`. Uncapped workspaces are `unlimited`. Otherwise `normal` means below 80%, `high` starts at 80% and `full` means at or over the effective limit, including a zero cap. |
| `pwq_cluster_received_bytes`, `pwq_cluster_reserved_bytes`, `pwq_cluster_pending_uploads` | Logical bytes received, reservations including unfinished uploads, and count of those unfinished uploads |
| `pwq_cluster_stale_uploads`, `pwq_cluster_stale_staged_chunks` | Incomplete uploads with no recent staged write and uncommitted staged chunks beyond the seven-day maintenance threshold |
| `pwq_cluster_pending_deletions` | Number of chunks waiting for background removal after campaign deletion |
| `pwq_cluster_jobs` | Counts by `state`. Jobs awaiting their retry time are `scheduled`, due jobs are `queued`, live leases are `running` and lapsed or missing leases on running jobs are `expired`. |
| `pwq_cluster_oldest_queue_seconds` | Age since the oldest due job entered the queue or became eligible for retry, zero if none are due |
| `pwq_cluster_workers_registered`, `pwq_cluster_workers_recent` | Registered workers with active credentials and the subset seen within five minutes or holding a live lease |

For example, alert if `pwq_cluster_sample_up == 0` persists across two intervals. If `pwq_cluster_oldest_queue_seconds > 600`, check recent workers, workspace assignments, model availability and permissions. A recent worker might be busy or serve another workspace. No worker is needed for basic sharing.

The gauges contain no identifiers. Use the [private usage report](operations.md#monitor-recording-reservations) to investigate high reservations. Keep separate measurements of disk space, object versions and backup storage.

## Back up and upgrade

Stop the server to pause uploads and writes while leaving PostgreSQL running. Back up the database with `docker compose exec -T db pg_dump -U pwq -d pwq -Fc > pwq.dump` and snapshot the media volume or S3 bucket. Protect both backups as private campaign data. Keep the credentials separately. Test restoration on an isolated host.

To upgrade, update `PWQ_IMAGE_TAG` if pinned and rebuild the editor if used. Run `docker compose pull` followed by `docker compose up -d`, keeping the same override files for both commands. Schema migrations run at startup. Keep the same PostgreSQL major version until you have planned a database upgrade. Avoid removing persistent volumes during ordinary updates.

### Automate an offline filesystem backup

The repository includes [deployment/backup.py](https://github.com/vechs/power-word-quill/blob/main/deployment/backup.py) for hosts with a private, dedicated filesystem media root. Use Python 3.10+ with PostgreSQL client tools matching your server. Run it from the checkout under a trusted account. Keep the backup root private and on separate encrypted storage. The dump includes password hashes, access records and private campaign data. Protect backup copies accordingly.

1. Stop all workers, regional replicas and maintenance jobs. Block reconnects until the snapshot completes. Leave the database running. Disconnect other clients, including connection poolers.
2. Provide standard libpq settings. Set `PGHOST`, `PGUSER`, `PGDATABASE`, `PGSSLMODE` and a private `PGPASSFILE` as appropriate. Use the writer and an account with access to all PWQ tables. The script does not read `PWQ_DATABASE_URL`. Point `--media` at the directory containing `audio/`.
3. Schedule the following commands in that maintenance window. Use a **new** directory each time.

```sh
snapshot="/private/backups/pwq-$(date -u +%Y%m%dT%H%M%SZ)"
python3 deployment/backup.py create --media /srv/pwq/media "$snapshot"
python3 deployment/backup.py verify "$snapshot"
```

For [backup age and verification alerts](monitoring.md#alert-on-missed-or-failed-backups), use the host monitor in place of the second command.

Creation checks for other database clients at the start and end. Keep writers stopped throughout, including during database failover. The tool rejects symlinks below the media root and verifies each database chunk against its stored SHA-256. It copies other media files under `audio/` too, including interrupted uploads. Verification requires only the backup and `pg_restore`. It checks the manifest, file inventory, checksums and dump catalogue. Protect the manifest from modification independently. It can detect accidental damage but cannot establish who created a backup. Keep a previous verified copy when a job fails. Inspect partial directories manually and retry with a new path.

For unversioned stores such as R2, [pair a frozen media copy with the database](media.md#recover-an-unversioned-bucket). For **S3** stores with snapshot or versioning support, use provider snapshots or a separately backed-up versioned bucket for the whole `audio/` prefix. Include the `pwq/probe/` prefix whenever you [bind a shared recording store](media.md#bind-a-shared-recording-store). The filesystem backup tool refuses a bound database even if the backup shell lacks S3 settings. Restore the matching marker before a recovery audit or routing traffic. Record the object versions, including deletion markers, at the same stopped-writer boundary as the database dump. Restore to a dedicated bucket. Keep older object versions at least as long as the database backups which refer to them. Test your provider’s retention policy and delete permissions independently.

### Rehearse recovery

On an isolated host, verify a trusted backup. Use a **new** empty database and an unused media path. Run the following under the recovery service account or adjust ownership for the server UID. Keep the public endpoint, worker access and outbound integrations disabled.

```sh
createdb pwq_rehearsal
pg_restore --single-transaction --exit-on-error --no-owner --no-privileges \
  --dbname=pwq_rehearsal "$snapshot/database.dump"
mkdir -m 0700 /srv/pwq/restored-media
cp -R "$snapshot/audio" /srv/pwq/restored-media/
```

Configure the matching PWQ Server release with a private `PWQ_DATABASE_URL` for the restored database and `PWQ_MEDIA_DIR=/srv/pwq/restored-media`. Leave `PWQ_S3_BUCKET` unset for local media. Run `quill_server --audit-media` and investigate any missing or invalid chunks. Start one isolated replica, verify login, access boundaries, session playback and upload resumption. Account changes and revocations after the backup may be absent. Reconcile these before routing users to the restored service. Keep production separate until verification succeeds.

Schedule regular rehearsals and monitor the age of the most recent successful restore. For example, retain seven daily and four weekly copies on encrypted storage with a second independently protected copy. Use a storage lifecycle rule appropriate for your recovery goals. The script never removes old backups.

### Preview filesystem backup retention

Use a dedicated, private backup root containing snapshots named `pwq-YYYYMMDDTHHMMSSZ`, as in the [backup example](#automate-an-offline-filesystem-backup). Run the following read-only command between backup runs. It needs `pg_restore` and reads every file in every matching snapshot. It does not connect to PostgreSQL or change the snapshots.

```sh
python3 deployment/backup.py plan-retention /private/backups --daily 7 --weekly 4
```

The tool verifies every matching snapshot before printing a single JSON document. If a matching directory is a link, incomplete, damaged or has invalid creation metadata, it exits unsuccessfully without issuing a plan. Protect the manifest independently. Ordering uses its recorded creation time in UTC. Other names are counted in `ignored` and never considered for expiry.

- `keep` includes **all** copies on the latest seven available UTC dates, the newest copy in each of four older ISO weeks and the newest verified copy per schema version.
- `complete` means enough distinct dates and weeks exist. It cannot establish that the backup schedule is running on time. If coverage is incomplete, every matching snapshot is kept.
- `review_for_expiry` lists remaining names for manual review. Treat this output as private. Check ongoing restores, recovery objectives, holds and independent off-site copies before deciding whether to retire anything. Never pipe this list directly into a deletion command.

Monitor [snapshot age](monitoring.md#alert-on-missed-or-failed-backups) separately. This preview covers local filesystem snapshots only. S3 versions require their own retention policy coordinated with database backups.

### Invalidate credentials on an isolated restore

A backup can bring back logins, invitations, public handout links and worker tokens that were revoked after the snapshot. To force a fresh sign-in, use the following optional operator command **only on the restored copy** before opening it to users. Normal startup, media audits and backup verification never run it.

1. Keep an untouched, verified backup. Stop all PWQ services, workers and maintenance jobs. Block incoming database connections except from the recovery operator, disconnect other clients and bypass poolers.
2. Check the host, port and database in the private `PWQ_DATABASE_URL`. Use the server version matching the restored schema. Confirm the actual restored database name on the command line. Multiple hosts can have databases with identical names.
3. For the isolated example above, run this command.

```sh
quill_server --invalidate-restored-credentials --confirm-database pwq_rehearsal
```

The command checks the database name, schema and connected clients. It signs out every browser, phone and desktop, revokes public handout links, closes playback grants and expires pending QR approvals, OAuth exchanges, group suggestions and invitations. It clears email challenges, pending authenticator setups and every single-use recovery code, including unused ones. Enrolled authenticators remain required. Have affected users replace recovery codes after signing in. It also revokes worker registrations, cancels queued and running jobs and closes microphone rooms. **Unfinished browser room takes become unrecoverable.** Completed recordings and ordinary resumable uploads remain available under normal permissions. Changes commit together.

Before restoring traffic, check passwords, linked identities, memberships, access policies and shared content against your records. These remain as of the backup. Use [account recovery](signin.md#recover-a-self-hosted-account) where needed, issue fresh invitations and register trusted workers again. Verify old tokens fail and new sign-ins work. Previously downloaded copies remain on client devices.

### Check and apply schema updates separately

Use the target version of `quill_server` with the restored or staging writer's private `PWQ_DATABASE_URL`. `--check-schema` reads migration markers without starting HTTP, provisioning an account or touching media. It also works on a fresh database. Inspect the JSON `installed`, `target`, `current` and `pending` fields. An exit status of zero means the history is compatible. Require `current` to be true for a deployment that must start without pending migrations.

```sh
quill_server --check-schema
```

For an explicit rollout step, verify a backup, stop replicas and writers, confirm the database host and replace the example database name below. This name check cannot distinguish two hosts with identically named databases.

```sh
quill_server --migrate-only --confirm-database pwq_rehearsal
```

This applies pending migrations in one transaction and prints the resulting schema report. Running it again against a current database leaves the schema unchanged. Normal startup still applies migrations automatically. Both paths refuse migration histories with unknown versions or missing intermediate markers. Check against a verified backup if the history is inconsistent. Migration markers alone cannot detect manual changes to tables.

#### Restore native campaign sync

Schemas 83 and 84 add optional resource accounting and the [server plugin registry](plugins.md). Upgrading alone does not activate a provider. Create the restricted runtime role before migration so that it receives the extension schema grants.

Schema 82 records whether a device signed in interactively. Existing native credentials and manually created device tokens were indistinguishable. The migration leaves both limited. Upgrade all replicas together and ask users to [sign in again on their native devices](desktop.md) for private campaign data. A device name cannot prove how it was issued. Full browser sessions keep their existing access. No database reset or archive reimport is needed.

#### Prepare for campaign transfers and GM access

Before upgrading to schema 81, remove any `gm` mappings from [SSO role suggestions](signin.md#suggest-roles-from-single-sign-on) on every replica. The server checks this setting at startup. Back up the database and stop writers as described above.

- Migration 80 adds private staging workspaces for [campaign transfers](collaboration.md#leave-a-campaign). Reapply runtime grants for `campaign_transfers` and `campaign_transfer_reviews`.
- Migration 81 makes the campaign owner the sole PWQ GM. Members with a separate GM role become editors. Reissue pending GM invitations with an appropriate member role. PWQ discards outstanding GM role suggestions and removes that role from sponsored AI access rules.
- Review scheduled announcements, public handout links and wizard keys. Queued announcements from users who no longer own the campaign are cancelled. Their public links and wizard keys are revoked. Foundry world permissions and local recording rosters stay unchanged.

#### Check PostgreSQL capacity

Use one dedicated database per installation. Run the following in a fresh connection to the target cluster. A monitoring role with visibility of statistics can report other connections. With a restricted role some counters can be unavailable. The script reads PostgreSQL statistics and returns counts and table names. It avoids statement text, bind values and user identifiers.

```sh
psql -X -v ON_ERROR_STOP=1 -f scripts/postgres-health.sql
```

Compare snapshots during normal uploads and peak recovery. Watch oldest transactions, lock waiters, dead tuples, invalid indexes, WAL growth since reset, replay distance and retained WAL on inactive slots. A missing replay distance can mean there is no follower. Alert on the rate of change and the installation's storage and recovery budget. Budget pool sizes across **all** server replicas, workers and operators. Keep the notification listener on a session-bound connection.

Use the writer for grants, withdrawals, quotas and read-after-write operations. Keep asynchronous replicas for disaster recovery or stale-tolerant work. Exercise point-in-time recovery with the matching object versions and isolate provider credentials. Fence the old writer before promotion, verify grants and sample recordings, then resume traffic. Recheck durable changes on reconnect even if no notification arrived.

Measure write latency, index use and maintenance costs before partitioning. Keep one authority for each workspace and a single writer for each account's reservations across workspaces. A future regional move needs a placement version, a fenced copy and catch-up, verified grants and checksums and a rollback point. This release does not route writes between shards.

#### Prepare for migration 60

On a new installation, run the normal migration. For a populated installation at migration 59, rehearse on a restored copy first. For an earlier release, rehearse the upgrade through 59 with a matching binary before checking the data. Run the following read-only query from the checkout using a database service configured for the rehearsal database.

```sh
psql -X -v ON_ERROR_STOP=1 -f scripts/check-campaign-integrity.sql
```

Expect no result rows. Each returned count indicates records without a matching campaign in that workspace or tracks without their exact upload, session and track name. The migration stops and rolls back on either problem. Verify mismatches against a known-good backup before scheduling the upgrade. Avoid guessing ownership, assigning a missing invitation to the whole workspace, or removing a recording outside the normal cleanup workflow.

The migration checks scope constraints, adds stable row IDs to default permissions, review budgets and reactions, and preserves both workspace-wide and restricted membership scopes. Plan a maintenance window for rewrites of those three tables, memberships and invitations. Allow for temporary disk space, WAL, a full integrity scan and replica catch-up. Missing indexes build inside the same transaction. To reduce write blocking, you can prebuild these four indexes with the migration role against the intended writer before scheduling the maintenance window. Run each command separately in autocommit mode. [PostgreSQL concurrent builds](https://www.postgresql.org/docs/17/sql-createindex.html#SQL-CREATEINDEX-CONCURRENTLY) cannot run inside the migration transaction.

```sql
CREATE INDEX CONCURRENTLY memberships_by_user ON memberships (user_id, workspace_id);
CREATE INDEX CONCURRENTLY devices_by_user ON devices (user_id, id);
CREATE UNIQUE INDEX CONCURRENTLY audio_uploads_scope ON audio_uploads
    (workspace_id, campaign_id, session_id, track, id);
CREATE INDEX CONCURRENTLY audio_tracks_by_upload ON audio_tracks (upload_id);
```

Check for existing indexes first and run only the missing builds. Use the same query afterwards. All four rows should show ready, valid B-tree indexes with the expected tables and columns.

```sql
SELECT indisready, indisvalid, pg_get_indexdef(indexrelid)
FROM pg_index
WHERE indexrelid IN (to_regclass('memberships_by_user'), to_regclass('devices_by_user'),
                     to_regclass('audio_uploads_scope'), to_regclass('audio_tracks_by_upload'));
```

The migration refuses an invalid index or a mismatched key definition. Check `pg_stat_progress_create_index` for in-progress work. Investigate any failure and have the owner repair or rebuild only the affected index before retrying. Prebuilding does not replace the normal fenced migration step.

### Run replicas without migration privileges

Set `PWQ_SCHEMA_MODE=verify` in the HTTP service environment to disable automatic migration and account creation. This works with the same binary and features as the default `auto` mode. Replicas refuse to start before migrations are current and an account exists. Explicit operator commands such as `--migrate-only` remain separate.

1. Use a dedicated PWQ database. Keep its migration role in a private operator environment. Stop the replicas and apply the [schema update](#check-and-apply-schema-updates-separately) with that role.
2. On a new installation, [provision the first workspace and owner](operations.md#provision-a-separate-workspace). Configure the shared recording store and its identity check before starting the application.
3. Supply replicas a separate login with no schema creation, object ownership, role management or elevated database privileges. Use the following example only for a dedicated PWQ schema containing no unrelated tables. Create the login through your PostgreSQL service first. Apply the grants as the object owner and repeat after migrations that introduce new tables or sequences.

    ```sql
    GRANT USAGE ON SCHEMA public TO pwq_runtime;
    GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO pwq_runtime;
    GRANT USAGE ON ALL SEQUENCES IN SCHEMA public TO pwq_runtime;
    REVOKE INSERT, UPDATE, DELETE ON schema_versions, media_probe, recording_default, recording_limits FROM pwq_runtime;
    GRANT EXECUTE ON FUNCTION initial_recording_limit() TO pwq_runtime;
    GRANT INSERT(workspace_id, owner_limit), UPDATE(owner_limit) ON recording_limits TO pwq_runtime;
    REVOKE UPDATE, DELETE ON workspace_audit, game_notices FROM pwq_runtime;
    REVOKE ALL ON campaign_gm_grants FROM pwq_runtime;
    ```

4. Check inherited grants, including PUBLIC, and verify the runtime role cannot create tables or modify migration markers. Use this role in the replicas' `PWQ_DATABASE_URL`. Remove bootstrap password settings. Start a single replica and check readiness, sign-in and an authorised write before adding capacity.

Every readiness probe checks migration markers against the running binary. This lets a balancer withdraw a replica after an incompatible writer switch. It cannot interrupt an existing connection or enforce a maintenance window. Fence traffic before migrating and keep old replicas stopped.

### Recover an interrupted upgrade

For a schema change, pause writes and start **one** upgraded replica first. PostgreSQL serialises schema upgrades in a transaction. If startup stops during migration, PostgreSQL rolls the transaction back when that database session ends. Check for a blocked or disconnected session and wait for rollback before retrying the same release. Do not manually insert migration markers. A failed start after the transaction commits can leave the new schema in place. Verify readiness and the media audit before starting other replicas. Only roll back the binary alone if it supports that schema. Otherwise restore the matching database and media backup together on a separate host before switching traffic.

### Upgrading from the first server preview

Update the desktop and server together. Migration 4 preserves completed recordings and retires incomplete pre-migration uploads because their original track version is unknown. The updated desktop restarts a retired upload with a fresh ID. Older clients cannot overwrite an existing track without a version. See [recording maintenance](media.md#audit-and-clean-up-recordings) before removing abandoned data.

## Layered service configuration

See the [environment reference](../reference/environment.md) for every PWQ server and worker key.
The generated Compose file passes through explicit PWQ settings. Leave optional
entries commented out so empty values do not mask YAML. For object storage,
supply provider variables in the [storage overlay](media.md) or use the
`storage.s3` keys in the server YAML.

To use the supplied layered overlay, place a private `config/config.yaml`
beside `compose.yaml` and run `docker compose -f compose.yaml -f layered.yaml up -d`.
Supply the database URL through YAML or a mounted credential in that directory.
The base file alone builds its database URL from the bundled database password.
Mount a separate directory and set `PWQ_CONFIG_FILE` in `worker.env` for a worker.
Do not share the server credential volume with workers.

The repository's `deployment/config/` contains generated server and worker
YAML templates, ConfigMaps and strategic merge patches for the example
Deployments. Apply a ConfigMap as a resource and its corresponding patch
through Kustomize. Supply credentials in a separate Secret named
`pwq-server-files` or `pwq-worker-files`. Reference mounted keys from the
YAML file using the paths in the patch comments. Remove any replaced
environment entries from your deployment. Never commit real credentials.

Download the [server YAML template](examples/server.yaml.example), [worker YAML
template](examples/worker.yaml.example), [layered Compose override](examples/layered.yaml)
or [S3 override](examples/s3.yaml). In the S3 override, keep the bucket and
provider credentials together in `s3.env` so the base Compose environment does
not mask a file-provided bucket. The worker has no need for those credentials.
