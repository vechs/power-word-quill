# Environment variables

PWQ Server and PWQ Worker read an optional YAML file from `PWQ_CONFIG_FILE`.
Use a separate file per process. Environment variables override the same YAML
field. Empty PWQ environment overrides are treated as unset, except that an
explicitly empty bucket is invalid. For a credential use its `_FILE` variable or YAML `_file` field. A file
wins over an inline value. Only a missing file can use the inline fallback.
Unreadable or empty files are errors. Paths are inside the container.
Quote identifiers, URLs and secrets. Lists accept YAML sequences or comma-separated text.

```yaml
server:
  origin: https://games.example.org
  base_path: /pwq
security:
  require_invitation: true
  mfa:
    keyfile: /run/secrets/mfa
vtt:
  foundry:
    pf2e_cache: /packs/pf2e.json
oauth:
  discord:
    client_id: "123456789012345678"
    client_secret_file: /run/secrets/discord
storage:
  db:
    url_file: /run/secrets/database
observability:
  metrics:
    listen: "127.0.0.1:8701"
    seconds: 60
```

For S3, set either `storage.s3.access_key` or `storage.s3.access_key_file` and
either `storage.s3.secret_key` or `storage.s3.secret_key_file`. The same file
precedence and fallback rules apply. The MFA key is a binary file.

The hostname comes from `server.origin`. Keep the path separate to avoid
conflicting callback URLs. In the worker, choose a protocol rather than a
vendor. An OpenAI-compatible endpoint can serve several different model
runtimes without additional keys. The following example belongs in a separate
worker file.

```yaml
inference:
  worker:
    server_url: https://games.example.org/pwq
    token_file: /run/secrets/worker
  transcribe:
    whisper: /models/ggml-small.en-q5_1.bin
    rewhisper: /models/ggml-medium.en.bin
  provider: openai-compatible
  providers:
    openai:
      url: https://inference.example.org/v1/chat/completions
      model: example-model
      api_key_file: /run/secrets/inference
```

Use `quill_server --check-config` or `quill_worker --check-config` before
starting a service. These check local configuration without connecting to a
database or claiming a job. Use `--print-config` for the source and redacted
state of each setting. The checks cannot verify external access, existing
accounts or provider availability. See [deployment](../server/deploy.md) for
first sign-in and [media storage](../server/media.md) for provider-specific
variables. This page covers PWQ-owned settings.

The server rereads the named file every five seconds. Registration policy and
self-hosted model aliases can change live. Restart for all other settings,
including worker changes. A malformed file or a change to a restart-only field
leaves the running snapshot in place. Mount the directory for projected volumes
so replacement files remain visible. Avoid Kubernetes `subPath` file mounts.

Booleans accept `true`, `false`, `1`, `0`, `yes`, `no`, `on` and `off`.
An em dash means optional or derived. Defaults below describe the binary.

## PWQ Server

### Storage

| Variable | YAML key | Default | Purpose |
| --- | --- | --- | --- |
| `PWQ_DATABASE_URL` | `storage.db.url` | required | PostgreSQL DSN including authentication when needed. |
| `PWQ_DATABASE_URL_FILE` | `storage.db.url_file` | — | Mounted credential for `PWQ_DATABASE_URL`. |
| `PWQ_DB_MAX_CONNECTIONS` | `storage.db.max_connections` | 16 | Maximum pooled connections per process. Range 4–256. |
| `PWQ_SCHEMA_MODE` | `storage.db.schema_mode` | auto | Apply migrations automatically or verify a separately migrated database. Options auto, verify. |
| `PWQ_MEDIA_DIR` | `storage.media.path` | ./data/media | Local media store. The image uses /var/lib/pwq/media. |
| `PWQ_S3_BUCKET` | `storage.s3.bucket` | — | Select an existing private S3-compatible media bucket. Omit for local storage. |

### HTTP and browser

