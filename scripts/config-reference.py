"""Regenerate the deployment reference and fail CI on drift. Uses no live settings."""
from collections import defaultdict
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
REG = ROOT / "crates/quill_worker/config/src/settings.txt"
rows = [line.split(" ", 5) for line in REG.read_text().splitlines()]
keys = {r[1] for r in rows}
if len(keys) != len(rows) or len({r[2] for r in rows}) != len(rows):
    sys.exit("Duplicate setting or YAML path")
check = "--check" in sys.argv


def write(name, contents):
    path = ROOT / name
    contents = contents.rstrip()+"\n"
    if check:
        if not path.exists() or path.read_text() != contents:
            sys.exit(f"Stale {name}. Run python3 scripts/config-reference.py")
    else:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(contents)


def names(row):
    yield row[1]
    if row[3].startswith("secret"):
        yield row[1]+"_FILE"


def public(scope):
    return [row for row in rows if row[0] == scope and row[1].startswith("PWQ_")]


for service in ("server", "worker"):
    known = {n for r in public(service) for n in names(r)} | {"PWQ_CONFIG_FILE"}
    for file in (ROOT/f"crates/quill_{service}/src").rglob("*.rs"):
        used = set(re.findall(r'"(PWQ_[A-Z0-9_]+)"', file.read_text()))
        missing = used - known - {"PWQ_BUILD_REVISION", "PWQ_RELEASE_TAG"}
        if missing:
            sys.exit(f"Register {missing} in {REG.name}")
    for provider in ("DISCORD","GOOGLE","FACEBOOK","OIDC"):
        for suffix in ("CLIENT_ID","CLIENT_SECRET"):
            if f"PWQ_{provider}_{suffix}" not in keys:
                sys.exit("Missing OAuth field")

deployment = [
    ("PWQ_IMAGE_PREFIX", "ghcr.io/vechs", "Image registry namespace."),
    ("PWQ_IMAGE_TAG", "latest", "Image tag. Standalone demo defaults to main."),
    ("PWQ_MODELS_DIR", "./models", "Host directory mounted at /models for the worker."),
    ("PWQ_PACKS_DIR", "-", "Absolute host directory for the PF2e overlay."),
    ("PWQ_PROMETHEUS_IMAGE", "-", "Pinned image required by the monitoring overlay."),
    ("PWQ_MONITOR_CONFIG", "../monitoring", "Host directory with scrape configuration and alert rules."),
]
doc = """# Environment variables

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
"""
titles = {"server":"HTTP and browser", "security":"Access and registration", "storage":"Storage",
          "oauth":"Sign-in providers", "observability":"Monitoring and dashboard",
          "vtt":"Virtual tabletops and Campaign Wizard","smtp":"Email","integrations":"Extensions","plugins":"Plugin registry",
          "inference":"Campaign intelligence"}
