# Correct the transcript

Consecutive sequences from the same speaker and actor share a panel. Speaker corrections can join adjacent matching panels. Each sequence keeps its timestamp, actor, edit, Rewhisper, revision history and Bin controls. Use the Bin button at the far right to hide just that entry from Power Word Quill and Obsidian exports. Open **Bin** and choose **Restore entry** to bring it back.

## Edit one entry or a turn

Changing the actor from the main view applies it to the remaining entries in that speaker’s turn. The chevron beside a speaker name lets you reassign the whole turn. Double-click transcript text or use its pencil to edit the speaker, actor and text for that one entry. By default **Enter** saves and **Shift+Enter** inserts a newline. Swap these in Settings. The speaker name identifies the person whose voice was captured. The actor identifies the character they are playing.

[![Single-entry edit. Correct Mara’s line without reassigning the rest of the turn.](../images/edit.png)](../images/edit.png)

## Classify dialogue

Each speech entry has six equal tabs at the top right. The strip stays the same height when dialogue wraps. Hovering over a tab extends it slightly past the right edge. The selected tab extends twice as far. Read the name at the start of a speaker block and whenever the classification changes. [Colour vision presets](settings.md#language-and-accessibility) add a matching symbol to the tab and name.

| Tab from top | Default colour | [Find](search.md) |
| --- | --- | --- |
| In Character | Red | `tag:ic` |
| Out of Character | Yellow | `tag:ooc` |
| Narration | Green | `tag:narration` |
| Rules | Blue | `tag:rules` |
| Table Talk | Violet | `tag:table` |
| Unclassified | White | `tag:unclassified` |

Click a tab to apply the classification from here to the end of the same speaker and actor block. To change a single entry, double-click its text, choose a classification and save. **Suggest classification** fills in the draft using English phrases, the actor and the campaign GM. You can change it or cancel. Existing dialogue starts as Unclassified. Foundry events have no classification.

[Curate](knowledge.md) sends classifications to the selected model and asks it to leave rules, table talk and out-of-character discussion out of the narrative. Check its suggestions before confirming.

[![Transcript with a green insertion line below Mara’s question and classification tabs on the right](../images/classification.png)](../images/classification.png)

## Split a line

On the [waveform](playback.md#edit-on-the-waveform), place the playhead between two phrases. Press **S**. The first entry keeps its identity. The second inherits the speaker, actor and classification and starts at the cut. Press **E** to correct its speaker, actor or wording.

Power Word Quill uses the nearest estimated word boundary to divide text. For untimed words it estimates the boundary from elapsed time. A single word stays on one side, leaving the other ready for typing. Older clips without a duration use the next same-track entry or up to five seconds as an estimate. Check both sides by ear. A highlight crossing the cut becomes two highlights.

Use **Revision History → Undo** on the first entry to rejoin an untouched split. If the second entry has changed, review both rows before using **Multi-Select → Merge**. Dragging a clip edge adjusts timing only. Check the words after changing the boundaries.

## Insert a missed line

Hover at the left end of a divider or just inside the left margin. A green line shows the insertion point. Select the green **+** and edit the blank **Discord speaker** entry. The new line appears at the divider. Earlier playback positions stay fixed and the [public feed](../reference/feed.md) appends a manual insertion with an ordering anchor.

## Select several entries

Shift-click an entry, hold its text for half a second or choose **Transcript actions (…) → Multi-Select**. The menu starts with the first visible entry. Speaker and actor menus stay available for ordinary edits outside Multi-Select. Click to set a new anchor, Control-click to toggle individual rows, Shift-click to select a range, or use Shift and the arrow keys to extend the selection. The transcript keeps its speaker groups. A single outline surrounds each run of selected entries. The toolbar below playback lets you assign a speaker or actor, or move the selection to the Bin. Each changed entry gets its own correction. Leave Multi-Select to restore the usual playback shortcuts.

## Merge transcript entries and undo changes

In **Multi-Select**, select two or more consecutive entries and choose **Merge** or press **M**. You can also Shift-drag a waveform range and press **M**. Multi-Select takes priority when both selections exist. They must share a session, speaker, actor, classification and source recording. A search cannot hide intervening speech to make a selection contiguous. The first entry keeps its timestamp and playback position. Power Word Quill joins fragments locally, smoothing spaces and punctuation at the boundaries. For example, “Tickets.”, “and...” and “confirmations that we printed for the trip.” become “Tickets and confirmations that we printed for the trip.” Double-click to refine the result.

Outside text fields, **⌘Z** on macOS or **Ctrl+Z** on Linux and Windows undoes the most recent split, trim, merge or single-entry edit. Redo with **⌘⇧Z** on macOS or **Ctrl+Shift+Z** or **Ctrl+Y** on Linux and Windows. In a selected session, these keys follow that session’s edits. **All sessions** follows edit order across sessions. A new edit clears redo for its session. Zooming and seeking leave this history alone.

Power Word Quill remembers the shortcut history in memory while you work in a campaign. Switching campaigns or quitting clears that history. The session journal preserves earlier revisions, including undo and redo corrections.

Open **Revision History** on the resulting entry and choose **Undo** to bring the fragments back. You can also redo the change or restore a specific saved version. For grouped speaker and actor changes, **Undo group** applies within the session and checks for later edits first. History reflects the versions saved in the session journal.

See [Find and Replace](shortcuts.md) for recurring spelling mistakes. To combine entire recordings, use [Merge sessions](library.md).
