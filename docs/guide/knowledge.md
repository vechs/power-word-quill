# Curate an Obsidian export

Use **Curate** to turn one finished session into notes you can review file by file. **Chapters** and scenes are below the export controls and work without a vault or a model.

## Prepare a review

1. [Link the campaign’s vault](../assistant/obsidian.md). Choose a provider and model in **Settings → Assistant**. A [local inference server](../assistant/local.md) works too.
2. Select one finished session. Check names, [classifications](editing.md#classify-dialogue) and [chapter markers](notebook.md#mark-scenes-and-generate-notes) before you begin.
3. Open **Curate → Obsidian Export**. Check the model and sharing notice, then choose **Use Assistant to Review**.

This sends the visible session transcript, including public game events, together with the campaign name, roster, cast, tags and markers. **Include active references** adds relevant excerpts from active documents. A long session takes several requests and a cloud provider may charge for each one. This review is independent of the Review Queue, the Ask tool limit and the MCP listener. It does not send recordings, player pages or the entire vault.

## Decide what to keep

Choose a section to open its proposed Markdown files. **Session** is the recap. **Characters**, **Monsters**, **Lore**, **Locations**, **Factions**, **Items**, **Quests** and **Timeline** collect subject notes across sessions. An empty section has no suggestions for this review. You can switch sessions and come back. Switching campaigns, binning the session or quitting clears its draft.

- Expand one file or use the collapse and expand controls for the whole section. Check the proposed text against its source times, speakers and entry IDs. A citation identifies the evidence the model selected. Check whether the speaker was speculating or speaking in character.
- Double-click a suggestion or use the pencil to edit its prose. Save the edit and approve it again. An edit clears the earlier decision.
- Use the check mark to approve or the cross to reject. Repeat a decision to return the file to pending. Close the dialog to review another section. All decisions and edits stay in memory.

For example, if a guard claims that the lighthouse is empty, write “The guard said the lighthouse was empty.” Keep that distinction even if the model suggested a stronger claim.

[![Curate. Two proposed character files awaiting individual decisions, each with its source time and entry ID.](../images/knowledge.png)](../images/knowledge.png)

## Write approved files

Choose **Confirm** below the sections to write only the approved files. Unapproved files are skipped. **Discard review** abandons the draft. Finish reviewing before quitting. If the transcript or destination files have changed, check those changes and run a new review.

The Session file includes the approved recap, cast, related links, markers and citations. Each generated subject page has a separate contribution per session. Reviewing a session again replaces that contribution while preserving other sessions. To keep a full copy of the dialogue instead, use [Export to Obsidian Markdown](library.md).
