# Connect a desktop campaign

Connect desktop campaigns to different workspaces on one PWQ Server with a single account. Server sync is off by default. It works independently of the [Local Sync](../guide/local-sync.md) switch and phone pairing.

## First sync checklist

1. In the browser choose your workspace, then the destination campaign. Confirm its name and your role. On the desktop select the matching local campaign before signing in.
2. In **Connected Devices**, select the server. For a private deployment choose **Self-hosted**, give the address a recognisable name and include the installation path, for example `https://table.example.org/game`.
3. Start with one completed session. Clear **All current and future sessions**, select the session and review the [private data choices](#private-sync-choices). Leave audio off for the first test.
4. Open **Sessions** in the browser using the same account. Verify the session and a familiar line before widening the selection.

[![A synthetic campaign with Sessions selected and a single session named Beacon](../images/server-campaign.png)](../images/server-campaign.png)

| What happened? | Next step |
| --- | --- |
| The cloud shows a paused or offline state | Check the selected campaign and [connection state](readers.md#change-campaigns-and-check-your-connection) before changing your sign-in. |
| A shared record differs | Open [Review changes](#review-changes) and compare the current local and server fields before choosing a version. Keep a copy of any local text you need. |
| Several private sections report denied access | Check the account, campaign owner and sharing choices. Use [Check sync and recovery](#check-sync-and-recovery) before relinking. |
| This computer has no local campaign yet | Use [Recover from server](#recover-from-server). Only uploaded content can return. Keep an independent backup of the original recordings. |

## Link a campaign

1. Select the campaign on the desktop. Check the workspace membership on the server and agree with participants about what to share.
2. Open **Settings → Connected Devices → PWQ Server**. Choose **Self-hosted** and enter your server's HTTPS base URL, or use **PWQ Cloud**. HTTP is accepted only on loopback for desktop development.
3. [Sign in](signin.md) using your password, browser or phone. **Load workspaces with clipboard token** can use a manually issued device token for session publication. Private campaign data requires interactive sign-in. Check the server first and clear the clipboard afterwards. Authorise keyring access when prompted.
4. Check the campaign and workspace names. Turn off **All current and future sessions** to choose individual sessions. An empty selection shares none. Leave **Upload completed recordings** off for transcript-only sharing. To share [selected recordings](#choose-recordings), enable it and choose the sessions and tracks.
5. Choose **Sync with** beside the workspace name. Check the campaign, destination, audience and audio setting under **Confirm campaign sharing**. Choose **Publish campaign** to start. Sync resumes when the desktop starts.

[![Connected Devices with server selector, password, authenticator, browser and QR options](../images/server-signin.png)](../images/server-signin.png)

Each link checks only its own local campaign archive. A damaged or unavailable archive in another campaign won’t interrupt this link. To link another campaign, switch to it, open **Connected Devices → Share another campaign**, choose **Sync with** beside the intended workspace and confirm its sharing choices. Each campaign can link to one workspace. The list of linked campaigns shows the destination, status and last successful sync. Click a row to manage its choices. Use the refresh icon beside **Workspace** after joining a new workspace. Recovery is available independently for each workspace. Older profiles without an account ID stay limited to their original workspace. Sign out and link again to upgrade them. Browsing an unlinked campaign keeps it private. Selecting a linked campaign displays its own status, sharing choices and review. Sync rotates through linked campaigns. A pause or unresolved review affects only that campaign.

By default the server receives **all existing and future sessions** in the linked campaign, including live dialogue, speaker and actor names, tags, timing, Foundry events, highlights, explicitly shared highlight notes, reference titles and article headings. Private Notebook and Knowledge materials stay local unless you [share them separately](collaboration.md#share-from-the-desktop). Reference bodies stay local unless you opt into private campaign data. Private revision history, vault paths, API keys and recording credentials stay local. Only share with a server and workspace you trust. The server can read the published data.

## Choose what to synchronise

The cloud button between the campaign name and the edit pencil opens the connection controls. The arrows indicate active transfers. Opening the controls checks the linked campaign without changing its sharing choices. Check session counts, the status of each optional resource and any confirmed version. **Review** takes priority over pending edits. While paused the check runs locally and the recovery inventory stays unavailable. Choose **Check sync and recovery** to update the snapshot after a transfer. Choose **Work offline** to pause this link. Resume it before reviewing changes. Pausing does not sign you out.

In **Connected Devices → Sharing choices**, choose separately whether to receive sessions and replicate private campaign data.

- **Download new completed sessions** installs selected, completed transcripts from this campaign one at a time. PWQ checks access and the revision again after staging. Existing sessions, Bin entries and previous publication checkpoints take precedence. Use recovery to bring audio to a fresh desktop. Copies already installed remain on disk if access changes.
- **Sync private campaign data** sends your roster, default actors, actor catalogue, groups, selected casts, chapters, scenes and current imported reference text. This requires campaign ownership and a matching server campaign. Other campaign members cannot read this data. The server operator can read it. Leave it off for sensitive documents. PWQ excludes vault mappings, vault copies, archived reference editions and local capture settings.
- **Review campaign data** shows a comparison when the server has a different version. Stop recording, check the differences, then choose **Keep desktop version**, **Server copy** or **Merge** when independent changes can be combined. **Apply choices** checks both versions again. The choice applies to the entire section, including changes beyond the preview. PWQ keeps the previous local value in the link database before replacing it.

### Private sync choices

**Partial sync** means one or more optional resources could not sync. Open **Connected Devices** to see which ones and why. Other eligible resources continue independently. Fix the problem or deselect that category, then use **Sync now**. The desktop retains unacknowledged operations for retry. A pending review remains visible between checks.

- **Sign in again to sync campaign data.** Use password or provider sign-in. After the server upgrades to schema 82, sign in once more on each previously connected native device. For desktop QR sign-in, sign in again on the approving phone first. If you sign out, reconnect your campaigns and check their sharing selections.
- **Sync denied. Check campaign permissions.** Check copy permission, ownership for campaign-wide sections and transcript access for saved searches. Signing in again cannot restore a revoked campaign permission.

PWQ pauses a refused section while other sections continue. It checks for access changes independently of transcript edits. When the entire inventory is refused, the desktop checks again after five minutes. **Sync now**, changing the sync selection or reconnecting lets you retry sooner. On older servers without access revisions, use **Sync now** after permissions change.

Each option starts off, including on older links with private campaign data already enabled. Check the destination under **Connected Devices → Sharing choices**. The server operator can read uploaded data. Switching a category off pauses future transfers and leaves previously saved copies in place.

| Choice | What follows the signed-in account |
| --- | --- |
| Sync speaker identities | Campaign owners can review speaker names, aliases and Discord IDs before each changed upload. The recipient needs the same roster. A numeric display name stays an alias when marked as one. To clear the server copy, remove the bindings on desktop and approve the empty replacement. |
| Guests and speaker tracks | Owners can restore guest names and track labels for selected sessions. A label does not recreate missing audio or add a guest to the campaign roster. |
| Approved spellings | Manual word pairs and pauses. The learning switch, examples, scores and Review Queue history stay local. |
| Saved searches | Up to 250 expressions of 512 bytes each. Compatible single filters such as `tag:ic` and `source:speaker` also appear in the browser's list of up to 50. Desktop-only expressions remain private to desktop search. Results are recomputed under current access. |
| Saved views | Named Board and Timeline views, story calendar, Graph bookmarks and arrangements, and highlight category names. Window size, selection and zoom stay local. |
| Private atlas | Review pin coordinates, relationship labels and world origins for matching private entries. The entries, links and matching map must already exist. No map images travel with the pins. Origins require an approved local world template with matching content. The limit is 1,024 annotations and origins combined. |
| Reference preferences | Order and active status match by imported edition ID. No text, source paths or archived citations travel with these preferences. |

Use **Review campaign data** to compare differences. Independent changes can be merged where offered. Merging competing edits to a named Board or Timeline view keeps both versions with a numbered name for the second. For competing changes to the same Graph arrangement, inspect both versions before choosing the section to keep. A recovery count includes only permitted content. Unavailable content or an excluded category is not an instruction to delete anything. Keep a separate [archive backup](privacy.md) for full history, unshared originals and local-only state.

### Private document links

For a linked campaign, choose the upload icon labelled **Sync notes and Knowledge** in Notebook or Knowledge. Check the account and destination, select individual entries or a page, then choose **Confirm**. The selection starts empty. PWQ creates **Only Me** copies and links matching titles and bodies. A batch can finish partially. Refresh and review before retrying. The uploader will not overwrite a server entry or restore a deleted ID.

The batch picker is for plain notes and Knowledge. For a one-time copy of a private note, handout or Knowledge entry, switch to **Copy to server** or **Copy to desktop**. Choose **Compare and update** to inspect the source and destination. **Confirm** creates the missing copy or replaces that document at the reviewed version. This includes tags, links, collection, status, story dates, quest progress, PNG covers and inline images. Removing an image in the source also removes it from the destination. Copying does not start automatic sync.

Only your own **Only Me** documents qualify. For downloads the campaign and each linked document must permit copying. Copy linked entries first so both sides can identify them by ID. Relationship labels stay private to the author. PWQ rejects circular prerequisites. Stop any automatic text link before copying the whole entry. Drafts, pending suggestions, map pins, citations, imported origins, private profiles, secrets and local file links are excluded. Discussions stay in place. A change to the destination or access can cancel the review. Refresh both copies before retrying a failed transfer.

After publishing a matching plain private document, choose **Sync title and text both ways · Only Me** for that document. PWQ checks linked documents while the campaign is active. A change to just one copy can update the other. Changes to both keep both copies. Choose **Review server edits** to stage the server text in the local editor and review before saving. **Stop syncing text** leaves both copies intact.

This link covers title and body only. Attachments, sensitive blocks, audience, relationships and citations still use the reviewed publication and recovery workflows. Removing an entry from one device does not silently delete the other copy.

## Review a server session

Open a completed, shared session and choose **Curate → Campaign intelligence**. This loads your server review history. It does not submit work. You need permission to read, copy and edit that session.

Choose a workspace worker or an available personal or sponsored allowance. All six dialogue classifications start selected. Select **Review session** for a recap or enter a question and choose **Send question**. Only questions let you opt into other sessions. The worker uses the server copy, so finish syncing corrections before submission. Local files and audio stay out of the request.

Keep the selected queued or running review open to check progress automatically every five seconds. The circular arrow refreshes on demand. Checks pause during edits and stop when the review finishes, closes or becomes unavailable. Reopen the same review on another signed-in device to continue. Select a run and use the arrows to inspect each suggestion. Matching timestamps jump to your local transcript. Other sources show their identifiers. Use the pencil to adjust a pending title or text. The check mark saves the displayed suggestion as private Knowledge with its source status, such as a character statement or theory. Refreshing manually or leaving discards unapproved changes. The cross rejects it. Cross-session answers are read-only. If the request fails, refresh the history before trying again to avoid duplicate work.

## Choose recordings

Enabling **Upload completed recordings** starts with **Selected recordings only** and no audio selected. Click **Audio** next to each session whose recording you want to share. Only shared transcripts have an audio switch. Check the number of selected recordings and the track switches before confirming. For example, share every transcript, enable **Audio** on the first session only and leave only **Speaker audio** on to share that session’s Discord recording.

For automatic audio uploads, turn on **Audio for every shared session**. This also includes future sessions if **All current and future sessions** is on. Existing links keep their previous setting. Turning off automatic audio selection starts with an empty list. Removing a transcript from the selected list clears its individual audio choice.

The track switches apply to every allowed recording. Turning off **Microphone** or **Speaker audio** also switches off **Legacy mixed audio**. A mix can contain both sources. You can still opt in to mixed files separately. This does not change previously saved choices until you edit them. Optional audio includes completed microphone and Discord tracks or a supported older mixed recording. Recordings can contain people excluded from transcription. Uploads resume in 4 MiB chunks. The desktop replaces a recording only when the server still has the version that desktop previously published. **Recording changed on server** means the remote track was preserved. Check the session's **Audio** tab in the browser. If you intend to replace the remote track, choose it by name in that tab and explicitly confirm the replacement. Other tracks can continue syncing. Incomplete recording segments and spatial microphone data stay local.

## Adjust sharing

Open **Connected Devices → Sharing choices** in the linked campaign to revise your selection. Choose **Save sharing choices** to apply it. Excluding a session or track stops future transfers, leaving server copies intact. This includes sessions you later move to the Bin while excluded. To withdraw a previously published session, keep it selected while moving it to the Bin and wait for sync.

To share the current backlog while keeping future sessions private, turn off **All current and future sessions**. Beside **Selected sessions only**, use the check mark to add the transcripts listed on every page. Existing selections remain checked. The cross clears the whole selection, including audio choices. Check the count before saving.

Adding transcripts this way keeps audio limited to the recordings already selected. If automatic audio sharing was on, PWQ switches to individual recording choices when the selection grows. Review these choices before saving. Neither bulk action starts sync or changes offline mode.

**Work offline** persists for this linked campaign on this desktop across restarts. Finish any shared drafts, discussion replies or reviews first. It stops uploads, document reads, attachment requests and campaign intelligence without signing out. Existing in-flight requests may finish. Local work and other campaign links continue. While offline, **Check local changes** compares the current session selection against this device’s last acknowledgements without contacting the server. It counts new or restored sessions, changed sessions to compare and explicit Bin withdrawals. A changed session can include private edits that will be skipped when the shared fields are compared. The count excludes recordings.

**Resume sync** reconnects to shared documents and continues the queue. The desktop checks the signed-in account and campaign ownership before replaying changes. New links separate publication checkpoints by server, account, workspace and campaign. If a saved link has no account identifier, PWQ verifies the original username. Sign out and link again if that name is unavailable. Use **Sync now** when idle to recheck the account, ownership and optional campaign data immediately. **Offline · retrying** means the connection failed. Permission, size, data, revision and server errors have separate messages. Keep the account signed in while resolving those errors. An expired login prompts you to sign in again. During audio upload, progress refers to the current track. A legacy mix can contain both sides of a conversation even with individual tracks disabled.

## Review changes

When the status bar shows **Review server edits**, open **Settings → Connected Devices**. Switch to the linked campaign and stop recording before applying edits. Each review shows the changed fields for one session and marks conflicting values. Sync pauses until you decide.

- Choose **Desktop** or **Server** separately for each speaker, actor, classification, passage and individual highlight. For example, keep a speaker correction you made at home and take the classification your GM added. A tick marks the selected value.
- Independent server edits start selected. Two people can change different highlights on the same line without losing either. If one person removes a highlight that another person edited, choose whether to keep it. Removing a shared mark preserves your private note. Older sync records without individual highlight fingerprints can require extra choices. If both sides edited the same field, choose a value before continuing. Page through larger reviews with **Previous** and **Next**. **Select all desktop values** stages your local values across every page, including conflicts.
- If the order, entry IDs, event data or timing changed on the server, check the counts before choosing **Keep desktop order, entries and timing**. Use **Previous entry** and **Next entry** to compare positions, timing and excerpts. A dash on one side indicates a missing entry or field. The reorder count compares the relative positions of entries present on both sides, so an insertion alone does not count as a reorder. Splits, merges, deletions and restorations can change the other counts. The desktop can still accept corrections to matching dialogue. It never imports remote recording offsets, extra lines or Foundry events through this review.
- **Apply choices** rechecks permission to copy the session, its version and the reviewed rows before saving the selected corrections to your local journal. If access was withdrawn or the server copy changed, PWQ discards the comparison and requests a fresh sync. A connection failure keeps your choices for another attempt. Switching campaigns or starting a recording during this check leaves the comparison pending. The next sync publishes the combined copy against the reviewed version. Desktop-only changes remain in place. This can replace server-only entries and edits. To investigate first, leave the review pending.
- **Recheck** fetches a fresh comparison. Use it if someone edited the session while the review was open.

The desktop journal remains authoritative. Automatic imports of new completed sessions are off by default. Moving a previously published session into the Bin removes it from the shared catalogue when sync next succeeds. Restoring it on the same linked desktop republishes it. Wait for sync before emptying the Bin. If a server edit intervenes, restore the session, review the changes and move it to the Bin again.

<!-- coderabbit-ai-generated:v1 -->

<!-- coderabbit-ai-generated-section:v1:b711e5bc7903bf885f00c76042b60625004d726616789d8c500700477a38dab8 -->

The desktop limits reconstructed highlight quotes to 64 MiB per session. If a review would exceed that limit, no choices are saved. Keep more desktop highlight values or ask a session editor to reduce the shared highlights before retrying. If recovery exceeds the limit, PWQ discards the staged campaign.

## Check sync and recovery

Here the session has been acknowledged, but **Actors** needs review and **Chapters** is still pending. Check each category before you rely on the server copy.

[![Connected Devices showing one acknowledged session and separate member, actor and chapter states](../images/sync-status.png)](../images/sync-status.png)

In **Connected Devices**, choose **Check sync and recovery** for a snapshot. The confirmed fraction counts included sessions matching a saved acknowledgement. Audio counts included sessions selected for at least one source, even when recording files are absent. Linked private documents are counted by kind. Compare these local selections with the separate server recovery inventory before relying on a backup. The first section compares selected local sessions with saved acknowledgements and shows the last acknowledged revision of each enabled private category. A pending write may still need to be sent. Review means PWQ needs a decision before it can proceed. While paused, **Check local changes** reads only this computer.

The local preview separates unchanged linked text, local edits, links needing review and unlinked material. It also counts drafts, images and local files. Counts can overlap. A checkpoint describes the last local comparison and cannot confirm the server still has a copy.

When reviewing a rich document download, expand the document and select the fields you want to **keep on this device**. Other fields use the server copy. Text travels with its inline images. Knowledge category, progress, status and dates stay together. Changing pages or documents clears the selection. Saving this comparison changes only the private copy. Review any subsequent upload separately.

To resolve a specific conflict, open the active linked campaign and select the checklist icon beside a **Review** section while online. **Review campaign data** opens the first outstanding section instead. Closing a comparison leaves the conflict pending. If the section changes during review, run the check again. PWQ verifies the selected section before showing it and again before applying a choice.

**Recover from server** shows a separate inventory of currently accessible completed sessions, audio tracks, room tracks, copyable documents and images. Unavailable can mean nothing is visible, permission is missing or the server could not be reached. Never use an empty result as evidence of deletion. Excluding a category from a restore leaves its server copies alone.

For a full backup, close PWQ and copy the entire transcript folder, including hidden files. Recovery leaves the copy unlinked. Confirm the intended account, workspace and campaign before enabling sharing again.

## Recover from server

<!-- /coderabbit-ai-generated:v1 -->

On a fresh desktop, sign in and choose **Recover from server** beside the workspace in **Connected Devices**. Select a campaign, check its list of completed sessions and optionally enable **Download available recordings**. Choose **Recover campaign**, then open it from **Campaigns**. This creates a local copy and leaves sharing off. Keep that copy private on a trusted device. Removing access on the server later cannot erase downloaded files.

The review lists campaigns whose IDs are absent from this desktop, including campaigns without a first session on servers with campaign recovery support. The **Documents** count includes only writing the current account can both read and copy. Newer servers break the count down into notes, handouts and Knowledge entries. PWQ checks these counts against the downloaded documents and a fresh inventory before installing a copy. If they differ, refresh the inventory and review it again. Enable **Copy permitted notes, handouts and Knowledge** to create a private Notebook from that writing. Sharing remains off. This includes tags, status, story dates, quest progress, links between copied documents and citations to unchanged, accessible completed sessions. Secret blocks, discussion and permissions stay on the server.

Choose a preset above the inventory to stage the listed categories together. Adjust individual switches before selecting **Recover campaign**. Presets never change the separate microphone room switch or start a transfer. For a campaign with documents alone, select document recovery to enable **Recover campaign**. Older servers without image counts require a separate image selection.

**Include PNG covers and inline images** is off by default and hidden when the server confirms there are no images to copy. When enabled, PWQ fetches one permitted document at a time and checks and re-encodes each static PNG before saving it locally. The combined document download, including encoded images, is limited to 64 MiB. If the server lacks image recovery support, an image fails validation or the download is too large, retry without images. Leave document recovery off to recover sessions separately.

If an audio download is interrupted, PWQ retries the current range once against the same upload. A changed upload, lost access or a second interruption stops the recovery. Nothing is installed. Start recovery again after resolving the issue.

Recovery preserves the published lines, speaker and actor labels, classifications, shared highlights and recording offsets. Blank transcript entries keep their playback positions so you can fill them in later. Older sessions without a start time use the recovery date. Newly published Foundry rows preserve the public event type, total, known die faces and available dice colours. Older copies keep the visible event text. PWQ never guesses a missing roll from its total. Private revisions, private notes, the campaign roster, reference files and live sessions are outside the snapshot. Keep a full local backup for those.

[Microphone rooms](media.md#microphone-rooms) have a separate option, **Recover microphone rooms as separate audio sessions**. Check the room ID prefix, participant label, upload ID prefix and padded duration listed under each session. Only completed tracks you can access appear. Wait for everyone to finish uploading before recovery. Leave the option off to skip room audio, even when downloading other recordings.

Each room becomes a new audio-only session in the recovered campaign. Select it and choose [Transcribe speaker tracks…](../guide/library.md#transcribe-saved-speaker-tracks) to review the inputs and create a new transcript locally. Its clock begins when the room opened. The desktop mixes the available tracks and keeps an aligned private track for each upload, including duplicate labels. It pads shorter tracks with silence. The original transcript remains with the source session because its clock may differ. Allow temporary space for the downloads, mix and uncompressed tracks. Recovery accepts up to 16 microphone tracks per room. Conflicting IDs, clock metadata or unsupported track formats cancel audio recovery.

Check **Recording download** before starting. It counts only the selected audio downloads. Allow extra space for the transcript, extracted tracks and any room mixes. During recovery you can see completed sessions and downloaded bytes. **Cancel** stops after the current request or processing step and discards the temporary copy. It leaves your server login and other synchronisation active.

PWQ compares the selected campaign, account, access grant, sessions and requested document and audio revisions again after downloading. It records the restored IDs and versions in the private campaign’s `.callnotes/recovery.json`. This checkpoint contains no access token. If access, a reviewed revision or a selected upload changes during recovery, check the server and retry. PWQ stages the download before registering the campaign and never merges it into an existing local campaign.

## Offline and sign-out

PWQ retries while running. It compares revisions and sends only changed sessions, skipping matching rows at the beginning and end of a transcript. After publication, editing a private note or creating a [local highlight](../guide/notebook.md#annotate-a-passage) by itself leaves the shared version unchanged. Changing a shared highlight to local still removes the mark from the shared copy on the next successful sync. Unsynced edits survive restarts in your local library. Treat **Session missing on server** as a reason to check access and server history. PWQ avoids automatically recreating a remotely removed session.

Select your initials in the top right, choose **Sign out** and confirm. This stops further transfers and removes the saved connection and keyring credential. PWQ also requests token revocation. If offline, revoke the device separately in the browser. Already shared data stays on the server. Sign-out ends all campaign links for that account. To switch servers, sign out and link again.

## Test with a disposable server

For an isolated run, build the server and put its debug binary, PostgreSQL tools and Cargo on your path. Run `python3 tests/server/desktop.py` from the checkout. The test creates its own temporary local database, access token and desktop settings, then shuts down and removes the fixture.

To use an existing disposable server instead, use an empty local workspace and its owner’s temporary native sign-in token from `POST /native/password` with `platform` set to `desktop`. The integration test writes a synthetic campaign, edits its transcript, uploads a synthetic audio fixture and exercises Bin and restore. It leaves the synthetic session on the disposable server.

```sh
CALL_NOTES_PREVIEW_HOME="$(mktemp -d)" \
PWQ_TEST_URL=http://127.0.0.1:8700 \
PWQ_TEST_WORKSPACE="<workspace UUID>" \
PWQ_TEST_TOKEN_FILE="/path/to/private/token-file" \
cargo test --locked -p power-word-quill hosted_sync_roundtrip -- --ignored
```

## Returning to a saved login

PWQ resumes a saved session automatically when the operating system allows access. Ordinary server requests detect revocation. The desktop also checks the account in the background every five minutes while connected, including when no campaign is syncing. A QR login can end when the phone that approved it is revoked.

Choose your initials and **Security** to manage devices in a separately authenticated browser. The link opens account settings without sending credentials or showing the transcript first. Compare the device name, creation time and expiry before revoking a login. Short device references can repeat.

PWQ stores the device token in the operating system keyring under the **PWQ Server** account for that server address. It checks the account label and token format before using a saved login, including during sign-out. During a login, sync, Notebook and Knowledge reuse the same in-memory connection. Closing the app releases that connection. Signing out stops the current connection and requests revocation. If PWQ cannot confirm revocation, open the same server in your browser and check **Security → Devices**. Revoke the old device there if it is still listed. A separate notice tells you if the OS could not delete the saved login.

If PWQ detects that the saved server or campaign sharing settings changed while you were unlocking the keyring, it stops the retry. Close any other copy of PWQ and reopen the app to check the current login before syncing or signing out.

If the server rejects a saved login, PWQ stops automatic sync and closes shared materials. Follow the sign-in prompt or open **Settings → Connected Devices → Sign in**. Use your usual sign-in method on the same server. Link the campaigns you want to publish. A temporary server outage leaves your login intact, and losing access to one campaign does not sign you out of the others.

[Connected Devices with a saved server address and a Recheck button for keyring access (archived 0.6.6 view)](https://github.com/vechs/power-word-quill/blob/a55b253b249b16adca64dc5d656671114303d1af/docs/images/server-keyring.png)

On macOS, PWQ requests a non-interactive Keychain read at startup. It temporarily suppresses prompts in its own process for that lookup, including for older login Keychain items. This leaves your Keychain lock and access permissions unchanged. If the item needs your approval, open **Settings → Connected Devices → Recheck**. Your link stays saved while access is unavailable. If you recognise the signed PWQ app and the server item, macOS can remember your choice with [Always Allow](https://support.apple.com/guide/mac-help/kychn002/mac). Keep access limited to the app. A locked keychain, a changed signing identity or a revoked token can still require attention. An ad hoc build has a different code identity after each rebuild. The first upgrade to a Developer ID release may need approval again. Subsequent releases should keep the same identity. For local builds, [reuse the same signing identity](../development/signing.md).

On Linux, PWQ checks for the existing server credential in an already unlocked desktop keyring. If the keyring is locked or unavailable, automatic sign-in pauses. Choose **Recheck** in Connected Devices to allow an unlock request. Sandboxed installations using the secret portal also need **Recheck**. Your desktop environment controls whether the keyring unlocks when you sign in to Linux. Leave keyring protection enabled.

## Developer portal

On a managed deployment that offers developer access, select a linked campaign and open **Settings → Connected Devices → Developer portal**. The desktop checks availability for your saved login over HTTPS. Sign in fully if the server requires it. Only the available API or hosted MCP options appear.

1. Check the server, workspace and campaign. Choose the intended client and select only the read permissions it needs. No permission starts selected.
2. Select **Review**. Anyone with this key can read the selected data while the grant remains valid. Clipboard history and device sync may keep a copy.
3. Select **Issue and copy key** once. Paste it directly into the client’s secret storage, then clear your clipboard and any synced clipboard history. PWQ does not save the key or show it again.
4. Under **Active keys**, check the short reference, permissions and expiry in UTC. Select **Revoke** and confirm to stop future access. Copies already made remain with the client.

If you close the dialog or lose the connection while issuing a key, refresh the list before trying again. Revoke any key you did not receive. A hosted MCP grant is separate from the desktop’s local MCP settings.

## When a campaign stops connecting

A damaged local checkpoint only stops that campaign. PWQ leaves the file in place and keeps unrelated campaigns running. Back up the sync directory before any repair. Check file permissions for a storage warning. For damaged history, restore the matching checkpoint from a known good backup with the app closed. Never substitute another account's checkpoint or delete it to force a fresh upload. Choose **Sync now** after correcting the cause.

A network failure, an expired approval window and a rejected sign-in have different recovery steps. Check connectivity first, restart expired sign-ins, and recheck the sign-in method after a denial. After an unconfirmed change to account settings, read the current version before editing again.
