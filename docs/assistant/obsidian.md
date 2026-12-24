# Connect an Obsidian vault

Set **Obsidian Vault** in **New Campaign** or use the pencil beside the campaign name to open **Campaign Settings**. To edit an inactive campaign, use **Settings → General → Edit campaign…**. Click **Choose folder…** under **Obsidian Vault** or enter an absolute path. The choice takes effect when you save the campaign. Each campaign starts with no vault. Whisper hints, live session notes and the References tab share that campaign’s choice on this device. Use a separate vault for each campaign so their references and session filenames stay independent.

## Optional vocabulary hints

Whisper refreshes its name hints at the start of a session. Power Word Quill reads Markdown filenames and simple frontmatter fields (`name`, `title`, `alias`, `aliases`) locally. When recent unprompted speech matches a distinctive word, Whisper can use up to three related names in the next phrase from the same input if the speaker label matches and less than 20 seconds have elapsed. This uses the time of speech even in Deferred mode. If the transcript looks like a copy of the full three-name list, Power Word Quill checks the audio again without the hint. Disconnect the folder to stop using it for future sessions. Whisper reads metadata only. It skips hidden folders, generated output and symlinks, and runs no Dataview queries. The vault stays local. Names transcribed into dialogue can be shared like any other transcript text.

## Vault structure

Saving a blank vault in **Campaign Settings → Obsidian Vault** creates these folders. Obsidian’s own hidden settings can already be present. An existing vault with other content skips the template. Recording still creates the two session directories as needed. Existing vaults with the earlier folder name keep using their original paths, tags and embeds. There is no need to move or rename notes.

```text
Power Word Quill/
  Sessions/
  Transcripts/
  Highlights/
  References/
  Generated/
    NPCs/
    Locations/
    Factions/
    Quests/
    Lore/
  Pending Changes/
Player Notes/
  Sessions/
System/
  Items/
  Creatures/
  Spells/
Characters/
Maps/
Attachments/
```

## Write alongside generated notes

**Write in Player Notes.** Starting a recording creates two linked files before the first transcript entry. For example, a campaign’s first session on December 3 would create both of these files.

- `Player Notes/Sessions/Session 001 - 2026-12-03.md` is yours. It starts with YAML frontmatter, the embedded summary, a link to the full transcript, a horizontal rule and a **Player notes** heading. Power Word Quill never rewrites an existing player file. You can add your own properties and keep typing while the summary refreshes.
- `Power Word Quill/Sessions/Session 001 - 2026-12-03.md` is managed by Power Word Quill. It contains the summary, NPCs, lore, quests, chapters, transcript, cited references and a link back to the player note. Its frontmatter includes the session UUID, campaign, alias, UTC start, actors, speakers and tag. Timestamps link to the supporting transcript blocks. Keep your own edits on the player page. Power Word Quill refuses to replace unrelated files or a manually changed generated page.

In Obsidian’s Reading view or Live Preview, the player page uses a [native note embed](https://help.obsidian.md/embeds) such as `![[Power Word Quill/Sessions/Session 001 - 2026-12-03#Session summary]]`. Invisible HTML comments delimit the embed in the Markdown source. The next top-level heading keeps the transcript out of the embed. No plugin is required. Even if an editor saves an older copy of the player file, that copy contains only a link to the latest summary.

During capture the generated page refreshes about once a minute using offline excerpts. Recording never starts an LLM. After recording drains, Power Word Quill refreshes the page with the final dialogue and matches related vault notes by unambiguous names and aliases. Generating new notes from **Chapters**, including with a local model, also updates the linked page. To publish an older session or retry a failed write, select that session, generate current notes and choose **Chapters → Publish to Obsidian**. If Power Word Quill reports a conflict, preserve your edits by moving the conflicting generated file aside before retrying.

The filename uses the session’s local start date and reverse position in the full campaign picker at first publication, starting at `001`. This number is independent of JSONL sequences. Later imports, merges and renames leave published filenames and links in place. Moving a session to the Bin leaves both pages in place. When you empty the Bin, you can [keep, archive or delete the paired notes](../guide/library.md#obsidian-notes-when-emptying-the-bin). **Transcript actions → Export to Obsidian Markdown** saves a standalone copy without updating either linked note.

## Add reference material

**Sync references.** Put Markdown (`.md` or `.markdown`), PDF or DOCX files under `Power Word Quill/References/` or the corresponding `Call Notes/References/` folder in a legacy vault. The active campaign checks for changes about every five seconds. Each readable file becomes a separate document in **References**. PDF extraction uses PDFKit on macOS and Poppler’s `pdftotext` on Linux and Windows. Updating a file at the same path retains its display name and active status. Removing a file or disconnecting the vault removes its linked copy from the active library. Manual imports are independent. Source files are never changed. Extracted documents behave like other references, including in ZIP transfers and the context available to enabled assistant tools. The vault path stays on this device.

[Archive or keep notes when emptying the Bin](../guide/library.md#obsidian-notes-when-emptying-the-bin)
