# Deploy PWQ Server

Use a Linux AMD64 or ARM64 host with Docker Compose or Podman Compose. The same server source powers both architectures. The example runs PostgreSQL 17 privately and publishes only the PWQ HTTP service on the host's loopback interface. Terminate HTTPS at your reverse proxy. The recording service needs persistent storage and each optional [inference worker](media.md) needs a separate worker token.

## Start with Compose

From the repository root, create credentials for this installation. The two passwords should be unique. Hexadecimal avoids special characters in the database URL. Keep the file private and do not commit it.

```sh
cd deployment/compose
umask 077
if [ ! -e .env ]; then
  printf 'POSTGRES_PASSWORD=%s\nPWQ_ADMIN_USER=admin\nPWQ_ADMIN_PASSWORD=%s\n' \
    "$(openssl rand -hex 32)" "$(openssl rand -hex 32)" > .env
fi
docker compose up --build -d
curl -fsS -o /dev/null http://127.0.0.1:8700/health
```

For Podman, substitute `podman-compose` for `docker compose`. The initial build can take several minutes. A healthy server returns HTTP 204. Check `docker compose logs server` if the service is unavailable. Keep the generated administrator password in a password manager. After signing in successfully, clear `PWQ_ADMIN_PASSWORD` in `.env` and recreate the server with `docker compose up -d --force-recreate server`. Keep `POSTGRES_PASSWORD` unchanged.

The first launch creates an administrator account and workspace. Changing the bootstrap password later will not change the existing account. A secret mount referenced by `PWQ_ADMIN_PASSWORD_FILE` can replace `PWQ_ADMIN_PASSWORD`. Restrict the mount to the server's UID 10001.

### Optional GPUI editor

The server includes the management interface. To serve the GPUI WebAssembly editor as well, run `./scripts/build.sh web` at the repository root or copy the complete matching editor distribution into `dist/web/`. Check that `dist/web/index.html` and the WASM binary exist before starting. From `deployment/compose`, add the supplied read-only volume override.

```sh
docker compose -f compose.yaml -f editor.yaml up --build -d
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

The build context is the individual crate. The Rust dependencies are locked independently of the desktop app. The worker image includes CPU whisper.cpp and FFmpeg. Supply model files separately. To build for the host's architecture, run these commands at the repository root.

```sh
docker build -t localhost/pwq-server -f crates/quill_server/Containerfile crates/quill_server
docker build -t localhost/pwq-worker -f crates/quill_worker/Containerfile crates/quill_worker
```

Both recipes support `podman build`. Use a native builder on each target or a configured cross-architecture builder with `--platform linux/amd64` or `--platform linux/arm64`. Reduce parallelism on memory-constrained builders with `--build-arg CARGO_BUILD_JOBS=1`.

With an existing PostgreSQL database, give the server a private environment file with `PWQ_DATABASE_URL`, `PWQ_ADMIN_USER` and a first-run `PWQ_ADMIN_PASSWORD`. The database role must be able to create tables and run migrations. For the worker, set `PWQ_SERVER_URL`, `PWQ_WORKER_TOKEN` and the appropriate model variables in a **separate** environment file. Use paths inside the container, for example `PWQ_WHISPER_MODEL=/models/ggml-small.en-q5_1.bin`. Run each service as needed.

```sh
docker run -d --name pwq-server --restart unless-stopped \
  --env-file /etc/pwq/server.env -p 127.0.0.1:8700:8700 \
  -v pwq-media:/var/lib/pwq localhost/pwq-server

docker run -d --name pwq-worker --restart unless-stopped \
  --env-file /etc/pwq/worker.env -v /srv/pwq/models:/models:ro \
  localhost/pwq-worker
```

The worker needs access to the HTTPS service. Its loopback address belongs to its own container. Set `PWQ_OLLAMA_URL` to a reachable HTTPS endpoint if Ollama runs elsewhere. Both images run as UID 10001. Ensure host-mounted directories and files are accessible to that user. On SELinux systems apply the appropriate volume labels for your container engine.

## Back up and upgrade

Stop the server to pause uploads and writes while leaving PostgreSQL running. Back up the database with `docker compose exec -T db pg_dump -U pwq -d pwq -Fc > pwq.dump` and snapshot the media volume or S3 bucket. Protect both backups as private campaign data. Keep the credentials separately. Test restoration on an isolated host.

To upgrade, check out the desired version, rebuild the editor if used and run the same Compose command again. Schema migrations run at startup. Keep the same PostgreSQL major version until you have planned a database upgrade. Avoid removing persistent volumes during ordinary updates.

### Upgrading from the first server preview

Update the desktop and server together. Migration 4 preserves completed recordings and retires incomplete pre-migration uploads because their original track version is unknown. The updated desktop restarts a retired upload with a fresh ID. Older clients cannot overwrite an existing track without a version. See [recording maintenance](media.md#audit-and-clean-up-recordings) before removing abandoned data.
