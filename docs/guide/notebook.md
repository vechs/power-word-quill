# References, highlights and chapters

Open **Sessions → Session tools** for these panels. To write notes or share handouts, use the [Notebook workspace](workspaces.md).

## Follow a reference

1. In **References**, import a text-based PDF, DOCX or Markdown document into the active campaign. Expand each document to browse its headings and subsections.
2. The transcript shows matching headings, numbered citations and quoted definitions as rounded chips. Hover to preview the source. Click a heading or a transcript citation to read the article in the References sidebar. Use the back arrow or press **Backspace** to return to the expanded list. Backspace still edits the search field while it has focus.
3. Double-click the document name to rename it. At the right of the document, click **ACTIVE** to switch it to **INACTIVE** and exclude it from matching, review and assistant retrieval. Click again to restore it. You can still read the document while it is off.

Use the pin beside an imported reference to move it ahead of other imports. Choose another pin to change which book comes first. Archived editions and vault copies keep their positions.

In **Connected Devices → Sharing choices**, **Reference preferences** syncs the order and active status of current imports by edition ID. Only a matching edition already on the receiving device can change. Importing another file with the same name gives it a different ID. This choice sends no titles, document text, vault paths or historical transcript links. **Sync private campaign data** is a separate option that includes current imported reference text.

### Replace a rulebook

Choose **Import a new edition** (the circular arrow) on a manually imported document. Pick a single PDF, DOCX or Markdown file. PWQ keeps the earlier document and page numbers, and adds the next edition with the same active setting. Existing links in Notebook still open their original pages. If an older edition was active, unchanged transcript passages keep numbered historical chips alongside current matches. Changing the passage text removes its historical chip until the text matches again.

The history icon identifies earlier editions. Their titles and contents are read-only. They stay available for reading and named local searches. Open a section and choose **Copy link** beside the document title. Paste it into [campaign search](search.md#copy-and-open-a-local-link) to return to that section of the same edition.

Open a section and choose **Compare** beside an adjacent version number. The reader shows the other edition’s heading, text and PDF page above the original, and flags changes to the heading or text. **Hide** closes the comparison. The original citation stays on its own page. PWQ compares sections by a unique section identifier or, for unnumbered sections, an exact heading. If you see **No unique section match**, expand the other edition and browse its headings manually.

Automatic matches for new dialogue, Assistant lookups and `has:reference` use active documents only. Files maintained automatically by a linked vault continue to follow vault refreshes separately.

[![References. Check a mention of the Lantern Guild against the Coastal Almanac.](../images/references.png)](../images/references.png)

## Link a private text file

On desktop, open a private Notebook note, handout or Knowledge entry and choose **Edit → Link text file**. Select a non-empty UTF-8 `.txt` or `.md` file up to 256 KiB. Add a short **File description** so the reader knows what the file contains. You can link four files per entry. Choose **Save** to keep the links.

**Read file** displays a plain-text preview in PWQ. Links, images and formatting in the file stay inert. **Hide** closes the preview. Each new preview checks the file against the version you linked. If it has moved or changed, choose **Edit → Unlink file**, select the file again and review the new version. Unlinking leaves the original file alone.

The private notebook stores the local path, a description and a fingerprint. Keep those files available on this computer. File contents stay outside the notebook. Linked files are excluded from sharing, templates, Markdown export, Transfer copies and Assistant or MCP lookups. For a picture that everyone with access can see, [add a PNG to a handout](../server/collaboration.md#illustrate-a-desktop-note).

## Annotate a passage

**Highlight a passage.** Select text within a transcript entry and press **H**, or right-click and choose **Highlight Selection**. In **Highlights**, select the sticky note to open a 5×2 colour grid. Click a swatch or use the arrow keys and Enter. **Reset** restores the theme’s quill colour. The passage and its card share the tint. Use the jump icon immediately left of Remove to seek to the first highlighted word, or the entry start when word timing is unavailable. This preserves the player’s play or pause state. Double-click a highlight to edit its **Private note**. The chevron hides notes below the divider and keeps the quote visible.

**Keep a mark private.** Select text and press **Shift+H**, or right-click and choose **Highlight privately** to create a **Local only** mark from the start. This keeps the mark, swatch and both note fields out of PWQ Server, Local Sync, browser search, Assistant and MCP transcript searches, and Markdown. The words themselves remain part of the transcript. Full ZIP backups include local marks. Keep those backups private and avoid opening them with older versions that may ignore this choice.

Double-click a highlight to change **Keep highlight local** and save. Turning it on withdraws the mark on the next successful sync and keeps the former shared text as an **Unpublished note**. Turning it off makes the mark and the **Shared note** field available again. Check that field before saving. Changing this switch cannot recall copies that people already received.

**Private notes** stay off PWQ Server, paired phones and Markdown exports. This includes older notes and notes suggested by Assistant. A full ZIP backup contains both notes. Keep it private.

Choose **Add shared note** to write for readers of the synced session or **Copy to shared note** to start from the private text. Check the second field before selecting **Save both notes**. The two notes are independent. Changing the private one later leaves the shared text unchanged. Clear the shared field and save to remove its text on the next sync. People can still see the highlighted excerpt and its colour. Markdown includes the shared text below the quote. If you later edit the words out of the transcript, Markdown omits the stale quote. Review the shared text separately.

Copies already downloaded, exported or synced with earlier versions can still contain old notes. Removing a shared highlight during server review keeps any private note on a local copy.

**Campaign colours.** Open the gear in **Highlights** and give any of the ten swatches a category name. For example, name yellow *Clue* and blue *Next step*, then search the desktop with `colour:(Clue "Next step")`. The swatch still matches its original name and number. Saved searches store the number so a later rename leaves them working. Category names stay on this desktop. Turn on **Colour speakers and actors** to give transcript labels a consistent colour based on the name. Names remain visible because different people can share a colour.

**Organise highlights.** Use **Sort By** to group by session, speaker or colour. Within a group, entries follow session and timestamp order. Click the adjacent arrow to reverse the order. **Collapse All** and **Expand All** act on the notes in Highlights, documents in References, the current cast in Current Actors, or the catalogue groups in All Actors.

[![Sort highlights. Group colour-coded passages by speaker, session or colour.](../images/highlights-sort.png)](../images/highlights-sort.png)

## Mark scenes and generate notes

1. Select a session and open **Curate → Chapters**. Use **Add** or select the bookmark beside playback on an entry.
2. Choose chapter or scene and enter a title. Markers appear in transcript order. Use scenes for events within a chapter. Select a marker to jump, or use the edit and remove controls. A marker follows its entry through transcript merges and undo. Session merges copy the markers onto the new timeline.
3. After recording, choose **Knowledge** or **Obsidian Export**, then **Use Assistant to Review** to [prepare journal entries](knowledge.md#prepare-a-review). You can still use chapter markers and include them in a ZIP without generating any notes.


[Publish to your campaign vault](../assistant/obsidian.md) or [export Markdown and recordings](library.md).
