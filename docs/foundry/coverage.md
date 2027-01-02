# Foundry integration coverage

This review compares PWQ `0.6.8` with the integration branches based on PWQ `fef3ee0f` and connector `0.2.9`. It covers the [Foundry v14 public API families](https://foundryvtt.com/api/v14/) and the integration paths PWQ uses. Findings come from code inspection and synthetic tests. A live world with its installed systems and modules still needs acceptance testing.

## Current reading behaviour

For PWQ 0.7.2 and Connector 0.3.3, start with [journal visibility and troubleshooting](index.md#missing-journal-pages). A native text page with only the inactive appendix marker is readable. A specialised sheet still needs its supported type and permissions. The hybrid browser can move through individual permitted pages, including large compendium books. Campaign owners use [Campaign wizard](index.md#find-the-campaign-wizard) for creation. A paired active GM reviews publication in Foundry.

The measurements below describe the original test runs. They are not performance results for these newer builds.

## What changed since 0.6.8

| Symptom | Finding | Change in this working tree |
| --- | --- | --- |
| A player sees some pages or no book | The connector discarded a page reporting `INHERIT` as its stored level even when the page passed the live permission check and the parent had permanent access. | World and pack reads handle explicit inheritance. The test also exercises denied, hidden, temporarily shown and revoked cases. |
| Readers disagree about page order | Ordering used page sort alone. Insertion and reordering have no wire position in the current delta format. A rename could reinsert a page at the end. | Sort by Foundry category then page order, preserve existing row positions on replacement and invalidate the directory for structural changes. Entry-only links use the same ordering. |
| Browser readers have to return to search for every page | The browser displayed separate directory results with no sibling controls. | Desktop and browser share an index of authorised row positions. Browser navigation can follow a book across search results and directory pagination. Duplicate titles stay separate. |
| The wizard is missing | Desktop had no wizard entry. Browser visibility depended on the selected surface, PWQ role and sign-in method. A notebook-only campaign can lack a Foundry tab. | Campaign Home exposes it to campaign owners and GMs. Linked owners and GMs have native editors on desktop and Android. Citation inspection and publication use the hybrid browser. |
| A campaign needs a choice of tabletop | Relay configuration and protocol names assumed Foundry. | Campaign settings and the [server API](../server/api.md) now distinguish None, Foundry and read-only Owlbear Rodeo. Both API versions share one stored binding and revision. |

### What can still hide a book

[Foundry journal permissions](https://foundryvtt.com/article/journal/) apply to the book and its pages. The connector requires observer access to both, even when Foundry can display an individual page independently. A temporary reveal is insufficient. The paired role matters, especially when comparing the desktop GM library to the browser player library.

Use **Configure relay → Check journal visibility** in the paired Foundry tab for a local count. Books need at least one eligible page. Native image, PDF and video pages can appear as references. Monk’s Enhanced Journal descriptions follow a sheet allowlist and hidden-tab checks. Encounter and shop descriptions require a live active GM and an enabled description tab. Stock, adversaries, private tabs and secret sections stay excluded. Unknown sheets stay excluded. Live clients can negotiate directory continuation and load large compendium journals a page at a time. Older module and relay pairs can truncate the directory at 10,000 entries or the response byte budget. Offline snapshots still need a combined book to fit the size limit.

### Wizard access

The campaign owner has PWQ GM access automatically. Native devices must be linked to that campaign. Use the hybrid portal for source review, MCP credentials and sending a proposal to the active GM in Foundry.

If the wizard disappears, reconnect to PWQ and check that you selected a linked campaign you still own. A Foundry GM role alone does not grant ownership. Desktop and Android show where to continue in the browser. A missing export destination still allows saving in PWQ. Check the configured provider and relay. For a paired destination, reconnect the active GM and verify the world before resending an unconfirmed request. No second pairing prompt is needed.

The optional `PWQ_WIZARD_REQUIRE_PLAN` check runs on the server after role authorisation. The default is off. A plan denial is distinct from a hidden button. A saved draft needs no open world. Publication requires a matching system, a fresh review and approval by the active full GM in Foundry. Paired relays accept a single signed proposal. Legacy relays require the separate GM library credential. An ambiguous result requires checking the world before trying again.

## API coverage

The [document index](https://foundryvtt.com/api/v14/modules/foundry.documents.html) defines the data boundaries. PWQ should consume approved document projections and [document hooks](https://foundryvtt.com/api/v14/modules/hookEvents.html). Sheets, canvas rendering and private module internals are unsuitable as portable storage formats.

| API family | Current coverage and next boundary |
| --- | --- |
| [JournalEntry](https://foundryvtt.com/api/v14/classes/foundry.documents.JournalEntry.html), [JournalEntryPage](https://foundryvtt.com/api/v14/classes/foundry.documents.JournalEntryPage.html), [JournalEntryCategory](https://foundryvtt.com/api/v14/classes/foundry.documents.JournalEntryCategory.html), Folder | Text, formatted desktop blocks, links, limited enhanced descriptions and reviewed PWQ handouts. Preserve folder and category hierarchy only when labels are independently safe to share. |
| [Actor](https://foundryvtt.com/api/v14/classes/foundry.documents.Actor.html), ActorDelta, Item, ActiveEffect | Inventories, identified descriptions, selected stats and actor links. Distinguish world actors, embedded items and synthetic token actors. Never export arbitrary flags, private notes, effects or scripts. |
| [Scene](https://foundryvtt.com/api/v14/classes/foundry.documents.Scene.html), Level, [Note](https://foundryvtt.com/api/v14/classes/foundry.documents.NoteDocument.html), Token, FogExploration | Desktop GM previews and visibility-checked map pins. Player-safe maps need a separate approved image. A raw background can disclose unexplored rooms. |
| Tile, Wall, Drawing, AmbientLight, AmbientSound, Region, RegionBehavior, canvas layers and HUD | No general scene mirror. Prefer reviewed atlas links and discovered locations. Leave automation, lighting, collision and rendering to Foundry. |
| [ChatMessage](https://foundryvtt.com/api/v14/classes/foundry.documents.ChatMessage.html), rolls, dice terms, [Combat](https://foundryvtt.com/api/v14/classes/foundry.documents.Combat.html), Combatant, CombatantGroup | Public chat and events, eligible kept die faces, adjustments, optional styling and encounter markers. Expand supported system messages with public fixtures. Keep blind rolls, whispers, hidden turns and concealed results out. |
| [CompendiumCollection](https://foundryvtt.com/api/v14/classes/foundry.documents.collections.CompendiumCollection.html), [Adventure](https://foundryvtt.com/api/v14/classes/foundry.documents.Adventure.html) | Visible journal, actor and item indexes, selected reads and opt-in snapshots. Large live books support page reads. Adventure import is outside this scope. Never bulk import a world on connect. |
| [RollTable](https://foundryvtt.com/api/v14/classes/foundry.documents.RollTable.html), TableResult, Cards, Card | No general library support. Start with published draw outcomes. An unrevealed deck, hand or result table is private. |
| Playlist, PlaylistSound, audio, video and voice chat | No general media replication. Optional public cue timestamps are useful. Recording still requires the normal explicit capture workflow. |
| User, Setting, Macro, game management, hooks, application windows and interactivity | Pairing, role checks, revocations, configuration and explicit GM review. Keep administrative settings, arbitrary macros and system code outside the relay. |

## Measurements

The synthetic native benchmark uses books of 20 text pages, 500 selections per sample, one warm-up and the median of seven samples. The baseline scans a directory and collects siblings by the old UUID grouping rule. The indexed version includes the desktop binary search and a numeric lookup. Construction is measured separately. No rendering, disk reads, hashing of document bodies or relay traffic is included.

| Visible pages | Previous scan, 500 lookups | New index, 500 lookups | One index build |
| ---: | ---: | ---: | ---: |
| 100 | 5.57 ms | 0.036 ms | 0.035 ms |
| 1,000 | 39.51 ms | 0.045 ms | 0.173 ms |
| 10,000 | 401.45 ms | 0.105 ms | 1.37 ms |

The index costs additional memory proportional to the number of pages in multi-page books. It retains row positions only. Rebuild after a directory replacement and clear on revocation. At the largest size the saving is about 0.8 ms per lookup. End-to-end open latency still depends on the paired browser, content conversion and transport.

A separate 10,000-item synthetic pack run measured 66 ms before and 68 ms after for a cold index. Ten unchanged checks took 95 ms before and 98 ms after. Treat the difference as inconclusive. Each unchanged response averaged 230 bytes against 2,115,393 bytes for the cold response. The 100 requested reads fetched 80 authorised bodies in both runs. The one-second idle test observed zero index loads, document reads, outbound bytes and timer callbacks. This cannot establish real-world heat, memory or long-session performance.

An additional 300-page synthetic pack fixture measured the first response at 60,770 bytes and 1.49 ms for a combined read versus 557 bytes and 0.16 ms for one page. The 4,800 KiB source exceeded the old limit. Its first page took 0.14 ms. These are projection times, excluding network and UI work.

The hybrid portal used a disposable PostgreSQL server and simulated relay. With a 300-page book, 30 page changes took a median of 32.9 ms in Chrome and 23 ms in Firefox. The 95th percentiles were 34.1 and 24 ms respectively. Both cleared revoked content, combined three invalidations into one refresh and made zero library requests in a one-second idle sample. Browser process memory includes the entire test browser. A short sample cannot establish sustained energy use.

The extended loopback relay test used four simulated players in each of two worlds. It delivered 120,000 events and 12,000 library invalidations, checked 720 socket closures and refused 480 stale grants in 22.3 seconds. The median batch took 1.13 ms and the 95th percentile took 4.00 ms. The test process including relay and simulated clients reached 41.2 MiB resident memory. These measurements exclude Foundry, a network hop and client rendering.

Run from the PWQ repository with the connector checked out under `FoundryVTT`. Use a Python environment with the relay test dependencies.

```sh
rustc --edition 2024 -O tests/foundry/book_navigation.rs -o /tmp/pwq-book-navigation
/tmp/pwq-book-navigation
node FoundryVTT/tests/bench-packs.mjs
node FoundryVTT/tests/bench-books.mjs
node FoundryVTT/tests/bench-session.mjs
python3 tests/foundry/relay.py
python3 FoundryVTT/tests/bench-relay.py --players 4 --cycles 30 --rounds 500
```

## Delivery phases

| Phase | Scope | Acceptance check |
| --- | --- | --- |
| 1. Visibility and diagnostics | Show the active campaign, PWQ role, pairing type, module and relay capabilities, last refresh and partial-directory status. Count exclusions locally without transmitting hidden titles or identifiers. | Reproduce an empty book with a clear local reason and no hidden data on the wire. |
| 2. Campaign provider binding | Extend the current None and Foundry setting into a provider registry for desktop, browser and mobile. Scope credentials and caches by provider, campaign, world, user and grant. | Changing providers closes subscriptions, invalidates stale handles and preserves historical citations and drafts. No automatic reconnect to the prior provider. |
| 3. Journal completeness | Add paged directory cursors, readable categories, exact page links, mixed-media placeholders and a nested browser book list. Treat revocation as a cache eviction. | A 300-page book with duplicate names, hidden chapters and category edits works on both readers. Verify reorder, removal and expiry in a real v14 world. |
| 4. Compendiums and enhanced sheets | Negotiate per-page pack reads, bounded attachment retrieval and sheet-specific adapters. Cache revisions by permission scope and revalidate on open. | A book over the current size limit opens a single permitted page. Test native and enhanced books together, with the module enabled and disabled. |
| 5. GM onboarding and native wizard | Support an audited explicit GM assignment for owners, distinct from ownership. Move draft state and validation presentation into shared Rust. Add native list, editor, copy, review and result screens. | A sole owner can explicitly adopt the GM role without granting it to other owners. Non-GMs and restricted sessions still fail every wizard API. |
| 6. Rulesets and publication | Separate ruleset adapters from VTT transport. Expand PF2e item types, creature actions and level checks. Keep 5e manual drafting until its publication adapter passes fixtures. | Validate generated documents in a disposable world. Current PF2e encounters create a private journal. Require separate approval and exact actor references before staging combat. |
| 7. Actor and asset parity | Share public character summaries, inventory inspection, rich text, citations and safe media across renderers. | An unidentified item and a hidden GM note remain absent from player views, search, logs and saved copies. |
| 8. Atlas and discovery | Relate authorised levels, player-safe maps, pins, journal pages and Knowledge. | Removing map visibility removes pending previews and links. A player cannot infer hidden areas from assets. |
| 9. Session events | Unify GM and player opt-in, roll breakdowns, event deduplication and game clocks with recording, pauses and uploaded streams. | Replay a synthetic four-hour session with reconnects and verify offsets and privacy. |
| 10. Intelligence and transfer | Keep model context opt-in. Add reviewed citations, system-aware draft checks and provenance across campaigns. Require GM rights on each side. | An MCP proposal never publishes automatically. A revoked citation or stale destination blocks the affected operation. |
| 11. Reliability and performance | Measure initial sync, deltas, page-open percentiles, frame time, memory and idle power with real browser tabs. Test interrupted links and stale grants. | Compare the same synthetic world and hardware across releases. No polling at idle and no automatic retry after an ambiguous publication. |
| 12. Second tabletop | Prove the boundary with a read-only adapter for one other VTT after checking its supported API and licence. Advertise only verified capabilities. | The same campaign screens run against two adapters without interpreting another provider's IDs as Foundry UUIDs. |

## Remaining acceptance work

The table lists acceptance goals. For licensed testing, use the separate connector checkout’s `tests/acceptance/README.md`. Its staging script creates a new test directory. After confirmation in the empty test world, expect five readable pages as the GM and four as the player. Never point the fixture at an existing world.

The current test environment uses synthetic data. Synthetic fixtures exercise the connector, desktop, Android, browser and server separately. Before release, repeat the permission, reorder, media, encounter creation and reconnect checks in a disposable v14 world with and without Monk’s Enhanced Journal. Check an installed Owlbear extension separately. The second adapter previews reviewed labels only. It has no live relay. Measure idle power on hardware during a full session.

The tabletop controls the connection. The ruleset controls drafting and encounter calculations. Switching providers leaves saved drafts in place. PF2e publication creates one reviewed private document. A separate GM-only [placement preview](../server/collaboration.md#prepare-a-campaign-draft) in Foundry can stage linked NPCs as hidden tokens. It never starts combat. Keep raw scene images restricted to the active GM and share only separately reviewed handouts with players.
