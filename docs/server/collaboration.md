# Collaborate on a campaign

## Start on campaign Home

After signing in, choose a workspace. **Home** shows the selected campaign. Choose another campaign name in the sidebar to switch its overview, or select a session name to open that session directly. A campaign with no recordings can still show its journal, handouts and notes.

- **Session recap** shows the most recently updated Session entry tagged `recap`. Without that tag it shows the latest Session entry. Open its title to read the original and check its claim status.
- **Sessions** shows up to five recent sessions you can access. Selecting a session opens the transcript, or its available audio or notebook if the transcript is restricted.
- **Quests**, **Handouts** and **Notes** each show up to four recent entries. Completed quests stay in Knowledge. The unread count reflects discussion posts.
- **GM preparation** shows GMs their visible GM-only materials and private entries tagged `prep`. Choose **Prepare session** to draft an opening scene, unresolved leads, people and places, encounters and handouts. Rename the plan and link relevant entries in the editor, then save. Each plan starts as an **Only Me** server note even if the campaign shares new notes by default. The tag organises your plans. The audience controls who can read them.

Use the refresh icon to check for changes. The overview reads the current server catalogue and permitted campaign materials. It excludes device-only notes and does not download transcripts, recordings, attachments or discussion bodies.

## Choose a virtual tabletop

Use **Campaign settings → Virtual tabletop** in the hybrid portal. Remove the current live relay before switching to **Owlbear Rodeo · read only**. The optional extension in the connector’s `owlbear/` folder lets a GM review and copy selected visible character labels. Choose **Follow selection** for an automatically refreshed preview inside the extension. Review the labels and select **Copy JSON** to export them. Paste that selection in the browser preview, **Edit Campaign → Virtual tabletop** on desktop or **Knowledge → Transfer** on Android. Closing the preview clears it. The clipboard may still contain the text. This option does not write to the scene or synchronise the labels with PWQ Server.

## Set up a Foundry relay

Choose **Campaign settings → Virtual tabletop** in the hybrid portal. Select **Foundry VTT** for this campaign. To disconnect an existing integration, choose **Edit relay → None**, then review and confirm **Remove relay**. This affects the campaign preset and managed hosting. It does not revoke independently paired devices or delete drafts. Use a full sign-in. The demo and QR sessions do not manage relays.

1. A campaign owner can save a self-hosted relay’s HTTPS origin, such as `https://relay.example.org`, and the Foundry world ID. Do not include a path, password or token. Start with private access for the owner and GMs.
2. If your host offers **Managed**, the campaign owner can provision a relay against their eligible plan. Enter the **Foundry** HTTPS origin and world ID. Copy the private GM registration key directly to the Foundry module before closing the panel. Disconnect the managed relay before transferring or deleting the campaign.
3. Choose **Campaign members** to share the relay address and world ID with current campaign members. Each player still approves their own setup in Foundry. Turning sharing off stops further distribution. Revoke existing registrations in Foundry if required.

### Check a new connection

After saving the Foundry settings, choose **Connect Foundry**. The setup guide walks a GM through installing the connector in Foundry VTT 14, enabling it in the world and registering the relay. **Copy manifest URL** uses the latest connector release. Use **Copy relay URL** for the public address. Paste a managed GM registration key only into **GM relay key**. Keep the active GM signed in. Private managed hosting accepts only the active GM. Choose **Campaign members** before inviting players to register.

Players can choose **Copy player setup** in the guide and then **Verify connection** under **Live events**. Use **Allow desktop library** in Foundry if you want to browse documents. Each player needs their own registration.

1. After **Save and connect**, reopen **Configure Settings → PW: Quill (Connector) → Configure relay** in Foundry.
2. Expand **Verify setup in PWQ** and choose **Copy setup check**. If this option is missing, update the connector or continue with the manual connection below.
3. In PWQ choose **Verify connection → Check clipboard** within five minutes. The browser may ask for clipboard permission. Only use a check copied from your own Foundry session.
4. Compare the connector version, world, relay and role. A managed owner can also check the Foundry origin. Correct any mismatch and reconnect. The check describes the connection when copied. It cannot sign you in or grant access. Open **Library** to verify actual document visibility.

The check contains world and server addresses, world ID, Foundry generation, connector and protocol versions, role, time and library status. It omits credentials, identities and documents. PWQ compares the values locally. Copying a check replaces any key or player setup still on the clipboard, so finish registration first.

### Browser relay access

For browser viewing, the PWQ operator must set `PWQ_RELAY_ORIGINS=https://relay.example.org` and restart PWQ Server. List trusted HTTPS origins separated by commas. Managed deployments can allow their dedicated tenant domain with `https://*.relay.example.org`. Do not allow a domain others can claim. Configure the connector relay with `pwq_origins: ["https://quill.example.org"]`, substituting your exact PWQ site origin without a path or trailing slash. Restart the relay and forward WebSocket upgrades for `/v1/browser-events` and `/v2/browser-library`, preserving the original Origin header. Leave both lists empty to disable live browser viewing.

Open **Foundry → Library and live events** or use the campaign relay settings. Choose **Copy player setup** and paste it into the Foundry module. This replaces the previous player token. Treat the clipboard as a private credential. Disconnect any desktop listeners for this registration. To allow document access, also enable **Allow desktop library** in Foundry. Save and approve the connection there.

- Choose **Library** to browse the current directory. **All** lists world documents in Foundry order. **Journals**, **Actors**, **Items**, **Scenes** and **Compendiums** appear only when available. Switching categories filters the current authorised batch locally. Use the expand icon beside search to open all journals, or expand a single book and navigate between readable pages. Supported text includes headings, emphasis, lists and tables. When permissions change, PWQ clears the affected view. Use **Refresh library** if needed. Browser player access excludes publication, GM secrets, offline copies and raw maps.

- Choose **Live events → Connect after approval** for public events. The latest 30 entries use the browser receipt time. In **Foundry**, the viewer checks for an existing microphone room in the selected session if you have recording access. **Room clock** estimates the time from room opening, using the midpoint of a single server status request and a monotonic timer. **Listener clock** starts at the first event connection when no room is available, access is denied, the request takes over two seconds or you open from campaign settings. Connecting leaves your microphone and roll recording off. Delivery latency can shift these times relative to the audio.
- To record rolls, have someone start a consented take in the selected session’s microphone room before connecting. With transcript, copy, edit and new-track access, choose **Record public rolls** after the room clock appears. Tell the group first. PWQ Server saves future roll categories, totals, available d20 faces and estimated offsets. It uses a room-specific fingerprint to avoid duplicates. It receives no chat, names, raw Foundry IDs or player keys. Choose **Stop recording rolls** to stop sending new rolls. Closing the viewer or losing the connection ends recording. An in-flight write can still complete.
- Use **Foundry → Recorded room rolls** to review results, even after the invitation closes. A playable time requires an uploaded take covering that moment in the same room. Recording rolls is independent of uploading audio. Rolls remain with the session until it is deleted. Desktop recovery includes the rolls with the corresponding microphone room recording.
- When copying is allowed, **Download public rolls (JSON)** saves an optional local file from the visible event history. It contains the clock type, millisecond offsets, roll categories, totals and verified d20 results when supplied. Names, document contents, identifiers and chat are excluded.

Desktop recording excludes pauses from audio offsets. Browser room offsets start when the room opens and continue through silent gaps. PWQ accepts new rolls only while a consented take is active and its heartbeat is recent. Uploading an independent recording does not attach its timeline to room events.

Closing the panel disconnects both sockets and drops the tab’s key, documents and events. The server keeps only the public rolls explicitly recorded. Starting a new viewer requires fresh approval.

## Prepare a campaign draft

The **campaign owner** is the GM in PWQ. The owner can design and save creations, review citations, manage MCP access and publish to a paired world. To copy creations between campaigns, own both campaigns. The Connector checks the active Foundry GM separately and shares only their selected catalogue.

Choose **Campaign wizard** from campaign Home, Foundry or Campaign settings in the hybrid portal. Home and Campaign settings also work before the first shared session. A QR session, the demo, and the classic browser interface do not offer this editor. Choose **Pathfinder Second Edition** or **Dungeons & Dragons Fifth Edition** and set the game system. Changing systems requires an empty Campaign Library.

For **5e**, prepare items with weight, price, rarity and attunement, monsters with challenge rating and combat statistics, or encounters with groups of creatures by challenge rating. You can edit and transfer saved drafts between 5e campaigns. Templates, MCP proposals, encounter XP evaluation and sending drafts to Foundry currently require **Pathfinder Second Edition**.

