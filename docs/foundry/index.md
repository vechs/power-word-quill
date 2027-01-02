# Foundry VTT 14

The optional [power-word-quill-connector](https://github.com/vechs/power-word-quill-connector) can add public chat, dice rolls and supported system events to the transcript. Its optional **Foundry** workspace lets you read world documents your paired account can access. The active GM can also send a Notebook page to Foundry for approval. The module runs in Foundry. The relay is a separate service that forwards events and document requests between paired clients. Use the relay provided by your campaign or [host a relay](relay.md). GitHub hosts the installer.

[![Public rolls between lines of dialogue, showing the die, modifier and total](../images/transcript.png)](../images/transcript.png)

## Choose your role

| Role | First session | Each game |
| --- | --- | --- |
| Host | [Configure the relay and HTTPS](relay.md), then choose one deployment below | Check the service and proxy |
| Active GM | [Install and enable the module](pairing.md) and enter the world key | Sign into the world and keep the tab open |
| Player | [Register a campaign token](pairing.md#connect-the-table) in your own browser | Start a transcript, choose **Connect Foundry**, keep your player tab open |

## Find the Campaign wizard

[Follow a worked example](wizard.md) from selecting a PF2e template to reviewing an encounter in Foundry.

In the hybrid server app, check **Campaign settings → Your role**. A campaign owner can open **Campaign wizard** from campaign navigation or the menu on a narrow screen. Home and Campaign settings also lead here. Reloading `/wizard` opens the library under the configured server path. You can [prepare drafts](../server/collaboration.md#prepare-a-campaign-draft) before connecting a world.

The PWQ campaign owner is the GM in PWQ. Foundry verifies its own GM independently through the Connector.

On desktop, select **Campaign wizard**, press **⌘5** on macOS or **Ctrl+5** on Linux and Windows, or use **Foundry → Campaign Library** or the anvil in **Knowledge**. On Android, open the navigation drawer or **Knowledge** and choose **Campaign wizard**. Select the linked server campaign first. Both apps use your existing signed-in account. Save before closing. Local-only campaigns have no server wizard. Use the hybrid browser for live compendium searches. A campaign GM can use the browser to review cited excerpts, manage MCP access and submit a draft for publication.

### Start from an indexed monster

In the paired Foundry world, open **Module Settings → PW: Quill → Configure Compendiums** as the active GM. Choose world Actors and Items separately. **Select all** and **Deselect all** affect only the eligible compendiums. **Share public descriptions** starts off. Save to remember your choices for this GM in this world. Only share material you have permission to use in this campaign.

In the hybrid browser the campaign owner can now choose **Open Foundry catalogue**. Keep the paired GM connected to the world. There is no extra pairing prompt or countdown. **Disconnect catalogue** closes the current connection and leaves the settings intact. Change the selection in Foundry and save to revoke the old selection. Saved creations remain in the campaign.

A live search returns names and source information. Selecting a template fetches the supported mechanics for that entry. Save a creation explicitly to retain it in the campaign. The wizard excludes these creations from AI, MCP and cross-campaign transfers. You can return them to the original paired destination through the normal GM review. Changing the relay revision blocks that return. [See setup and limits](../server/collaboration.md#live-foundry-catalogue).

If your operator offers a separate catalogue, choose **Use operator index** to search it explicitly. Check **Licenses → Game content** for the active publications and review the saved credits before exporting. A permitted new creation includes its credits in the Item description, NPC GM notes or Encounter journal. Existing Foundry items stay unchanged. Premium pack portraits and tokens stay in Foundry. Use only artwork you have permission to upload or share.

1. In a PF2e campaign, open the destination collection and choose **Browse templates**. Choose the approved Foundry sources or an [operator-provided index](../server/collaboration.md#optional-pf2e-pack-cache).
2. Select **monster**. Search by name or leave it blank and choose **Search packs**. The book title or pack name helps distinguish creatures with the same name. **Remaster Only** includes only creatures explicitly marked as Remaster in the source. Turn it off to include Legacy and unlabelled creatures. Use **Next page** to see more.
3. Choose a monster. Review **Missing or partial mechanics** when shown. Select a checked component to drop it, or select it again to restore it. **Back to results** lets you try a different monster.
4. Check **Action descriptions needed**. The preview includes available public text and spell counts. An ellipsis can indicate shortened text. For actions without source text, supply your own description or choose **Skip undescribed actions** to deselect them and their rules. You can reselect individual actions before copying.
5. Choose **Use as template**. Rename the creature, check its statistics and review the copied descriptions, casting entries, ranks and uses. Include triggers for reactions when known.
6. Choose **Save to library** to store an independent copy. If any descriptions are missing, the wizard opens **Actions** and names the first one to complete or remove. The indexed creature stays unchanged. Future index refreshes leave your copy alone.

### Restore a monster from the installed PF2e pack

After updating PWQ, the relay and the connector, reload the GM tab and select the monster template again. Existing drafts and Actors are unchanged. New selections remember the original name and source book when available, even if you rename your monster.

During export the connector looks for a single matching NPC in the GM’s readable PF2e system packs. Check the source shown in Foundry before approving. The installed edition can differ from the index. If the template is missing or ambiguous, the review warns that the export will use ordinary wizard data instead.

For a match, the connector uses the selected creature’s own abilities, gear and spells before looking for generic items. It restores details such as native links, icons, attack effects, spell ranks and prepared slot order. Removed components stay removed. For unchanged public notes, choose **Show on Actor sheet** (the default) or **GM notes only** in the review. An edited monster description goes into GM notes. Check the preview and reject the creation if the visibility or source is wrong.

If an older template shows a bow as melee, ask the operator to [refresh the index](../server/collaboration.md#optional-pf2e-pack-cache), then select the monster again. For a saved copy, verify each strike against the original or its preserved mechanics and enter the range manually. The wizard cannot reliably match older preserved ranges to renamed or reordered attacks.

### Build a Pathfinder creature or item

Choose **Monster** and enter the base statistics. Set **normal**, **weak** or **elite** once. Foundry applies that adjustment to the base creature. Expand a section to edit its components. Collapsing a section keeps the edits.

| Section | What to enter |
| --- | --- |
| **Attacks** | A creature can have zero to ten attacks. **Add primary strike** and **Remove primary strike** control the first one. Each strike counts towards ten. Enter a bonus, damage such as `2d6+3` or `5`, type and optional comma-separated traits such as `agile, finesse`. |
| **Range** | Leave both fields blank for melee. Enter either **Range increment (ft)** for a weapon with range bands or **Maximum range (ft)** for a fixed limit. Use a whole number from 1 to 10,000. Check each strike individually. |
| **Damage** | Use **Add damage component** for additional types or dice. Set a category for persistent, precision or splash damage. Leave **Only when** blank for an automatic roll. For example, add `1d4` cold with **Only when** set to “Target is swimming”. The GM rolls that component manually. A strike with only conditional components has no automatic damage roll. |
| **Actions** | Choose a hollow diamond for a free action, one to three filled diamonds for ordinary actions or the clockwise return arrow for a reaction. Enter the description, then any **Trigger**, **Requirements** and frequency. Put passive abilities in **Passives**. |
| **Defences** | List **Immunities** by type. Give each **Resistance** or **Weakness** its amount. Use system names or slugs and check any **Text only** warnings in the Foundry review. |
| **Movement** and **Senses** | Add fly, swim, climb or burrow speeds in feet. Give each sense its acuity and optional range in feet. |
| **Conditional skills** | Enter the total modifier that applies in that situation. For example, use `15` for Athletics when swimming if the creature rolls at +15 in water. |
| **Spellcasting** | Choose prepared, spontaneous, innate, focus or ritual. Set tradition, DC and attack. Rituals may omit tradition. Enter slot counts starting at rank zero. For example, `0,2,1` gives two rank-one slots and one rank-two slot. Use **Add spell** for each name, rank and optional number of uses. |

[Save a reusable monster](../server/collaboration.md#reuse-a-monster-across-campaigns) in your personal or workspace collection, or [choose monsters for an encounter](../server/collaboration.md#choose-monsters-for-an-encounter) from all available sources.

### Link to Foundry items

In a description, write `[[Fireball]]` to link an item by name. Use `[[Fireball|Spell]]` to distinguish a spell from an action with the same name. The GM sees the proposed sources during Foundry review. Only Foundry inserts the actual UUID, so the same draft can travel between worlds. Missing or ambiguous references remain readable as plain text.

- The connector checks eligible world items and enabled Item compendiums. It prefers a unique world match of the right type. For a standalone item, **Use existing** opens the matching sheet unchanged. Rename your draft to create a separate item.
- Monsters need their own embedded items. The connector copies matching mechanics into the NPC, applies the reviewed values and leaves the sources alone. For custom features with no match it uses the wizard fields.
- Matched spells appear under their casting entry. Check prepared slots and repeated uses on the sheet. Unresolved spells remain in the GM notes for manual completion. A partial receipt means you should inspect the created NPC before doing anything else.

### Portraits and tokens

Save a monster or item and choose **Upload artwork** in the desktop or web wizard. Choose a static PNG up to 4096 pixels on each side. The wizard shows your campaign’s limit. Choosing a file uploads it immediately. PWQ retains a resized copy for the entry and lets you preview, replace or remove it. See [server setup](../server/api.md#campaign-artwork).

Exporting artwork requires a paired relay and an updated connector. The connector copies the reviewed portrait into Foundry before creating the document. If Media Optimizer converts the PNG to WebP in the same folder with the same filename stem, the connector uses that WebP. For incomplete exports, check both **PWQ Exports** and the `pwq-artwork` folder before resending. For a monster without an upload it looks for a unique exact name in enabled compendium artwork and then in supported Paizo galleries. Check the proposed source in Foundry. Ambiguous names are left alone.

A matching token keeps its existing frame. For a portrait without a token, the connector prefers Tokenizer 2. It draws the configured frame directly into the new token image so the world’s dynamic ring stays off for that token. Existing actors and placed tokens keep their previous settings. If Tokenizer 2 is unavailable, the connector can use the original Tokenizer. Neither module is required. A partial result can mean the portrait or actor was saved before token creation failed. Inspect the world before trying again.

### Prepare an encounter

Set the levels of active characters under **Campaigns → Characters**. When all levels are present for a party of one to twelve, **Use party** fills in the size and level. For mixed levels PWQ uses the median rounded up. Adjust both values for the actual participants.

Choose **Check balance** for a treasure suggestion. The GM’s scoped `balance_encounter` MCP tool provides the same estimate as `loot_suggestion`. PWQ estimates a share of the [PF2e treasure budget for the level](https://2e.aonprd.com/Rules.aspx?ID=2656) using the encounter XP divided by 1,000, capped at the extreme budget for this party size. This is a planning estimate. Adjust for rewards already distributed and the pace of advancement. A suitable healing potion can replace part of the coin value. **Add to description** appends the editable suggestion to the draft. No inventory changes happen automatically.

If Monk’s Enhanced Journal has registered its Encounter sheet, the connector offers it for the private encounter journal with the NPCs you linked in the Foundry preview. Without the module you get a regular journal. Both paths keep the linked inactive Scene and unstarted Combat.

### Find a component

- **Filter library** searches available Campaign Library components locally. **Search packs** sends the search term to your PWQ server to check its configured pack index. Choose a match and **Add selected**, then check the copied fields. A name alone gives no action cost. For a name-only match, choose the cost explicitly. A passive belongs under **Passives**.
- On desktop, connect the updated Foundry library as the active GM. **Filter library** includes names in the live directory, actor inventories and the currently opened compendium. Closing the connection removes those options. A label is a starting point for a new component. Check the mechanics before saving.
- **Live Foundry** in the hybrid browser can retrieve names for actions, attacks, items, passives and effects. Use an updated connector and a browser-enabled relay with a GM active in the world. Close any other reader using that GM library credential. Check the relay and world, enter the separate GM library token and choose **Read names**. Select a result and choose **Use name**. This copies only that name into your edit. Supply the mechanics yourself. The list expires within a minute and closes on selection or loss of access.

### Choose Rule Elements

Open an item, or expand an action, equipment entry, passive or effect on a monster. Add up to 32 Rule Elements per entry. Choose a flat modifier, resistance, weakness, roll option or damage dice. Choose the roll or statistic it affects. Flat modifiers, resistances and weaknesses accept a number or the exact expression `@actor.level`.

Under **All conditions**, enter comma-separated roll options. Every term must match. For example, `self:in-water, target:trait:fire` requires both options on the roll. Verify that the intended roll actually supplies them. A trigger, requirement or action cost alone does not switch a rule on and off. If the controls cannot express the full condition, describe it for the GM and leave the automation out.

The editor also offers four PF2e presets for specific automations. Add each one to the ability that owns it. PWQ recognises the exact Rule Elements in the template, so renaming the ability leaves its behaviour intact.

| Preset | What to check |
| --- | --- |
| **Frightful presence** | Set the aura radius in feet (1–240). The aura carries the emotion, fear and mental traits. A visible numeric Will DC in the description remains readable as text. The radius alone does not roll a save. |
| **Mythic resilience** | Choose Fortitude, Reflex or Will. Add one rule per affected save. Each improves all outcomes on that save by one degree. |
| **Void healing** | Enables the creature’s void healing attribute. |
| **Physical resistance** | Set the amount (1–50). Only damage that is both magical and bludgeoning bypasses this resistance. Add this separately when a void healing ability also grants it. |

These presets have fixed conditions. PWQ skips unsupported variations rather than silently deleting extra conditions. Check the omission list before saving. To recover mechanics lost on an earlier import, start a new copy from the original template after refreshing the catalogue or index, or add the missing presets manually. Updating an existing installation leaves previous Actors and saved drafts unchanged.

**Preserved mechanics** are read-only structured details for GMs. They can travel with an authorised PWQ copy. They never run as rules and stay out of AI requests, MCP responses and Foundry submissions. Review the omission list as well. Some mechanics cannot safely be retained at all.

[Ask for a Rule Element suggestion](../server/collaboration.md#ask-for-a-rule-element-suggestion) for one saved action or [review a creation in Foundry](../server/collaboration.md#create-a-document-in-foundry). Saving a creation to the Campaign Library works without a connected world.

## Browse the world

[![Harbour records with the contents open at page 30 of the synthetic browser journal](../images/foundry-browser.png)](../images/foundry-browser.png)

[Enable the desktop library](pairing.md#enable-the-desktop-library), select the registered campaign, then open **Foundry → Connect**. Browsing works without recording. The header identifies the paired world, user and role. The GM checkbox in Campaign Settings affects transcript attribution only.

- **Journals** starts with each book collapsed. Use **Expand All** beside Search to browse permitted pages, or expand a single book. Search opens matching groups. Choose **Previous** and **Next** to move between pages in Foundry order. GM secret blocks require a separate **Reveal** and stay out of private copies.
- **Actors** and **Items** link visible inventory to its owner. A **World item** is independent of the copies under actor inventories. Identically named actors have separate folders. **Carried by** on an inventory item opens the owning actor. Saved links in Knowledge identify the item’s source. Owners and the active GM can see common numeric stats such as level, hit points, armour class, saves and ability scores on live reads when the game system provides them. Other readers see permitted inventory. The connector omits raw system data and private sheets.
- **Scenes** shows the active GM a preview of the [initial level’s background](https://foundryvtt.com/api/v14/classes/foundry.documents.Scene.html#createThumbnail) when Foundry can render it. In multi-level scenes use **Previous** and **Next** to browse up to 64 [available levels](https://foundryvtt.com/api/v14/classes/foundry.documents.Scene.html#availablelevels). Each selection loads one background and its pins without changing the level shown at the table. A restricted initial level opens the first available level instead. Update the relay, connector and desktop together for this control. The map can reveal unexplored areas. **Copy to Notebook** rechecks the selected level and creates a private handout. Check the preview, then use **Share** to send it to selected recipients on PWQ Server. Copies remain independent of Foundry permissions. Players see a schematic of linked, visible map notes. Hover over a pin to see its book and page, then select the pin or the matching title below the map. A [map note](https://foundryvtt.com/api/v14/classes/foundry.documents.NoteDocument.html) attached to the whole book opens its first readable text page in page order. Notes targeting inaccessible pages stay hidden. Players need to be viewing the scene in Foundry to see its visible pins. **Back** and **Escape** return to the previous document. For a GM returning to a multi-level map, PWQ rechecks access and requests the same level again.
- **Compendiums** lists visible journal, actor and item packs. Choose a pack to load its index. Search within that pack and select an entry to read it. Choose **Compendiums** above the entries to return to the pack list. Pack entries are read-only. Formatted multi-page books include page navigation. If an entry is unavailable, choose another entry. A permission change can refresh the directory.
- **Events** shows previous events recorded in this campaign, even while disconnected. Select an event and choose **Open in transcript** to revisit its dialogue and playback position. Use the history icon on a Foundry transcript row to inspect that event.

**Linked from** on a journal page opens scenes with a visible pin for that page. Repeated pins share one label with all their numbers. These links follow the current live directory and disappear when access ends.

Search by document or parent name within each tab. A document needs at least observer access. A temporary reveal in Foundry does not create a permanent grant. The paired browser batches edits and sends changes while you browse. Unrelated edits leave the open page in place. If a change affects the page or its links, select it again. Permission changes and uncertain updates can clear the view and reload the directory. Use **Refresh** to request a complete list. Disconnecting removes live documents from view and leaves any independent event recording running.

### Missing journal pages

An empty opening page does not mean the book is empty. Expand its title and choose a named page. In a world journal the first page keeps its place even when it is blank. Native text pages work without Monk’s Enhanced Journal.

If ordinary pages disappeared after moving a book between worlds, update the **Foundry module** to 0.3.3 or later and reload the paired tab. That version recognises native text pages carrying only the leftover `appendix: false` marker under Monk’s flags. It also preserves visible paragraphs pasted with supported word-processor formatting. PWQ uses its own fonts and spacing. The fix does not convert enhanced sheets, expose private sections or grant write access.


Check **Access** in the desktop library, then **Configure relay → Check journal visibility** in Foundry as the paired user. This counts eligible pages locally without listing hidden titles. A readable book can contain privately owned pages. PWQ checks the parent and each page independently, orders visible pages by v14 category and page order, and puts uncategorised pages last. A book with no supported, permitted pages has no directory row. Check **Compendiums** separately for pack entries. A partial directory or an oversized book can also limit what appears. See [integration coverage and limits](coverage.md).

In the hybrid browser, use **Foundry → Library and live events** and the approved player library. Expand a book in the world directory or select an authorised compendium and its book, open a page and use **Previous page** or **Next page**. The counter includes only readable pages in the current directory. When the relay includes the complete book, page turns are local. Longer books request one page at a time. The browser library does not use the wizard's GM credential.

In the browser reader, expand **Table of contents** to filter readable pages by title or page number. Each batch lists up to ten pages in Foundry order. Filtering does not request any pages. For a long compendium journal delivered one page at a time, only the open page has a known title. Choose a number to request that page. A permission change clears the outline with the reader.

In the hybrid browser and Android library, combine search words across visible names, parents, categories and document types. For example, search for `Mira compass` to find a compass carried by Mira. Open **Inventory** on the actor or **Carried by** on an embedded item to follow the link. These controls only appear for entries in the same authorised world directory.

[![Page 30 in a phone browser with page navigation above the watch log](../images/mobile-foundry.png)](../images/mobile-foundry.png)

A compendium page can be read separately. Use the book controls to move to the next permitted page.

[![The second page of a compendium book in the browser library](../images/foundry-pack.png)](../images/foundry-pack.png)

## Reading without Foundry

Offline copies live on your group's relay. You can read them when Foundry or the paired browser is closed, provided PWQ can still reach the relay. Ask the operator to [enable snapshot storage](relay.md#optional-offline-copies) and update PWQ, the connector and relay together. The original v0.2.6 release supports manual saves only.

1. Open **Foundry → Connect** and check the displayed world, account and role. Choose **Sync offline → Confirm**. PWQ remembers this choice for this campaign and paired account on this device.
2. Keep the live library and paired browser connected during sync. PWQ copies eligible journal pages, actor summaries and items in the background, even while you use another workspace. Browsing takes priority. Changes trigger updates, and copies nearing expiry are checked again while connected.
3. To include a compendium, open it under **Compendiums** and choose **Sync this pack offline**. You can select up to 32 packs. **Stop syncing this pack** removes it from the next sync plan and the relay drops its copies.
4. On desktop, select the count next to **Stop sync**. It shows current copies out of the known eligible entries as pack indexes arrive. Expand it to see the relay's copy limit, how many cached entries still need refreshing, unsuccessful requests and the earliest expiry among current copies. **Partial sync** can also indicate an incomplete directory or a busy or full relay. Check access and [relay limits](relay.md#optional-offline-copies).
5. Choose **Resync** to recheck your live permissions and rebuild the plan. This closes the current document and keeps your pack selection. PWQ reuses copies still current on the relay.

For just one world journal page, actor or item, use **Save offline → Confirm** on the open document. Both modes check access through the paired browser. Neither saves scenes, pins, GM secret sections, link targets or editing controls.

Disconnect the live library and choose **Open offline copies** using the same campaign registration. The desktop read-only view counts available copies and groups saved compendium entries by pack. Copies can be outdated. When the first expires, reconnect to see any others.

**Stop sync** stops scheduling copies. To erase them too, stop sync on each desktop, disconnect, then choose **Open offline copies → Clear offline copies → Confirm**. If you leave automatic sync enabled, the next live connection can recreate them.

A change to permissions can go unseen while the paired browser is disconnected. Keep lifetimes short. Logging out while the GM is online, disconnecting and forgetting the pairing, or changing permissions may remove copies early. Previously imported Notebook copies are separate.

## Standard and enhanced journals

Standard Foundry text pages work without additional modules. If your world runs [Monk’s Enhanced Journal](https://foundryvtt.com/packages/monks-enhanced-journal), the connector detects it automatically. Both kinds appear together under **Journals**. Search by title, journal or the displayed enhanced type. The integration targets version 14.02.

- For players, enable player access in Monk’s settings and grant persistent Observer access to the journal and page. Hidden descriptions remain hidden. If the module is disabled, its specialised pages stay out of the library.
- PWQ shows the title and formatted description of enhanced journals, people, places, points of interest, organisations, quests and events. A quest description can provide a clue without revealing its private objectives or rewards.
- Enhanced pages are read-only. Secret sections, personal notes, relationships, attributes, images and alternate content stay in Foundry, including for GMs. Only the active full GM can read an enabled shop or encounter description in a live connection. Stock, adversaries and loot stay in Foundry. These descriptions are excluded from snapshots. The connector skips loot sheets, lists, pictures, slideshows and unknown or conflicting types.
- Publish handouts as standard pages. Converting a PWQ-managed journal or one of its pages into an enhanced sheet prevents PWQ from updating it.

[![Player view of Beacon Hill, the third of four permitted pages in the Coastal gazetteer](../images/foundry-journals.png)](../images/foundry-journals.png)

### Reading formatted pages

PWQ uses its own fonts and colours for headings, emphasis, lists, tables, quotes and dividers. Select a linked world document to open it and **Back** to return. Each destination requires its own permission check. PWQ asks before opening a supported HTTPS link in the browser. Links into the currently opened pack can be followed after an access check. Other compendium references remain labels. PWQ never runs macros, rolls, scripts or embedded media.

## Inspect an item

Select **Foundry → Items** or follow a link from an actor’s inventory. An identified item can show its public description, type, level, rarity, category, traits, quantity, usage, bulk, weight and price. Available fields depend on the game system. Players cannot read an unidentified item through this view. GM notes and alternate descriptions stay in Foundry.

[![Compass 13 in the hybrid library with its rank and the character carrying it](../images/foundry-items.png)](../images/foundry-items.png)

If you see plain journal text or only an item name, update the desktop, module and relay together and reopen the paired tab. The original v0.2.5 module and relay support the initial library format. Very large descriptions can fall back to plain text. A private Notebook copy always uses plain text.

## Keep a link or copy

Choose **Import to PWQ → Save private link**. Journal links appear in Notebook, actors in Cast and items in Knowledge. Each link reopens the original with a fresh permission check. Changing relay, token, world or user keeps the old links separate. **Linked in PWQ → Remove link** affects only the local link.

To associate a world actor with a differently named character, open **Foundry → Actors**, choose **Import to PWQ → Link to campaign actor**, then type to filter the existing campaign catalogue. Add a character in **Actors** first if the catalogue is empty. PWQ checks the world actor again and saves a private link. In **My Foundry links** the arrow points from the Foundry name to your local actor. Select the magnifying glass to search their transcripts. The choice stays on this device, leaves the session cast and past dialogue unchanged and follows local renames. Removing the local actor leaves a plain Foundry link. Use **Remove link** to clear both.

To record who carried an item, connect as the active GM and open **Items → Import to PWQ → Record item**. This requires an identified world or inventory item with a type. PWQ reads the item again and checks the carrier, revision and displayed values. Review the private **Knowledge → Items** draft before saving. It records the observation time, item name, type, carrier and whole-number quantity where available. Item descriptions, private fields and other inventory stay out of the draft.

Each new observation links to the previous saved private record for the same Foundry item in this registration. You can remove that link. Moving an item between actors may create a new Foundry document. Link the records manually when you know they represent the same object. PWQ never joins items by name. Saved records remain private copies even if Foundry access changes.

The active GM can also choose **Copy to Notebook** on a journal page. Review and save the private draft there. This independent text copy survives changes to Foundry access. Avoid copying anything that should remain revocable.

To make a private atlas entry as the active GM, open **Scenes**, select a level and choose **Copy to Knowledge**. PWQ checks the level and revision again, then opens a **Locations** draft with the preview as its cover. Save the draft to keep it. The map can reveal unexplored areas. It stays private unless you share it yourself.

To bring over pins, first copy and save the corresponding journal pages in Notebook. PWQ adds a pin only when a visible page has one map note and one matching private copy in the same registration. Missing or ambiguous matches are skipped. It never imports the linked text through a map. You can edit pins and add links in the draft. **Copy to Notebook** still creates a handout without these links.

For an item observation, journal copy or map copy, select its **↗ Foundry VTT** source in Notebook or Knowledge to reopen the live original. The link works while connected as the same active GM in the same world with the same registration. A scene opens at its currently allowed starting level. If the original becomes unavailable, the source stays as a plain label. Publishing a copy creates a separate managed handout and leaves the original untouched.

To go the other way, open the original in the live GM library and select **Private copies**. This lists saved copies on this device, newest first. Select a title to inspect the private note and its references. The list starts closed. No note titles or reference counts are sent to Foundry. Unsaved drafts, deleted copies and server copies do not appear.

### Review an updated source

While connected as the same active GM, look for **Changes** on a saved copy’s Foundry source. The indicator follows the live directory revision for that exact document. It can appear even if only metadata changed. Copies made before revision tracking have no indicator.

Open the original and expand **Private copies → Compare**. For a journal, review the private title and text beside the latest permitted page text. For an item, compare the name, type, carrier and quantity. Removed words are crossed out and additions are underlined. The comparison stays on this device. For a scene, inspect the latest map and select the appropriate level manually.

Choose **Copy to Notebook** or **Record item** to start another private draft. PWQ asks Foundry to recheck access and the reviewed version. If it changed again, reopen the original. Existing copies keep their own versions. PWQ never publishes changes or replaces private work automatically.

## Find your exports

Look for **PWQ Exports** at the top level of Actors, Items, Scenes or Journals. On the first approved creation in each directory, the connector creates that directory’s folder in Original Gold maroon (`#281925`). It reuses an existing folder and keeps its colour. If two top-level folders in the same directory have that name, rename one before exporting.

You can move an exported document afterwards. Updates to a linked handout follow the page in its current journal. New handouts go into **Journals → PWQ Exports → Power Word Quill**. See [creating a document in Foundry](../server/collaboration.md#create-a-document-in-foundry) for encounter Scenes, journals and combatants.

## Publish a handout

1. Connect as the active full GM. Open the saved note in **Notebook** and choose its Foundry publishing action.
2. Check whether the source is a private entry or a server copy. Review its saved version, title and text. Inline image markers become placeholders. Images, secret blocks, comments and private links stay out of the handout. For an update, PWQ loads the current managed page from the paired GM and shows it alongside the proposal. The **Changes** line identifies edits to the title, text or audience. Removed words are crossed out in the current page and additions are underlined in the proposal. For a large rewrite PWQ marks the changed section as a whole. Compare both audiences, especially if the visibility warning appears. You can send the update only after the current version loads. New pages default to **GM only**. Choose individual Foundry users or **All players**, which includes future players. These choices do not change sharing in PWQ.
3. Select **Send for GM approval**. PWQ rechecks the saved source on disk or, for a server copy, with PWQ Server. If the source, your access or the selected campaign changes, reopen the entry to start a new review.
4. Review the same text and audience in the paired GM’s Foundry window and approve or decline. The review expires after 90 seconds. If you see a conflict or the connection drops after approval, check Foundry before trying again. A hook or a concurrent edit can change the saved page before the connector confirms it.

The connector writes a plain text handout in a **Power Word Quill** journal. Titles allow up to 160 characters and bodies up to 32,768. Remove Foundry enrichment syntax, inline rolls or templates if the module rejects the text. Repeat publication from the same local note to update the linked, unchanged page. A changed revision, a missing page or a page no longer managed by the connector blocks replacement. Check the existing page in Foundry before creating a separate handout. If another copy of PWQ changed the local link while the GM was reviewing, PWQ keeps that newer link. Check the resulting pages before sending another update.

## Choose one deployment

- [Docker run](docker.md) for a standalone container on a Linux host.
- [Compose](compose.md) for a repeatable Docker or Podman installation with Caddy.
- [Quadlet](quadlet.md) for a rootless Podman service managed by systemd.
- [Kubernetes](kubernetes.md) for an existing cluster with an HTTPS Ingress.
- [Python](relay.md#run-directly-with-python) for a native service or local development.

## Verify the first connection

With the GM and a registered player online, start a test recording and connect Foundry. Send a harmless public text message from the player with chat enabled in both filters. Confirm one timestamped Foundry row appears and that its play button seeks to the right audio. Disconnect Foundry and check that subsequent messages stay out of the timeline. There is no backfill.

[Event visibility and filters](events.md) · [Connection diagnostics](operations.md) · [Wire protocol and packaging](protocol.md)
