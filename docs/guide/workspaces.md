# Campaign workspaces

Choose a campaign in the top bar. **Sessions** opens first. You can take notes, compare accounts or look up a world document while the recorder continues. The timer excludes pauses. Select it to return to the live transcript.

| Workspace | What you can do |
| --- | --- |
| **Sessions** | Record, play back, search and edit dialogue. Open **Session tools** for references, highlights, actors and Curate. The bookmark opens Chapters in Curate. |
| **Notebook** | [Format a note or handout](../server/collaboration.md#format-and-connect-notes), link related entries, [attach a private text file](notebook.md#link-a-private-text-file), [illustrate a page](../server/collaboration.md#illustrate-a-desktop-note), reveal GM secrets or [discuss a shared copy](../server/collaboration.md#discuss-a-material). |
| **Knowledge** | [Start a Journal](knowledge.md#start-a-campaign-journal), compare claims on the Board, explore the Graph, follow the Timeline or [Transfer a copy](knowledge.md#copy-between-destinations). Open References, Highlights, Actors and Curate here or in Session tools. |
| **Foundry** | Read documents available to the paired account, follow map pins and revisit public events. This tab appears for a campaign with a registration or recorded events. |
| **Campaign wizard** | As the owner of a linked campaign, [create and organise monsters, items and encounters](../foundry/index.md#find-the-campaign-wizard). The Campaign Library works without a live Foundry connection. |

[![Glass Harbour in Notebook with a callout, a concealed secret and backlinks](../images/workspace-notebook.png)](../images/workspace-notebook.png)

Use **Insert table** with a caret for a two-column starter after the current line. To convert a selection from a spreadsheet, paste plain tab-separated rows including column headings, select those complete lines and choose **Insert table**. A malformed selection stays unchanged. Edit cells in Markdown and use **Preview** to check the result.

Desktop journal and browser readers display simple Markdown tables. Use a header, a separator such as `| --- | --- |` and one to 64 rows with two to eight columns. Start and end each row with a pipe. Keep image markers and linked passages outside the table. Other formats remain readable as text.

## Resume work in the browser

Choose a campaign to return to the last session you selected there during this visit to the workspace. Use the session picker to change it. PWQ checks that the session is still available. **Return to session** includes the session name so you can see where it will take you.

Choose **Knowledge** to return to the previous view. Choose **Journal** to go straight to entries. In **Transfer**, choose the source library, then select an entry to see which destinations are available. **Campaign Library** opens saved Wizard creations. **Campaign wizard** also offers creation tools.

In **Foundry**, use **Library** to browse documents or **Live events** for the incoming stream. The events recorded with the session stay searchable separately. These views still depend on your campaign and relay settings.

## Review an ownership transfer

Open **Campaign transfers** from the account menu in the browser or from the connected PWQ Server controls on desktop or Android. The native apps open the same server in your browser. Sign in there if needed and check the active workspace and campaign. Opening the inbox leaves the decision pending.

## Follow a source and return

1. On a transcript entry, choose **New note from this line** or **New claim from this line**. The new draft points to that entry.
2. Give your note a title or your claim a subject. Save locally or keep the draft. Use **View in transcript** to check the source. PWQ opens the right session and clears the transcript filter so you can read the surrounding lines.
3. Use the return bar above the transcript or press **Escape** after closing any popups. You can resume the previous workspace and search. If a source has been removed, the link can no longer open it.

**Review Queue** uses the main pane. Select an issue to see the surrounding dialogue when there is room. Open its transcript to investigate and return to continue [reviewing](review.md). The Assistant is available alongside your work.

## Choose what to share

Compare the author’s Notebook with the recipient’s view before publishing a handout. Look for material in the ordinary body that gives away the secret even when the block itself is closed.

[![Glass Harbour in the browser demo with a callout and secret block](../images/handout-browser.png)](../images/handout-browser.png)

The owner of a PWQ Server campaign is its GM. To hand over the campaign, offer a [campaign transfer](../server/collaboration.md#leave-a-campaign) to a current member. While the offer is pending, the campaign waits in a private staging workspace. The recipient can accept into a workspace they own or create a new one. After acceptance, you lose access even if you own the original workspace.

| Where you open a session | Access | Where edits go |
| --- | --- | --- |
| [Open in Browser](library.md#share-one-session-in-a-browser) | A temporary link from the running desktop. Choose **Local network** to share beyond this computer. | The full editor downloads a separate copy. Player and public copies are read-only. |
| [Local Sync](local-sync.md) | A phone paired with the desktop can browse your library. | Transcript edits stay on the computer. Highlight colour overrides stay on the phone. |
| [PWQ Server](../server/index.md) | A signed-in member sees permitted campaigns even while the desktop is offline. | The [server browser editor](../server/readers.md#browser-editor) saves permitted changes to the shared version. Review differences on desktop. |

A saved local note or claim stays on this computer. [Share an individual material](../server/collaboration.md#share-from-the-desktop) to give it an audience on PWQ Server. [Publishing a campaign](../server/desktop.md) separately shares its current and future sessions with authorised members. Review the destination and audio setting before confirming.

[Publishing a handout to Foundry](../foundry/index.md#publish-a-handout) uses the GM’s Foundry account and a separate recipient list. Neither sharing route requires an Obsidian vault.
