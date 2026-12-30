# Connect an MCP client

The HTTP server is for external gateways and clients. It shares the built-in Assistant’s Rust tools and adds a stateless dialogue citation lookup. Its bearer token stays separate from provider API keys and is never included in the built-in Assistant’s requests. An external client has campaign-wide access regardless of the Assistant’s session and reference preferences.

## Start and authenticate

The [Streamable HTTP](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports) server is off by default and works independently of provider keys. Select a campaign and open **Settings → Assistant → Local MCP server**. Leave the port at **8800** or enter another available port, then choose **Start server**. The endpoint and **Copy bearer token** appear immediately. Configure your client with the displayed URL (default `http://127.0.0.1:8800/mcp`) and `Authorization: Bearer <token>`.

Keep this token private. An authenticated client can read the entire active campaign’s non-binned dialogue, roster and active reference excerpts. It can forward data to its own model. Switching campaigns or restarting rotates the token.

**Stop server** revokes the token and keeps the port for next time. Start and Stop take effect immediately and are remembered across launches. Use **Save changes** to change a running server’s port. Saving `0` disables it and restores the suggested port of 8800. Previously saved ports are preserved. Choose different ports when running MCP and local inference together.

## Read a session and propose changes

For transcript review, call `read_dialogue` with a session UUID. Each entry is `[visible position, UTC Unix milliseconds, speaker, actor, classification, text]`. It omits links, IDs, marks, game events and chapter data. Keep following `nextOffset` until null, even if a page contains only game events and returns no speech. Positions start at one and can change with edits. To cite specific entries or prepare a proposal, call `resolve_dialogue` with the same `session`, page `offset` (default zero), returned `revision` and an array of up to 40 distinct `positions` from that page. PWQ rereads the visible page and returns the selected line IDs in request order, with local links when available. It omits the dialogue. If a row is edited, removed or replaced, read the page again and review the evidence before retrying. Ordinary navigation tools still return identifiers.

The server accepts stateless JSON-RPC POST requests with `Content-Type: application/json` and `Accept: application/json, text/event-stream`. It replies with JSON or acknowledges notifications with HTTP 202. There is no standalone GET stream. For a whole session, ask the client to use `list_sessions`, `campaign_context` and `read_session` with a session UUID. Pass each `nextOffset` back as `offset` until null. Use `search_references` for relevant context. Use `search_transcripts` with a `query`, optional `session` and optional `offset` to [filter entries](../guide/search.md). Dates in this tool use UTC. For example, search for `tag:ic -actor:*` to find in-character dialogue missing an actor. Read results include classifications, chapter context and marked passages with their colours.

You can combine grouped values and campaign roles, for example `speaker:@gm tag:(narration ic)`. Use `session:` for a saved session name or a merged session title. To restrict results to an unnamed session, pass its UUID in the tool’s `session` argument. The tool can search active citations with `has:reference` and `reference:"Harbour Guide"`. Inactive references are available only in desktop Find. The built-in Assistant also needs reference access enabled to use citation filters. Its `is:flagged` scan uses only the context it can access.

## Inspect a session

Pass a session UUID to these read-only tools. They follow the same session and Bin rules as transcript search.

| Tool | Result |
| --- | --- |
| `read_passage` | One visible entry and up to five neighbours on each side. Supply its UUID as `line` and set `context` from 0 to 5. The default is 1. |
| `session_statistics` | Speech entries, whitespace-separated word counts, timed duration and overlap indicators by speaker and actor, plus counts by classification and Foundry event type. |
| `list_markers` | Chapters and scenes anchored to visible entries in transcript order. |
| `list_foundry_events` | Public events saved in this session, including the natural d20 face and modified total when recorded. No live Foundry connection is needed. |

Use `read_passage` with the session and line IDs from a marker or recorded event. To quote one entry, set `context` to 0. The response excludes all highlight metadata. If PWQ knows the campaign UUID, an external client also receives `sessionLink` and `entryLink`. These are private PWQ links for the local campaign. Paste a link inside PWQ to navigate. A link does not grant access or start playback.

If public d20 results were recorded, `session_statistics` also returns `d20FacesByUser`. Each Foundry display name maps to 20 counts in order from 1 to 20. Discarded dice, replaced faces and totals without face data are excluded. For a single roll, check `list_foundry_events` for context.

For both lists, pass `nextOffset` as `offset` to continue. Use a result’s `transcriptOffset` with `read_session` to inspect surrounding evidence and check the line UUID if the transcript changed. Durations can overlap, older entries can lack timing, and simultaneous speaker labels alone cannot establish who interrupted whom.

## Return to the source in PWQ

An authenticated external client can quote a private link alongside evidence. Paste the link in the desktop app with the matching local campaign available. The built-in Assistant receives no generated navigation links. These fields are optional and require a known campaign ID.

| Result | Link field |
| --- | --- |
| Session list | `sessionLink` |
| Transcript lines, chapter and scene markers, recorded Foundry events | `entryLink` |
| Approved notes, handouts and claims | `materialLink` |
| Active references with stable section numbers | `sectionLink` |

Vault documents can change section order when refreshed, so their results omit permanent section links. None of these links convey access, start playback or contain file paths. A copied link can remain useful on your own device after you withdraw a client’s permission.

## Propose a change

Each proposal tool accepts a `session` UUID and a `suggestions` array of up to 150 items. Copy the entry UUID into `line` and its exact full text into `before`. Include a `reason`. Use separate proposals for corrections and highlights. Re-read the entry after a correction changes the text.