- Choose **Item**, **Monster** or **Encounter** to begin. **Browse templates** searches the server’s optional packs. Choose **reference** there to look up a rule without changing your draft. Manual drafts work without packs.
- Set **Collection** to a relative path such as `Coast/Beacon Hill` or leave it blank for the library root. Create within a collection to prefill its path. Each category holds typed creations, separate from Knowledge journal notes.
- Choose **Save draft** for work in progress or **Save to library** for a finished item or monster. **Save and evaluate** finishes a PF2e encounter. Either status persists without a relay. Use **All**, **Saved** or **Drafts** to browse. **Edit** lets you move a creation or return it to draft. Foundry publication never removes the PWQ copy or changes its status.
- For a PF2e item choose equipment or treasure. For a monster, [start from a template](../foundry/index.md#start-from-an-indexed-monster) or [enter your own mechanics](../foundry/index.md#build-a-pathfinder-creature-or-item). Review partial entries, conditional damage and Rule Elements before saving.
- For a PF2e encounter, enter the party level and size, then the creatures’ levels and counts. **Check balance** previews the [GM Core encounter budget](https://2e.aonprd.com/Rules.aspx?ID=2716) and offers changes to one group at a time when possible. Select an alternative to adjust the unsaved form, or **Return to draft** to leave it unchanged. Complete the names and choose **Save and evaluate** for a fresh server calculation. The XP shown is the encounter cost. Party awards, hazards and terrain require separate GM judgement.
- **MCP access** issues a key for the displayed endpoint for 24 hours. Copy it once into a trusted client and clear the clipboard. Reissuing replaces the previous key. Leave the context checkbox off unless you want to share permitted session dialogue and cloneable documents with that client. **Refresh** the draft list and check each MCP suggestion before using it. Choose **Revoke key** to stop access early.
- For a suggestion with citations, choose **Review cited sources**. Check the excerpts against the proposal before copying it or sending it for review in Foundry. If a source has changed or you can no longer access it, prepare a new draft from current material. Editing an existing proposal preserves its source revisions.
- To reuse work, open **Knowledge → Transfer**, select the campaign and choose **Campaign Library**. Open a creation and choose **Copy via Transfer**. Review the destination workspace and campaign, then **Confirm copy**. Both campaigns require GM access and the same game system. The destination GMs can edit their own independent copy. It keeps the status, collection and attribution but leaves source links in the original campaign. Review the actual draft text for spoilers before copying. No Foundry action occurs.

### Reuse a monster across campaigns

Choose **Monster** and set **Save in** before saving a new creature. A collection path such as `Coast/Reef` organises the entry within the selected library.

| Save in | Who can use the monster |
| --- | --- |
| **Personal** | Only you, across eligible PF2e campaigns on this server. |
| **Workspace** | Private by default. Enable **Share with workspace GMs** to let other GMs with workspace library access and campaign copy permission use and copy the full monster. Check the text for spoilers first. |
| **Campaign** | The current campaign’s GMs. Only campaign entries support draft status and Foundry publication. |

Use **Save to library**. Return to **Monster collections** in the wizard to search your personal and workspace entries. You can edit or delete entries you authored while you retain the required permissions. Choose **Copy to campaign**, review the creature and save the new entry before requesting Foundry review. Existing copies stay independent if the author changes, deletes or stops sharing the original.

Each author can save up to 100 personal monsters and 100 in each workspace. A campaign invitation alone does not grant workspace library access. Losing membership can hide a workspace entry without deleting it. Deleting a workspace removes its reusable entries. Deleting an author’s account removes their reusable entries.

### Choose monsters for an encounter

1. Choose **Encounter** and set the party level and size. Open **Browse monsters**. Search by name or leave the field blank to browse.
2. Use **Filter monsters** to include **Personal**, **Workspace**, **Campaign** or **PF2e index** in any combination. **Remaster Only** restricts the pack results and keeps your custom creatures. **Clear filters** returns to all available sources. A campaign creature appears here after **Save to library**.
3. Choose a result. PWQ fills the first unnamed group or adds a new group, up to 12. You can change its count. The creature’s displayed level already includes its weak or elite adjustment. Keep it within four levels of the party.
4. Choose **Check balance** to review XP and **Save and evaluate** to save the encounter. Each group keeps a snapshot of the name, adjusted level and count. Later changes to the monster leave the roster unchanged. The full creature stays in its original library.

### Ask for a Rule Element suggestion

Save a PF2e monster and open its entry. Choose **Suggest rules** beside an action. Check the name, cost, description and any trigger, requirements or frequency before sharing that action with the selected model. The server excludes other actions, the monster’s name, session text, campaign identifiers, preserved mechanics and existing rules. Creations with linked source citations are excluded from this workflow.

Choose **Ask workspace worker** to use a language worker registered in your workspace or **Ask managed AI** to spend your own monthly allowance. Where available, select a managed model first. The two choices never fall back to each other. The browser checks for results while the suggestion is open. Use **Refresh** to check manually on a native client. You can reopen the same action later. A library revision change invalidates prior suggestions.

Review up to six suggested rules. Check every selector, value and condition. The model may return no supported rule. **Add to editor** stages new rules alongside existing ones, skipping duplicates. If the combined list exceeds 32 rules, edit the action manually. Saving the entry and requesting Foundry review are separate decisions.

### Live Foundry catalogue

Deploy the matching connector and relay, including support for WebSocket upgrades on `/v2/browser-catalogue`. Use the [origin allowlists](#browser-relay-access) and [per-campaign signing setup](#create-a-document-in-foundry). A server with a managed relay control plane prefers Foundry. Self-hosted deployments initially use the operator index and can choose **Open Foundry catalogue** for a paired campaign. No automatic fallback occurs on refusal, expiry or disconnection.

1. In the paired Foundry world, open **Module Settings → PW: Quill → Configure Compendiums** as the active full GM. Choose world Actors, Items and eligible packs. **Select all** and **Deselect all** leave world sources and **Share public descriptions** unchanged. Descriptions are off initially. Save the settings for that GM and world.
2. In PWQ, choose PF2e and **Open Foundry catalogue** as campaign owner. No additional code or timed approval is needed. Keep the paired GM connected. Only select material the campaign may reuse.
3. Search templates, choose a component or add monsters to an encounter. **Remaster Only** uses the source flag. Search pages contain up to 20 Foundry matches. Narrow a component search to reach further entries. If the selection exceeds 40,000 indexed entries, reconnect with fewer packs.
4. Review omissions and supply missing descriptions before saving. The editor accepts NPCs and supported equipment, including integral gold prices. Other supported Item types appear as references or monster components. The connector omits unsupported automation, raw scripts, art, GM notes and Foundry identifiers. A selected projection must fit 128 KiB and its draft must fit the editor budget.
5. **Disconnect catalogue** closes the connection. Reconnect to reuse the saved choices. Saving a changed selection invalidates the previous directory. Refresh the wizard after changing the relay. Removing access leaves already saved creations intact.

The active Foundry GM tab holds the directory. Each read uses its own signed grant. PWQ Server sees the search request and verifies the current campaign and destination again before the editor uses the response. Results travel through the relay directly to the owner’s client. The operator pack file, database and offline snapshots do not receive the live directory. A saved creation retains a campaign-restricted source marker and publication label. The label is supplied by the client. This marker enforces restrictions on tracked creations and does not establish ownership or prevent manual transcription. The operator catalogue has a separate rights policy.

### Optional PF2e pack cache

You can save and copy drafts without connecting to Foundry or installing packs. For **Browse templates**, the server operator can index a compatible [PF2e source checkout](https://github.com/foundryvtt/pf2e/tree/v14-dev/packs/pf2e). Review the [project’s licensing notes](https://github.com/foundryvtt/pf2e/blob/v14-dev/README.md#licenses) before providing pack content to others. Use a dedicated directory outside the web root. Never mix the pack index with recordings, private material or credentials.

**Upgrade before turning on the catalogue.** Apply public migration 0079 and use matching clients, server, relay and Foundry module. For managed hosting also apply private migration 023. Authoring is available on every managed tier. AI, MCP and relay services have separate permissions and budgets. A subscription or free access does not establish rights to a publication. Check [Paizo’s licences](https://paizo.com/licenses/) and the exact source notices for your intended use. The software licence covers no third-party game content.

#### Publication policy and automatic refresh

Use Git, Python 3.10 or later and PyYAML on the operator host. Install both `scripts/pf2e-cache.py` and `scripts/pf2e_policy.py` side by side. No PF2e checkout belongs in the server image. Start with the [disabled policy example](examples/pf2e-policy.example.yaml). Keep the policy, discovery report and generated approval manifest outside every mounted or served directory.

```sh
umask 077
mkdir -p "$HOME/pwq-review"
cp deployment/compose/pf2e-policy.example.yaml "$HOME/pwq-review/policy.yaml"
python3 scripts/pf2e-cache.py --ref v14-dev --discover --output "$HOME/pwq-review/discovery.json"
```

1. Start with ORC. Compare the exact source volume, edition, applicable declarations and attribution with the private report. Match the SHA-256 of the reviewed upstream declaration to `licenses.ORC.sha256`. Supply your reviewed attribution, including any required notices for modifications and reserved material. A title match helps locate a credit and never authorises use by itself.
2. For each approved publication, set the exact title and licence. If the credit match is missing or ambiguous, include the verified credit in your attribution and repeat that exact text under the publication’s `credit` key. Keep ambiguous material disabled. Review the list of labels for names, expressions, setting terms and other exclusions. List only cleared strings in `labels`. Put excluded terms in `reserved`, which matches normalised substrings. Never bulk-copy discovery labels into the policy.
3. Set `approved: true` only for a reviewed mechanics projection. `ai` and `export` each require their own explicit decision. Numeric changes and new combinations of reviewed labels can pass subsequent runs. Unique material, unmatched labels, reserved terms, conflicting embedded publications and unrecognised licences are withheld. Descriptions and archived structures are omitted. The compiler cannot establish rights or determine whether a name is reserved.
4. Review OGL separately. The generator keeps the full upstream 1.0a text and Section 15. Supply required additional credits and an explicit Open Game Content designation in the reviewed OGL attribution. Check the complete resulting notice. Never combine OGL and ORC sources in one creation.
5. Generate a private manifest and a separate serving file. The manifest records the revision, exact record hashes, licence decisions and complete declarations. Each declaration is stored once by its SHA-256. A changed declaration with an unrecognised hash withholds that licence’s records until reviewed again.

```sh
export PWQ_PACKS_DIR="$HOME/pwq-packs"
python3 scripts/pf2e-cache.py --ref v14-dev \
  --policy "$HOME/pwq-review/policy.yaml" --manifest "$HOME/pwq-review/manifest.json" \
  --container-readable --output "$PWQ_PACKS_DIR/pf2e.json"
docker compose -f deployment/compose/compose.yaml -f deployment/compose/pf2e.yaml up -d
```

Use a directory traversable by the server UID. When using the restrictive umask above, explicitly grant that UID directory traversal. Mount only the serving directory. Point the operator dashboard at the same read-only index using `PWQ_PF2E_CACHE`. **Game content review** shows publication counts, reasons and record changes. Review decisions are made in the private YAML file. A component-only record can contribute choices without adding a template. The private manifest is an audit output, never a `--review` input.

#### Manual review of exact records

From the repository root, use Git and Python 3.10 or later. Generate the private review inventory outside any mounted or served directory. Keep its permissions private. It includes candidate text, even for records you will reject.

```sh
python3 scripts/pf2e-cache.py --ref v14-dev --inventory --output "$HOME/pf2e-review.json"
```

1. Review each candidate’s exact fields, including embedded features, conditional text, names, lore and extracted choices. Prefer the candidate with `prose: false`. This suppresses description fields but does not certify every remaining field as mechanics. Only approve a prose variant with explicit redistribution rights. Omit reserved, unknown or mixed material. Unknown publication licences are excluded. Each candidate is identified by its `sha256`.
2. Create a separate JSON array in `$HOME/pf2e-approvals.json`. Each object contains `publication` (exact source title), `license` (`ORC` or `OGL`), `attribution` (full string), `records` (list of approved hashes), and explicit booleans `ai` and `export`. Keep both false unless the relevant use has been cleared. Approve just one variant per record. An empty array withdraws all templates.
3. For ORC include all required source attribution, copyright and modification credits. PWQ adds the licence declaration and reserved material statement. For OGL supply the entire 1.0a licence with complete Section 15, copyright notices and identification of Open Game Content. The checks for required text are structural only. A qualified reviewer must verify completeness. Notices are public under **Licenses → Game content**. Never put secrets or source text in a notice.
4. Generate the distributable catalogue from the same source. For Compose set `PWQ_PACKS_DIR` to an absolute path. Only the published file belongs there.

```sh
export PWQ_PACKS_DIR="$HOME/pwq-packs"
python3 scripts/pf2e-cache.py --ref v14-dev --review "$HOME/pf2e-approvals.json" --container-readable --output "$PWQ_PACKS_DIR/pf2e.json"
docker compose -f deployment/compose/compose.yaml -f deployment/compose/pf2e.yaml up -d
```

#### Serving and operating either format

The [optional overlay](examples/pf2e.yaml) mounts this directory read-only. Allow the container user to traverse the directory. Only the generated index is made readable by other users with `--container-readable`. For a native server set `PWQ_PF2E_CACHE` to the absolute JSON path on each replica and omit that flag when the service runs as the index owner.

- Add `--daily` to the Python command under a process supervisor or run the single refresh from a daily timer. The updater checks the upstream revision, fetches the PF2e pack tree on change and atomically replaces the index after a successful build. The server picks up replacements at the next search. A failed refresh leaves the previous file in place.
- To read an existing checkout offline, replace `--ref v14-dev` with `--source /path/to/pf2e --revision local`.
- Replace scheduled generator copies and specify either `--policy` for format 7 (`policy-mechanics-v1`) or `--review` for format 6 (`reviewed-content-v1`). Manual approvals lapse whenever their projected record changes. Policy approvals are regenerated against each source revision. The index limit is 48 MiB. A rejected refresh leaves the previous catalogue on disk. To withdraw a catalogue immediately, unmount it from all replicas.
- The editor sends source IDs. The server attaches its own notices, retains them on edits and campaign transfers, and refuses mixed OGL and ORC sources. Removing a component does not automatically remove its credit. Saved notices survive refreshes. Reusing a component after its source disappears may require renewed review. Old drafts and manually entered text have no inferred provenance. Review these separately before transfer or AI use.
- AI reads require all tracked sources to allow AI. Template searches omit descriptions. The wizard MCP key retains the union of credits from eligible template, component, encounter and action reads, even when a model omits citations. Rotate the key for a separate work or incompatible source. The union must fit 32 credits and 24,000 encoded bytes. Never shorten a notice to fit an export. Inline proposals must fit 32 KiB. A format 7 export requires both peers to advertise `wizard_notices`. The complete request must fit 192 KiB with at most 128 KiB per declaration. A saved creation retains its original notices in PostgreSQL even if the index is withdrawn.
- Search returns up to 20 matches per page. Use **Next page** to reach the remaining templates. Use the item and monster tabs for compatible equipment and NPC statistics. Encounter templates start with a pair of creatures. Look under **reference** for compact entries such as classes, feats and spells. Mechanics take priority within the draft budget. For explicitly reviewed format 6 prose, public text is limited to 3,000 characters per creature and 500 per feature. Private notes, scripts and artwork are excluded. Copy a fresh template for the new fields. Existing drafts stay unchanged. Check the proposed statistics against the rules and installed world before importing.
- For campaign transfers, enable the same system in the destination first. The source requires permission to copy and the destination requires both edit and copy access. A stale revision requires a refresh. The copy remains usable if the pack cache later changes.

### Create a document in Foundry

Configure the [campaign relay](#set-up-a-foundry-relay) and forward WebSocket upgrades for `/v2/browser-choices` (temporary GM name lookup) and `/v2/browser-wizard` (reviewed creation) with the original Origin header. Sign in to the PF2e world as the active full GM and connect the module to the campaign relay.

In the hybrid browser, open a saved creation and check its relay and world. On a paired deployment, choose **Send for GM approval**. No desktop token is needed. The browser has 30 seconds to deliver this one proposal. In Foundry, the GM has 90 seconds to approve or decline it. If confirmation is interrupted, check the world before sending again. The module refreshes the affected directories and combat tracker after creation.

**Self-hosted pairing.** Generate a unique signing key for each world with `openssl rand -hex 32`. Set it as the world's `wizard_secret` in the relay configuration. On every PWQ Server replica, supply `PWQ_WIZARD_BINDINGS` as a private JSON array. Each entry needs the exact workspace and campaign UUIDs, approved relay origin, world ID and the same 64 lowercase hexadecimal characters in `secret`. For example, replace the placeholder below before starting the services.

```json
[{"workspace":"11111111-1111-4111-8111-111111111111","campaign":"22222222-2222-4222-8222-222222222222","relay_url":"https://relay.example.org","world":"lantern-coast","secret":"<unique wizard signing key>"}]
```

Keep the key out of source control, logs and browser settings. Configure both [origin lists](#browser-relay-access) and restart the relay and PWQ Server. Use one relay process per world. Its short-lived replay cache clears on restart. Managed relays provision signing keys automatically.

**Legacy pairing and lookups.** On deployments without signing, enable **Allow desktop library**, close any other GM library reader and choose **Review for Foundry**. On a trusted HTTPS site, enter the separate GM desktop library token and choose **Send for GM approval**. Live name lookup also needs this separate permission. Never enter the GM roster or registration key.

For new documents, check that the Foundry preview names **PWQ Exports** before approving. A standalone item match offers **Use existing** instead. Upgrade the module and relay together if the preview only mentions an encounter journal. The saved PWQ entry stays in your library.

- **Items and monsters** go into the [export folder](../foundry/index.md#find-your-exports) in Items or Actors. Review creature actions before choosing **Create**.
- **Encounters** create a private journal and an inactive 40 × 40 square-grid Scene of the same name. Open **Scenes → PWQ Exports** to find the map. The Scene links to the journal. An unstarted Combat links to the Scene. The combat tracker may show the generic name **PWQ Encounter**. The connector keeps the Scene out of navigation and leaves your current Scene and Combat alone.

**Manual damage** stays in the strike description for GM adjudication. Prepared, spontaneous, innate and focus entries carry casting statistics and slots. The active GM’s connector resolves [item references](../foundry/index.md#link-to-foundry-items) and embeds matched spells and rituals. Prepared slots point to the NPC’s own spells. Check the preview for missing, ambiguous or mismatched spells and add those manually from the private NPC notes. Unmatched labels marked **Text only** stay in notes or the item description. Preserved records stay in PWQ. Update the connector and relay together before sending these proposals.

For encounters of up to 24 creatures, match each group to a world NPC in Foundry and select **Preview hidden tokens after saving**. Enter the starting column and row, counting from 1 at the top left. Review the NPCs and positions on the new Scene. **Leave encounter empty** is the default. **Add tokens and combatants** places hidden, unlinked tokens and hidden combatants without rolling initiative or starting combat.

Foundry saves the documents in separate steps. If the connection drops, or PWQ reports a partial export or a duplicate, inspect Journals, Scenes and the combat tracker before taking further action. Check token placement separately. PWQ never retries an uncertain write automatically.

## Link a recorded Foundry event

Select a shared session and open **Foundry**. Filter recorded events by type or search for an actor, speaker, title or result. Checks with a verified face display the die and adjustment separately. Rolls that only supplied a total keep that total. **Open in transcript** returns to the original row.

With permission to write Knowledge and copy this transcript, choose **New linked event**. Write the entry in your own words, check its audience and save. The form starts with an unverified Event and an exact citation. Readers see linked titles in **Foundry** only when they can access both the citation and the entry at the cited session revision. A later session edit makes those links stale until an author reviews and saves the citation again.

The server view reads recorded public events from published sessions. The desktop relay and world document catalogue stay separate.

## Review a shared transcript

In the browser, an editor can use **Marker** beside a transcript line (the bookmark icon in the current interface, **＋** in classic) to start a **Chapter**, mark a **Scene** or flag it for **Review later**. Give the marker a short title. For review flags, choose an editor with access to this session or leave the flag unassigned. Everyone with access to the transcript can see these markers and titles. Assignment does not grant access.

In an unmarked session, **Chapters & review → Mark first line** opens an unsaved marker for the first transcript line. Open **Chapters & review** or **Review Queue** and click a title to jump to the starting line. The queue shows unreviewed flags first. Select **All issues** to include reviewed ones. Use **Edit** to mark a flag **Reviewed**, reopen it or change the assignee. These annotations are shared on the server and stay separate from private desktop markers.

## Browse campaign Knowledge in the browser

Select a campaign, open **Knowledge**, then choose **New entry**. Give the entry a category, a title and a description. A transcript citation is optional. Add a story date or an inclusive range for the timeline. A **Quest** can also track progress independently of its claim status.

- **Journal** shows server entries you can read, including shared notes and handouts. Device-only notes stay in **Notebook**.
- **Board** groups entries by claim status or collection. Choose **Quests** to group objectives by progress.
- **Graph** centres on one entry. Arrows show the direction of links. Dotted lines connect entries that share a transcript citation without a direct link. Choose a neighbour to centre it, the back arrow to retrace a step, or **Open entry** to read it. Use the page arrows for more than eight neighbours. Search narrows the visible entries and links. **List** offers the same navigation without the diagram and opens automatically on narrow screens.
- **Timeline** orders entries by story date. Use the sort arrow beside search to switch between **Newest first** and **Oldest first**. Undated entries stay at the end in either direction.
- **Transfer** opens the campaign library for reuse.

Search and unread filters apply across views. Clearing the search restores visible neighbours hidden by a filter.

## Start before your first recording

Choose a workspace you own, or use **Workspace settings → Create workspace**. Select **New Campaign**, enter a name and choose **Save**. Open **Notebook** or **Knowledge** from the campaign tabs. You can now create a handout, write a Knowledge entry and configure invitations and session permissions before recording.

Use **Campaigns** in Notebook to reopen navigation. The search field checks campaign and session names across the entire workspace, even before you choose **Show more**. Select a campaign and open **Campaign settings** to manage its members. Withdrawing the last session leaves the campaign and its materials available.

Desktop publication also creates campaigns automatically. Campaign identity comes from its ID, so choosing the same name on desktop and in the browser creates two independent campaigns.

## Reuse Knowledge across campaigns

In the hybrid browser, select the campaign name in the top bar. **Personal** opens **My knowledge**. Use the workspace selector to switch groups, or select **Workspace** to open its shared library if you have access. The campaign list reflects only the selected workspace. Choose a campaign to open its home, expand its arrow to jump to a session, or search for either by name. The cloud and campaign settings controls stay beside the campaign name.

Open **Libraries** while signed in. A single account can create or join multiple workspaces. Choose a workspace and campaign first if you want to see those libraries alongside **My knowledge**.

In the hybrid browser, open **Knowledge → Transfer**. The **Source** heading names the library you are searching. Switching source clears that search. Choose an entry to see its audience and the destinations you can use. The settings cog beside the library actions opens your sharing defaults.

1. Write a page in **My knowledge**. This library belongs to your account. Only you can read these originals, even when your default for shared libraries is **Members**.
2. Choose **Promote to** and review the destination workspace and audience. If the destination permissions cannot be verified, close the preview and reopen the entry to check them again. Promotion creates a separate version that you can adapt to this group.
3. In the workspace library, promote the page to the selected campaign. Repeat for another campaign to reuse the same world. The resulting Knowledge entry starts unverified. Open **Source** to revisit the parent. The version number identifies the revision used at promotion. Editing or removing a parent does not rewrite its descendants.

Promotion is for your own writing and goes down one tier at a time. A reader needs explicit cloning rights and, in a campaign, copy access to take a page back into **My knowledge**. That independent copy starts private with inheritance and further cloning off. It includes text, title and category. [File transfers](api.md#reviewed-knowledge-transfers) use the same checks.

### Inheritance and exceptions

Use **My sharing defaults** to choose **Only me** or **Members**, and decide whether readers can clone text. Your choices affect your own inheriting documents. A campaign uses your closest override, looking first at that campaign, then the workspace, then your account. Without a choice the defaults are private and cloning off.

For example, share a world guide with workspace members but give one campaign a private default while you prepare a surprise. The workspace guide stays shared. Pages inheriting from that campaign become private. A change applies immediately to existing inheriting pages as well as future ones. A change of audience clears the existing discussion and reactions. Downloaded copies cannot be withdrawn.

Open a page's **Permissions** and clear **Inherit permissions** to keep an exception. Set **Individual members** or **GM only** in Notebook. Changing cloning rights alone keeps those recipients. Enable inheritance again to replace the exception with your current defaults. A private note stored on a device is outside this hierarchy.

## Invite someone

In the server's browser interface choose a workspace and choose your initials in the top right, then **Security**. Choose **Invite member**. Pick a role and scope. Create or publish a campaign before inviting people if they should only see that campaign. **All current and future campaigns** also grants access to campaigns added later. Choose **Create invitation → Copy link**. Send it privately. The link and the displayed code share one use and expire after 24 hours. Anyone who receives the link can respond until it is reserved, used, revoked or expired.

If the server has an [SMTP relay](deploy.md#optional-smtp-relay), enter one **Recipient email** and choose **Send invitation** to email the link. **Create invitation** alone never sends mail. Check the scope before sending. The link can be used by whoever holds it, even if the email is forwarded. If the relay fails, copy the existing link or revoke it before creating another.

Open the link in a browser. PWQ shows the signed-in username, workspace, scope, role, initial session restrictions and expiry. Check the account and choose **Accept** or **Decline**. Declining retires the invitation without joining. To decide later, close the dialog and use **Review invitation** in the header, or reopen the link before it expires.

If asked to sign in, use your password, a previously linked provider or **QR login**. You can also choose **Sign up**. Stay in the same tab through sign-in. A new tab can ask one open, signed-in PWQ tab on the same origin to handle the decision in browsers supporting shared workers. If several tabs respond or none is available, sign in directly. No login token passes between tabs.

**Workspace only** is the default. The member joins the workspace library without access to any campaigns. Invite them separately to each campaign, or deliberately choose **All current and future campaigns** for broad membership. A direct campaign invitation alone grants no workspace library access. Accepting a later **Workspace only** invitation adds that library and keeps your campaign role unchanged. After accepting a campaign invitation, choose a character to share or dismiss the picker.

For a single campaign the browser starts with **No sessions until granted**. The new member can read materials shared with them and use the Notebook according to their role. No sessions, references or recordings are shared until you set session access. Choose **All current and future sessions** only if immediate access to transcripts and recordings is appropriate. Older invitations and invitations to a whole workspace apply the role defaults immediately.

Keep the short reference shown beside the code. Open **Pending invitations** in **Workspace settings → Members** or **Campaign settings → General**. Filter by workspace only, all current and future campaigns, or a campaign you own. Match the reference, role, initial access and expiry before choosing **Revoke**. You cannot retrieve the code from the list. If the invitation was used in the meantime, review the member’s access separately. **Expire all invitations** previews the workspace-wide count and affects every campaign in the workspace. If the set changes before confirmation, reopen the preview.

New users on invitation-only servers need the URL to register. Ask the sender for the full link if you received only a code. Existing users can still redeem the code directly in **Workspace settings → Join workspace**. Each account has a default role and scope per workspace. The workspace owner can change the default role directly. Use another campaign invitation to add a campaign without expanding access to all campaigns.

| Action within scope | Viewer | Player | Editor | Owner (GM) |
| --- | --- | --- | --- | --- |
| Read shared transcripts, highlights and materials, play uploaded audio | Yes | Yes | Yes | Yes |
| Write notes and knowledge, comment, reply and react | — | Yes | Yes | Yes |
| Edit speech and shared highlights, create handouts, confirm claims, request jobs | — | — | Yes | Yes |
| Use the GM audience and Campaign wizard | — | — | — | Yes |
| Publish a session | — | — | If delegated | Yes |
| Withdraw sessions, manage access and invite campaign members | — | — | — | Yes |

GM rights in PWQ follow ownership. Marking a speaker as GM for transcription changes attribution only. Foundry handles its own GM permissions.

## Bring a character to a campaign

On the server website, open the account menu and choose **Security → My characters** to create a private character. An account can have several characters. Creating one does not join a campaign or give anyone else access to it.

If you already belong to the workspace, use **Join workspace** with a campaign invitation code to add another campaign to your existing scope. You can be in several campaigns without seeing the other campaigns there. A new code cannot upgrade a campaign you already belong to.

Under **Campaigns**, choose **Characters** beside the campaign. Add one of your characters and confirm the audience. Campaign members see the character name and account username. Viewers can read this roster. You or the campaign owner can remove an assignment. Leaving a campaign removes your assignments there only. Remove all assignments before deleting a character. Roster changes leave transcript labels unchanged.

The campaign owner can choose **Set level** next to an assigned character, select a level from 1 to 20 and save. Choose the current level to change it, or select **Not set** to clear it. Members see the level only within that campaign. Using the same character in another campaign leaves its level there unchanged. The Campaign wizard receives the list of assigned levels, including missing values, without character names or account identifiers.

### Invite a temporary viewer

For a visitor who is new to the workspace, choose a single campaign and **viewer**, then set **Access duration** to 6 hours, 24 hours or 7 days. The invitation itself lasts 24 hours. The visit starts when accepted. Visitors can check the end time on campaign Home. Workspace owners can see it in Members and remove a guest early. Choose **No sessions until granted** to start with shared writing alone. A guest can read permitted transcripts in the browser but cannot download them, play recordings, edit or take ownership. A person can still retain information they see.

**Session access** shows when the visit ends. The server checks expiry on subsequent requests and live subscriptions. Previously displayed content may remain on screen. Remove the member to end the visit early. Temporary visitors cannot combine a second membership in that workspace with the visit. After expiry or removal, issue a new invitation for the required scope.

## Choose session access

**Preview as** updates while you edit. It counts existing transcripts and recording tracks that would be available under the proposed policy and pages through five sessions at a time. For longer lists, search by session or track name without clearing hidden choices. Switch **Review sessions** between visible sessions, access changes and sessions with no transcript or audio. A track swap shows both the added and removed counts even if the total stays the same. Switching views leaves your draft intact and never saves it. The writing count covers your own saved notes, handouts and Knowledge visible to that member. The breakdown distinguishes campaign-wide sharing, direct selection and GM-only access. It includes inherited audiences and excludes other writers’ documents. The preview also explains whether the member can keep device copies and whether publishing includes new sessions. Guests always see browser-only access for permitted transcripts. Use each document’s audience controls to change who can read it.

In the browser, open **Campaign settings → Session access** as the campaign owner and select one member. Their invitation and campaign role set the starting permissions. A narrower campaign role on return overrides the default workspace role. Leaving a campaign or losing membership takes precedence over every setting here.

Check whether the role comes from the workspace or campaign and whether a separate session policy applies. The preview compares your draft with the saved permissions for existing transcripts and recording tracks. Swapping two sessions can show both an addition and a removal even when totals stay the same. The two **All current and future** controls determine coverage for future resources. Only **Save access** applies the draft.

- **Sessions** controls which session names and contents the member can see. Turn off **All current and future sessions** to choose individual sessions. Leave the list empty to keep only Notebook access.
- **Read transcripts, highlights and references** and **Play recordings** work separately. For example, share the transcript without sharing voices. Limit playback to selected **Track names** if necessary. A name such as `speaker` matches that track in every allowed session. Check the contents of mixed recordings before sharing them.
- **Allow device copies and exports** permits regular session downloads, including offline readers and the web editor. Disable it for browser reading and playback only. This controls PWQ’s download paths. Readers can still retain what they see and hear, and already saved copies remain on their devices.
- **Edit transcripts and upload recordings** is available to editors. Editing requires transcript access. Uploading requires permission for that track. Worker jobs require transcript, copy and edit access. Changing permissions revokes current browser playback grants and cancels jobs that lose access.
- **Publish and replace sessions** lets an editor with transcript, copy and edit access replace whole transcripts within the selected sessions via the API. Only **All current and future sessions** allows new session IDs. Confirm this grant carefully. It never grants withdrawal, invitations or ownership. A role change clears delegated publication.

Choose **Save access** before switching members. If another owner action changed the membership or permissions, reopen the dialog. A new campaign owner receives full session rights. A fresh invitation after removal creates a new membership. Use **No sessions until granted** if the previous access should stay restricted.

Notebook audiences, discussions and GM secrets are independent. The server withholds transcript citations when their source is unavailable for copying. A quotation or picture in the body of an entry remains visible to its audience. Review those entries before inviting someone even if you plan to share no sessions.

## Manage a workspace

The browser opens **Workspace settings** on **General**, with the selected workspace and its available actions. Owners can check recording usage there, open **Members** to search by name or role and manage invitations, or use **Workers** to register or revoke processing workers. Choose **Campaign settings** for a single campaign. Its **General** section shows your current role. Opening **Session access** as an owner previews session and track access without changing the audience for notes and Knowledge.

In the browser choose **Workspace settings → Members**. Use a browser login for administration. A device token cannot change permissions.

- **Change role** updates a member without another invitation. The scope, explicit campaign ownership and separately rejoined campaign roles stay in place. Switching to Viewer or Player cancels queued and running jobs for that member in the workspace. A changed membership requires refreshing Settings before retrying.
- **Transfer ownership** gives the selected workspace-wide member the workspace and every campaign remaining in it. Resolve any pending campaign offers and disconnect managed relays first.

### Keep campaigns when transferring a workspace

1. Review the campaign list. By default all campaigns go with the workspace. Select any you want to keep and choose another workspace you own or name a new one. You can keep all, some or none.
2. Review the destination and successor, then type `TRANSFER` to confirm. PWQ moves the selected campaigns first. They start private in the destination, with the same rules for invitations, links, integrations and private jobs as [individual campaign transfers](#accept-or-cancel-a-transfer).
3. The successor becomes owner and GM of every remaining workspace campaign, even those they previously left. You become a workspace editor. Earlier invitations expire. Campaigns already owned separately by another person under older releases remain theirs.

The entire change succeeds or fails together. If the campaign list changes before confirmation, review it again. On a managed server, the incoming owner's plan must cover the campaigns and storage they receive. If the transfer fails, both owners keep their original campaigns and no empty destination is created.
- **Workspace activity** shows the latest 50 administrative changes. Choose **Load earlier activity** for another page. This owner-only history starts at the upgrade and records member names, role changes, invitations, ownership and departures. It omits campaign names, transcript text, tokens and codes. It is stored in the workspace database and does not provide tamper-proof logging.

## Leave a campaign

In the browser, open **Campaign settings → Membership** and choose **Leave campaign** or, as owner, **Transfer or delete campaign**. Confirm to remove your access on every device. Your shared contributions stay with that campaign. Your account, local archives and other campaigns stay intact. To end only your current login, use **Sign out**.

The workspace owner starts as the owner of each campaign. An owner has two choices when leaving.

- **Send transfer** offers the campaign to a current member. If necessary, invite them first and wait for them to join. Guests cannot receive a campaign. See [Accept or cancel a transfer](#accept-or-cancel-a-transfer).
- **Delete all campaign data** requires typing `DELETE` and choosing **Delete campaign**. This permanently removes server sessions, revisions, materials, discussions and jobs for everyone. Server access to recordings ends immediately and the server queues the files for deletion. Local copies, backups and storage-provider version histories are unaffected. The deleted campaign ID cannot be republished to this workspace.

To return, request a new invitation for that campaign. Rejoining grants the role in the invitation. It never restores ownership.

### Accept or cancel a transfer

1. Finish live sessions, recordings, uploads and worker jobs. Resolve pending suggestions and intelligence drafts. Disconnect a managed relay before sending the offer.
2. Sending moves the campaign into a staging workspace with no members. Everyone loses access while the offer is pending. The sender can cancel in **Account → Campaign transfers**. Campaign invitations, public links and Wizard keys are revoked immediately.
3. The recipient opens **Account → Campaign transfers**, selects the offer and chooses an existing workspace they own or **Create a new workspace**. Select **Accept transfer** or **Decline transfer**. Declining or cancelling restores the source campaign, prior membership scopes and private job history. Issue new links and credentials if needed.
4. Acceptance moves sessions, recordings, notes, discussions, Knowledge and Wizard creations. Only the recipient has access initially, even if the former GM belongs to the destination workspace. Invite players again and reconnect integrations. Private job history stays out of the transfer.

On a managed server the sender's campaign and storage quotas stay reserved until acceptance. The recipient needs room under their own plan for the campaign and its storage. A failed acceptance leaves the offer pending. Membership alone consumes no owned campaign slot.

## Choose where to save

When creating a note, handout or Knowledge entry, look in the top right of the editor. The icon shows the current destination. Click it to switch before saving.

- **Home** keeps the document on this device. The desktop starts here. In the browser, private notes live in this browser profile, scoped to your account, workspace and campaign. Clearing site data removes them. Home is unavailable when the session forbids copying.
- **Globe** saves directly to PWQ Server. The server browser starts here. On desktop, switching to the globe removes the local draft and keeps the unsent text in memory. Choose **Review before sharing**, check the audience and finish with **Save to server** before switching campaigns or closing the app.

The dropdown beside the globe starts with the audience from **Preferences**. **Only me** stores the document on the server for your account. **Individual members** requires you to choose readers in the current campaign. **Campaign members** includes the whole campaign. **GM only** is available to GMs and falls back to **Only me** elsewhere.

In the public demo, both destinations are simulated in the current tab and reset with the sample campaign. In the GPUI browser prototype, **Demo · Private** and **Demo · Campaign** identify the two temporary libraries. Neither sends your draft to a real campaign.

### Compose in the GPUI browser prototype

Open **Notebook → New note**. Choose the type before saving. The available options depend on your role. Changing the type updates the title and save action. **Choose PNG** attaches an image to your draft. Use **Preview** to check the result and **Edit** to return to the draft. Check the audience and any sharing confirmation before publishing.

The prototype and desktop use the same heading, bold, italic, list, callout and task tools. Select text for emphasis or place the cursor in a line to format the block. Selecting a line with its trailing newline leaves the next line untouched. Formatting preserves illustration markers.

## Write in the desktop app

Choose a campaign and open **Notebook → New**. Write a **Note** or change its type to **Handout**. Notes and handouts can include a cover and four inline PNGs. Each must be static, up to 2048 × 2048 pixels and 512 KiB after processing. The desktop strips image metadata and file names. The browser also strips metadata from new PNG uploads. Check what is visible in the picture itself before sharing.

- **Save** keeps the material private in this campaign on this computer. Local drafts are saved as you type. Choose **Keep draft** to set one aside, then **Resume draft** to finish it. **Discard draft** leaves any earlier saved version intact.
- **Link sources** lets you cite a transcript line or connect local notes, Knowledge, highlights and reference sections. **View in transcript** opens the original line if it is still available.
- In **Knowledge**, give an entry a subject and category and choose its status. The default is **Unverified**. Sources are optional. Filter by category or status to compare different accounts of the same event.

These tools work without a server or an Obsidian vault. Private materials and unfinished local drafts are in the campaign’s `.callnotes/Notebook.json`. Include it when backing up the campaign. Sharing a session or sending it to a paired phone does not publish these notes.

### Illustrate a desktop note

Choose **Add inline PNG**, give the picture a short description, then put the cursor in the paragraph it belongs to and choose **Place after paragraph**. Repeat to move the same picture. **Preview** shows the layout. Use **View image** to load a picture. Unplaced images appear at the end. Deleting a placement line returns the image to the end. Use **Remove image** to detach it.

Everyone with access to the document can see all attachments. Keep concealed maps in separate restricted notes. When saving a private copy of a server note, open every image first. Use an up-to-date server to publish illustrated notes.

## Format and connect notes

Use **All**, **Notes** or **Handouts** in Notebook to narrow the document list. In the browser, **All** includes visible Knowledge entries. Search and **Unread** apply within the chosen type. Follow a link to open its target even when the current filters would hide it. **Clear filters** restores the full authorised list after an empty search.

Notebook shows the matching speaker and dialogue beside a citation when the current transcript is open, the source revision matches and you can read and copy the line. Select its timestamp to return to the transcript. A source in another session or an older revision can appear as a timestamp without an excerpt. Opening it checks access again.

Choose **Insert outline** on an empty new note, handout or Knowledge draft to start with headings for its category. In the browser you can select a different category in **Details, images and links** before inserting. Changing categories does not replace your text. Review the draft and its audience before saving.

On desktop and in the hybrid browser, place the cursor on a line or select several lines and choose **Task**. Each selected line cycles from text to an open task, then to a completed task and back to text. Preview shows the checkboxes. The saved text uses ordinary Markdown (`- [ ]` and `- [x]`). Illustration markers and empty lines within a selection stay intact.

Notebook and Knowledge share a formatting toolbar. Hover over an icon to see its name. Select text in a note, handout or journal entry and use **Heading**, **Bold**, **Italic**, **List** or **Callout**. The eye icon opens **Preview**, including links and emphasis. Use the pencil to return to editing. You can also type Markdown such as `## Next stop`, `**Clue**`, `*emphasis*`, `- A task` or `> A warning`. Enter tags separated by commas. Use **Link source** for local connections. For server copies, select **Related** entries during review or in the browser editor. Use **Backlinks** to open the notes that point here. Each incoming note appears once, with its relationship when one was specified. Private links stay separate from server links. A link never grants access to its target.

In the server browser, Knowledge entries can have tags, related entries and one cover PNG. Every reader of an entry can see its tags and cover. Each reader sees links and backlinks only between entries they can read. Use a note or handout for secret blocks and inline illustrations.

### Secrets

As a GM, use **Add secret block** to keep text out of the public body. Save the note, open the server copy and select the closed eye (**Reveal**) in the block. Confirm to show it to everyone who can read that entry. Select the open eye (**Hide**) and confirm to withdraw it again. New and edited blocks start hidden. Remember that changing the audience can give more people access to a revealed block.

The server withholds hidden text from non-GM readers. A GM also needs permission to read the note itself. Only the GM author can reveal or hide blocks. Hiding cannot erase copies a reader already saved. Keep sensitive details out of the title, tags, pictures, comments and ordinary text. Private desktop drafts can include secret blocks before sign-in. Only a GM can publish those drafts.

## Preview a reader’s copy

During desktop review, set the audience and select a non-GM member under **Preview as**. The preview shows the proposed text, tags, shared image and unchanged, previously revealed secrets. Your draft stays on this device. When the audience stays the same, you can page through the server discussion. Use the back arrow beside the reader’s name to return to review. Nothing is saved by previewing.

For an existing shared citation, select **Check shared source** to request its timestamp and up to 500 characters from the server. The server checks the saved note and session revisions, the current audience and both accounts’ transcript and copy permissions. Neither your local transcript nor unsaved edits are sent. If the reader is new, the source has changed or verification fails, the preview omits the excerpt. Select the circular arrow to check again. Refreshing the note clears the excerpt.

[Preview as Finch showing a verified timestamp and quote, the discussion, a reply and a reaction count (archived 0.6.6 view)](https://github.com/vechs/power-word-quill/blob/a55b253b249b16adca64dc5d656671114303d1af/docs/images/server-reader-preview.png)

The preview shows comment authors, dates, reply numbers and reaction totals. It omits personal indicators such as unread messages, your own mentions and the reactions you chose.

The preview omits private links, Knowledge covers and relations where the reader’s access cannot be verified. It uses the latest available membership list and leaves the surrounding editor visible. Keep your screen private. The server checks permissions again at access time.

## Share from the desktop

[Sign in](desktop.md) and open the campaign you want to share. A linked publisher uses its configured workspace. Other signed-in members can choose a workspace under **Connect materials for this campaign** for this visit. PWQ requires the same campaign ID on both sides and at least one published session. An unrelated campaign with the same name will not work. If you do not have the campaign locally, use the server browser interface.

1. Choose a saved note, handout or claim and select **Share**. Review its contents, source, destination and recipients. **Only me** is the default, even for an owner.
2. Choose **Selected members** for specific readers, **Campaign members** for everyone with campaign access or **GMs** for a GM discussion. Select **Save to server** to create a separate server copy. The original stays on this computer.
3. Open the saved private original to see the workspace, server address, audience, revision and last server change. Older publications may have no timestamp until their next change. **Compare and update** stages differences in the title, text, transcript citation, tags or Knowledge classification. Compare the current server copy with the proposal, then choose **Save to server** or **Back**. The update retains server images, relations and secret blocks. A change by another device blocks a stale update.
4. Use **View server copy** to edit the published version. Choose **Review update** before saving changes. If its source or version changed, compare the current line and server copy first. Use **Save private copy** to keep your edits locally before closing or switching campaigns. Open an attached image first if you want to keep it.
5. On the server copy, choose **Stop sharing** and confirm to make it private again. This works even if a cited line changed. Use **Remove** on the server copy to delete it. Changes apply to future access. Copies people already saved stay with them.

Use **Refresh** to request the latest server materials. The open workspace also checks periodically. When offline, the private notebook remains available. Shared copies require server access. Publishing to Foundry is a separate action with its own audience.

## Suggest and review edits on desktop

Open a **server copy** in Notebook or the Knowledge Journal. Choose **Suggest changes** on another member’s entry. Edit the title or text and select **Send to author**. Only changed fields are sent. Reopen **Suggest changes** to inspect or withdraw your existing submission. A suggestion remains private between you and the author. An unsent draft only exists in this panel and can be lost on refresh if the version or access changes.

On your own entry, **Review & history** shows pending suggestions and saved text revisions. Desktop and browser reviewers see removed words crossed out and additions underlined. A large rewrite can appear as a single marked passage. Open one to compare its title and text with the current copy. Select **Use this change** separately for each field, then **Apply selected** or **Restore** and **Confirm**. To decline an entire suggestion, leave all fields unselected and choose **Reject** then **Confirm**. Publication clears other pending suggestions. Recheck the audience before restoring an earlier version. Only the title and body are restored.

For an optional count of other people reviewing this version, choose [Review together](#review-together). Switching away from the window or leaving the current review panel stops your participation.

## Suggest and review edits in the browser

Open **Notebook**, choose another member’s entry and select **Suggest changes**. Edit the title or text and select **Send to author**. The browser keeps your unsent draft in memory while the dialog is open. Only you and the author can see your pending suggestion. To replace it, withdraw it first. Viewers cannot propose edits.

As the author, choose **Review & history**, open a suggestion and compare it with your current version. Check each field you want to publish. Leave both unchecked to reject the suggestion. **Review decision** asks for confirmation. A new material version expires all outstanding suggestions for the previous version. If a conflict occurs, review the latest wording and audience before proposing again.

### Combine two suggestions

If two people suggest edits to the same version, select the two checkboxes in **Review & history** and choose **Compare together**. PWQ can combine a title edit with a body edit, identical changes or changes to separate lines. It treats the span from a person’s first changed line to their last changed line as one edit. If the spans overlap or the titles disagree, review the suggestions separately.

[Selecting two proposed edits on desktop (archived 0.6.6 view)](https://github.com/vechs/power-word-quill/blob/a55b253b249b16adca64dc5d656671114303d1af/docs/images/peer-selection.png)

Check the combined wording and choose **Publish together**. Confirm only if you want every change in the preview to reach the current audience. The author’s history credits both contributors. Publishing expires any other pending suggestions. To accept just one field, open an individual suggestion instead.

[Reviewing the combined edits before publication (archived 0.6.6 view)](https://github.com/vechs/power-word-quill/blob/a55b253b249b16adca64dc5d656671114303d1af/docs/images/peer-comparison.png)

### Review together

On desktop or in the browser, in a shared entry’s **Review & history** or **Suggest changes** dialog, choose **Review together** to join a count for that version. Each participant sees how many **other accounts** joined. Two devices belonging to one person count once. The count never displays names, selections or unsent drafts. In a small group, people may still infer who is present. The server needs the account and device IDs to apply access and count each participant once.

Select **Leave review count** to stop. Hiding the browser tab, closing the review or changing the version ends participation. After a lost connection the count expires within 45 seconds. You can still edit independently when the count is unavailable. In the browser, the author can refresh new suggestions without closing the review.

The author’s private text history starts with the version present at upgrade or creation. Compare an older version, select the fields to restore and confirm publication to the **current** audience. Restoration creates a new version. It leaves secret blocks, access settings, images, citations, tags and links alone. Check older wording for anything you no longer want to share. Removing a material deletes its history.

## Discuss a material

Expand **Discussion** on a note, handout or Knowledge entry. Select an emoji to add your reaction and select it again to remove it. Post a comment or choose **Reply** on a comment. Each message can contain up to 4096 UTF-8 bytes. Viewers can read shared discussions. Players, editors, GMs and owners who can see the material can also participate.

When signed in, comments and reactions go to the server. On desktop, a private entry with a matching published copy opens that copy’s discussion. Otherwise, share the entry first or open an existing server copy. Android requires opening the server copy. Earlier private discussions, local links and event dates stay on their original device. A shared transcript citation is checked against the published session. Any excerpt you inserted in the body is visible to everyone who can read the copy.

### Post a comment and react

On desktop, Discussion uses the same submit key as the transcript editor. In the browser, the selector below the comment lets you choose which key posts. By default, Enter posts and Shift+Enter starts a new line. You can reverse those keys. The browser remembers the choice on this device.

Use **Add reaction** below a particular post or beside the note’s reactions. On the web, choose from the grid or enter a single emoji with your system keyboard. Arrow keys move through the grid. On desktop, use **+** to open the quick choices and the emoji input. Flags, skin tones and joined emoji count as a single reaction. Select a reaction again to withdraw it.

In the browser, the campaign owner can open **Add reaction → Upload emoji**. Choose a PNG, JPEG or WebP image up to 4 MB and give it a unique name of up to 24 lowercase letters, numbers, hyphens or underscores. The browser creates a small static image. Each campaign can hold 32 custom emoji. Everyone in the campaign can see them, including members who cannot see the note where you uploaded one. Use **×** beside a campaign emoji and confirm to remove it and all its reactions across the campaign.

### Follow a discussion on desktop

Open **Discussion** on a server copy in Notebook or the Knowledge Journal. **Follow discussion** adds alerts for new comments. **Unfollow** stops them. To notify a specific campaign member when posting a comment or reply, choose **Mention** and select a name. The comment remains visible to everyone who can read this entry. Only members with access receive alerts.

Use **Unread** above the notebook or journal list to show entries with outstanding alerts. Your search and category still apply. Open **Discussion** and select a numbered **Comment** or **@You** link. PWQ loads the corresponding page, highlights the comment and scrolls to it. **Mark read through** clears your alerts up to the last comment on that page, including earlier pages. Other accounts keep their own unread state. Unfollowing does not clear old alerts or stop mentions.

These controls require a server with discussion alerts. A previous server still supports ordinary comments and reactions. An offline private discussion has no server subscriptions or mentions.

### Follow a discussion in the browser

In **Notebook**, open **Discussion** and choose **Follow discussion** to receive new comment alerts in the campaign notebook. Viewers can follow too. **Unfollow** stops new alerts from that subscription. Mentions still arrive independently. To notify one member, select them in **Mention someone** before posting. The comment goes to the full discussion audience. A mention never grants access.

Use **Unread** to filter the notebook. Select an entry, then choose a numbered comment or **@You** to open its exact place in the thread. Up to twelve unread links appear at once, oldest first. **Mark read through** clears your alerts up to the indicated comment, including earlier pages. Later messages stay unread. Other readers keep their own markers. For notes with transcript citations, **Source** returns to the line in the published session.

These alerts appear in the browser and desktop app. No emails or device notifications are sent. Changing the audience clears follows and alerts along with the thread. Role and membership changes also clear the affected member’s subscriptions and alerts.

### Keep the original discussion

To prepare a different version for new readers, open your published entry on desktop, choose **Share** and change the audience. Choose **Start a separate draft** before saving. This opens a private editor with the proposed title and body. Give the draft a distinct name and check the wording, including any links typed into the body. Save it, then share it separately and select its readers. The new entry starts without attachments, citations, secret blocks, tags or a discussion.

The original stays available to its existing audience with its comments and reactions intact. Use **Stop sharing** on the original if you need to withdraw access. When already editing a server entry, return to the editor and use **Save private copy** to preserve your edits.

Desktop and browser both group the current roster by **Gain access**, **Lose access** and **Keep access**. The author is excluded. Individual selections show every affected account, including those removed. A campaign or GM group may show three names and a count of additional readers. A change to the reviewed list requires a new confirmation. Future membership changes still apply to campaign and GM audiences.

!!! warning "Changing readers clears the discussion"

    Changing the audience or the set of selected recipients clears all comments and reactions on that copy. On desktop, review the names and select **Confirm and clear discussion** after **Save to server**. Choose **Back** to cancel. This also applies when you stop sharing with others. Editing only the text keeps the discussion. If the server copy changes while you are writing, refresh and check the recipients before posting again.

## Private notes and shared evidence in the browser

Open a session and select **Notebook**. Search across titles, text, tags, type, visibility and status for the entire campaign. Choose **New material** or use **Add note** beside a transcript entry to preselect its source.

- **Note** records a reminder or observation. **Only me** is the default, including for players in a workspace owned by someone else.
- **Handout** distributes text to the chosen audience. Use **Selected members** to share a clue with a single player or **Campaign members** for the whole party. The browser displays a cover above the text and [illustrations](#illustrate-a-note-or-handout) in the body. Select an image to enlarge it when fullscreen is available. Editing the text preserves the images.
- **Knowledge** can stand alone. If you cite a transcript, the server records the session, revision, entry ID and timestamp. If the source changes while you are writing, reload and check the new version before saving. Use **Source** to return to that line. The link can become unavailable if the line or session is removed.

Mark a claim as unverified, a theory, a character statement or a contradiction. Authors with editing permission can explicitly mark their own claims confirmed. For example, record a sailor's claim about a missing ferry as a statement. A player can write a theory about it without changing the original. The server makes no automatic judgements about truth. These materials live on the server independently of Obsidian.

Only the author can edit or remove their material. Changing the audience changes who can read it next. The original transcript is still visible to everyone with access to that campaign. Use private materials for secrets and keep secrets out of session text, highlights and audio.

### Format and preview in the browser

The Notebook editor and **Suggest changes** use the same toolbar. **Heading**, **List** and **Callout** apply to whole lines. Choose a command again to remove it. **Bold** and **Italic** apply to the selection. Keep image markers on their own lines outside the selection.

| Action | macOS | Windows and Linux |
| --- | --- | --- |
| Bold or italic | ⌘B or ⌘I | Ctrl+B or Ctrl+I |
| Preview the body or return to editing | ⌘Enter | Ctrl+Enter |
| Focus the toolbar | Option+F10 | Alt+F10 |
| Choose a tool | Left or Right, Home or End | Left or Right, Home or End |
| Use a focused tool | Enter or Space | Enter or Space |
| Return from preview or the toolbar | Escape | Escape |

**Preview** shows the formatted body and illustrations. It excludes secret blocks. Return to **Edit** and review those separately before choosing **Save material** or **Send to author**. The browser warns before discarding an unsaved edit when you close the dialog. Drafts stay in memory only. If access is revoked, the dialog closes immediately.

### Public handout links

A [server operator can enable](deploy.md#public-handout-links) temporary read-only links. You need a full sign-in and the GM role. In desktop or hybrid browser **Notebook**, open a handout you authored on the server. It must be shared with the campaign and allow cloning. Your campaign permissions must allow copying. Check the handout’s **Permissions** in the browser if needed.

Choose **Public link** to check the current revision. Review the title and text, including any pasted quotations or names. Choose **Create and copy 1-hour link** to put the link on your clipboard. PWQ sends nothing to recipients. Paste the link only where you intend to share it and clear the clipboard afterwards. You cannot retrieve the link again. If the browser blocks clipboard access, revoke the link and check your clipboard permission before creating a replacement.

Anyone with the link can read or copy the title and plain text without signing in. The page excludes images, secret blocks including revealed ones, citations, tags, author details and discussion. Reopen the original link to read it again after a reload.

To stop future reads, choose **Public link → Revoke link → Confirm revocation**. Edits, loss of the GM role or copying rights, departure and expiry also end access. Previously opened or saved copies can remain with readers. Only one link can be active for a handout. If creation was interrupted, check its status and revoke any existing link before creating another.

### Illustrate a note or handout

1. In the server browser, open **New material** or **Edit**. Choose a **Cover PNG** if you want a picture at the top.
2. Choose **Add illustration** for up to four more pictures. Use static PNGs up to 512 KiB and 2048 × 2048 pixels each. Write **Alternative text** describing what matters in the picture, up to 240 UTF-8 bytes. The notebook search includes these descriptions.
3. Place the cursor in **Text** and choose **Insert at cursor** for the illustration. Its `![[image:<uuid>]]` marker must occupy its own line. Move the marker to change its position. Unplaced pictures appear below the text in the order set by **Move up** and **Move down**.
4. Check **Preview**. Return to **Edit** to replace an image or choose **Remove** to detach it. Select the audience and choose **Save material**. On an older server that cannot save illustrations, the editor keeps the draft open.

**Every reader can see every attached image and its description.** Deleting a marker or putting it in a secret block does not restrict the picture. Keep a private map in a separate restricted note. Changing the audience clears discussion and cannot recall a picture someone already saved.

## Edit together

In **Transcript**, **Edit** changes one speech row. Foundry events are read-only. **Highlight** creates a shared highlight for the whole entry. Use **Edit highlight** to adjust the text and swatch or remove it. Anyone with session access can see these highlights. Use **Add note** for a private comment.

Edits require the revision you opened. If someone else saved first, copy your draft before reloading and compare changes. On the publishing computer, [review server edits](desktop.md#review-changes) before applying them to local history. The browser library saves directly to the server. The optional GPUI editor stages changes until **Save to server**.

## Revoke access

A workspace owner can **Remove** a member or **Expire all invitations** in **Workspace settings**. Rejoining requires a new invitation. Check selected audiences again before sharing more. Revoke a lost device separately under **Devices**. A device token carries its account's library permissions across workspaces. Keep each token private and create a fresh one for each client.

### Add a planned session to your calendar

On desktop, the calendar-plus button saves the start time of a scheduled private plan to a new `.ics` file. Existing files are never overwritten. In the browser, open **Prepare** and select a plan with a valid date, time and UTC offset in its **When** line. With copy permission, **Add to calendar** downloads a private `.ics` event containing only the scheduled start and the generic title **PWQ session**. No roster, description, campaign name, reminder or invitation is sent. Each export creates an independent event. Edit an existing calendar entry manually if the plan changes.
