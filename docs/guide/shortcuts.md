# Keyboard shortcuts and search

## Look up a shortcut

Press **Command+/** on macOS or **Shift+/** on Linux and Windows to open **Keyboard shortcuts**. Type a command, group or key to filter the list. **Escape** returns to the previous view.

[![Keyboard shortcuts on macOS with primary and alternate keys for Workspace commands](../images/shortcuts.png)](../images/shortcuts.png)

The guide shows your saved bindings, playback intervals and transcript submit key. Try searching for `navigation`. On macOS, **First entry** has **Home** as its primary key and two alternatives. Clearing a primary binding leaves its alternate in place. **Unassigned** marks a slot you can configure. Fixed controls such as Tab have a blank alternate column.

[Navigation search with Cmd+Up and Cmd+Home stacked in the Alternate Hotkey column for First entry (archived 0.6.6 view)](https://github.com/vechs/power-word-quill/blob/a55b253b249b16adca64dc5d656671114303d1af/docs/images/shortcuts-nav.png)

## Change a shortcut

In **Settings → Hotkeys**, select the **Primary Hotkey** or **Alternate Hotkey** for a command and press the new combination. Select **Unassigned** to add a shortcut. A few commands have two alternates, each with its own button.

[![Hotkeys settings with separate primary and alternate bindings for each action on macOS](../images/hotkeys.png)](../images/hotkeys.png)

Press **Backspace** to clear the selected shortcut or **Escape** to cancel. The reset icon beside a changed shortcut restores just that key. **Reset all** restores every default. Resolve any conflicts and choose **Save changes**.

## Global shortcuts during recording

Under **Settings → Hotkeys → Global while recording**, assign **Ctrl+Shift** and a letter A–Y to **Mark scene**, **Highlight**, **Review later**, **Next GM actor**, **Clear GM actor**, **Pause** or **Resume**. Use Control on Mac too. Ctrl+Shift+Z is reserved for editing. All start unassigned. Changes take effect at the next recording. Clear both slots to disable an action.

These combinations are reserved during recording, even while Discord or Foundry has focus. Choose combinations you do not use elsewhere. On macOS, letters use the physical US key positions. Wayland requires a desktop with a Global Shortcuts portal and may ask you to approve or change assignments. If a key is unavailable, use the controls beside the recording timer.

**Pause** and **Resume** are separate commands. While editing text or focused on a picker in PWQ, only **Pause** works. While assigning a key in Hotkeys, all global actions are ignored. An editor left open behind Foundry or Discord does not block your shortcuts.

**Next GM actor** cycles from GM through the live cast and back to the campaign default. **Clear GM actor** returns directly to that default. These two shortcuts register only when the campaign has a GM. [Quick markers](record.md#quick-markers) work before the first transcript line arrives.

## Default bindings

Tab navigation, text editing and selection commands stay contextual. Linux and Windows keep **?** available while typing in a text field.

| Action | macOS | Linux and Windows |
| --- | --- | --- |
| Keyboard shortcuts | ⌘/ or F1 | Shift+/ or Ctrl+/ or F1 |
| Sessions, Notebook, Knowledge, Foundry | ⌘1 through ⌘4 | Ctrl+1 through Ctrl+4 |
| Campaign wizard for the owner of a linked campaign | ⌘5 | Ctrl+5 |
| Open or close campaign search | ⌘K | Ctrl+K |
| Find | ⌘F | Ctrl+F |
| Find and Replace | ⌘⇧F or ⌘⌥F | Ctrl+Shift+F or Ctrl+H |
| Next match | ⌘G or F3 | Ctrl+G or F3 |
| Previous match | ⌘⇧G or Shift+F3 | Ctrl+Shift+G or Shift+F3 |
| Scroll up a page | Page Up or Fn+↑ | Page Up |
| Scroll down a page | Page Down or Fn+↓ | Page Down |
| First entry | Home, ⌘↑ or ⌘Home | Home or Ctrl+Home |
| Last entry | End, ⌘↓ or ⌘End | End or Ctrl+End |
| Settings | ⌘, | Ctrl+, |
| Review Queue | ⌘⇧R | Ctrl+Shift+R |
| Toggle Follow live | ⌘⇧L | Ctrl+Shift+L |
| Jump to playback position | J or ⌘⇧J | J or Ctrl+Shift+J |
| Merge selected lines or waveform range | M | M |
| Undo a transcript edit, split, trim or merge | ⌘Z | Ctrl+Z |
| Redo a transcript edit, split, trim or merge | ⌘⇧Z | Ctrl+Shift+Z or Ctrl+Y |
| Previous or next speaker block | ↑ or ↓ | ↑ or ↓ |
| Open the speaker dropdown | S | S |
| Open the actor dropdown | A | A |
| Classify the speaker block | C then 1–6 | C then 1–6 |
| Split at playhead after clicking or pinning the waveform | S | S |
| Edit selected clip | E | E |
| Toggle Assistant | ⌘⇧A | Ctrl+Shift+A |
| Start Multi-Select | ⌘⇧M | Ctrl+Shift+M |
| Highlight selected transcript text | H | H |
| [Highlight privately](notebook.md#annotate-a-passage) | Shift+H | Shift+H |
| Undo a table edit | ⌘Z | Ctrl+Z |
| Redo a table edit | ⌘⇧Z | Ctrl+Shift+Z or Ctrl+Y |
| Play or pause | Space | Space |
| Skip back | ← | ← |
| Skip forward | → | → |
| Previous entry | Shift+← or Shift+↑ | Shift+← or Shift+↑ |
| Next entry | Shift+→ or Shift+↓ | Shift+→ or Shift+↓ |
| Slow down | `[` | `[` |
| Speed up | `]` | `]` |
| Normal speed | `=` | `=` |

In Multi-Select, Shift and the arrow keys extend your selection. Click back into the workspace to use playback shortcuts after typing in a field.

## Work through speaker blocks

With the transcript focused, press **↓** to put the next speaker block at the top of the view, or **↑** to return to the previous block. These keys follow the filtered list, skip read-only Foundry events and leave audio playback where it is.

**S** and **A** open the speaker and actor dropdowns for the top visible block, even when only part of it is visible. Type to narrow the actor choices and press **Enter** to apply one. **Escape** closes the menu. Hovering over the waveform previews it. Click inside the waveform or pin it to use **S** to split at the playhead. Move the pointer away and unpin the editor to return to speaker selection.

Press **C**, then a number on the main keyboard or numeric keypad within one second. The same block must still be at the top.

| Key | Classification |
| --- | --- |
| 1 | In Character |
| 2 | Out of Character |
| 3 | Narration |
| 4 | Rules |
| 5 | Table Talk |
| 6 | Unclassified |

These commands use the normal [cascade rules](editing.md#cascade-edits-or-change-one-entry). Press **⌘Z** on macOS or **Ctrl+Z** on Linux and Windows to undo the whole cascade. Open the single-entry editor to change just one line.

## Find or replace dialogue

**Find** selects the live transcript search field. Use [structured filters and saved searches](search.md) to narrow dialogue, speakers, actors, tags, highlights and references without changing any entries. Type `?` alone to choose a keyword. Type a colon after a field such as `actor:` to see suggestions. Keep typing or use ↑ and ↓ to pick a suggestion and Enter to insert it. With no suggestion selected, **Enter** and **Shift+Enter** step through matches. **F3** and **Shift+F3** also work. Page and boundary keys scroll the transcript or the open Review Queue. Navigating the transcript this way turns off Follow live.

**Find and Replace** opens a separate dialog with a copy of the current query. It searches editable dialogue across the selected session or **All Sessions** in the current campaign, independently of the live filter. Matching is literal and ignores case unless you enable **Match case**. Check the before and after preview, then replace one occurrence or confirm **Replace All** for the displayed entry count. Binned entries and Foundry events are excluded. Each changed entry gets one text correction in JSONL, with bulk changes grouped by session for undo.

## Focus, menus and messages

Use **Tab** and **Shift+Tab** to move between controls. In a dialog these keys stay inside the dialog. Enter or Space activates a focused button.

**Messages** appear in a banner in the workspace, Review Queue or current dialog. Select **×** on the right to dismiss a message without closing the dialog or discarding your edits. Success notices clear automatically after about eight seconds unless **Keep notices visible** is on. Dismissing a warning leaves the underlying problem unchanged. For example, an edited generated note remains protected from overwrites.

Open a dropdown with a click, Enter, Space or an up/down arrow. You can also type directly on a focused dropdown. In an actor dropdown, type any part of a name to hide non-matches. Names beginning with the search text appear first. The filter stays active while the dropdown is open. Use **Backspace** to shorten it. Other dropdowns jump to a name when you type its first letters within 800 ms of each other. Press **Enter** to apply the highlighted option. Selecting an actor in the transcript returns focus to the workspace, so **Space** resumes or pauses playback. **Escape** cancels. Use arrows, Home, End or Page Up/Down for longer menus. In Sessions, Right and Left move between a finished session and its Bin action.

In [Export](library.md#export-transcripts-and-audio), press **Right** or **Enter** to open a submenu. Press **Left** or **Backspace** to go back one level, or **Escape** to close the menu.
