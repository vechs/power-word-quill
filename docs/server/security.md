# Secure a PWQ installation

Serve the library over one HTTPS origin. Keep the database, media store, metrics and server port on private networks. Only the reverse proxy should accept public traffic. The standalone demo runs as a separate service and needs no database or account credentials.

## Configure Caddy

Set `PWQ_PUBLIC_ORIGIN=https://cloud.pwq.app` in the library's environment, replacing the hostname with yours. Leave it empty for a loopback-only installation. It accepts an HTTPS origin without a path, query or credentials. Use the dedicated demo routing below for `/demo`.

For an existing socket-activated Caddy with its HTTPS listener at `fd/4`, keep the existing HTTP listener and merge these directives into your two HTTPS sites. Keep any other website handlers on the second site. A conventional Caddy installation can omit the two `bind` blocks. The upstream addresses assume Caddy can reach the host loopback ports.

```caddyfile
(pwq_edge) {
	header {
		-Server
		?Strict-Transport-Security "max-age=31536000"
		?X-Content-Type-Options "nosniff"
		?Referrer-Policy "no-referrer"
		?X-Frame-Options "DENY"
	}
	request_body {
		max_size 67108864
	}
}

https://cloud.pwq.app {
	bind fd/4 {
		protocols h1 h2
	}
	import pwq_edge
	log_skip /api/v1/oauth/*
	log_skip /api/v1/wizard/artwork/*
	reverse_proxy 127.0.0.1:8700 {
		header_up X-Real-IP {remote_host}
	}
}

https://pwq.app {
	bind fd/4 {
		protocols h1 h2
	}
	@demo path /demo /demo/*
	handle @demo {
		import pwq_edge
		reverse_proxy 127.0.0.1:8701 {
			header_up X-Real-IP {remote_host}
		}
	}
}
```

Validate the merged file with your installed Caddy before reloading. Preserve the demo path and WebSocket upgrades. The server already sends the browser policy. Caddy's [default headers](https://caddyserver.com/docs/caddyfile/directives/header) fill gaps without appending another CSP or a permissive CORS rule. HSTS lasts one year and affects the entire hostname, including the main site when a visitor opens `/demo`. Enable it only on hosts that will continue to support HTTPS. Subdomain inheritance and preload are off.

