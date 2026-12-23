# Connect an MCP client

The HTTP server is for external gateways and clients. It exposes the same Rust tools as the built-in Assistant. Its bearer token stays separate from provider API keys and is never included in the built-in Assistant’s requests. An external client has campaign-wide access regardless of the Assistant’s session and reference preferences.

## Start and authenticate

The [Streamable HTTP](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports) server is off by default and works independently of provider keys. Select a campaign and open **Settings → Assistant → Local MCP server**. Leave the port at **8800** or enter another available port, then choose **Start server**. The endpoint and **Copy bearer token** appear immediately. Configure your client with the displayed URL (default `http://127.0.0.1:8800/mcp`) and `Authorization: Bearer <token>`.

Keep this token private. An authenticated client can read the entire active campaign’s non-binned dialogue, roster and active reference excerpts. It can forward data to its own model. Switching campaigns or restarting rotates the token.

**Stop server** revokes the token and keeps the port for next time. Start and Stop take effect immediately and are remembered across launches. Use **Save changes** to change a running server’s port. Saving `0` disables it and restores the suggested port of 8800. Previously saved ports are preserved. Choose different ports when running MCP and local inference together.

## Read a session and propose changes

The server accepts stateless JSON-RPC POST requests with `Content-Type: application/json` and `Accept: application/json, text/event-stream`. It replies with JSON or acknowledges notifications with HTTP 202. There is no standalone GET stream. For a whole session, ask the client to use `list_sessions`, `campaign_context` and `read_session` with a session UUID. Pass each `nextOffset` back as `offset` until null. Use `search_references` for relevant context. The `suggest_corrections` tool takes a session UUID and up to 150 suggestions per call. Each contains `line` (entry UUID), `before` (exact current text), `after` and `reason`. These proposals require the same approval in the Assistant panel.
