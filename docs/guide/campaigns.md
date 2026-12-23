# Campaigns, speakers and actors

Use one campaign per ongoing game. A **speaker** is the player at the microphone. An **actor** is the character they are playing in this scene.

## Create or edit a campaign

Use **Campaigns → New Campaign** to enter the campaign name and Discord server name. When a selected Discord window exposes a recognized server name, Power Word Quill selects its matching campaign. Pick the campaign manually when the server name is hidden or ambiguous. The selected campaign scopes the session picker, transcripts, actors and highlights.

Use the pencil beside the campaign or **Settings → General → Edit campaign…** to update a campaign. Use the **Speaker** column to manage Discord display names. Check **GM** beside a speaker to designate the game master. Checking another speaker moves the selection. Uncheck the current GM to leave the role empty. Power Word Quill uses the list to match live speaking indicators and populate the speaker picker. Set a member’s **Default Actor** to fill in the actor when their Discord speech is transcribed.

With a member list, automatic detection only assigns names from that list. Add guests before the call. Sharing a covered window can still provide frames with clipped labels or badges next to a speaking ring. If the name cannot be matched, the entry uses **Discord speaker** or is skipped under **Skip unidentified Discord audio**. Without a roster, macOS can use the name read from the screen directly.

[![Campaign settings. Robin is marked as GM. Five other speakers have default characters.](../images/campaign.png)](../images/campaign.png)

## Switch the GM’s character

During recording, **GM Actor** appears beside **Review Queue** if the campaign has a designated GM. Pick a character before the GM starts speaking. For example, select **Captain Lark** for the harbour scene, then choose **GM** when the narrator returns.

[![GM Actor beside Review Queue with Captain Lark selected and GM pinned above the cast](../images/gm-actor.png)](../images/gm-actor.png)

- **GM** stays at the top. The rest of the menu lists the live session’s **Current Actors** alphabetically, even if you’re reading an older session. Type to filter, then press Enter to select.
- The selection applies to new speech attributed to the designated GM. Other speakers keep their own defaults. If you are the GM and your local microphone is labelled **You**, designate **You** as GM in the campaign. Power Word Quill cannot infer your Discord name from the microphone alone.
- Use **×** to clear the override. Ordinary attribution resumes, including any applicable default actor. Dismissing the selected character from the cast clears the override too.
- The selection survives a recording pause and resets for the next session. Earlier lines keep the actor in effect when speech began, even if Whisper finishes later. [Edit a line](editing.md) to correct an earlier assignment.

## Keep a session cast

**Actors** has two lists. **Current Actors** is the cast of a single session. A new session inherits the previous session’s cast. Remove an actor here to take them out of the scene. In **All Actors**, the **+** adds an actor. Click the folder icon beside it to name a new group and press **Enter** to create it. Assign actors to groups and use **Import** to bring someone into the selected session. Current cast members are hidden from the groups and Ungrouped until you dismiss them from the cast. They return to their previous group. **All sessions** shows the full catalogue. Removing a mistaken actor from All Actors removes them from session casts while preserving past dialogue and configured member defaults.

Click **Current Actors**, any group name, or **Ungrouped** to collapse or expand just that list. Counts stay visible when collapsed. Import keeps the actor in the catalogue. Moving an actor between groups or removing them from the cast closes the gap immediately.

Transcript actor dropdowns show only **Current Actors** for that entry’s session, even in **All sessions** and the Review Queue. To add a missing choice, select its session and import the actor from **All Actors**. Multi-Select offers actors shared by every selected session. **No actor** clears an assignment. An earlier assignment stays visible if the actor has since left the cast.

[![Actors. The five current characters stay separate from the harbour crew and guild catalogue.](../images/actors.png)](../images/actors.png)

[Correct an assignment](editing.md) · [Link a vault](../assistant/obsidian.md) · [Register Foundry](../foundry/pairing.md)

## Choose the library location

In **Settings → General → Transcript folder**, use **Choose folder…** or enter an absolute path. **Save changes** moves the campaign folders. Cancel leaves them in place. The default is a `Transcripts` folder inside your system’s Documents directory, usually `~/Documents/Transcripts` on macOS. The app stores each campaign under its own folder. Public JSONL files are directly inside the campaign folder. Recordings and private archive data are in its `.callnotes` subfolder.

Legacy transcripts, recordings, binned entries, highlights and actors are copied into **Imported sessions**. The dash in the server field leaves automatic matching off. Set your own server in Campaign Settings to enable it. Existing campaigns keep their names and settings. The legacy source folders are retained as a migration backup. Discord window frames are processed in memory. The built app can transcribe offline.
