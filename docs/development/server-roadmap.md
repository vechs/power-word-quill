# PWQ Server roadmap

The campaign owner is the sole PWQ GM. A workspace owner can [create a campaign](../server/collaboration.md), invite players, prepare a private note and share a handout before the first recording. The recording computer can be switched off throughout. See the [reader guide](../server/readers.md) for the signed-in browser workflow and the [API guide](../server/api.md) for permission checks and test commands.

## Campaign synchronisation

Use the [desktop linking guide](../server/desktop.md), [reader guide](../server/readers.md) and [replication protocol](../server/api.md#campaign-replication) together. Each row identifies a boundary to check before extending a client.

| Phase | Available path | Boundary |
| --- | --- | --- |
| 1. Inventory | Account, workspace and campaign identity plus resource revisions | No content or credentials in the manifest |
| 2. Change tracking | Durable PostgreSQL stamps, conditional reads and incremental removals | Latest state only. A disconnected reader presents its previous keys |
| 3. Desktop | Local archive, opt-in receipt of new sessions and a durable metadata queue | Preserve local history and never infer deletion from an absent folder |
| 4. Documents | Reviewed batch creation, private text links, relationship and PNG recovery | Rich documents and handouts require reviewed sharing |
| 5. Campaign data | Owner roster, actors, casts, groups, chapters, scenes and reference text | Device details, vaults and archived editions stay local |
| 6. Conflict review | Compare copies, check versions and merge independent metadata changes | Conflicting lists require an explicit section choice |
| 7. Connection | Persistent per-campaign controls on desktop, Android and the hybrid portal | Pausing leaves other campaigns and account login intact |
| 8. Offline changes | Private Android speech drafts and encrypted browser speech and writing drafts | Reopening the web app requires connectivity. No queued automatic publication |
| 9. Permissions | Inventory filtering, copy checks, revalidation and eviction of inaccessible drafts | Withdrawal cannot erase independent copies already exported |
| 10. Discovery | Indexed document text, campaign dialogue search and inbox links to pending edits | Home uses the current visible inventory |
| 11. Providers | Scope and revision comparisons, reviewed Foundry imports, event-driven browser refresh | A fresh authorised provider read remains necessary. Scene maps require manual review |
| 12. Operations | Two-replica restart, concurrent update and revocation fixtures, bounded API requests | Exercise real deployment capacity, backups and regional failover separately |

## Release checks

Run the [workspace checks](testing.md), both browser hosts, the Android companion tests and the [server fixtures](../server/api.md) against the same revision. Use synthetic accounts and the previous schema for upgrade and recovery tests. Apply the full ordered migration set shipped with the candidate. Rehearse the upgrade against an isolated restored copy, check pending jobs and media receipts and verify the previous client can still recover authorised data.

| Area | Verify | Boundary |
| --- | --- | --- |
| Account access | Verify an address, reset a password and reject a reused recovery code on a second replica | [Mail and authenticator setup](../server/deploy.md) are independent. External identities use provider policies |
| Campaign sync | Link campaigns in two workspaces and recover one without replacing the other | One server per client |
| Documents | Review a private copy with a PNG and typed links, then change the peer revision before confirming | Automatic writing sync covers title and body. Rich transfers require review |
| Permissions | Preview an audience, redeem a scoped guest invitation and check expiry | Withdrawal cannot erase a copy already downloaded |
| Clients | Exercise Android Review filters, browser transcript exports and keyboard navigation | Unavailable source metadata stays unavailable offline |
| Intelligence | Ask about an older character, follow a citation and stage a proposed correction | Ranked text search uses English word stems. Editing requires the current transcript and a separate save |
| Collaboration | Start a private GM session plan and open unread mentions beyond the first page | In-app alerts require a connection |

### Companion scope and distribution

The release workflow exercises the mobile Rust library on the Mac test runner. It covers Android reading, workspace changes and revocation alongside iOS foreground and late-response handling. Android permission checks run independently of signing. A passing host run does not measure device performance or authorise store distribution.

| Target | Required before extending distribution |
| --- | --- |
| [Android companion](android.md) | Test on a disposable emulator and physical device. Switch accounts with a saved session, withdraw the grant, reconnect, and verify Back cannot restore it. Check foreground audio cancellation and a resumed correction against a changed revision. Record device memory and frame intervals separately from the synthetic reader benchmark. |
| [iOS simulator](ios.md) | Verify foreground loss clears the session and stale callbacks cannot reopen dialogue. Keep distribution simulator-only pending a separate device, accessibility and signing review. |
| [Browser](shared-ui.md#session-workflow-scorecard) | Exercise owner, editor and player journeys at phone and desktop widths. Check draft recovery, a revoked export and cancelled playback on the same build. |

## Server capability inventory

The middle column describes working paths in the source tree. Check the installation’s advertised capabilities before enabling a workflow. The public tour uses disposable sample data and has its own views. Desktop, Android and the WebAssembly session editor have separate interfaces.

| Phase | Working in the server and signed-in browser | Further work |
| --- | --- | --- |
| 1. Campaigns and accounts | Optional open registration, multiple workspaces, campaign creation, Home, expiring guest invitations, password recovery, optional authenticators and player characters | Identity mapping and archival |
| 2. Permissions | Workspace and campaign grants, author defaults, closest override, page exceptions and separate cloning rights | Explain effective access per reader across all clients and preview bulk audience changes |
| 3. Shared documents | Personal and workspace libraries, campaign materials, linked promotion, version checks and ordered transcript citations | Rich content round trips across every client and conflict resolution for simultaneous edits |
| 4. Notebook | Notes, handouts, discussions, reactions and confirmed secret visibility changes with shared eye icons | Cross-device draft recovery, moderation and offline discussion drafts |
| 5. Knowledge | Journal, Board, Graph, Timeline, Atlas annotations, story dates, quest progress and reusable world entries | Portable custom calendar definitions and richer relationship editing |
| 6. Sessions | Campaign search and saved queries, chapter and scene markers, assigned review flags, cascade preview and undo, text, Markdown, printable HTML, CSV, SRT and WebVTT exports | Full waveform editing and remaining desktop export formats |
| 7. Intelligence | Rank permitted dialogue across sessions, review citations and save linked private evidence after reconciliation | Live model evaluation and broader Assistant and MCP support |
| 8. Foundry VTT | Review recorded public roll events, browse approved libraries and prepare GM wizard drafts | Linked identities and broader system coverage |
| 9. Transfers | Review one Markdown, Obsidian Markdown or JSON file at a time and export permitted text | Browser batch updates, renamed source matching and live provider synchronisation |
| 10. Operations | Transactional changes, replica notifications, database migrations, indexed search and automated recovery checks | Regional deployment tests and repeatable end-to-end performance measurements |

### Checks for each phase

Use synthetic accounts, a workspace with two campaigns and two replicas. Verify that a workspace-only invitation shares no sessions, a campaign-only invitation shares no workspace library, and changing a character never grants access. Exercise withdrawal while a document is open. Check stale edits, hidden citations, export permissions and restoring from a backup. Run the [server checks](../server/api.md) before promoting a build.

Use shared icons for frequent, familiar actions. The closed eye means hidden and the open eye means visible. A translated action label explains what will happen next. Keep explicit confirmation wording when changing an audience, publishing or deleting. Test focus, keyboard access and touch targets alongside permission enforcement.

## Design goals

The following scenarios describe the intended end state. Each combines existing behaviour with proposed improvements. The table above tracks which parts work today.

## P0 · Make a campaign usable from the server

### 1. Give the campaign a home

- Support creation, naming, membership, archival, restoration and export before desktop publication. Preserve existing campaigns and their IDs. Keep Notebook-only invitations working for a campaign with no visible sessions.
- Put **Home**, **Sessions**, **Notebook**, **Knowledge** and **Foundry** in the signed-in workspace. Keep campaign search, creation and the account menu available across views. Hide unavailable actions and explain read-only states.
- Give players a landing page with the latest recap, recent reveals, open leads, mentions and their own drafts. Give the GM a preparation view with unpublished handouts, unresolved suggestions and the next session. Derive each list from the reader's access.
- Let a desktop link to an existing campaign, preview matching IDs and resolve duplicates. Keep the private archive and its rebuildable index local. Continue requiring a deliberate sharing choice for recordings, source files and private notes.

### 2. Separate accounts, people and characters

A user can play two characters, guest in a different campaign and run a third. A speaker may never create an account. A GM may speak as several NPCs.

- Maintain separate IDs for the account, campaign membership, speaker, actor and Foundry world user. Let a GM confirm suggested mappings, review duplicates and unlink identities. Never grant permissions from a display name, Discord label, speaker designation or character assignment.
- Add a campaign directory with nicknames, default actors, current cast, groups, party membership and guest access limited to selected sessions or an expiry. Preserve historical attribution after departure. Offer rename previews with affected counts and a separate choice to update history.
- Complete invitation management across clients, including pending, redeemed, revoked and expired states. Add a guided departure flow covering ownership, outstanding tasks, authored documents and personal export. Keep campaign transfers separate from role editing. Test acceptance in an existing or new workspace and restore the source after cancellation or refusal.
- Extend [sign-in](../server/signin.md) with verified account recovery, passkeys or MFA, recovery codes, session history and identity linking with reauthentication. Plan group provisioning and offboarding for self-hosted SSO. Keep privileged administration behind appropriate account authentication.

### 3. Make access understandable and enforceable

Keep **Home** for device-private content. **Only me** is an account-private copy on the server, subject to the operator's storage and backup policies. Keep **Individual members**, **Campaign members** and **GM only**. Add named groups and timed access where useful. Show actual recipients before sharing, especially when a new member will inherit older material.

| Decision | Proposed rule |
| --- | --- |
| Can I discover it? | Filter titles, aliases, snippets, counts, autocomplete, recent activity and notifications before returning them. |
| Can I follow this link? | Require visibility of both ends and the relationship. A visible clue grants no access to its source. Omit inaccessible previews, file names and thumbnails. |
| Can I change it? | Distinguish comment, suggest, edit, reveal, manage audience, publish and delete. Show who can approve each action. |
| Can I take it elsewhere? | Evaluate playback, copying, downloads, printing, export, external AI, MCP and connector publication separately. Check again when delivering a result. |
| What happens when access changes? | Stop affected streams and work, invalidate caches and pending links, withdraw future access to history and derived views. Explain that previously saved copies cannot be recalled. |

Expand the reader preview into **View as member** with a reason for each permission. Apply the same server policy to lists, individual requests, search, attachments, revision diffs, live updates and background jobs. Record audience changes, downloads, reveals, transfers and administrative actions in an access-controlled audit trail. Avoid logging private message bodies.

### 4. Let shared documents survive a round trip

Extend the existing materials API in place. A note, handout or Knowledge page should be useful on its own, with zero or many sources.

- Preserve stable IDs, author, editor, revision, audience, rich body, tags, cover, attachments, callouts, secrets, aliases, typed relationships, event dates and status. Give blocks stable anchors for citations and comments. Keep real-world edit time separate from story time.
- Cite passages, time ranges, highlights, reference sections, documents, Foundry pages and events by stable ID and source revision. Store only approved excerpts. Mark moved, withdrawn or superseded evidence for review without exposing hidden details.
- Keep device paths, private source files, provider credentials and private Foundry cache contents out of shared payloads. Preview unsupported fields before publication. An older client editing a title must preserve fields it cannot display.
- Use revision checks and retry-safe writes. Keep both drafts on conflicts and show the base, current and proposed text. Provide version comparison, restore as a new revision, recoverable deletion and an explicit permanent purge policy.

**First milestone test.** A GM creates a campaign, gives Robin a letter and keeps its last paragraph secret. Taylor cannot infer the letter from search, a backlink, an image URL or an activity count. Robin comments. The GM reveals the paragraph, then hides it. Old revision links respect the new audience. The GM adds the first recorded session later and cites one line without granting either player recording access. Repeat with an older client editing the title.

## P1 · Bring the group back between sessions

### Notebook, handouts and discussion

1. **Write and organise.** Bring the richest authoring controls to each client. Include automatic draft recovery, folders, templates, headings, lists, tables, callouts, internal links, backlinks, tags, attachments, keyboard shortcuts and a rendered preview. Keep the destination and audience visible throughout.
2. **Prepare and reveal.** Offer a GM original and a separately reviewable player edition. Reveal individual blocks, images or map pins immediately or on a session cue. Confirm the audience, allow re-hiding and show delivery status. Never send hidden content to a browser for visual masking.
3. **Manage assets.** Start with reusable images, then reviewed PDF handouts and audio clips. Validate uploads, scan and quarantine where appropriate, generate safe previews and enforce quotas. Protect thumbnails and originals equally. Track references before storage cleanup.
4. **Discuss and decide.** Retain replies, mentions, follows, reactions and campaign emoji. Add passage-level threads, resolution, assignments, moderation, mute and a unified unread inbox. Keep Enter and Shift+Enter consistent. Make shared discussions clearly distinguishable from device-only annotations.
5. **Handle changing audiences.** Changing recipients currently clears a discussion. Offer to preserve a separate version for the original audience, with a fresh thread for new readers. Never silently widen the audience for old comments. Build on suggestions and presence with draft recovery and paragraph-level merging before investing in simultaneous typing.

### Knowledge as a shared journal

Use one collection of documents for all five [Knowledge views](../guide/knowledge.md). A change to an entry should appear in every view without creating copies. Search, filters and a persistent selection should survive switching views.

| View | First shared implementation | Further development |
| --- | --- | --- |
| Journal | Browse sessions, characters, monsters, lore, locations, factions, items, quests and events. Create a page from scratch or from selected evidence. | Category templates, character aliases, affiliations, appearances, ownership history, nested maps and clickable pins |
| Board | Group by category, evidence status or quest progress. Keep progress independent of whether a claim is true. | Assign tasks, dependencies, deadlines, saved personal and party boards |
| Graph | Follow directed, typed links and backlinks between documents, actors, passages, highlights and references. Filter by distance and kind. | Explain paths, explore competing theories and save layouts. Permit cycles in relationships while checking task dependencies for loops. |
| Timeline | Let authors choose story date, range, approximate order or unknown. Link events to a chapter or scene. | Custom calendars, parallel party timelines, discoveries and an “as known after this session” view |
| Transfer | Preview fields, attachments, permissions and link remapping. Distinguish a link from a detached copy. | Managed updates, provenance, duplicate matching, conflict review and reversible batches |

**A useful distinction for a mystery campaign.** The GM knows the tavern keeper's name. One player suspects a connection to a disappearance. The party has only heard an accusation. Store the person, the accusation, the theory and the GM's confirmation separately. A private alias must never appear in another player's autocomplete, graph layout, recap or historical transcript. At the reveal, let the GM choose which alias, claims and earlier labels to publish and preview the number affected.

### Sessions, search and review

- Bring the [desktop query language](../guide/search.md) to permission-filtered server search across sessions, chapters, scenes, actors, speaker rosters, GM, tags, colours and numbered swatches, review flags and references. Share grouping, negation, suggestions and saved searches. Extend results to notes, documents, permitted comments and Foundry sources. Re-evaluate saved searches for each reader.
- Preserve cast changes, chapters, scenes, highlights with exact ranges, notes and colour, and reference anchors. Let users share a reference citation without automatically uploading the source book. Offer links back to the exact authorised line and audio offset.
- Bring the editor's direct edits and downward cascades to shared review with a preview of affected rows. Support revision history, undo, waveform selection, splits and merges with stable redirects for affected citations. Keep public Foundry events read-only.
- Display confidence separately for words, speaker, actor, overlap and reference matches. Add a shared Review Queue with ownership, issue filters, remaining counts, alternate words and editable Rewhisper proposals. Avoid duplicate work when two people review the same passage.
- Offer live follow for a published session, visible recording consent and per-track access. Respect permission and redaction choices in ZIP, Markdown, text, PDF, CSV, searchable HTML, subtitles, chapter audio and individual clips.

**Exit check.** A phone user follows a handout to a permitted highlight, turns it into a quest and assigns it. A browser user updates its progress. Desktop shows the same quest on the Board, in the Journal and through its backlinks. A transcript-only member cannot play the recording or export an inaccessible attachment.

## P2 · Make campaign intelligence trustworthy

The [current review workflow](../server/intelligence.md) covers filtered session reviews, cited private proposals, bounded cross-session questions and optional managed allowances. The priorities below also cover broader evidence sources, collaborative decisions and direct transcript proposals. Manual journalling, search, sharing and review should work without a worker or GPU.

1. **Select evidence.** Pick a campaign, sessions, chapters, passages or documents. Show which material would leave the device or server and which provider receives it. Keep private notes and unpublished recordings out by default. Start with structured and full-text retrieval. Evaluate optional semantic retrieval against real search tasks later.
2. **Extract claims.** Record who said what, the character they spoke as, the source session, line, timestamp and revision. Distinguish unverified extraction, character statement, player theory, contradiction and confirmed fact. Let a document contain claims in several states. Keep confidence separate from truth.
3. **Review together.** Stage suggested additions and edits by category and destination page. Support compare, edit, approve, reject, defer, assign and undo. Preserve dissent and superseded evidence. Flag stale proposals after source edits. Only an authorised human can confirm a claim or publish a batch.
4. **Use the result.** Generate cited answers, player-safe recaps, GM preparation briefs, unresolved clues, outstanding promises and NPC appearance histories. Offer combined actor and classification corrections, colour-coded highlights and reversible campaign-specific spelling suggestions. Keep rules discussion and table talk optional in narrative summaries.
5. **Control disclosure.** Retrieve evidence with the requester's permissions. Check every citation against the proposed audience before sharing. Recheck access during jobs and before delivering results. Restrict existing derived material for review if a source becomes private. Treat imported prose as evidence with no authority to invoke tools.
6. **Extend Assistant and MCP.** Provide scoped discovery, search, citation lookup, neighbours, timelines, review queues and proposed edits. Give tools the calling user's permissions, separate read access from writes, require confirmation for publication and log actions. Expose available capabilities to the Assistant. Keep provider keys out of clients, responses and tool arguments.

**Exit check.** A character makes a false accusation. The system can cite the statement, identify conflicting testimony and propose a follow-up. It cannot turn the accusation into a confirmed fact or answer a player's question using the GM's private explanation. Removing access while a job runs prevents delivery.

## P2 · Connect Foundry and other libraries

This work can proceed alongside intelligence once P0 permissions and P1 document links exist.

### Foundry VTT

- **Link accounts per world.** Keep the [existing connector and relay](../foundry/index.md) optional. Bind an authenticated campaign member to a verified Foundry user and world. PWQ campaign ownership conveys no Foundry privileges. Never share a GM's cached library with the entire party.
- **Read the library.** Offer multi-page journals and optional Enhanced Journals, rich headings, lists, tables and links, permitted actor statistics and inventory, item descriptions, scenes, maps and compendiums. Convert supported content into safe document structures. Handle unavailable modules and unknown system fields gracefully.
- **Keep two ways to share.** A live link needs current source access. A deliberate publication creates a reviewed, independently permissioned PWQ copy with provenance and a clear warning about future revocation. Let the GM publish a cropped map or selected journal page without hidden layers, secrets or unrelated pages.
- **Sync economically.** Reuse connector change events, version checks and bounded refresh. Load large compendiums on demand. Partition caches by world and viewer, expire access, recover from disconnects and process deletions. Defer direct access to Foundry's backing filesystem.
- **Show events.** Preserve per-viewer roll visibility, GM and player publishing, deduplication and recording offsets. Show natural die, modifiers and total separately. Use permitted Dice So Nice styling when available. Keep a d20 animation within 1–20 and never infer an unknown face from a total. Omit blind rolls and hidden combatants.
- **Publish back safely.** Start with a GM-approved handout or journal page. Compare revisions and show the exact changes and audience before writing. Detect stale targets, retries and sync loops. Add item and actor writes only where the game system has a reliable mapping.

### Transfer between providers

| Route | Recommended first step |
| --- | --- |
| PWQ to PWQ | Copy selected pages between notebooks or campaigns with explicit recipient review and link remapping. Drop inaccessible dependencies. |
| Obsidian | Keep the vault optional. Use a device with explicit folder access. Preview the nine sections, update only managed files and preserve the existing player-note embed exception. Keep backups. |
| LegendKeeper and World Anvil | Extend file-based imports with a preview of unsupported fields, maps and broken links. Assess API permissions and export rights before promising live synchronisation or write-back. |
| Foundry | Start with permission-checked links and reviewed copies. Test GM publication with both standard and enhanced journals. |

**Exit check.** The GM and a player open the same world. The player sees only permitted pages and map content. A revoked page disappears from live search and link previews. A retried publication creates one page, and a concurrent Foundry edit requires human review.

## Ongoing engineering and later priorities

Start these checks with the first shared workflow. Add infrastructure as usage warrants it.

- **Reliable sync.** Build on change notifications with durable per-client cursors, incremental updates, deletion records, retry-safe offline queues and explicit conflict resolution. Process lost access before replaying queued edits. Test sleep, reconnect, duplicate delivery and interrupted uploads.
- **Operations.** Keep self-hosted and managed features equivalent. Use one signed-in origin per client. A managed deployment can route requests to interchangeable regional replicas backed by resilient PostgreSQL and shared object storage. Test failover, stale reads after revocation and restoring database and media together before considering sharding.
- **Safety and ownership.** Give administrators storage usage, quotas, retention controls, data export, deletion and recovery workflows. Exercise orphan cleanup, migration rollback, redacted diagnostics and version compatibility. Keep the disposable demo isolated. Include abuse reporting and moderation for hosted groups.
- **Cross-client quality.** Test browser, desktop, Android and the optional editor against the same synthetic campaign and permission cases. Cover keyboard navigation, screen readers, colour-independent states, translations, small screens and slow connections. Provide a list alternative to graphs and maps.
- **Measure the result.** Track time to first shared handout, search latency, reconnect time, conflicting edits, duplicate pages and stale links. Benchmark small campaigns growing one session at a time as well as large archives. Treat any disclosure to an unauthorised reader as a release blocker.

**Deferred by design.** Live rewind, floating captions, simultaneous connections to independent servers, multilingual Whisper and speaker diarisation remain outside this plan.
