# Foundry integration coverage

This review compares PWQ `0.6.8` with the working tree based on PWQ `fef3ee0f` and connector `0.2.9`. It covers the [Foundry v14 public API families](https://foundryvtt.com/api/v14/) and the integration paths PWQ uses. Findings come from code inspection and synthetic tests. A live world with its installed systems and modules still needs acceptance testing.

## What changed since 0.6.8

| Symptom | Finding | Change in this working tree |
| --- | --- | --- |
| A player sees some pages or no book | The connector discarded a page reporting `INHERIT` as its stored level even when the page passed the live permission check and the parent had permanent access. | World and pack reads handle explicit inheritance. The test also exercises denied, hidden, temporarily shown and revoked cases. |
| Readers disagree about page order | Ordering used page sort alone. Insertion and reordering have no wire position in the current delta format. A rename could reinsert a page at the end. | Sort by Foundry category then page order, preserve existing row positions on replacement and invalidate the directory for structural changes. Entry-only links use the same ordering. |
| Browser readers have to return to search for every page | The browser displayed separate directory results with no sibling controls. | Desktop and browser share an index of authorised row positions. Browser navigation can follow a book across search results and directory pagination. Duplicate titles stay separate. |
| The wizard is missing | Desktop had no wizard entry. Browser visibility depended on the selected surface, PWQ role and sign-in method. A notebook-only campaign can lack a Foundry tab. | Campaign Home now exposes it to full GM logins. Linked desktop GMs have a browser shortcut to Campaign settings. The full editor remains browser-only. |
| A campaign needs a choice of tabletop | Relay configuration and protocol names assumed Foundry. | Campaign settings and the [server API](../server/api.md) now distinguish None and Foundry. Both API versions share one stored binding and revision. |

### What can still hide a book

[Foundry journal permissions](https://foundryvtt.com/article/journal/) apply to the book and its pages. The connector requires observer access to both, even when Foundry can display an individual page independently. A temporary reveal is insufficient. The paired role matters, especially when comparing the desktop GM library to the browser player library.

The connector lists eligible text pages rather than empty containers. Image, PDF, video and other unsupported page types can leave an otherwise visible book empty. Monk’s Enhanced Journal descriptions follow an explicit sheet allowlist and hidden-tab checks. Unknown enhanced sheets stay excluded. The world directory has a 10,000-row cap and a byte budget below 4 MiB. The first limit reached can truncate later entries. Compendium journals currently combine their pages into one response. Rich layout can fall back to plain text, and oversized books can be unavailable. The browser does not browse packs.

### Wizard access

[Campaign settings](../server/collaboration.md#prepare-a-campaign-draft) displays the effective PWQ role. Full login, a selected campaign and an explicit GM role are required. A workspace owner cannot assign themselves a different workspace role through member management. A sole owner can therefore miss the wizard even when they run the game. Use an explicitly invited GM account for verification. Keep ownership and GM authority separate.

The optional `PWQ_WIZARD_REQUIRE_PLAN` check runs on the server after role authorisation. The default is off. A plan denial is distinct from a hidden button. A saved draft needs no open world. Publication requires a separate active GM library connection, a matching system, a fresh review and approval in Foundry. An ambiguous result requires checking the world before trying again.

## API coverage

The [document index](https://foundryvtt.com/api/v14/modules/foundry.documents.html) defines the data boundaries. PWQ should consume approved document projections and [document hooks](https://foundryvtt.com/api/v14/modules/hookEvents.html). Sheets, canvas rendering and private module internals are unsuitable as portable storage formats.

| API family | Current coverage and next boundary |
| --- | --- |
| [JournalEntry](https://foundryvtt.com/api/v14/classes/foundry.documents.JournalEntry.html), [JournalEntryPage](https://foundryvtt.com/api/v14/classes/foundry.documents.JournalEntryPage.html), [JournalEntryCategory](https://foundryvtt.com/api/v14/classes/foundry.documents.JournalEntryCategory.html), Folder | Text, formatted desktop blocks, links, limited enhanced descriptions and reviewed PWQ handouts. Preserve folder and category hierarchy only when labels are independently safe to share. |
| [Actor](https://foundryvtt.com/api/v14/classes/foundry.documents.Actor.html), ActorDelta, Item, ActiveEffect | Inventories, identified descriptions, selected stats and actor links. Distinguish world actors, embedded items and synthetic token actors. Never export arbitrary flags, private notes, effects or scripts. |
| [Scene](https://foundryvtt.com/api/v14/classes/foundry.documents.Scene.html), Level, [Note](https://foundryvtt.com/api/v14/classes/foundry.documents.NoteDocument.html), Token, FogExploration | Desktop GM previews and visibility-checked map pins. Player-safe maps need a separate approved image. A raw background can disclose unexplored rooms. |
| Tile, Wall, Drawing, AmbientLight, AmbientSound, Region, RegionBehavior, canvas layers and HUD | No general scene mirror. Prefer reviewed atlas links and discovered locations. Leave automation, lighting, collision and rendering to Foundry. |
| [ChatMessage](https://foundryvtt.com/api/v14/classes/foundry.documents.ChatMessage.html), rolls, dice terms, [Combat](https://foundryvtt.com/api/v14/classes/foundry.documents.Combat.html), Combatant, CombatantGroup | Public chat and events, eligible kept die faces, adjustments, optional styling and encounter markers. Expand supported system messages with public fixtures. Keep blind rolls, whispers, hidden turns and concealed results out. |
| [CompendiumCollection](https://foundryvtt.com/api/v14/classes/foundry.documents.collections.CompendiumCollection.html), [Adventure](https://foundryvtt.com/api/v14/classes/foundry.documents.Adventure.html) | Visible journal, actor and item indexes, selected reads and opt-in snapshots. Add paged books before considering a reviewed Adventure manifest. Never bulk import a world on connect. |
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

Run from the PWQ repository with the connector checked out under `FoundryVTT`.

```sh
rustc --edition 2024 -O tests/foundry/book_navigation.rs -o /tmp/pwq-book-navigation
/tmp/pwq-book-navigation
node FoundryVTT/tests/bench-packs.mjs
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

Phases 1–5 should precede wider document coverage. A provider answers how to connect, locate, read and submit a document. A ruleset answers how to interpret an item or calculate encounter difficulty. One campaign can switch tabletop while keeping its ruleset, provided the destination supports it. That last capability remains planned.