| Variable | YAML key | Default | Purpose |
| --- | --- | --- | --- |
| `PWQ_LISTEN` | `server.listen` | 127.0.0.1:8700 | HTTP socket. The image listens on 0.0.0.0:8700. |
| `PWQ_PUBLIC_ORIGIN` | `server.origin` | — | Public HTTPS origin without a path, used for CORS, callbacks, mail and artwork. |
| `PWQ_BASE_PATH` | `server.base_path` | / | Application prefix. Standalone demo defaults to /demo. |
| `PWQ_DEMO` | `server.demo` | false | Also serve the isolated demonstration under /demo. |
| `PWQ_PORTAL_DIR` | `server.portal_dir` | — | Browser assets. The image supplies /usr/share/pwq/hybrid. |
| `PWQ_EDITOR_DIR` | `server.editor_dir` | — | Optional standalone editor directory served under /editor. |
| `PWQ_DRAIN_SECONDS` | `server.drain_seconds` | 0 | Shutdown delay in seconds after readiness is withdrawn. Range 0–120. |

### Access and registration

| Variable | YAML key | Default | Purpose |
| --- | --- | --- | --- |
| `PWQ_TRUSTED_PROXY_IPS` | `security.trusted_proxy_ips` | — | Exact proxy IPs allowed to overwrite X-Real-IP. |
| `PWQ_ADMIN_USER` | `security.default_admin` | admin | First administrator username. |
| `PWQ_ADMIN_PASSWORD` | `security.admin_password` | — | Bootstrap password, 12–512 bytes. Changing it does not reset existing accounts. |
| `PWQ_ADMIN_PASSWORD_FILE` | `security.admin_password_file` | — | Mounted credential for `PWQ_ADMIN_PASSWORD`. |
| `PWQ_REQUIRE_INVITATION` | `security.require_invitation` | true | Require invitations for registration. |
| `PWQ_PUBLIC_HANDOUTS` | `security.public_handouts` | false | Allow eligible authors to issue expiring read-only links. |
| `PWQ_MFA_KEY_FILE` | `security.mfa.keyfile` | — | Path to exactly 32 random binary bytes shared by replicas. |

### Sign-in providers

| Variable | YAML key | Default | Purpose |
| --- | --- | --- | --- |
| `PWQ_DISCORD_CLIENT_ID` | `oauth.discord.client_id` | — | Discord application ID. |
| `PWQ_DISCORD_CLIENT_SECRET` | `oauth.discord.client_secret` | — | Discord application secret. |
| `PWQ_DISCORD_CLIENT_SECRET_FILE` | `oauth.discord.client_secret_file` | — | Mounted credential for `PWQ_DISCORD_CLIENT_SECRET`. |
| `PWQ_GOOGLE_CLIENT_ID` | `oauth.google.client_id` | — | Google OAuth client ID. |
| `PWQ_GOOGLE_CLIENT_SECRET` | `oauth.google.client_secret` | — | Google OAuth client secret. |
| `PWQ_GOOGLE_CLIENT_SECRET_FILE` | `oauth.google.client_secret_file` | — | Mounted credential for `PWQ_GOOGLE_CLIENT_SECRET`. |
| `PWQ_FACEBOOK_CLIENT_ID` | `oauth.facebook.client_id` | — | Facebook application ID. |
| `PWQ_FACEBOOK_CLIENT_SECRET` | `oauth.facebook.client_secret` | — | Facebook application secret. |
| `PWQ_FACEBOOK_CLIENT_SECRET_FILE` | `oauth.facebook.client_secret_file` | — | Mounted credential for `PWQ_FACEBOOK_CLIENT_SECRET`. |
| `PWQ_OIDC_CLIENT_ID` | `oauth.oidc.client_id` | — | OpenID Connect client ID. |
| `PWQ_OIDC_CLIENT_SECRET` | `oauth.oidc.client_secret` | — | OpenID Connect client secret. |
| `PWQ_OIDC_CLIENT_SECRET_FILE` | `oauth.oidc.client_secret_file` | — | Mounted credential for `PWQ_OIDC_CLIENT_SECRET`. |
| `PWQ_OIDC_ISSUER` | `oauth.oidc.issuer` | — | HTTPS identity provider issuer. |
| `PWQ_OIDC_ROLE_HINTS` | `oauth.oidc.role_hints` | — | Workspace UUID to group and suggested role mapping. Roles are viewer, player or editor. |

### Email

