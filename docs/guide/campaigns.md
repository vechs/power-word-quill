# Campaigns, speakers and actors

Use one campaign per ongoing game. A **speaker** is the player at the microphone. An **actor** is the character they are playing in this scene.

## Create or edit a campaign

Use **Campaigns → New Campaign** and enter a campaign name. Leave **Discord server name** blank for in-person games, Craig imports or manual selection. You can add or clear it later in **Edit Campaign**. When a selected Discord window exposes a recognized server name, Power Word Quill selects its matching campaign. Pick the campaign manually when the server name is hidden or ambiguous. The selected campaign scopes the session picker, transcripts, actors and highlights.

Desktop remembers the session you select for each campaign on this device. When you reopen the campaign, PWQ checks that the session is still available before restoring it. Choose **All sessions** to clear the selection. Recording and playback never start automatically when restoring a session.

The desktop editor opens on **Characters**. **Virtual tabletop** manages the Foundry connection. **Transcription** contains the Obsidian vault and learned spellings. Switching sections preserves edits until you choose **Save campaign** or cancel.

For a linked campaign, **Members** opens campaign management in your browser. Workspace owners can also open workspace settings there. Check which workspace and campaign the browser has selected before making changes. The avatar menu offers **Campaign transfers** for incoming and pending transfers, even before you have a campaign of your own.

Use the pencil beside the campaign or **Settings → General → Edit campaign…** to update a campaign. Use the **Speaker** column to manage Discord display names. Check **GM** beside a speaker to designate the game master. Checking another speaker moves the selection. Uncheck the current GM to leave the role empty. Power Word Quill uses the list to match live speaking indicators and populate the speaker picker. Set a member’s **Default Actor** to fill in the actor when their Discord speech is transcribed.

When visible speakers overlap, desktop capture keeps the names together. If the longest speaking times tie, neither person is selected as dominant. A separately labelled speaker track keeps its own identity regardless of the screen.

