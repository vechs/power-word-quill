# Build a PWQ service plugin

This local example trims text when a user requests it. Independently, it counts committed session publications without reading dialogue. There are no third-party Python dependencies. [The declaration](plugin.yaml) belongs to the plugin. [The registry](registry.yaml) belongs to the operator, who grants permissions and supplies credentials.

## Run locally

From the repository root, run the following in a disposable checkout. Creating the token uses exclusive mode. Keep it for subsequent runs and skip the creation command if the file already exists.

```sh
cd plugins/sdk
(umask 077 && python3 -c 'import secrets; open("plugin.token","x").write(secrets.token_hex(32))')
python3 example.py
```

In a second terminal, use the same directory as the working directory of a development PWQ Server. Supply its usual configuration with absolute paths and a disposable database. Set `PWQ_PLUGIN_REGISTRY="$PWD/registry.yaml"`. Run the server with `--check-config` to validate the files, then start it normally. This minimal registry is for a fresh self-hosted development instance. If a registry already exists, merge the single installation into that file and resolve paths from its configured directory.

A signed-in full account can POST `{"version":"1.0.0","input":"  Hello  "}` to the server at `/api/v1/plugins/session-helper/transform`. The server checks identity and version before forwarding only the input. Expect `{"output":"Hello"}`. Publishing a synthetic session increments the local `events.sqlite` counter once per distinct publication. Multiple revisions of one session can each count.

## Adapt the example

Supply a string-to-string transform and a mapping of subscribed event names to Python callbacks in [example.py](example.py). The [service helper](pwq_plugin.py) authenticates every request with the installation's bearer token. The [TypeScript contracts](contract.ts) describe the same wire shapes for other adapters.

| Private route | Request | Success |
| --- | --- | --- |
| GET `/v1/health` | No body | 200 with `{"status":"ok","api":1}` |
| POST `/v1/transform` | `{"input":"…"}` | 200 with `{"output":"…"}` |
| POST `/v1/events` | `{"id":"…","type":"session.published.v1","data":{"workspace":"…","campaign":"…","session":"…"}}` with UUID values | 204 after commit, including identical retries |

Use UTF-8 JSON. Each input and output string is limited to 65,536 UTF-8 bytes. Encoded responses must fit in 256 KiB. Keep handlers within the server's five-second deadline. A malformed request returns 400, failed authentication 401, and a reused receipt with a different payload 409.

Callback writes and the receipt share one SQLite transaction. Use the supplied connection without committing or closing it. An exception rolls back the effect and permits retry. For external work, enqueue an outbox record in the same transaction and pass the event ID as the downstream idempotency key. For multiple replicas use a shared transactional store with the same unique receipt constraint. Scope the store to one installation and do not assume delivery order.

To remove event access, drop the subscription, remove `sessions.metadata.read` from both YAML files and pass an empty callback mapping. Bump the plugin version for contract changes. Keep tokens out of code, command-line arguments and logs. The development listener binds only to loopback. For deployment use a production WSGI host, private TLS, bounded request reads, a protected credential mount and durable storage.

## Verify

Run `python3 -B -m unittest discover -s plugins/sdk -v` from the repository root. Set `PWQ_SERVER` to the built executable to include the Rust registry check. The tests use synthetic requests and a temporary database without starting network listeners.
