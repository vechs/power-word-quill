# Campaign Intelligence

!!! warning "Obsidian Export is still in early preview"

    We recommend starting with a new, separate Obsidian vault. Back it up regularly or use Git to track changes and restore earlier versions of your notes.

## Compare accounts without a vault

Choose **New claim from this line** on a transcript. Set a category and subject, then mark the claim **Unverified**, **Player theory**, **Character statement**, **Contradiction** or **Confirmed**. Claims start unverified. In **Knowledge**, matching subjects within a category appear together, each with its own evidence. Use **View in transcript** to check a source. PWQ warns if the line has changed.

**Ask Assistant** opens the prompt. If it was empty, PWQ prepares a question about this subject. Check the question, selected session and history settings before sending it. This action does not submit the notebook or automatically confirm claims. [Sharing a claim](../server/collaboration.md#share-from-the-desktop) is optional.

[![A character statement and a player theory about the same item, each linked to its source](../images/workspace-knowledge.png)](../images/workspace-knowledge.png)

## Trace a clue to its source

In the [Lantern Coast demo](../gallery.md), the lighthouse goes dark as the last ferry leaves port. A few seconds later, Finch notices a new seal on the tide key. How much can the party actually prove?

1. [Search the transcript](search.md) for `(tag:ic OR tag:narration) AND "key"`. Replay Finch’s line at **19:00:19** to hear what he saw. Search and playback work without an Assistant or vault.
2. Open the [Assistant](../assistant/overview.md) and ask “Who has the tide key? What did they notice on the ferry? Cite the speaker and time.” To compare the answer with the Coastal Almanac, enable **Include active references**. Check [what the provider receives](../assistant/overview.md#provider-and-sharing-scope) before asking.
3. Ask a tool-capable model to “Mark investigation clues in blue and suggest missing actors.” Check each passage and suggested role before accepting. Find accepted blue highlights later with `colour:7`.

[![The Assistant proposes Captain Lark and an In Character tag for Robin’s line, plus a blue highlight on the seal](../images/suggestions.png)](../images/suggestions.png)

The seal links the key to the Lantern Guild. Nobody saw who put out the light. Keep that question open when reviewing the recap.

## Curate an Obsidian export

Use **Curate** to turn one finished session into notes you can review file by file. **Chapters** and scenes are below the export controls and work without a vault or a model.

### Prepare a review

1. [Link the campaign’s vault](../assistant/obsidian.md). Choose a provider and model in **Settings → Assistant**. A [local inference server](../assistant/local.md) works too.
2. Select one finished session. Check names, [classifications](editing.md#classify-dialogue) and [chapter markers](notebook.md#mark-scenes-and-generate-notes) before you begin.
3. Open **Curate → Obsidian Export**. Check the model and sharing notice, then choose **Use Assistant to Review**.

This sends the visible session transcript, including public game events, together with the campaign name, roster, cast, tags and markers. **Include active references** adds relevant excerpts from active documents. A long session takes several requests and a cloud provider may charge for each one. This review is independent of the Review Queue, the Ask tool limit and the MCP listener. It does not send recordings, player pages or the entire vault.

[![Curate shows nine export sections, five approved files and chapter and scene markers underneath](../images/curate.png)](../images/curate.png)

### Decide what to keep

Choose a section to open its proposed Markdown files. **Session** is the recap. **Characters**, **Monsters**, **Lore**, **Locations**, **Factions**, **Items**, **Quests** and **Timeline** collect subject notes across sessions. An empty section has no suggestions for this review. You can switch sessions and come back. Switching campaigns, binning the session or quitting clears its draft.

- Expand one file or use the collapse and expand controls for the whole section. Check the proposed text against its source times, speakers and entry IDs. A citation identifies the evidence the model selected. Check whether the speaker was speculating or speaking in character.
- Double-click a suggestion or use the pencil to edit its prose. Save the edit and approve it again. An edit clears the earlier decision.
- Use the check mark to approve or the cross to reject. Repeat a decision to return the file to pending. Close the dialog to review another section. All decisions and edits stay in memory.

[![Finch’s character note is approved and Mara’s is pending. Each includes a source time, speaker and entry ID.](../images/knowledge.png)](../images/knowledge.png)

### Write approved files

Choose **Confirm** below the sections to write only the approved files. Unapproved files are skipped. **Discard review** abandons the draft. Finish reviewing before quitting. If the transcript or destination files have changed, check those changes and run a new review.

The Session file includes the [approved recap](../images/recap.png), cast, related links, markers and citations. Each generated subject page has a separate contribution per session. Reviewing a session again replaces that contribution while preserving other sessions. Keep your own writing in **Player Notes**. For a full copy of the dialogue, use [Export to File → Markdown (.md)](library.md#export-to-file).