base = "# Generated by scripts/config-reference.py. Uncomment only overrides.\n"
for scope in ("server", "worker"):
    lines = [base]
    if scope == "server":
        lines += ["# PostgreSQL and first-run administrator. Supply separate random passwords.",
                  "POSTGRES_PASSWORD=", "# PWQ_ADMIN_PASSWORD can also come from a mounted file."]
        lines += [f"# {name}=" for name, _, _ in deployment]
    lines.append("# PWQ_CONFIG_FILE=/etc/pwq/config.yaml")
    groups = defaultdict(list)
    for row in public(scope):
        groups[row[2].split(".")[0]].append(row)
    doc += f"\n## PWQ {scope.title()}\n"
    for group, entries in groups.items():
        topic = titles[group] if scope == "server" else "Connection, speech and language models"
        lines.append("\n# "+topic)
        doc += f"\n### {topic}\n\n| Variable | YAML key | Default | Purpose |\n| --- | --- | --- | --- |\n"
        for row in entries:
            _, key, path, kind, default, purpose = row
            if ":" in kind:
                purpose += " Range " + kind.replace(":", "–") + "."
            if "|" in kind:
                purpose += " Options " + ", ".join(kind.split("|")) + "."
            doc += f"| `{key}` | `{path}` | {default if default!='-' else '—'} | {purpose} |\n"
            if kind.startswith("secret"):
                doc += f"| `{key}_FILE` | `{path}_file` | — | Mounted credential for `{key}`. |\n"
            lines.append("# "+purpose)
            if key=="PWQ_S3_BUCKET":
                lines.append("# Supply the bucket in s3.env with s3.yaml, or use storage.s3.bucket in YAML.")
            for name in names(row):
                lines.append("# "+name+"=")
    filename = ".env.example" if scope == "server" else "worker.env.example"
    write("deployment/compose/"+filename, "\n".join(lines))
    tree = {}
    for row in rows:
        if row[0] != scope:
            continue
        node = tree
        *parts, leaf = row[2].split(".")
        for part in parts:
            node = node.setdefault(part, {})
        node[leaf] = row[1]
        if row[3].startswith("secret"):
            node[leaf+"_file"] = row[1]+"_FILE"

    def example(node, indent=""):
        for name, value in node.items():
            if isinstance(value, dict):
                yield indent+name+":"
                yield from example(value, indent+"  ")
            else:
                yield indent+name+": null  # "+value

    write(f"deployment/config/{scope}.yaml.example", "# Replace nulls or omit unused settings.\n"+"\n".join(example(tree)))
    config = f"""# Generated example. Apply this ConfigMap and the corresponding Deployment patch.
apiVersion: v1
kind: ConfigMap
metadata:
  name: pwq-{scope}-config
data:
  config.yaml: |
"""
    config += ("    security:\n      require_invitation: true\n" if scope=="server" else
               "    inference:\n      context_tokens: 32768\n")
    write(f"deployment/config/{scope}-config.yaml",config)
    patch = f"""# Merge with the existing Deployment using a strategic merge patch.
apiVersion: apps/v1
kind: Deployment
metadata:
  name: pwq-{scope}
spec:
  template:
    spec:
      volumes:
        - name: pwq-config
          configMap:
            name: pwq-{scope}-config
        - name: pwq-files
          secret:
            secretName: pwq-{scope}-files
            optional: true
      containers:
        - name: {scope}
          volumeMounts:
            - name: pwq-config
              mountPath: /etc/pwq/config
              readOnly: true
            - name: pwq-files
              mountPath: /run/pwq
              readOnly: true
          env:
            - name: PWQ_CONFIG_FILE
              value: /etc/pwq/config/config.yaml
"""
    patch += "          # Use these YAML fields for keys present in the mounted Secret.\n"
    for row in rows:
        if row[0]==scope and row[3].startswith("secret"):
            patch += f"          # {row[2]}_file = /run/pwq/{row[1]}\n"
    write(f"deployment/config/{scope}-patch.yaml",patch)

doc += "\n## Compose deployment\n\n| Variable | Default | Purpose |\n| --- | --- | --- |\n"
for name, default, purpose in deployment:
    doc += f"| `{name}` | {default if default!='-' else '—'} | {purpose} |\n"
doc += """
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
"""
write("docs/reference/environment.md",doc)
compose = ROOT/"deployment/compose/compose.yaml"
old = compose.read_text()
start = old.index("    environment:",old.index("\n  server:"))
end = old.index("    ports:", start)
block = """    environment:
      # Generated by scripts/config-reference.py. Unset overrides inherit service defaults.
      PWQ_DATABASE_URL: postgresql://pwq:${POSTGRES_PASSWORD:?Set POSTGRES_PASSWORD in .env}@db:5432/pwq
      PWQ_CONFIG_FILE: ${PWQ_CONFIG_FILE:-}
"""
for row in public("server"):
    for key in names(row):
        if key not in ("PWQ_DATABASE_URL", "PWQ_S3_BUCKET"):
            block += "      "+key+": ${"+key+":-}\n"
write("deployment/compose/compose.yaml", old[:start]+block+old[end:])