[Limit request bodies](https://caddyserver.com/docs/caddyfile/directives/request_body) to at least 64 MiB at every intermediary to allow the largest session publications. Set finite header-read and idle timeouts at the public listener. Keep the proxy response-header timeout above 180 seconds and avoid a short overall timeout on playback or WebSockets. Suppress OAuth query strings in all proxy, tracing and WAF logs. Never record bodies, credentials, cookies or authorisation headers.

Omit temporary artwork URLs from all access logs and traces. With `PWQ_BASE_PATH`, prefix the `log_skip` paths accordingly. Preserve the cross-origin headers on successful artwork transfers. Only the temporary PNG response allows credential-free cross-origin reads. Normal previews require the campaign owner’s authorisation.

### Browser sign-in returns 403

If password, QR and provider sign-in all return **Access denied** while the desktop app works, check the browser's Network panel. The login request's `Origin` should match `PWQ_PUBLIC_ORIGIN` exactly. If it is `null`, check the response headers on the **page** where you signed in. A [no-referrer policy can suppress the request origin](https://fetch.spec.whatwg.org/#append-a-request-origin-header) on a same-origin POST.

PWQ sends `Referrer-Policy: same-origin` on all library page routes, including deep links. The demo, API and OAuth callbacks retain `no-referrer`. Keep the `?` fallback in the example above and let the server set the policy. Do not allow `null` origins or rewrite the incoming `Origin` header.

For an older image that still sends `no-referrer` on `/`, add the following directive at the **site level** in the library's HTTPS block, after `import pwq_edge` and outside `reverse_proxy`. The [deferred header override](https://caddyserver.com/docs/caddyfile/directives/header) applies only to the root path.

```caddyfile
header / >Referrer-Policy "same-origin"
```

Validate and reload Caddy, then reload the page before signing in. Remove the override after updating the server image.

## Rate limits and proxies

Each process allows a burst of 512 requests per source IP and restores 50 requests per second. Login, native password login, registration and password changes also share a bucket of 30 per IP that restores one request per second. Existing account checks and the four concurrent password work slots remain in effect. A depleted bucket returns HTTP 429 and a `Retry-After` delay in seconds. Buckets are local to each replica. Enforce a separate aggregate limit at the gateway for a multi-replica service.

By default the socket peer determines the bucket. Behind a reverse proxy, users may share a bucket. To separate them, first restrict the upstream port to your proxy, then have it [overwrite X-Real-IP](https://caddyserver.com/docs/caddyfile/directives/reverse_proxy) as above. Set `PWQ_TRUSTED_PROXY_IPS` to a comma-separated list of **direct proxy IP addresses as seen by PWQ**. Container forwarding can change the peer address. Only use `127.0.0.1,::1` when those are the real, exclusive peers. Never trust a shared gateway that also admits direct client traffic. Recreate the service after changing its environment.

## Request handling

| Boundary | Behaviour |
| --- | --- |
| Request size | 64 MiB global ceiling and session publication limit. Audio chunks and worker results allow 8 MiB, materials 5 MiB, emoji requests 36 KiB and microphone room control 2 KiB. Most account requests allow 256 KiB. |
| Time | Body reads have a 30-second inactivity limit. Tower drops a handler still waiting after 180 seconds. A timeout does not undo an operation that already committed. Reuse the operation ID or check upload progress before retrying. The deadline ends when response headers are ready. Playback and upgraded sockets have separate lifetimes. |
| Images | Static PNG only. Note images must decode within the size and dimension limits (512 KiB, 2048 pixels per side). Emoji are decoded and re-encoded at up to 96 pixels per side. |
| Audio | PWQ checks the declared MIME and the first chunk's container signature before writing new data. Send enough of the file in the first chunk to identify WAV, AIFF/AIFC, FLAC, MP3, Ogg audio or M4A/MP4. Later chunks must match the upload identity, declared size, type and offset. Existing stored recordings remain readable. |
| Errors | Invalid request diagnostics, panics and internal errors become short public messages. Expected conflicts can include a revision so clients can reload. Keep operator logs private. |
| Credentials | Local passwords use Argon2id with individual random salts, 19 MiB of memory, two passes and one lane. Revoke lost devices through account settings. |
| Browser | Same-origin by default. An explicit public origin restricts CORS to that origin and rejects conflicting browser origins on writes and WebSocket upgrades. Native clients can omit Origin and still need authorisation. CSP limits script sources, connections, forms and framing. Microphone access remains available to the same origin. |

The [upload checks](https://cheatsheetseries.owasp.org/cheatsheets/File_Upload_Cheat_Sheet.html) inspect file structure. They cannot certify every compressed frame or detect all malware. Isolate workers that process recordings, keep decoders updated and use a private quarantine and antivirus service if your policy requires whole-file malware scanning. Never send campaign content to a public scanner.

## OWASP review and deployment checks

Use the [OWASP Top 10](https://owasp.org/Top10/2025/) as a review checklist. Recheck campaign membership, audience, device revocation and worker grants with synthetic accounts after deployment. Keep database privileges scoped to the runtime role. SQL values use bound parameters. Keep user content in text nodes or escaped HTML and use fixed scripts in offline exports. Test restore procedures and keep audit records free of private content.

The [OWASP Core Rule Set](https://coreruleset.org/docs/) needs a compatible web application firewall such as Coraza or ModSecurity. Stock Caddy and the supplied Compose files do not run CRS. Start in detection-only mode on staging, use synthetic notes, markup, uploads and sign-in flows, and review false positives before blocking. Align WAF size limits with the API. Restrict exclusions to the affected rule, route and field. Check that the WAF does not log private content.

Check HTTPS responses for the library and demo, including errors. Confirm sign-in, microphone permissions, WebSockets, a large publication, resumable audio and range playback through the real proxy. Recheck these after any proxy or WAF change.

## Dependency checks before tagging

The Rust dependency audit runs on pull requests and ordinary pushes to `main`. Review it before tagging. The tag-triggered release workflow does not run the audit. To reproduce it locally, run `cargo audit --file Cargo.lock` and repeat with each lockfile in `crates/quill_server`, `crates/quill_worker` and `crates/quill_mobile`. Keep the independent upstream GPUI workspace unchanged. Review unmaintained packages as well as vulnerability findings.
