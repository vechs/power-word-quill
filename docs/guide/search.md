# Search transcripts

Press **Command+F** on macOS or **Ctrl+F** on Linux and Windows. Search within the selected session, or choose **All sessions** to search the current campaign. Press **Enter** for the next match, **Shift+Enter** for the previous match and **Escape** to clear the search.

Type `?` by itself in Find to browse the available keywords. Pick one with a click or use ↑ and ↓ followed by Enter. The keyword replaces `?` and its suggested values appear. You can also keep typing. To find a literal question mark, enter `"?"`.

In the [Actors tab](campaigns.md), click the magnifying glass beside a name to add a filter such as `actor:"Captain Lark"` to the current search. A plain phrase stays together. For example, `harbour OR lighthouse` becomes `(harbour OR lighthouse) actor:"Captain Lark"` so both alternatives are limited to the same actor.

Plain text finds a case-insensitive substring in dialogue, names, Foundry events and matching reference titles or headings. A plain multiword query keeps the words together. Combine filters with spaces to require every condition. Use double quotes for phrases or names with spaces and prefix a condition with `-` to exclude matches.

| Find | Query |
| --- | --- |
| A player speaking as a specific character | `speaker:"Robin" actor:"Captain Lark"` |
| Mentions of the harbour in October and November | `after:2026-10-01 before:2026-12-01 "harbour"` |
| Entries with sticky note 3 (red) | `has:highlight colour:3` or `has:highlight colour:red` |
| Low-confidence speech awaiting review | `is:unreviewed confidence:<0.65` |
| A chapter, excluding one speaker | `chapter:"The Crossing" -speaker:"Taylor"` |
| In-character dialogue about the ferry | `tag:ic "ferry"` |
| The campaign GM narrating | `speaker:@gm tag:narration` |
| A scene in a named session | `session:"The Ferry" scene:"Night Watch"` |
| Microphone speech in the Review Queue | `source:microphone is:flagged` |
| Tagged lines missing a character | `has:tag -has:actor` |
| Citations from a particular document | `reference:"Harbour Guide"` |

## Search across the campaign

On desktop, choose the magnifying glass beside the workspace tabs. Press **Command+K** on macOS or **Ctrl+K** on Linux and Windows to open the same search. Enter a query and choose **Find** or press **Enter**. This searches all sessions in the current campaign alongside private notes, Knowledge entries, active reference sections, visible discussions and loaded Foundry documents. Use **Saved searches** or **Save current search** to reuse queries in this campaign.

| Example | Scope |
| --- | --- |
| `workspace:(notebook knowledge) (ferry OR pier)` | Saved titles, body text, tags and Knowledge collections |
| `workspace:knowledge topic:location title:harbour` | Knowledge titles containing “harbour” in the Location collection |
| `workspace:comments "last crossing"` | Comments in accessible discussions |
| `workspace:(references foundry) lighthouse` | Active reference sections and the loaded Foundry catalogue |
| `workspace:sessions speaker:Robin ferry` | Robin’s transcript entries across sessions |

`title:` matches part of a document or section title. `topic:` matches a complete tag or Knowledge collection. Transcript-specific fields such as `speaker:` only match transcript entries. The regular transcript Find bar still displays transcript results only.

When results span several workspaces, choose a workspace above the results to narrow the list without rerunning the search. Choose **All** to restore the full list. Counts reflect results you can still open. Long previews start near a matching word or phrase. Select a result to open its source. With the search field focused, use **↑** and **↓** to move through visible results and press **Enter** to open the selected source. Changing the query makes **Enter** run a fresh search. Use **Find** to refresh an unchanged query. For comments, the matching discussion page opens with the comment marked. The arrow beside the workspace tabs returns to the results at the previous scroll position. **Close** or **Escape** dismisses the search. Run it again to refresh after edits. PWQ shows 50 matches per workspace at a time. To see more, select one workspace and use the page arrows beside the result range. Each page checks the current sources again. Choose **All** to return to the first page across workspaces. If someone adds or removes a match while you browse, **Find** starts again from the beginning.

