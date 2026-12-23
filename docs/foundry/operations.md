# Troubleshoot the relay

Open **Configure relay** in the corresponding Foundry profile. These messages describe different stages of sign-in.

| Status | Next step |
| --- | --- |
| Waiting for the active GM | The active GM must enter this world with their saved connection. A second GM stays idle while another GM is active. |
| Connected · syncing player registrations | Keep this GM tab open. Players can pair themselves without approval. |
| Connected · waiting for the recorder | Start the transcript and choose **Connect Foundry** in the desktop app. |
| Connected · recorder subscribed | Send a public message with the chat filter enabled in both places to check delivery. |
| Registration has changed | Check the campaign and re-enter its current player token. Automatic login stops when the stored token no longer matches the player verifier. |

If this browser still asks for a key, check that the site address, profile, world, account and role match the original pairing. **Disconnect and forget** clears that local connection. On a player account it also removes the server-side verifier. To stop receiving events for a single recording, use **Disconnect Foundry** in Power Word Quill instead.

## HTTP responses and retries

Open **Configure relay** for live module status. Players can see when the module is waiting for a recorder. Power Word Quill displays connection errors and retry delays separately from audio warnings. Only **Connect Foundry** starts a subscription. Temporary network or login interruptions trigger automatic retries with exponential backoff up to 30 seconds, extended for rate limiting. **Cancel Foundry retry**, disconnecting or ending the recording stops retries. Missed events are never replayed. When changing a campaign token or desktop filters, reconnect to load the new values.

| Response | What to check |
| --- | --- |
| 401 | Check the bearer token format and proxy forwarding of Authorization. |
| 403 | Check world, browser origin, GM key or matching active player registration. Reusing one token in two active worlds makes the match ambiguous. |
| 409 | Disconnect the other recorder or close the duplicate Foundry tab. |
| 426 | Install compatible versions of the desktop, relay and module. |
| 429 | Wait for the indicated retry time. Check proxy settings if many players are affected. |
| 502 from relay | The registered player's Foundry browser is offline. |
| 503 from relay | Check the GM connection. On GM sign-in, check that the relay can reach `foundry_url`. |

The desktop presents only a player token. If another world still has a GM online, a missing registration can mean that the intended GM is offline. A proxy-generated 502 or 503 can also mean the relay itself is unavailable.

## Rate limits and proxy addresses

The relay counts ticket requests and WebSocket upgrades together in a rolling 60-second window. Defaults are `auth_attempts_per_minute: 120` per source and `auth_global_per_minute: 600` across all worlds. Browser preflight requests and established traffic do not consume these allowances. A 429 response supplies `Retry-After` in seconds. Up to 64 module sockets can wait for a ticket simultaneously.

With `trusted_proxies: []` the relay counts the TCP peer. Players behind one Caddy instance may therefore share the source allowance. To count them separately, list only actual proxy peer IPs as seen by the relay, and ensure the proxy [sets X-Forwarded-For](https://caddyserver.com/docs/caddyfile/directives/reverse_proxy#defaults). The relay uses the last address from a single header only for those peers. Do not trust a shared network gateway that also carries direct requests.

## Browser workload

The GM sends the player roster on connection and when membership, registration or public identity changes. Hit point updates and unrelated user flags skip the roster scan. Each player processes chat only while a recorder is subscribed. Disabling encounter markers stops combat tracking until re-enabled, with no replay of skipped turns.
