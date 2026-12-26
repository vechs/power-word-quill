# Deploy PWQ Server

Use a Linux AMD64 or ARM64 host with Docker Compose or Podman Compose. Compose pulls prebuilt images from GitHub Container Registry (GHCR) for the host CPU. No Rust toolchain is needed. The example runs PostgreSQL 17 privately and publishes only the PWQ HTTP service on the host's loopback interface. Terminate HTTPS at your reverse proxy. The recording service needs persistent storage and each optional [inference worker](media.md) needs a separate worker token.

## Choose an image

| Service | Image | When to run it |
| --- | --- | --- |
| Server | `ghcr.io/vechs/pwq-server` | For the campaign library, browser interface and API |
| Worker | `ghcr.io/vechs/pwq-worker` | Only for delegated inference jobs |

Compose uses `latest` for both services. Set `PWQ_IMAGE_TAG` in `.env` to pin both to a published numeric release such as `X.Y.Z`, or use `main` to try the last successful server build. **Before the first tagged container release**, use `export PWQ_IMAGE_TAG=main` for setup and save `PWQ_IMAGE_TAG=main` in `.env` for subsequent commands. Older desktop releases have no matching images. See [CI and releases](../development/release.md#server-images) for publication and registry access.

## Start with Compose

From the repository root, create credentials for this installation. The two passwords should be unique. Hexadecimal avoids special characters in the database URL. Keep the file private and do not commit it.

```sh
cd deployment/compose
umask 077
if [ ! -e .env ]; then
  printf 'POSTGRES_PASSWORD=%s\nPWQ_ADMIN_USER=admin\nPWQ_ADMIN_PASSWORD=%s\n' \
    "$(openssl rand -hex 32)" "$(openssl rand -hex 32)" > .env
fi
docker compose pull
docker compose up -d
curl --retry 12 --retry-connrefused --retry-delay 2 -fsS -o /dev/null http://127.0.0.1:8700/health
```

For Podman, substitute `podman-compose` for `docker compose`. A healthy server returns HTTP 204. Check `docker compose logs server` if the service is unavailable. Keep the generated administrator password in a password manager. After signing in successfully, clear `PWQ_ADMIN_PASSWORD` in `.env` and recreate the server with `docker compose up -d --force-recreate server`. Keep `POSTGRES_PASSWORD` unchanged.

The first launch creates an administrator account and workspace. Changing the bootstrap password later will not change the existing account. A secret mount referenced by `PWQ_ADMIN_PASSWORD_FILE` can replace `PWQ_ADMIN_PASSWORD`. Restrict the mount to the server's UID 10001.

### Optional inference worker

Set up HTTPS first. Register a [worker](media.md) and give it its own token. From `deployment/compose`, copy `worker.env.example` to `worker.env` with mode 600. Set `PWQ_SERVER_URL` to the externally reachable HTTPS origin and `PWQ_WORKER_TOKEN` to that token. Keep worker credentials separate from the database and administrator credentials.

Put the desired Whisper models in `./models/` or set `PWQ_MODELS_DIR` in `.env` to a host directory. Set model paths in `worker.env` relative to the container's read-only mount at `/models`, for example `/models/ggml-small.en-q5_1.bin`. The worker image includes CPU whisper.cpp and FFmpeg. Supply model files separately.

```sh
docker compose -f compose.yaml -f worker.yaml pull
docker compose -f compose.yaml -f worker.yaml up -d
```

Include `-f worker.yaml` in subsequent commands for this deployment. For a worker on a different machine, use the [standalone command](#build-and-run-individual-images).

### Optional GPUI editor

The server includes the management interface. To serve the GPUI WebAssembly editor as well, run `./scripts/build.sh web` at the repository root or copy the complete matching editor distribution into `dist/web/`. Check that `dist/web/index.html` and the WASM binary exist before starting. From `deployment/compose`, add the supplied read-only volume override.

```sh
docker compose -f compose.yaml -f editor.yaml up -d
```

Use the same pair of files for subsequent Compose operations. The editor runs under `/editor/`. Keep the directory limited to public static assets. Never mount a transcript root, credential directory or recording volume there.

## Public hostname and port

Use a separate hostname such as `cloud.pwq.app` for the library, app API, authentication and secure WebSockets. A website at `pwq.app` can use the same IP and HTTPS port 443. The proxy chooses an upstream by hostname and may redirect HTTP on port 80. The container port 8700 stays private. Keep the server at the root of its hostname. See [sign-in and SSO](signin.md) for provider configuration.

## Put Caddy in front

For an existing Caddy service running directly on the host, add the following site to the Caddyfile and reload it. Replace the example domain with your own DNS name.

```caddyfile
quill.example.org {
    reverse_proxy 127.0.0.1:8700
}
```

If Caddy itself is containerised, attach Caddy and the server to a shared private network and target `server:8700` there. Keep PostgreSQL on the private Compose network. Other proxies must forward WebSocket upgrades and accommodate uploads of up to 8 MiB per audio chunk and 64 MiB per session publication. Avoid request body or authorisation header logging. Use `https://quill.example.org` in PWQ clients.

## Build and run individual images

To build from a checkout, use the individual crate as the build context. Run these commands at the repository root.

```sh
docker build -t localhost/pwq-server:local -f crates/quill_server/Containerfile crates/quill_server
docker build -t localhost/pwq-worker:local -f crates/quill_worker/Containerfile crates/quill_worker
```

To use these local images with Compose, set `PWQ_IMAGE_PREFIX=localhost` and `PWQ_IMAGE_TAG=local` in `.env` and skip the pull step. Both recipes support `podman build`. Use a native builder on each target or a configured cross-architecture builder with `--platform linux/amd64` or `--platform linux/arm64`. Reduce parallelism on memory-constrained builders with `--build-arg CARGO_BUILD_JOBS=1`.

To run the prebuilt images directly with an existing PostgreSQL database, give the server a private environment file with `PWQ_DATABASE_URL`, `PWQ_ADMIN_USER` and a first-run `PWQ_ADMIN_PASSWORD`. The database role must be able to create tables and run migrations. For the worker, set `PWQ_SERVER_URL`, `PWQ_WORKER_TOKEN` and the appropriate model variables in a **separate** environment file. Use paths inside the container, for example `PWQ_WHISPER_MODEL=/models/ggml-small.en-q5_1.bin`. Run each service as needed.

```sh
docker run -d --name pwq-server --restart unless-stopped \
  --env-file /etc/pwq/server.env -p 127.0.0.1:8700:8700 \
  -v pwq-media:/var/lib/pwq ghcr.io/vechs/pwq-server:latest

docker run -d --name pwq-worker --restart unless-stopped \
  --env-file /etc/pwq/worker.env -v /srv/pwq/models:/models:ro \
  ghcr.io/vechs/pwq-worker:latest
```

The worker needs access to the HTTPS service. Its loopback address belongs to its own container. Set `PWQ_OLLAMA_URL` to a reachable HTTPS endpoint if Ollama runs elsewhere. Both images run as UID 10001. Ensure host-mounted directories and files are accessible to that user. On SELinux systems apply the appropriate volume labels for your container engine.

## Back up and upgrade

Stop the server to pause uploads and writes while leaving PostgreSQL running. Back up the database with `docker compose exec -T db pg_dump -U pwq -d pwq -Fc > pwq.dump` and snapshot the media volume or S3 bucket. Protect both backups as private campaign data. Keep the credentials separately. Test restoration on an isolated host.

To upgrade, update `PWQ_IMAGE_TAG` if pinned and rebuild the editor if used. Run `docker compose pull` followed by `docker compose up -d`, keeping the same override files for both commands. Schema migrations run at startup. Keep the same PostgreSQL major version until you have planned a database upgrade. Avoid removing persistent volumes during ordinary updates.

### Upgrading from the first server preview

Update the desktop and server together. Migration 4 preserves completed recordings and retires incomplete pre-migration uploads because their original track version is unknown. The updated desktop restarts a retired upload with a fresh ID. Older clients cannot overwrite an existing track without a version. See [recording maintenance](media.md#audit-and-clean-up-recordings) before removing abandoned data.