Search reads saved private materials and currently authorised copies in memory. It excludes drafts, secret blocks, private profile fields, attachments, binned passages and archived reference editions. Assistant and MCP grants are independent of your own search. Local comments are available while disconnected. For shared content, open the relevant Notebook or Knowledge workspace to refresh access first. Search includes the currently loaded server discussion page. For Foundry it uses the loaded directory titles, including the currently open compendium index, and the open document’s ordinary text. Opening a result uses the normal permission checks. Search itself does not fetch remote content or send the query to any service.

### Copy and open a local link

Choose **Search campaign** beside the workspace tabs. Use **Copy campaign link**, **Copy session link** for a selected session or **Copy audio link** at the player’s current position. Choose the link icon next to a transcript entry, private note, private Knowledge entry or manually imported reference section to copy its individual link. Private material actions also offer **Copy link**. In **Claim history**, the link beside a replacement date returns to [that exact version](knowledge.md#trace-changes-to-a-claim) even after later corrections. In a private discussion, choose the link beside a comment or its campaign search result to bookmark that reply. Opening it finds the current page and marks the comment.

Choose **Open copied link** or paste the link into the campaign search field and press **Enter**. A link can switch to another known campaign when idle. Finish any open material draft before switching. Audio links seek without playing. They identify both the visible session and the source recording, including the compacted audio position after pauses.

These `pwq://campaign/…` links work inside the desktop app. They contain identifiers and, where needed, a section number or playback position in milliseconds. They grant no access and contain no names, text, local paths or credentials. Keep them private. Renaming a campaign, editing text or correcting a speaker preserves the link. When the original entry is folded into another, PWQ looks for a single visible survivor in that session. Missing, ambiguous or binned targets report **Source unavailable**. Reference links open the exact imported section, including after you rename a document or [import its next edition](notebook.md#replace-a-rulebook). Automatically refreshed vault files can reorder their sections, so the link button is unavailable for them. A private comment link works only when the private discussion is available. It cannot open a corresponding server thread. Shared copies, server discussions and Foundry documents have no portable local link.

## Look up a concept

If you remember an event but not the exact words, open **Search campaign → Concepts**. Each group lists the English words and phrases it matches. Choose one to add it to the search field, then press **Enter** when ready. Choosing travel after `dawn OR dusk` produces `(dawn OR dusk) concept:travel`, so both times require a travel cue. You can also type `concept:` in Find and choose an English term. Combine it with any other filter or save the query. For example, `concept:travel speaker:Robin` includes Robin saying “We set sail at dawn” or “The ferry left”. Try `concept:(stealth investigation) NOT concept:combat` to narrow a search for a scouting scene.

| Concept | Examples of matching words or phrases |
| --- | --- |
| `combat` | initiative, roll to hit |
| `danger` | ambush, trap, watch out |
| `death` | dying, slain, last breath |
| `deception` | disguise, bluff, lied |
| `escape` | fled, ran away, broke free |
| `healing` | cure, regain, patch up |
| `imprisonment` | hostage, prisoner, shackles |
| `investigation` | clue, footprints, inspect |
| `magic` | cantrip, enchantment, curse |
| `negotiation` | bargain, truce, persuade |
| `payment` | coins, price, debt |
| `promise` | sworn, vow, gave my word |
| `rescue` | rescued, set free, saved them |
| `rest` | sleep, campfire, inn |
| `stealth` | sneak, quietly, unseen |
| `theft` | stole, robbery, pickpocket |
| `travel` | voyage, wagon, ferry |
| `treasure` | loot, hoard, gems |

You can enter an exact cue as a shortcut. Both `concept:ferry` and `concept:"set sail"` search the whole travel group. A cue shared by two groups, such as `gold`, requires you to choose `concept:payment` or `concept:treasure`. For a literal match, search for `"gold"`. Phrases can span a line break or a hyphen.

The filter uses a small built-in English thesaurus of whole words and phrases. It runs on the visible transcript text and, in campaign search, the permitted titles and bodies. It creates no separate index, downloads no model and sends no text for processing. It can miss paraphrases outside the list or find an unrelated use of the same word. Check the quoted wording and open the source to verify it. Campaign results quote a matching cue alongside the group, such as **concept:travel · “SET SAIL”**, and show the surrounding passage. The match is a vocabulary lookup. It does not use embeddings or infer what the speaker intended.

## Combine conditions

Use `AND` to require both conditions, `OR` to accept either, and `NOT` or `-` to exclude a condition or a whole group. Operators ignore case. Find evaluates `NOT` first, then `AND`, then `OR`. Wrap conditions in parentheses to change that order.

| Find | Query |
| --- | --- |
| Either speaker, only while in character | `(speaker:Robin OR speaker:Taylor) AND tag:ic` |
| Dialogue or narration without a highlight | `(tag:ic OR tag:narration) NOT has:highlight` |
| Mentions of a ferry outside rules discussions and table talk | `"ferry" -(tag:rules OR tag:table)` |
| Robin discussing rules or speaking out of character, plus anyone's low-confidence lines | `(speaker:Robin AND (tag:rules OR tag:ooc)) OR confidence:<0.5` |

To match **any value** for one keyword, group the values in parentheses. For example, `tag:(ic ooc narration)` means `(tag:ic OR tag:ooc OR tag:narration)`. This works for every keyword, including names with spaces and campaign lists. Try `speaker:(@gm "Robin Lee") -tag:(rules table)`. Use separate conditions to require both, as in `has:tag has:actor`.

Use `harbour AND captain` to find both words anywhere in the same entry. Plain `harbour captain` searches for the continuous phrase. Quote words and punctuation that would otherwise act as operators, such as `"fish and chips"`, `"or"` or `actor:"Captain (retired)"`. This also applies to older saved searches containing those words.

Find waits 350 ms after you stop typing. Incomplete filters keep the previous results visible. Press Enter to run the query immediately or check for syntax errors. Finish both sides of each operator and close any quotes or groups before saving. Groups can nest up to 48 levels.

## Check names against lists

[Typing tag:ic actor: brings up the roster, current actors and individual character names (archived 0.6.6 view)](https://github.com/vechs/power-word-quill/blob/a55b253b249b16adca64dc5d656671114303d1af/docs/images/search.png)

Type `actor:` or `speaker:` and keep typing to narrow the suggestions. Click a value or use ↑ and ↓ followed by Enter. Escape dismisses suggestions first. Names with spaces are quoted automatically. Try `tag:`, `colour:` or `is:` to explore other values.

Power Word Quill uses the [Kibana Query Language](https://www.elastic.co/docs/reference/query-languages/kql) conventions for field values, field existence and negation. The `@` shortcut for a local list is specific to Power Word Quill. Matching ignores case. Existing `IN` and `NOT IN` searches still work.

| Query | Finds |
| --- | --- |
| `speaker:@gm` | The current GM designated in Campaign Settings, including earlier entries with that speaker name |
| `-speaker:@speakers` | Speaker names missing from the campaign’s **Speaker** column |
| `actor:@roster` | Characters listed as **Default Actor** in Campaign Settings |
| `-actor:@actors` | Entries without a character in that session’s **Current Actors** |
| `actor:@actors AND -actor:@roster` | Active characters who aren’t a player’s default |
| `actor:@roster OR actor:@actors` | Entries assigned to a character available in the transcript Actor dropdown |

Use `-actor:@roster` or `NOT actor:@roster` to exclude default characters. Add `actor:*` to require an assigned character, as in `actor:* -actor:@roster`. To find a character literally named @roster, use `actor:"@roster"`.

In **All sessions**, each entry uses its own session’s cast. A character in **All Actors** alone belongs to neither actor list. An entry with **No actor** matches both `actor NOT IN roster` and `actor NOT IN actors`. Saved searches use the current lists each time you run them.

## Filters

- **Speaker**, **actor**, **session**, **chapter** and **scene** use full names, ignoring case. Use the session name shown in the session picker. A chapter includes its starting entry and continues through scene changes until the next chapter in that session. A scene starts at its own marker and ends at the next scene or chapter.
- **Source** matches the audio icon on the transcript. Use `source:microphone` for the microphone and `source:speaker` for headphones. Foundry events have no audio source.
- **Has** accepts `highlight`, `tag`, `actor` or `reference`. An unclassified line has no assigned tag. Use `tag:unclassified` to find those lines. `has:reference` requires a visible citation chip from an active document.
- **Reference** matches the full document name, including inactive references. For example, `reference:"Harbour Guide" -has:reference` finds matching lines with no active chips. Searching leaves the document’s activation setting unchanged.
- **After** includes the specified local calendar day. **Before** excludes that day. Use `YYYY-MM-DD`.
- **Colour** or **color** matches a sticky note by number or name. The picker runs left to right across the top row (1 yellow, 2 orange, 3 red, 4 pink, 5 purple), then the bottom row (6 indigo, 7 blue, 8 turquoise, 9 green, 10 lime). [Colour vision presets](settings.md#language-and-accessibility) show these numbers. Both forms work in every palette. Use `colour:theme` for notes that follow the theme.
- **Tag** accepts `ic`, `ooc`, `narration`, `rules`, `table` and `unclassified`. For example, `-tag:rules -tag:table` hides rules discussions and table talk.
- **Review** accepts `is:reviewed` and `is:unreviewed` for speech. The review must match the current speaker, actor and text. Use `is:flagged` for the entries identified by the local Review Queue in the same session scope. This runs a review scan, so it can take longer than a text search. A line can be unreviewed even when the Review Queue has no concerns about it.
- **Confidence** compares the mean of Whisper's saved word probabilities against a number from 0 to 1. Use `<`, `<=`, `=`, `>=` or `>`. Rows without word scores are omitted from positive confidence searches.

Filter names and fixed values use the same English keywords in every interface language. To search for literal text that looks like a filter, put the entire phrase in double quotes.

## Search in a browser

Choose [Open in Browser](library.md#share-one-session-in-a-browser) to use these filters on one shared session. For example, try `speaker:@gm tag:(ic narration) -has:highlight`. The **Classification** dropdown further narrows the results. Type `?` to explore fields, or type a field such as `actor:` and pick a suggestion. Press **Enter** to check an unfinished expression. While typing, the previous results stay visible until the new query is valid.

Keep PWQ running for the first search involving campaign data. The browser checks names against the shared session’s visible speakers and actors. It searches only matching **active** reference titles and headings. A named search on the desktop can also find inactive documents. **Save copy** contains the transcript and edits. To search campaign lists, reviews, notes and markers again, reopen the session from PWQ.

When using **Open JSONL** independently, you can search the fields present in the file, including dialogue, names, classifications and available confidence scores. When a filter needs missing campaign information, the browser explains how to open the full session.

## Saved searches

Open the bookmark dropdown at the right of Find. Choose **Save current search** to keep the query in this campaign. Selecting a saved query runs it against your current session selection. The examples in an empty menu are suggestions. Choose an example and save it to keep it.

Use the bin beside a saved query to remove it, or select the query with the arrow keys and press **Right**, then **Enter**. This removes only the saved search. Queries are stored locally in `.callnotes/saved-searches.json` and are excluded from ZIP transfers.

Find only changes the view. [Find and Replace](shortcuts.md) has its own literal search and preview. Exports still use the full session selection.