The **GM** checkbox identifies a voice for transcription and the **GM Actor** picker. It never changes who owns a campaign on PWQ Server or who can run the game in Foundry. To give someone else the server campaign’s GM rights, [transfer the campaign](../server/collaboration.md#leave-a-campaign).

The optional **Level** field beside **Default Actor** accepts a whole number from 1 to 20. Leave it blank if the speaker has no character or the level is unknown. The value follows a speaker rename in the editor. Clearing the field or removing the speaker clears the level. It synchronises with the private roster when roster sync is enabled. It does not change a server account or assign a player to a speaker.

With a member list, automatic detection only assigns names from that list. Add one-time guests before the call as described below. Sharing a covered window can still provide frames with clipped labels or badges next to a speaking ring. If the name cannot be matched, the entry uses **Discord speaker** or is skipped under **Skip unidentified Discord audio**. Without a roster, macOS can use the name read from the screen directly.

[![Characters in Campaign settings with GM, Speaker, Default Actor, Level and identity controls](../images/campaign.png)](../images/campaign.png)

Open **Transcription** to review campaign-specific corrections. Expand **Learned spellings** to see the evidence for each suggestion.

[![The Transcription tab with the vault setting and expanded list of learned spellings](../images/campaign-spellings.png)](../images/campaign-spellings.png)

## Aliases and session guests

In **Edit campaign**, choose the user-tag icon between a speaker’s **Level** field and the remove button. Use **+** to add up to 16 aliases and Discord IDs combined for that speaker. Enter each name or ID in its own field. An exact alias beside a speaking ring resolves to the campaign speaker.

A fingerprint marks a Discord account ID when you enter 17–19 digits. Click the fingerprint to treat a numeric display name as an alias instead. The text icon restores ID detection for that number. Choose **Done** to return to the campaign draft, then **Save campaign**. Remove an entry with the minus button. You can also save a verified ID during [Craig import](library.md#import-a-craig-recording).

[![Discord aliases and IDs with separate icons for display names and numeric IDs](../images/campaign-aliases.png)](../images/campaign-aliases.png)

Aliases and IDs stay on this device by default. Campaign owners can separately [review and sync speaker identities](../server/desktop.md#private-sync-choices). The screen reader sees only names and cannot verify an account. Renaming a roster speaker carries these bindings along and keeps [updates to history optional](editing.md).

For someone visiting once, enter their display name under **Guests for the next Discord recording only** and save. Separate guests with commas. This list stays in memory until the next Discord recording starts or the app quits. Guests count as temporary roster members, so add the regular players first. A cancelled start or a microphone-only test leaves the list intact. Use [ignore settings](settings.md) to omit someone from attribution.

For an [imported recording](library.md#import-an-existing-recording), assign the isolated stream to an existing speaker, choose **Session guest** and enter a unique name, or choose **Skip track** to omit it entirely. An eligible visitor appears as **Session guest** in the speaker menus for that recording. Guest status alone never creates a roster entry, assigns a default actor or adds a suggestion to another session. To promote someone, select the original session, open the campaign pencil, choose **Add guest to roster** beside the name and save. The transcript retains the original searchable speaker label. Guest labels in the transcript are visible in ordinary exports. The private list used for promotion stays on this device.

## Switch the GM’s character

During recording, **GM Actor** appears beside **Review Queue** if the campaign has a designated GM. Pick a character before the GM starts speaking. For example, select **Captain Lark** for the harbour scene, then choose **GM** when the narrator returns.

[GM Actor beside Review with Captain Lark selected during live capture (archived 0.6.6 view)](https://github.com/vechs/power-word-quill/blob/a55b253b249b16adca64dc5d656671114303d1af/docs/images/gm-actor.png)

- **GM** stays at the top. The rest of the menu lists the live session’s **Current Actors** alphabetically, even if you’re reading an older session. Type to filter, then press Enter to select.
- The selection applies to new speech attributed to the designated GM. Other speakers keep their own defaults. If you are the GM and your local microphone is labelled **You**, designate **You** as GM in the campaign. Power Word Quill cannot infer your Discord name from the microphone alone.
- Use **×** to clear the override. Ordinary attribution resumes, including any applicable default actor. Dismissing the selected character from the cast clears the override too.
- The selection survives a recording pause and resets for the next session. Earlier lines keep the actor in effect when speech began, even if Whisper finishes later. [Edit a line](editing.md) to correct an earlier assignment.

## Keep a session cast

**Actors** has two lists. **Current Actors** is the cast of a single session. A new session inherits the previous session’s cast. Remove an actor here to take them out of the scene. In **All Actors**, the **+** adds an actor. Click the folder icon beside it to name a new group and press **Enter** to create it. Assign actors to groups and use **Import** to bring someone into the selected session. Current cast members are hidden from the groups and Ungrouped until you dismiss them from the cast. They return to their previous group. **All sessions** shows the full catalogue. Removing a mistaken actor from All Actors removes them from session casts while preserving past dialogue and configured member defaults.

Double-click an actor’s name or click the pencil in either list. Enter a unique name and press **Enter** or click **Save**. This updates the campaign catalogue, groups, session casts, matching speaker defaults and the active GM selection. To rename a speaker, edit their existing **Speaker** field in Campaign Settings and save. The GM designation and default actor follow that row.

When either rename matches previous transcript labels, a second dialog shows the count across the campaign. **Keep earlier labels** preserves the name as recorded. **Update labels** appends corrections for matching assignments, ignoring case. This leaves dialogue, binned entries, Foundry events and playback positions alone. For example, rename “Tavern Keeper” to “Nostrodamus” and check the count before updating. If several unrelated characters shared that label, keep earlier labels and edit just the relevant lines.

Use the magnifying glass to [filter the transcript](search.md) by actor. In **All Actors**, the stacked layers with a plus sign open the group picker. Choose **Ungrouped** to clear an assignment. Select a session to make **Import** available.

Click **Current Actors**, any group name, or **Ungrouped** to collapse or expand just that list. Counts stay visible when collapsed. Import keeps the actor in the catalogue. Moving an actor between groups or removing them from the cast closes the gap immediately.

Transcript actor dropdowns combine the campaign’s **Default Actors** with **Current Actors** for that entry’s session, even in **All sessions**, the Review Queue and Rewhisper. Each name appears once. Multi-Select offers the defaults plus actors shared by every selected session. To add another choice, import the actor into the session from **All Actors**. You can [search these lists separately](search.md#check-names-against-lists). **No actor** clears an assignment. An earlier assignment stays visible if the actor has since left the cast.

[![Actors beside the selected session and the current cast](../images/actors.png)](../images/actors.png)

[Correct an assignment](editing.md) · [Link a vault](../assistant/obsidian.md) · [Register Foundry](../foundry/pairing.md)

## Choose the library location

In **Settings → General → Transcript folder**, use **Choose folder…** or enter an absolute path. **Save changes** moves the campaign folders. Cancel leaves them in place. The default is a `Transcripts` folder inside your system’s Documents directory, usually `~/Documents/Transcripts` on macOS. The app stores each campaign under its own folder. Public JSONL files are directly inside the campaign folder. Recordings and private archive data are in its `.callnotes` subfolder.

Legacy transcripts, recordings, binned entries, highlights and actors are copied into **Imported sessions**. The Discord server field starts empty. Fill it in to enable automatic matching on this device. PWQ Server, browser and mobile campaigns need no Discord server name. Existing campaigns keep their names and settings. The legacy source folders are retained as a migration backup. Discord window frames are processed in memory. The built app can transcribe offline.