| Variable | YAML key | Default | Purpose |
| --- | --- | --- | --- |
| `PWQ_SMTP_HOST` | `smtp.host` | — | Relay hostname or IP. Enables invitation and recovery email. |
| `PWQ_SMTP_PORT` | `smtp.port` | 587 | SMTP port. Range 1–65535. |
| `PWQ_SMTP_SECURITY` | `smtp.security` | starttls | TLS upgrade, implicit TLS or unauthenticated loopback testing. Options starttls, tls, loopback. |
| `PWQ_SMTP_FROM` | `smtp.from` | — | Sender address. Required with SMTP. |
| `PWQ_SMTP_USERNAME` | `smtp.username` | — | Authentication username paired with the password. |
| `PWQ_SMTP_PASSWORD` | `smtp.password` | — | SMTP authentication password. |
| `PWQ_SMTP_PASSWORD_FILE` | `smtp.password_file` | — | Mounted credential for `PWQ_SMTP_PASSWORD`. |

### Extensions

| Variable | YAML key | Default | Purpose |
| --- | --- | --- | --- |
| `PWQ_EXTENSIONS_FILE` | `integrations.extensions_file` | — | Path to a private JSON file of approved webhook destinations. |

### Virtual tabletops and Campaign Wizard

| Variable | YAML key | Default | Purpose |
| --- | --- | --- | --- |
| `PWQ_RELAY_ORIGINS` | `vtt.foundry.relay_origins` | — | Approved HTTPS relay origins including optional wildcard subdomains. |
| `PWQ_WIZARD_BINDINGS` | `vtt.foundry.wizard_bindings` | — | Array of workspace, campaign, relay_url, world and secret bindings. |
| `PWQ_WIZARD_BINDINGS_FILE` | `vtt.foundry.wizard_bindings_file` | — | Mounted credential for `PWQ_WIZARD_BINDINGS`. |
| `PWQ_WIZARD_REQUIRE_PLAN` | `vtt.foundry.require_plan` | false | Require a current campaign owner intelligence plan. |
| `PWQ_PF2E_CACHE` | `vtt.foundry.pf2e_cache` | — | Generated PF2e mechanics index file. |
| `PWQ_MANAGED_RELAY_ORIGIN` | `vtt.foundry.managed.origin` | — | Private managed relay control plane origin. |
| `PWQ_MANAGED_RELAY_TOKEN` | `vtt.foundry.managed.token` | — | Shared control credential of at least 32 printable ASCII characters. |
| `PWQ_MANAGED_RELAY_TOKEN_FILE` | `vtt.foundry.managed.token_file` | — | Mounted credential for `PWQ_MANAGED_RELAY_TOKEN`. |

### Campaign intelligence

| Variable | YAML key | Default | Purpose |
| --- | --- | --- | --- |
| `PWQ_MANAGED_MODELS` | `inference.models` | — | Advertised model aliases on self-hosted replicas, up to 24. |
| `PWQ_MANAGED_WORKER_TOKEN` | `inference.managed_token` | — | Regional managed inference credential beginning with worker_. |
| `PWQ_MANAGED_WORKER_TOKEN_FILE` | `inference.managed_token_file` | — | Mounted credential for `PWQ_MANAGED_WORKER_TOKEN`. |
| `PWQ_INFERENCE_REGION` | `inference.region` | — | Region for managed inference claims. |

### Monitoring and dashboard

| Variable | YAML key | Default | Purpose |
| --- | --- | --- | --- |
| `PWQ_METRICS_LISTEN` | `observability.metrics.listen` | — | Private Prometheus socket serving /metrics. |
| `PWQ_CLUSTER_METRICS_SECONDS` | `observability.metrics.seconds` | 0 | Installation-wide sample interval in seconds. Use zero or 15–3600 with a metrics listener. Range 0–3600. |
| `PWQ_OPERATOR_BIND` | `observability.operator.bind` | 127.0.0.1:8810 | Loopback dashboard listener. |
| `PWQ_OPERATOR_KEY_SHA256` | `observability.operator.key_sha256` | — | Hexadecimal digest of the dashboard access key. |
| `PWQ_OPERATOR_KEY_SHA256_FILE` | `observability.operator.key_sha256_file` | — | Mounted credential for `PWQ_OPERATOR_KEY_SHA256`. |
| `PWQ_OPERATOR_POOLS` | `observability.operator.pools` | — | Up to 12 named pool endpoints in name=URL format. |
| `PWQ_OPERATOR_CONFIG_REPORT` | `observability.operator.report` | — | Optional local snapshot from the server print-config command for the isolated dashboard. |

