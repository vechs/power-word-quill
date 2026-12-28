# Correct the transcript

## Cascade edits or change one entry

Use the controls in the transcript to **cascade** a correction across a turn. For a single exception, **double-click the text or click the pencil**. The direct editor bypasses the cascade for all three fields.

A **turn** is a run of consecutive entries with the same speaker (the person talking) and actor (the character they play). A change of speaker or actor, a Foundry event or a session boundary ends the turn. **All sessions** also breaks turns at local date boundaries. A classification change alone keeps the turn together.

| Field | Control in the transcript | Where the change applies |
| --- | --- | --- |
| **Speaker** | Chevron beside the speaker’s name | The whole turn, including earlier entries |
| **Actor** | Actor dropdown on an entry | That entry through the end of the turn |
| **Classification** | [Coloured tab](#classify-dialogue) on the right edge | That entry through the end of the turn, even across existing tags |

The speaker menu includes [session guests](campaigns.md#aliases-and-session-guests) belonging to the entry’s original session, even when you are browsing **All Sessions**. For a batch change to a guest, first select the specific session.

Each control changes only its own field. For example, changing the speaker leaves the actor and classification in place.

!!! tip "Check the whole turn when searching"

    A cascade can reach entries hidden by your search. Clear the search to see the full turn, or use the pencil to change only the matching entry.

### When the GM switches roles

Robin narrates the ferry crossing for two entries, then speaks as Captain Lark for three. On the third entry, choose **Captain Lark** from the Actor dropdown and click **In Character**. Both changes apply to entries three through five. The first two keep their narration.

If the fourth entry was a quick rules question, double-click its text, choose **Rules** and save. The third and fifth entries stay **In Character**. You can also correct the speaker, actor and wording in the same dialog. By default **Enter** saves and **Shift+Enter** inserts a newline. Swap these in Settings.

[![The single-entry editor shows Alex as speaker, Mara as actor, the In Character classification and editable dialogue](../images/edit.png)](../images/edit.png)

Changing a speaker or actor can split a panel or join adjacent matching panels. Each entry keeps its own timestamp, Rewhisper, revision history and Bin controls. Use the Bin button to hide one entry from Power Word Quill and Obsidian exports. Open **Bin** and choose **Restore entry** to bring it back.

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

Click a tab or choose a tag from the menu beside the classification name to [cascade the classification](#cascade-edits-or-change-one-entry). For one entry, choose **Edit this line** in that menu or use the pencil. **Suggest classification** fills in the draft using English phrases, the actor and the campaign GM. You can change it or cancel. Existing dialogue starts as Unclassified. Foundry events have no classification.

[Curate](knowledge.md) sends classifications to the selected model and asks it to leave rules, table talk and out-of-character discussion out of the narrative. Check its suggestions before confirming.

[![Mara’s classification menu with In Character selected, five other tags and Edit this line](../images/classification.png)](../images/classification.png)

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

Outside text fields, **⌘Z** on macOS or **Ctrl+Z** on Linux and Windows undoes the most recent cascade, split, trim, merge or single-entry edit. Redo with **⌘⇧Z** on macOS or **Ctrl+Shift+Z** or **Ctrl+Y** on Linux and Windows. In a selected session, these keys follow that session’s edits. **All sessions** follows edit order across sessions. A new edit clears redo for its session. Zooming and seeking leave this history alone.

A speaker, actor or classification cascade counts as **one undo step**, whether you used the keyboard or the mouse. Multi-Select speaker and actor changes count as one step per affected session. Single-entry Rewhisper changes, accepted Rewhisper corrections and Revision History restores also join this order. Each affected entry gets its own previous value back, including entries hidden by a search. If another edit has changed any affected entry, check its Revision History before continuing.

Power Word Quill remembers the shortcut history in memory while you work in a campaign. Switching campaigns or quitting clears that history. The session journal preserves earlier revisions, including undo and redo corrections.

<!-- coderabbit-ai-generated:v1 -->

<!-- coderabbit-ai-generated-section:v1:726bcd1ffaf40f6076cfa31475dc9036059508b0b81e378103fd5234c60612b1 -->

Open **Revision History** on the resulting entry and choose **Undo** to bring the fragments back. You can also redo the change or restore a specific saved version. For grouped speaker, actor and classification changes, **Undo group in session** applies within the session and checks for later edits first. History reflects the versions saved in the session journal.

If an entry's revision history is too large to load, actions that need to replay it, such as restoring a version or merging lines, show an error. The saved journal stays intact.

<!-- /coderabbit-ai-generated:v1 -->

See [Find and Replace](shortcuts.md) for recurring spelling mistakes. To combine entire recordings, use [Merge sessions](library.md).