| Tool | Additional fields |
| --- | --- |
| `suggest_corrections` | Combine the changed fields in one item. Use `after` for replacement text, `tag` for classification and `actor` to fill a missing in-character role from the session cast or campaign defaults. |
| `suggest_highlights` | Give the exact substring in `quote` and a `colour` string such as `yellow`, `1` or `theme`. Use a one-based `occurrence` when the phrase repeats. Include `note` for optional sticky-note text. |

For example, a single correction can propose both a classification and a character.

```json
{
  "session": "00000000-0000-4000-8000-000000000001",
  "suggestions": [{
    "line": "00000000-0000-4000-8000-000000000002",
    "before": "Welcome aboard.",
    "tag": "ic",
    "actor": "Captain Lark",
    "reason": "The previous line introduces the captain."
  }]
}
```

Proposals wait for approval in the Assistant panel. These tools cannot publish files to Obsidian or directly edit the transcript.

## Search approved notes

In Notebook or Knowledge, open a saved private entry and choose the sparkle icon **Tool access → Allow MCP**. This allows any authenticated MCP client for the campaign to read this revision. Clients can pass the result to other services. The built-in Assistant has a separate permission.

Call `search_materials` with `{"query":"lighthouse"}` to search titles, bodies, categories and claim status. An empty query browses approved entries. Use `nextOffset` for more results. Each result has an ID, title, kind and text excerpt. Knowledge entries also carry category and status. A truncated excerpt is marked with `truncated`. Missing results can mean a note was never shared with tools.

For example, this request limits the results to confirmed events about travel that mention the beacon.

```json
{"query":"beacon","kind":"knowledge","category":"Event","status":"confirmed","concept":"travel"}
```

All supplied filters must match the same entry. Keep the filters when you request another page. The following filters are optional.

| Field | Accepted values |
| --- | --- |
| `kind` | `note`, `handout` or `knowledge` |
| `category` | One Knowledge category, such as `Character`, `Location`, `Quest` or `Event` |
| `status` | `confirmed`, `theory`, `statement`, `contradiction` or `unverified` |
| `concept` | A [concept group](../guide/search.md#look-up-a-concept) from the tool schema. Matches English cues in the title or body, such as “set sail” for `travel`. |

The `query` field stays literal. Use `"query":""` to apply just the filters. If a cue appears in the body, the excerpt starts near it. Read the actual passage before drawing a conclusion.

For an approved note, handout or Knowledge entry, call `read_material` with its `id`. Continue with the same `id` and the returned `nextCursor` as `cursor` until it is null. Each call rechecks the grant. A changed or revoked entry stops pagination. To include a Foundry document, import your permitted copy into Notebook first and grant access to that saved revision. The tools cannot read a live Foundry library or its private metadata.

**Knowledge → Journal → Tool access** lists approved private entries and puts pending proposals first. Select an entry to compare the evidence or revoke the client’s permission. **Revoke MCP** stops future reads. Saving an edited entry revokes both permissions. Stopping a client or rotating a token does not change approved entries. Drafts, separate secret blocks, attachments, discussion, source metadata, related IDs, tags and server copies stay out of the tool. Text and links written in the ordinary body can be read, including pasted excerpts. Previously retrieved results cannot be recalled.

## Search across sources

Call `search_campaign` with `{"query":"travel"}`. One ranked page combines visible dialogue, approved notes, handouts and Knowledge entries, plus active reference sections. For recorded public game events use `list_foundry_events` separately. The built-in Assistant needs campaign-wide access for this search and only receives references when enabled.

Enter a phrase of up to 16 words and 512 UTF-8 bytes. Exact speaker, character, title and heading matches rank first, followed by partial title matches, phrases in the text, then matches for all words in any order. A query that names one [local English concept or unambiguous cue](../guide/search.md#look-up-a-concept) also finds related wording. For instance, “travel” can return “set sail”. These results carry a `concept` field. A word shared by two groups, like “gold”, stays literal. There is no embedding service. For Boolean filters use `search_transcripts`.

For each entry, check its `kind` and `excerpt`. Use `session` and `id` with `read_passage` for the surrounding dialogue, `refId` for a supplied reference excerpt or `id` with `read_material` to inspect a saved entry before citing it. Pass `nextOffset` back as `offset` with the same query to continue. Each page checks current access again. Restart after an edit or a change in permissions.

## Review campaign evidence

Call `review_materials` with `{"view":"recap"}` to collect up to twelve representative excerpts from approved Knowledge entries. The other two views help prepare a follow-up.

| `view` | What to check |
| --- | --- |
| `recap` | Session accounts take priority, followed by events and quests. Read each source and preserve its status. A statement can be evidence of what someone said without proving the statement true. |
| `unresolved` | Questions, conflicting testimony, quests and English cues for missing clues or promises. Check later evidence before treating a lead as open. |
| `comparisons` | Compare each result with its nested `compare` entry. A `possibleRelation` flags similar accounts, opposite wording or possible progress. These suggestions never merge, confirm or publish anything. |

PWQ compares recent accounts with the same title in one collection. Tool grants exclude private aliases and details. Excerpts follow saved journal order from older to newer, which can differ from story chronology. Follow `nextOffset` as for search. Check both accounts with `read_material` before [proposing a relationship](#propose-relationships-between-notes). Only share a recap with people entitled to see its sources.

## Propose relationships between notes

Use `suggest_material_change` after `search_materials`. Provide `target` and `evidence` as two different approved entry UUIDs. Copy a short, exact body excerpt from each into `targetQuote` and `evidenceQuote`. Use `action` of `link`, `append` or `contradiction`. Include a short `reason`. For `append` this becomes the proposed paragraph. For `contradiction` it becomes the text of a separate disputed draft.

The response confirms a pending proposal only. The user can compare both quotations in **Tool access** on the target and [review the draft](overview.md#include-individual-notes). No tool can save it or publish it to other readers. Proposals are local to the running app.