### Plugin registry

| Variable | YAML key | Default | Purpose |
| --- | --- | --- | --- |
| `PWQ_PLUGIN_REGISTRY` | `plugins.registry` | — | Path to the optional operator-managed plugin YAML registry. Restart replicas to apply changes. |

## PWQ Worker

### Connection, speech and language models

| Variable | YAML key | Default | Purpose |
| --- | --- | --- | --- |
| `PWQ_SERVER_URL` | `inference.worker.server_url` | required | Server URL including its application prefix. |
| `PWQ_WORKER_TOKEN` | `inference.worker.token` | required | Worker credential beginning with worker_. |
| `PWQ_WORKER_TOKEN_FILE` | `inference.worker.token_file` | — | Mounted credential for `PWQ_WORKER_TOKEN`. |
| `PWQ_WORKER_GPU` | `inference.worker.gpu` | false | Advertise GPU capacity. Requires a compatible runtime. |
| `PWQ_FFMPEG` | `inference.transcribe.ffmpeg` | ffmpeg | Audio conversion executable. |
| `PWQ_WHISPER_CLI` | `inference.transcribe.cli` | whisper-cli | Whisper executable. |
| `PWQ_DIARISER` | `inference.transcribe.diariser` | — | Absolute path to a speaker attribution executable. |
| `PWQ_WHISPER_MODEL` | `inference.transcribe.whisper` | — | Default transcription model file. |
| `PWQ_REWHISPER_MODEL` | `inference.transcribe.rewhisper` | — | Correction model. Falls back to the default Whisper file. |
| `PWQ_WHISPER_SMALL_MODEL` | `inference.transcribe.small` | — | Small preset file. |
| `PWQ_WHISPER_MEDIUM_MODEL` | `inference.transcribe.medium` | — | Medium preset file. |
| `PWQ_WHISPER_TURBO_MODEL` | `inference.transcribe.turbo` | — | Turbo preset file. |
| `PWQ_WHISPER_LARGE_MODEL` | `inference.transcribe.large` | — | Large preset file. |
| `PWQ_LLM_PROVIDER` | `inference.provider` | ollama | Select the worker inference protocol. Leave unset without a model. Options ollama, openai-compatible. |
| `PWQ_LLM_MODEL_LABEL` | `inference.label` | — | Public model alias. Defaults to a valid model name or provider. |
| `PWQ_LLM_CONTEXT_TOKENS` | `inference.context_tokens` | 32768 | Context capacity, more than 256 tokens above output. Range 2048–1048576. |
| `PWQ_LLM_OUTPUT_TOKENS` | `inference.output_tokens` | 4096 | Generation limit. Range 1–65536. |
| `PWQ_OLLAMA_MODEL` | `inference.providers.ollama.model` | — | Ollama model. |
| `PWQ_OLLAMA_URL` | `inference.providers.ollama.url` | http://127.0.0.1:11434/api/generate | Ollama generation URL. |
| `PWQ_OPENAI_URL` | `inference.providers.openai.url` | — | OpenAI-compatible chat completions URL. |
| `PWQ_OPENAI_MODEL` | `inference.providers.openai.model` | — | Model identifier for chat completions. |
| `PWQ_OPENAI_API_KEY` | `inference.providers.openai.api_key` | — | Optional bearer credential for chat completions. |
| `PWQ_OPENAI_API_KEY_FILE` | `inference.providers.openai.api_key_file` | — | Mounted credential for `PWQ_OPENAI_API_KEY`. |

## Compose deployment

