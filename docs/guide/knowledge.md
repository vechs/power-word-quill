# Campaign knowledge

Open **Chapters → Campaign knowledge**. The index spans all sessions in the selected campaign, even while you have a single session open. You can use it offline without Obsidian or an assistant account.

[![Campaign knowledge with categories, review states and links to recorded dialogue](../images/knowledge.png)](../images/knowledge.png)

## Collect evidence

When a recording finishes, Power Word Quill extracts representative passages from the transcript. For older games, select **Index past sessions**. This scans completed sessions locally without calling a model, rewriting your summaries or publishing to a vault. Use **Refresh** to reload saved claims.

Automatic extraction samples the dialogue. It uses English wording and can miss names, details and events. **Out of Character**, **Rules** and **Table Talk** stay out of generated narrative summaries. An explicit out-of-character theory can still be indexed as a player theory. To include an observation of your own, click a transcript entry’s bookmark, choose **Add to campaign knowledge**, fill in the claim and save. This action leaves the original dialogue untouched.

[Generating session notes](notebook.md#mark-scenes-and-generate-notes) with a local model can also add proposals. **Local AI** identifies model-derived wording. The source is always a transcript entry, and an entry can support more than one category.

## Find and check a claim

1. Search for words in the subject, aliases, claim, transcript, speaker, actor, session name or date. Multiple words must all match. Order does not matter.
2. Choose a category, a status or both. Click an active filter again to clear it. Results run from earliest to latest across sessions.
3. Click a timestamp to jump to that entry. Choose **Play** to hear it if the recording is available.
4. Choose the pencil to review the original dialogue, edit the claim, add a subject or aliases, change category or assign a status. Save your decision.

| Category | What you can record |
| --- | --- |
| Characters | Names, aliases, relationships, affiliations, appearances |
| Locations | Settlements, buildings, regions, events at each place |
| Factions | Membership, leadership, allies, enemies |
| Items | Owners, acquisition, properties, disposition |
| Quests | Objectives, progress, rewards, completion |
| Timeline | Significant events in transcript order |
| Lore | Historical details and world knowledge |

A **Character statement** records what someone said. A **Player theory** records an interpretation. Other proposals start as **Unverified**. Only a reviewer can mark a claim **Confirmed**. Mark a claim **Contradictory** if it clashes with another account. The app preserves each account separately. **Dismissed** claims are hidden until you select that filter, so you can restore one later.

For example, a guard says the east gate is sealed. Keep that as a character statement even if you trust the guard. If the group later walks through the gate, cite that moment separately and mark the earlier account contradictory.

## Storage and changes

Claims live in each session’s private `chapters.json` and travel with [session ZIPs](library.md). Each carries the session ID, entry ID and original timestamp. Reloading or indexing again preserves reviews for unchanged sources. Editing the source dialogue, speaker, actor, tag or timestamp hides the old claim. Index again to collect proposals for the new wording.

Binning a source hides its claims. Restoring the unchanged entry restores the claims. Permanently emptying the Bin also removes claims tied to the purged evidence.
