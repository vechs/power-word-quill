# Read a shared session

A PWQ Server workspace contains the sessions published to it. Your desktop can be offline once publication finishes. Local Sync still connects directly to your paired desktop.

Your [campaign access](collaboration.md#choose-session-access) determines which sessions and track names appear. For a browser-only session, open the server in a browser and choose **Sessions** or, in the classic interface, **Transcript** or **Audio**. **Open editor** and device downloads require permission to copy the transcript. A campaign with no shared sessions can still appear as **Notebook** in the server browser.

On phones, the hybrid browser opens a continuous transcript. Scroll up or down to bring more dialogue into view. PWQ keeps a small window of rows on screen and searches the whole authorised transcript. Use **Previous** or **Show more** at an edge if scrolling is unavailable. Wider browser windows retain page controls.

In the classic phone layout, open **Sessions** above the transcript to search or switch sessions. Choosing a session closes the list. Press Escape from the empty search box to close it without changing the session. Wider windows keep the list beside the transcript. The classic demo has a single session.

## Change campaigns and check your connection

In the signed-in browser, choose the campaign name to switch campaigns. Select the cloud to check the workspace, role and session count or refresh. The browser needs a connection to publish.

The cloud shows the selected campaign's connection. **Sync paused** means you chose to stop transfers. **Offline** means there is no connection. Down and up arrows show requests in progress on desktop and in the browser. Android reports downloads while opening a session. Read the icon's accessible label or hover over it to check the current state. Wait for confirmation before leaving an edit.

[![Workspace selected as the source in Knowledge transfer for the Coast campaign](../images/server-workspace.png)](../images/server-workspace.png)

### Correct dialogue while disconnected

The campaign cloud button shows active requests by resource and direction. Counts refer to requests, not completed uploads. In an open transcript, choose **Review changes** here to compare a saved offline draft once you have resumed sync.

Open a completed session you can copy and edit, then choose **Work offline** on the cloud button. PWQ remembers the pause for this campaign. Save speech corrections while the transcript is open. Wait for the browser to confirm storage before closing the tab. Only encrypted correction drafts persist in the browser. Reopening the transcript requires a connection. Clearing site data or signing out can remove unpublished work.

Select **Resume sync** and open **Review changes**. Choose the values to keep for each conflict and acknowledge rows that have disappeared or become read-only. **Save to server** submits the reviewed changes against the latest authorised revision. Reconnecting alone does not publish anything.

In the browser, the pencil opens campaign settings for administrators and a book opens campaign details for members. On phones the three buttons sit beside the PWQ logo. Open the menu to the left of the logo for Home, Foundry, Audio, Jobs and workspace navigation, subject to your session permissions. Sessions, Notebook and Knowledge keep their positions on phones. Secondary pages show their own title and are marked in the menu. With audio-only access, Audio takes the Sessions position. The appearance switch sits beside your avatar.

## Search and review from Home

In the signed-in browser, open **Home** for the current campaign. The **Inbox** appears when a workspace invitation, pending offline corrections, unread replies, mentions or proposed edits to your writing need attention. Open a thread to read it or review a proposal before accepting it. Opening Home leaves your read position unchanged.

Use **Mentions** to jump to the oldest unread mention in a thread, even if dozens of replies precede it. **Discussion** counts all unread comments, including mentions, and starts at the oldest unread message. **Proposals** shows suggested changes to your own writing. Choose **Browser drafts** to recover offline corrections or your saved private Notebook and Knowledge drafts. The inbox lists titles only and checks your current access before opening the editor. Signing out clears browser drafts. Choose **All** to include invitations. Only filters with results are shown. Use **Refresh** to check for new activity.

Choose **Search** to find session titles and words in visible Notebook and Knowledge entries, including tags and image descriptions. The same query searches dialogue on the server using transcript filters. Choose a result to open the document or jump to the line. **Clear** returns to recent activity. Search excludes device-only notes, secret blocks, discussion bodies and other campaigns. **Refresh** reloads the campaign and clears the search.

## Notebook and Knowledge in the browser

On a phone, select a Notebook title to read it and choose **All notes** to return. The second line shows where the note lives and who can read it. In the editor, choose **Override** to change an inherited audience. **Preview as** lets you check a campaign member's view. New or edited secret blocks stay hidden until saved and explicitly revealed. Use **Details, images and links** for sources, categories and attachments.

Before confirming a new audience, check who gains, keeps or loses access. PWQ uses the roster loaded for this campaign and lists every individually selected account. It summarises large groups and warns if the roster is unavailable. Campaign and GM audiences follow membership changes after publication. If the draft or the known reader list changes, review it again.

Changing the audience clears comments and reactions and resets copying permission. Reordering the same readers preserves these settings. Unchanged, previously revealed blocks and attached images stay visible to the new audience. Hide sensitive blocks before sharing more widely.

### Link a saved browser note to Only Me

In **Notebook**, open a private note saved in this browser. Choose **Link private copy**, then **New Only Me note** or a plain Only Me note you already own in this campaign. Check the server document ID and revision, particularly when two notes have the same title. Choose **Use browser** or **Use server** for each difference, then **Confirm both copies**. Only the title and body move. Tags, links, sources, attachments, secret blocks and discussions stay with their originals. Any information typed directly into the body goes with it.

Use a full sign-in with write and copy access. Only plain server notes without sources, images, tags, relationships, secrets or pending proposals qualify. Notes with inline image markers cannot be linked. **Use server** requires the server document to permit copying. If that option is disabled, close the review to keep the server wording unchanged.

Choose **Review private copy** after editing. PWQ compares each field with the last confirmed version and shows which side changed. Nothing publishes automatically. **Unlink private copy** keeps both documents. The browser remembers the link alongside the saved note. Clearing site data can remove both the link and the browser copy.

For a new Only Me note, the browser reserves its destination on the private note before sending. If interrupted, refresh Notebook and choose **Review private copy**. Check the two versions, then confirm. If the note reached the server, PWQ compares the same document even if another note has an identical title. If it never arrived, confirming again uses the reserved ID. A removed or inaccessible destination cannot be overwritten by a retry.

Reopening never sends a change. **Unlink private copy** discards the reservation and leaves any published copy intact. Check for an existing copy before unlinking, clearing browser data or switching browsers, since a fresh link can create a separate document.

### Drafts and reading views

When editing your own existing **Only Me** note or Knowledge entry with copy access, choose **Save text offline** to keep the original and edited title and body in encrypted browser storage. Save each document separately. The server copy stays unchanged.

After reconnecting, open the campaign cloud button from **Notebook** or the **Knowledge** journal. **Browser drafts** lists the current titles of eligible documents in that view. Select a title and confirm **Restore text** to stage your changes in the editor. If the server revision changed or you have already made different edits, compare the draft with the editor. Editing a selected field clears that choice. When both sides edited a field, the original appears too, if saved. Select **Use draft** beside each field to replace. Check the selected fields and confirm **Stage choices**. Other fields keep their current values. Save to the server separately. **Discard browser draft** removes the local text. Signing out clears drafts. Images, secret blocks and metadata are excluded.

Closing the editor keeps one unfinished Notebook or campaign Knowledge draft in memory in this tab. Choose **Resume draft** in the same campaign and session. Closing a different draft replaces it. A changed role or document version prevents resuming. Reloading, changing campaigns or signing out can discard it. Choose **Discard draft** to close without keeping the current work.

- **Journal** puts the article first on phones. Toggle **Collections**, **Sources** or **Discussion** above it.
- **Board** shows counts in the column picker. Choose a lane to focus it or **All columns** to return. On phones, use **Detailed cards** to see covers and excerpts.
- **Graph** offers a directional list under **List**. Narrow screens use the list automatically. Choose **Details** for sources and relationship options. When your private links have types, choose **Relationships** and a type such as **Owns** or **Depends on**. The type and direction apply to Layers and Find path as well. **Link** selects ordinary links. **All** clears the type filter.
- **Timeline** distinguishes in-world dates from recording dates. Open **Filters** to narrow the dates or compare two linked entries. **Clear filters** keeps your chosen clock.
- **Transfer** keeps personal, workspace and campaign libraries separate. Preview the destination and its audience before promotion. The previous copy count covers your own promotions of that source into this destination. Each promotion creates another linked copy.

## Android

1. In the Android prototype open the left drawer and choose **PWQ Server → Connect to server**.
2. Select the cloud destination or **Self-hosted**. Use the origin of a trusted HTTPS server. The phone requires a trusted public certificate and rejects redirects.
3. [Sign in](signin.md) using a username and password, a linked browser identity or a device token.
4. Choose one workspace, then a campaign and session. Open each session you want to keep available offline.

When connected to a server campaign as its owner, tap the pencil beside the cloud. Select a character level from 1 to 20 or choose **Not set**, then **Save**. If the level changed elsewhere, refresh to check the current value before editing again. The pencil disappears while offline, when sync is paused or when using Local Sync. Use the browser for invitations and character assignments. Open the left drawer for **Settings**.

The phone reads transcripts, actors, highlights and reference titles. Long-pressing a highlight sets a colour on this phone only. Recording remains on the desktop.

### Campaign intelligence on Android

On a completed server session, select **Review session** and tap the star beside **Filters**. This needs a connection and permission to read, copy and edit the transcript. It is unavailable for Local Sync and offline copies. The initial view retrieves your previous runs without sending a new request to a model.

Use the [same review options as desktop](desktop.md#review-a-server-session). Choose the processing destination, deselect unwanted classifications and tap **Review session**. To ask a question instead, tap **Ask a question**, enter your question and then tap **Send question**. Turn on **Include other sessions** for permitted earlier dialogue.

Keep a queued or running review selected to check progress automatically every five seconds. Checks pause during edits and stop on completion, loss of access or closure. Tap the circular arrow for a manual refresh. Open a result and use the arrows to review one proposal at a time. Tap a matching timestamp to check its source. Tap the title or text pencil to adjust a pending suggestion. The check mark saves the displayed version as private Knowledge on the server. A manual refresh, leaving the review or switching devices discards edits you haven’t approved. The cross rejects the suggestion. Closing the panel leaves the server job running. The phone keeps no offline copy of the proposals.

### Correct a server transcript

Use [Review session](../guide/local-sync.md#review-session-on-android) to search dialogue and narrow the list by speaker, actor, classification, highlights or available audio source before editing. The phone applies these filters locally. Both views respect the current editing permissions and keep Foundry events read-only.

Open a completed session while connected. If your campaign role allows edits, tap the pencil next to a speech row. Change the speaker, actor, dialogue or classification. Clear the actor field to remove the assignment. Confirming a text field only changes the private draft in memory. **Save to server** sends the four fields for that line. The server checks your access and the session version again. Other readers see the published change after refresh. The desktop archive still requires a separate review.

If another edit arrives first, your draft stays private. Once the latest editable version loads, choose **Compare**. Each changed field starts on **Server copy**. Choose **Private draft** for the fields to carry over. **Apply selected** stages another draft, then **Save to server** publishes it. **Back** leaves the original draft alone. If the session changes again, compare the updated version before choosing fields again.

This also works for the text and colour of an existing highlight. The comparison always starts from the server swatch, even if this phone displays another colour. The app never retries a new highlight automatically. If **Compare** is unavailable, check access and reopen the current row before retrying. Deleted, moved or ambiguous highlights cannot be restored from the sheet.

Open the completed session online first so Android can check access and save the permitted rows. Use the cloud button to choose **Work offline** for this campaign. Choose **Save private copy** to keep an encrypted speech correction across restarts. The saved copy is a draft. Resume sync, compare with the current server text and select the fields to apply before choosing **Save to server**. Access changes can remove drafts. Unsaved editor fields can disappear when changing accounts, switching sessions or closing the app. Foundry events, live sessions and Local Sync remain read-only.

Android downloads sessions only where your campaign access allows both transcript reading and copying. For view-only access, use the browser. The campaign owner can change [permissions](api.md) there. An edit grant and audio access are independent. If permissions change during playback, the next catalogue refresh closes the player and refreshes the available controls.

### Play shared audio

With a completed session open and the server connected, tap **Audio**. Choose a track, press **Play** and drag the position slider to seek. The track list shows only [recordings published to that session](media.md) that you can play. If no tracks are available, the transcript can still be read. Android needs a compatible audio decoder. For older recordings, a WAV copy is a good choice.

To compare speakers from a [microphone room](media.md#microphone-rooms), seek to a passage and select another take with the same room number. The player pauses at approximately the same point. Press **Play** to listen. If the new take ends earlier, Android explains why it returned to the start. Switching to a different room or a recording without a shared clock starts at zero. Room numbers identify the tracks you can access while this player is open.

Audio streams on demand. The player closes when you leave the app. A replaced track, lost access or interrupted connection can stop playback. Reopen **Audio** to get the current tracks. The phone saves no recording for offline use. Local Sync continues to share text only.

### Knowledge and offline access

To add a highlight to an entire speech line, open the pencil and choose **+ Highlight** before changing the line. Tap the note to change its text, pick a numbered swatch or the theme and choose **Save to server**. To edit an existing highlight, hold it and choose **Edit entry · Server copy**. Both actions require edit access to a completed, connected session.

The first colour grid always changes this phone only, even offline. Once reconnected, hold the highlight to compare your colour with the current server copy. Choose **Use server colour** to discard your override or open the server copy and explicitly select and save a colour there. Saving to the server leaves phone overrides intact. A stale version cannot overwrite newer edits. Reopen the latest highlight to reconcile changes.

Open **Knowledge** in a server campaign to read the notes and claims shared with you. Tap a reaction, add a comment or reply to a comment if your role permits. Shared discussions require a connection. When access or a version changes, reopen the entry before trying again.

To notify one member, tap **Mention**, pick a name and then choose **Comment** or **Reply**. Check the recipient in the editor. Tap **×** beside a selection to clear it before writing. A mention cannot grant read access. The server sends alerts only to authorised readers.

Choose **Follow discussion** for updates on new comments or **Unfollow** to stop. Viewers can manage their own alerts even when they cannot post. Tap **Unread** in Journal to filter entries with alerts. Open an entry and choose a numbered **Comment** or **@You** to jump to it. **Mark read through** clears alerts up to the indicated comment for your account. Opening an alert leaves it unread.

Open a shared Notebook note or handout to see the secret blocks available to you. As the author who owns the campaign, choose **Reveal** or **Hide** on a block and confirm the change. Revealing a block makes it visible to readers of that document. Hiding it again cannot retract anything a reader has already seen. Android keeps these blocks out of private copies, link suggestions, search and exports.

As campaign owner, use **Add secret block** when sharing a new Notebook copy or editing your own server note or handout. Choose **Edit** or **Remove** on a block. **Undo** next to **Add secret block** resets all unsaved secret edits. Each block accepts plain text up to 16 KiB. A note can have up to 32 blocks. Review the visibility labels before saving. New and changed secrets start hidden, even when editing a previously revealed block. Use **Reveal** separately after saving.

To keep an **Only Me** note on the server, open a saved private entry in the connected server campaign and choose **Link private copy**. Check your account, workspace, campaign and the complete title and body. Select **Create Only Me copy** on the last page. The phone keeps its original entry. Categories, dates, sources, links, attachments, private replies and reactions stay on the phone. Anything typed into the text itself goes to the server. Remove embedded wiki links or local file references first.

After editing the phone entry, choose **Review private copy**, check the revision and confirm **Update Only Me copy**. Each update requires confirmation. If the server note has a newer revision, **Review private copy** opens a comparison when both your campaign access and the note’s permissions allow copying. Newly linked notes have cloning off by default. Keep the note private when enabling cloning.

Check which title and body changed on the phone, on the server or in both places. **Keep phone** is selected initially for each field. Choose **Use server** only for fields you want to replace and confirm **Save on phone**. PWQ rechecks permission and the exact revision online before saving. The server note stays unchanged. Sending any remaining phone edits is a separate review. If the server note has attachments, tags, links or pending edits, review it on the server instead. PWQ blocks replacement and never matches entries by title. Deleting the phone entry leaves its server note in place.

Create a private entry and choose **Share** to review its title, text, status and audience. **Only me** is the default. Choose **Share copy** to publish a separate snapshot. Private links, dates and discussion remain on the phone. Transcript citations are off by default. Covers stay private by default. Text you inserted into the body is included. Further local edits do not update the published copy.

To cite one source in a new server copy, open the completed server session you linked in your private entry. Choose **Share** from that entry and tap **Link source** beside the relevant passage. Check the current speaker, timestamp and text before sharing. Only the session ID, line ID and reviewed revision are sent as a citation. Linking a highlight cites its speech line. The phone’s annotation stays private. Use **Remove source** to leave the citation out or select another line. If the session changes, review the new version first. The server checks each reader’s transcript access before showing the link.

For a Notebook note, **Include cover** adds its PNG to the reviewed copy. Editors and owners can turn on **Handout** before publishing. Readers can tap **View image** on a shared note or handout to fetch an image for that exact version. In addition to the cover, a document can have up to four illustrations. Each shows its description before download. The reader displays each illustration once, at the first matching `![[image:<uuid>]]` line or at the end of the last page if unplaced. Images stay out of offline downloads and transfers. The server accepts static PNGs up to 512 KiB and 2048 × 2048. Android resizes new cover selections and strips file metadata.

While reviewing a new Notebook copy or editing an existing note or handout, tap **Add inline PNG** and choose a file. Give it an **Image description** of up to 240 UTF-8 bytes. The preview numbers each paragraph, skips blank lines and shows image descriptions in place of markers. Choose **Place after paragraph** and enter the number from the preview. Clear the position to leave the illustration at the end. All readers of the document can see every image, regardless of where you place it. Avoid including secret information in images or descriptions.

The system picker pauses PWQ. The phone keeps the pending changes in memory and checks access again before showing the editor. A lost permission or changed version discards the old draft. Use an updated PWQ Server for illustrated publications. Older servers cannot accept the new upload route.

To revise a shared Notebook note or handout you authored, open the **server copy** and choose **Edit entry**. Edit the title, text or audience. Use **Choose image** to replace the attachment, or **Remove image** to remove it. If there are more than ten potential recipients, tap **Campaign members** to search by name. Selections persist across pages and searches. Check the full list of selected members before tapping **Save to server**. For matching display names compare account IDs. The source citation, tags, links and existing secret visibility stay with the document. A new audience can read the body, images and any revealed blocks. Changing the audience or the set of selected members deletes the discussion. Check **Gain access**, **Lose access** and **Keep access** before tapping **Confirm and clear discussion**. A roster change or going offline clears that confirmation. Editing text or reordering the same members preserves comments and reactions. Stale versions, missing citations and permission changes can prevent a save. See [Knowledge on Android](../guide/knowledge.md#knowledge-on-android).

### Suggest changes and review history on Android

Open the **server copy** of a Notebook note, handout or Knowledge entry. A viewer cannot review edits. Private entries stay outside this workflow.

- **Suggest changes** opens someone else’s title and Markdown body. Edit either field and tap **Send to author**. This sends only changed fields. Reopen the suggestion to check it or choose **Withdraw** and confirm.
- As the author, open **Review & history**. Choose a contributor or an earlier version. Removed words have a line through them and additions are underlined. Long comparisons open near the first change. Use **Previous** and **Next** to read the rest.
- **Use this change** selects the entire title or body independently. **Apply selected** accepts those fields. **Restore** publishes the selected older fields as a new version. Review the choices and confirm. Publishing clears outstanding suggestions on the old version. To reject just one suggestion, select neither field and confirm **Reject**.
- To publish two compatible suggestions together, tick the circles next to both contributors and choose **Compare together**. Review their combined changes, then choose **Publish together** and confirm. Both contributors receive credit. If their edits overlap or disagree on the title, review each suggestion separately.

On a shared entry, **Review together** opts you into a temporary count of other reviewers. Contributors see a number, without a list of names. Reading or proposing changes does not join the count automatically. Choose **Leave review count**, close the review or put the app in the background to leave. After a lost connection the server can take up to 45 seconds to remove you.

Review needs an active connection. Suggestions and history are not stored in the phone’s offline journal. If the note or your access changes, reopen the latest server copy. An interrupted write can reach the server, so check the current version before submitting again.

While the app is in the foreground it checks the catalogue when the server reports a change. If the proxy cannot forward WebSockets, the reader polls instead. It downloads the open transcript when its version changes. Each response is limited to 64 MiB.

The server token, catalogue, opened sessions and local colour choices are encrypted in private app storage with a key protected by Android Keystore. Switching to **Local Sync** retains these downloads and switching back retains the desktop pairing. To change workspaces or remove the local copy, use **PWQ Server → Sign out and clear downloads**. Sign-out also requests server revocation, which signs out desktops approved by this phone. If offline, revoke the device in the browser. A phone that is offline can still read saved sessions. A server access denial on refresh clears the local server account and downloads.

Sign-out clears server downloads. Private entries stay encrypted on the phone, scoped to that server, account, workspace and campaign. Return to the same campaign with the same account to reopen them.

[See the mobile layout](../guide/phone.md#read-in-a-phone-browser) for continuous scrolling, waveform selection and compact Knowledge views.

## Browser playback

[![Two markers around a short passage in the hybrid desktop browser player](../images/browser-waveform.png)](../images/browser-waveform.png)

The Sessions player distinguishes an available track from loading or sustained buffering. Brief waits while you drag the seek bar leave the slider in place.

In **Transcript**, select a playable timestamp to start at the saved recording position. PWQ requests audio only after a playback command. It uses the matching microphone or speaker track, with a mixed recording as a fallback. A timestamp needs a saved recording offset and access to audio. Use **Audio** to choose a track directly.

In the hybrid portal, open **Sessions**. The player above the dialogue lists authorised recordings. The **Selected** mark shows which track the player controls, even before playback starts. Opening the list does not load audio. Press **Play** to hear the mixed track when available, or choose a different track to start it from the beginning. Adjust the volume or speed, mute, or use **Jump to playback position** to find the corresponding dialogue. **Audio** in the session toolbar opens recordings, uploads and microphone rooms according to your access. On a narrow screen it appears under **More session actions**. Use **Restart** to play from the beginning, or the skip buttons to move by your preferred interval. Browsers with media element capture and Web Audio support can show a live waveform during playback.

For a precise excerpt, expand the hybrid player. On a phone, start a long PCM WAV recording to see 30 seconds at a time. Swipe the waveform to browse, tap to seek or drag the slider to cross the entire recording. At the start of the passage, tap **Set selection start**. Then tap **Set selection end**. Each bracket shows the time you chose. Choose **Adjust selection** (pencil) to move either boundary in 0.1-second steps. The other end stays fixed. A disabled step would cross the other boundary or leave the recording. Use **Play selection** to check the result. Changing tracks clears the selection. Export and worker actions still require their own permissions.

In the classic browser interface, use the play button to pause or resume, drag the seek bar to move, or use the arrow keys while the bar has focus. The minus and plus buttons adjust speed from 0.25× to 8×. Select the speed itself to return to 1×. The speaker button mutes playback. The browser editor and exported HTML transcripts with audio use the same controls.

Confirmation dialogs open inside the app. Cancel or press Escape to return to your draft. The browser may still ask for microphone access when recording or warn you before leaving a tab with unsaved changes.

**Foundry** lists the events recorded in the selected transcript with its last server update when available. Choose **Open in transcript** to see the surrounding dialogue. Choose **Library and live events** for approved browser access to the relay. After approval, switch between **Library** and **Live events** in the Foundry workspace. Use **Close** in the top bar to disconnect and clear the open documents and events.

Open **Library** to browse the current world or its authorised **Compendiums**. Page controls and the table of contents sit beside a journal on wide screens and above it on a phone. In a journal with at least three visible pages, enter a number under **Go to page** and select **Go**. World page numbers follow the visible order in the current batch. A compendium with a large journal can load just the requested page.

**Related documents** lists links and backlinks in the current authorised directory, including related scenes where the relay supplies links. Opening one requests a fresh read. A permission change clears the directory and the open page. Scene map images and pins require a live GM connection in the desktop app.

Campaign GMs can open **Campaign wizard** to prepare and copy drafts without connecting to an active world. A Pathfinder draft requires an approved relay, HTTPS and a separate GM review before a Foundry creation. Review any cited sources before copying or sending. If no review destination is available, check **Campaign settings → Virtual tabletop**, then refresh the draft list. 5e drafts stay in PWQ.

## Change a turn or export a session

Find in a session and **Search campaign** both support keyboard suggestions. Type `?` to see the filters available at each scope. Choose **Back to results** to reopen the last campaign query while access and revisions are unchanged. Opening another result in the same session preserves playback. Switching sessions closes the previous recording.

On a phone, open the magnifying glass for Find and the three dots for session tools, export or additional row actions. **Edit** starts on **This entry**. Choose **From here** or **Whole turn** before editing a repeated label. The preview counts entries hidden by search and shows examples. A marker starts a new turn.

In the classic signed-in transcript, the pencil (**Edit**) changes just one row. For repeated labels, choose **Cascade…** on the first row you want to change. Select the speaker, actor or classification field and check the count and time range. The change follows the current speaker and actor until either changes or a Foundry event intervenes. It includes rows hidden by search. For a speaker change, **Whole turn** also includes earlier rows in the same turn. Confirming publishes one revision.

**Undo cascade** restores each original label from the last batch while this browser retains the same session revision. Another edit, a change of access, a reload or signing out can invalidate this in-memory action.

The hybrid browser shows your current editing, copying and audio restrictions in **Session tools**. While a playback request is pending, select **Cancel** to leave the current recording unchanged. A slow connection can show **Buffering…** in the browser or Android player. In the browser, exporting a marked passage requires copy and audio access and a PCM WAV recording. Select up to 16 MiB of audio per clip. A higher sample rate or more channels shortens the available clip duration.

With permission to copy the session, choose **Export** for the complete transcript as plain text, Markdown, printable HTML, CSV, SRT or WebVTT. Open the self-contained HTML file to search with your browser or print to PDF. The file includes no audio, notes or highlights. The preview counts included and omitted entries for the chosen format. Both subtitle formats use recording offsets and skip untimed or empty lines. A session with no valid cues still supports document downloads. A cue with no duration lasts two seconds. Search filters do not limit the export. Check for private material before sharing a file.

## Draft Knowledge from selected dialogue

For a full review or a question, open [**Transcript → Campaign intelligence**](intelligence.md). PWQ divides the selected dialogue into requests automatically and keeps your review history across devices.

For a single prompt, use the magnifying glass (**Review a range**) beside **Campaign intelligence** in a completed session. This requires editor or owner access, transcript editing and copying, and a registered workspace language model worker.

1. Choose **Session recap**, **Clues and quests** or **Knowledge** and a category. Owners also have **GM preparation**. Open **Classification** to exclude dialogue such as **Rules** or **Table Talk**. All six classifications start enabled, including **Unclassified**. Searching by dialogue, speaker or actor further limits the evidence.
2. Check the numbered preview. When the matches exceed 128 lines or the 128 KiB prompt limit, choose one time range for this request. Each range produces its own draft. Changing a filter recalculates the ranges. A line too large to fit by itself cannot be sent.
3. Expand **Prompt sent to the worker** to inspect the exact request. It includes the selected dialogue, speaker and actor labels, classifications and revision. It excludes annotations, documents, Foundry events and audio. Check for sensitive information in the dialogue itself.
4. Confirm sending to the worker. Keep the dialog open to receive the result automatically. Use the circular arrow (**Check jobs**) to check your receipt immediately. Closing the dialog drops the selection. The worker can continue and you can still read its output in **Jobs**.
5. Compare every claim with its numbered lines and correct any invented details or citations. Edit the title, category and draft, choose one primary transcript link and confirm **Save material**. PWQ creates an unverified Knowledge entry visible only to you, with numbered source links separate from the draft. Only readers with copy access to that transcript can see the links. Sharing and confirmation are separate decisions.

If the session changes, start again from the latest transcript. The browser never applies worker proposals automatically.

## Browser editor

Sign in to the server, open a session and choose **Open editor** in the same tab. The editor uses your tab's sign-in. The URL identifies a workspace, campaign and session. Sharing it does not grant access.

For browser fonts and keyboard navigation through speaker headings, timestamps and edit controls, enable [Text view](../development/browser.md#read-with-browser-controls). This uses the same session and search results as the canvas.

Edit the dialogue, speaker, actor or classification in a speech row and choose **Save**. This stages the correction in the tab. **Save to server** submits the staged changes against the version you opened. You need permission to edit that session. Foundry events are read-only.

**Save copy** downloads the current transcript as a local JSONL file. It does not update the server or the original desktop archive. The **Unsaved changes** indicator stays visible until you publish or revert your edits. Closing an edited row without saving asks for confirmation. Your browser may also warn before navigating away. Save a copy before leaving the tab, especially on mobile. Drafts live in memory only.

Use **↻ Refresh** to read the latest authorised transcript and refresh available tracks. If you have a pending draft, PWQ asks before replacing it. Cancelling or losing the connection during refresh keeps your draft open. If the first load failed, the same button offers **Retry**. Refresh never sends changes.

The **Offline** indicator reflects your browser’s network status. Your local server may still be reachable. PWQ does not publish or refresh automatically when the connection returns. Keep the tab open or use **Save copy** before leaving.

**Save unconfirmed** means the connection failed before PWQ could confirm the outcome. The server may already have accepted your edits. Once connected, choose **Save to server** again. Retrying an unchanged draft uses the original operation ID so the server can recognise the same save. If you change or revert a field after losing the reply, the draft stays pending until you save or resolve a conflict.

When someone else changes the transcript, **Review server edits** compares your draft with the latest version by entry ID. Changes to different fields can coexist. For each conflicting field, choose **Keep draft** or **Server copy**. If an entry disappeared or became read-only, save a copy before discarding that change. **Cancel** keeps the original draft intact. **Update draft** rebuilds the local preview. Check it before choosing **Save to server** again.

For sessions with uploaded recordings, select a timestamp to play from the recorded offset. **Auto** uses the matching microphone or speaker track, then a mixed recording if available. Choose a specific uploaded track to override it. Playback requires current server access. If a track is replaced, reopen the session to use the new recording. Entries without a recording offset cannot seek.

**Confidence** looks for word scores in the snapshot and the most recent matching [speech jobs](media.md#review-a-speech-result) among your 25 latest timed results for the current revision and uploads. No job starts automatically. The recording and revision must match. PWQ uses only unambiguous segments with the same words and starting within half a second of the line. Review underlined words below 65% and search with `confidence:<0.65` for low averages. A word without an estimate stays unscored and does not lower the average. Editing the wording clears scores for that line. Changes to just the speaker, actor or classification preserve aligned scores. Scores from a second pass describe that model’s estimate. They can differ from desktop confidence. **Save copy** includes any scores loaded into the editor. The original server transcript remains unchanged.

The standalone JSONL editor and desktop **Open in Browser** shares remain independent of PWQ Server.

### Review worker suggestions

If you submitted a [Whisper or Rewhisper job](media.md#submit-and-review-jobs), choose **Review in editor** on that job, or open **Review speech** from the editor before making other edits. Finish or revert any pending draft first. The editor checks metadata for up to 25 completed, timed results from the current session revision and uploads. It offers microphone and speaker results only. Older servers return the last 25 jobs of any kind, which can exclude earlier speech results. It never starts a new job.

1. Select a result. If the list or a result could not load, reconnect and choose **Retry** in the dialog. A retry fetches the list or the selected job, without submitting new work. PWQ compares each segment with the speech on that track. It skips unclear matches, including overlaps, splits and lines without usable timing. The start and end must each agree within half a second and the overlap must cover more than half of both intervals. Mixed recordings and Foundry events are excluded.
2. If another run covers the same recording and transcript revision, choose **Compare another result…**. **Other run** shows the matching passage, including when it agrees with the original transcript. **Next difference** cycles through passages where the two runs disagree. It compares the worker suggestions before your edits. The comparison is read-only.
3. Use **Play recording** to check the original audio and **Previous** or **Next** to compare changes. For a long review, enter a suggestion number and press **Go**, or use **Next uncertain** to cycle through suggestions with a word scored below 65%. Missing scores are skipped. You can edit the suggestion. Tick **Use this change** for each correction you want to keep.
4. To look through the transcript, choose **Pause review**. Return with **Resume review** in the same tab. Your place, selections and edited suggestions stay in memory. Finish or cancel the review before editing other lines. Closing or reloading the tab loses the review. Audio needs a connection even after you resume.
5. Choose **Update draft**. If a checked suggestion is blank or unchanged, **Fix checked suggestion** jumps back to it. Correct it or untick it. Only the checked corrections enter your private draft. PWQ asks before discarding edits to unchecked suggestions. The speaker, actor and classification stay as recorded unless you edit them yourself.
6. Check the transcript before choosing **Save to server**. The server checks the job, upload and revision again. If they changed, choose **Save copy** to keep your work, then reopen the latest session and review again.

### Enable the editor on a self-hosted server

Build the browser bundle with `./scripts/build.sh web`. Make the complete `dist/web/` directory available to the server and set `PWQ_EDITOR_DIR` to its absolute path before starting the server. The editor must share the same HTTPS origin as the library. Keep the contents of this directory restricted to trusted application assets. Forward `/editor/`, `/api/v1/` and WebSocket upgrades for `/api/v1/events` to the server.

### Browser language

On each page load, the sign-in screen, main navigation and common transcript and notebook actions use the first supported language in your browser preferences. PWQ supports English, German, French, Spanish, Simplified Chinese, Japanese and Korean. English is the fallback. Some administrative actions and error messages still use English. Changing the interface language leaves campaign content and the transcription language unchanged.