| Variable | Default | Purpose |
| --- | --- | --- |
| `PWQ_IMAGE_PREFIX` | ghcr.io/vechs | Image registry namespace. |
| `PWQ_IMAGE_TAG` | latest | Image tag. Standalone demo defaults to main. |
| `PWQ_MODELS_DIR` | ./models | Host directory mounted at /models for the worker. |
| `PWQ_PACKS_DIR` | — | Absolute host directory for the PF2e overlay. |
| `PWQ_PROMETHEUS_IMAGE` | — | Pinned image required by the monitoring overlay. |
| `PWQ_MONITOR_CONFIG` | ../monitoring | Host directory with scrape configuration and alert rules. |

## Desktop and relay

| Variable | Purpose |
| --- | --- |
| `POWER_WORD_QUILL_BASE16` | Custom desktop Base16 palette in JSON. |
| `CALL_NOTES_MODEL` | Local override for the Small Whisper model. |
| `CALL_NOTES_PREVIEW_HOME` | Isolated preview data directory for synthetic captures. |
| `PWQ_RELAY_VERSION` | Build-supplied version reported by the standalone relay. |
| `RELAY_IMAGE` | Standalone relay container image. |
| `RELAY_PORT` | Loopback relay port, default 8080. |
| `RELAY_USER` | Container user and group, default 65532:65532. |
| `RELAY_USERNS` | Optional user namespace mapping. |
| `PWQ_RELAY_GM_SECRET_<world>`, `PWQ_RELAY_GM_SECRET_<world>_FILE` | Relay registration key or file for the exact world ID. |
| `PWQ_RELAY_WIZARD_SECRET_<world>`, `PWQ_RELAY_WIZARD_SECRET_<world>_FILE` | Separate signing key or file for reviewed creations. |

## Packaging and release

The following PWQ controls apply to build tooling. Keep them out of runtime
service files. Workflows supply the revision and version metadata.

| Variable | Purpose |
| --- | --- |
| `PWQ_GIT_REVISION` | Embed a desktop source revision. |
| `PWQ_BUILD_REVISION`, `PWQ_RELEASE_TAG` | Supply server build identity and release metadata. |
| `PWQ_COMPATIBILITY` | Supply the generated compatibility manifest to image builds. |
| `PWQ_VERSION`, `PWQ_ANDROID_RELEASE_VERSION` | Package and Android version inputs. |
| `PWQ_REQUIRE_WEB` | Require the browser bundle during desktop compilation. |
| `PWQ_WHISPER_MODELS` | Additional model presets to package for offline use. |
| `PWQ_DESKTOP_PROFILE`, `PWQ_DESKTOP_DIST` | Build profile and distribution directory selected by the build script. |
| `PWQ_OFFICIAL_DESKTOP` | Enable official release behaviour at compile time. |
| `PWQ_CLEAN_BUILD`, `PWQ_SCCACHE` | CI cache bypass and compiler caching controls. |
| `PWQ_PREPARE_NATIVE`, `PWQ_NATIVE_CACHE_HIT` | Prepare native dependencies or reuse cached outputs. |
| `CALL_NOTES_CLANG`, `CALL_NOTES_WHISPER_BUILD`, `CALL_NOTES_WHISPER_LIB_DIR` | Native compiler, speech backend and library directory. |
| `POWER_WORD_QUILL_WINDOWS_RESOURCE` | Windows executable resource file. |
| `PWQ_DISTRIBUTE`, `PWQ_SIGN_IDENTITY` | macOS distribution mode and local signing identity. |
| `PWQ_MACOS_DISTRIBUTE`, `PWQ_MACOS_SIGN_IDENTITY`, `PWQ_MACOS_TEAM_ID` | Release signing mode, identity and team. |
| `PWQ_MACOS_P12_BASE64`, `PWQ_MACOS_P12_PASSWORD` | CI signing certificate bundle and password. |
| `PWQ_NOTARY_ISSUER_ID`, `PWQ_NOTARY_KEY_ID`, `PWQ_NOTARY_KEY_BASE64` | Notarisation issuer, key identifier and private key. |
| `PWQ_ANDROID_KEYSTORE_BASE64`, `PWQ_ANDROID_KEYSTORE_PASSWORD` | Android release keystore and password. |

The relay accepts `PWQ_CONFIG_FILE` for its own YAML document. See the
[relay guide](../foundry/relay.md) for installation and the
[release guide](../development/release.md) for build-time signing settings.
