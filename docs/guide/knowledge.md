# Campaign Intelligence

!!! warning "Obsidian Export is still in early preview"

    We recommend starting with a new, separate Obsidian vault. Back it up regularly or use Git to track changes and restore earlier versions of your notes.

## Knowledge on Android

Choose **Open Knowledge on this phone** before pairing, or use the **Knowledge** tab in a campaign. For a campaign journal, first select a campaign in Local Sync or PWQ Server. Its name appears under **Knowledge**. Choose **Personal** in the campaign picker to return to your standalone journal.

| View | On your phone |
| --- | --- |
| Journal | Choose **+ New entry**, add a title and body, pick a collection or Notebook and save. A date, PNG cover and evidence are optional. Use **Link sources** to link a private entry or cite a transcript line, highlight or reference title. |
| Board | Switch between status and collection, select a lane and open a card. Use **+ Add** to start a draft in that lane. |
| Graph | Choose a private or server entry and follow incoming and outgoing links within that library. Tap a neighbour to move through the graph. Choose **Two links away** for indirect connections. **Back** retraces your path. **Recenter** returns to the selected entry. |
| Timeline | Sort by event date, source or creation date. Undated entries appear last. **Server updates** sorts shared documents by their last revision without changing story dates. |
| Transfer | Choose a source and destination, then review a copy. PWQ and Notebook can copy to each other. Obsidian uses Android’s file picker to read a Markdown file or save a new one. |

Tap the sparkle for **Prepare**. Use **+** for a new private plan or tap the checkboxes to track your tasks. Shared plans tagged `prep` open as read-only previews. The **Notebook** tab lists notes and handouts and can filter down to **Handouts**.

**Search** carries across the five views. In a campaign, open a session first to cite its lines and highlights. **Link** records a source, while **Insert excerpt** also puts the words in your draft. Check those words before sharing. To turn a title into a link within the body, link the entry and write `[[Title]]` or `[[Title|label]]`.

In a new private draft, choose a collection and tap **Insert outline** to add its suggested headings. For example, Quest starts with Objectives, Progress and Rewards. The button appears only while the body is empty and the collection has an outline. Notebook starts blank.

Open an existing private entry and choose **Use as template** to start a new draft with the same body and collection. The title is blank. Claims start unverified. The original event date, links, evidence, images, comments and reactions stay with the original. Words, including quoted material and wiki markup, remain in the copied body. Review those words before saving or sharing.

Choose **Edit body** in a private entry or **Text** when revising a server copy. Select text and choose **Bold** or **Italic**. **Heading**, **List** and **Callout** apply to whole lines. Swipe along the formatting controls to find **Undo** and **Redo**. Leave inline image markers on their own lines and use the placement control to move them. **OK** returns the text to your draft. Save the entry separately.

In an Android draft, tap **Find links** to scan this journal’s private titles. Review the quoted passage, then tap **Link** to stage the link or **Remove link** to undo it. Use the arrows for other matches. Save the entry to keep the links. The scan skips duplicate titles, server copies and already linked entries. It leaves your wording unchanged.

To look in the opposite direction, open a saved private entry and tap **Unlinked mentions**. Read the passage from each matching entry. **Add link to draft** opens that other entry with the connection staged. Save to keep the connection or discard to return without changing either entry.

For Foundry, select **Transfer → Foundry**, enter the HTTPS relay URL and player token, then choose **Connect live** or **Offline copies**. The latter still needs the relay. Only a live Foundry GM can import a journal or propose a new journal from a private entry. Review the audience and approve publication in Foundry. Leaving Transfer drops the connection. The Android app never scans a vault or a Foundry data directory.

When connected, use **Search** to find a shared Notebook entry by tag. **Graph** also shows relationships between visible server documents and entries citing the same source. A matching title in your private journal stays separate. A relationship never grants access to another document.

**Two links away** shows each route through a visible intermediary. For example, A Light at Dusk → Captain Lark ← Ferry crossing means the quest and the event both link to the same captain. Tap a route to centre its destination. The arrows describe the direction of saved links. They do not establish a story fact. This view omits direct neighbours, loops and links through unavailable documents. If an entry is no longer visible, the phone skips it when you go back.

| Explore indirect links | Follow the route to Glass Harbour |
| --- | --- |
| [![The Tide Key reaches Glass Harbour through Beacon Hill](../images/android-routes.png)](../images/android-routes.png) | [![Glass Harbour shows the incoming link from Beacon Hill](../images/android-route-focus.png)](../images/android-route-focus.png) |

Offline discussions stay on the phone. Local Sync does not mirror the desktop's private journal. When connected to [PWQ Server](../server/readers.md#android), open **Show server entries** from the private entry and select the published copy to comment, reply or react. If no copy exists, review the audience under **Share** before publishing one. Earlier phone discussions remain private and read-only while connected. Export important private entries before uninstalling or clearing app storage.

## Start from an outline or a template

On desktop, choose a collection in an empty private Knowledge draft and select **Insert outline**. For example, a Quest starts with Objectives, Progress and Rewards. Edit the headings like ordinary text. Once you start writing, changing collections leaves your text intact.

To make a reusable layout, save a private note, handout or Knowledge entry with your own headings and prompts. Choose **Use as template** from its actions. The new private draft starts with the same body, collection and tags, and an empty title. It has its own identity and review status. Attachments, links, citations, comments, secret blocks and access grants stay with the original.

## Find related entries on desktop

An empty **Notebook** offers **New note** and **New handout** in the reader. With existing entries, use **New** above the list. If filters hide every result, choose **Clear filters** to show the whole notebook again.

In a private Notebook or Knowledge draft, click the chain icon **Find links** beside **Link sources**. PWQ checks the body locally against saved titles in this campaign. Review the first matching passage beside each suggested title and collection. Step through matches with the arrows. Choose **+** to add the link to the draft or **×** to dismiss this suggestion until the next scan. Remove a staged link with **×** before saving. Editing the body clears suggestions. Run **Find links** again to refresh them. Your wording stays intact. An exact title or `[[Title|label]]` works. Use **Link sources** to choose between duplicate titles. The scan skips secret blocks and server copies.

To find mentions in the opposite direction, open a private entry in **Journal** and click the magnifying glass beside **Connections**. **Unlinked mentions** looks through saved private Notebook and Knowledge entries for the current title and aliases. It leaves out secret blocks, server copies and entries already linked here. Open a matching title to read it, or click **+** to stage a link back to this entry in the mentioning record’s draft. Review that draft and choose **Save** to create the backlink. A changed journal requires a fresh scan.

## Start a campaign journal

Open **Knowledge**. The same top bar lets you switch between **Journal**, **Board**, **Graph**, **Timeline** and **Transfer**. **Search campaign** keeps your query as you switch views. Clear it to see the full collection again.

Choose **New entry**. Enter a subject and text. You can start before the first recording, without a transcript, vault or server. Choose **Session**, **Character**, **Monster**, **Lore**, **Location**, **Faction**, **Item**, **Quest** or **Event**. Give events an optional date in `YYYY-MM-DD` format.

To start with evidence, choose **New claim from this line** on a transcript. Entries start **Unverified**. Mark an account **Player theory**, **Character statement**, **Contradiction** or **Confirmed** as appropriate. Matching subjects within a category appear together, each with its own evidence. Use **View in transcript** to check a source. PWQ warns if the line has changed.

In **Journal**, choose a collection or use the status filter beside **Collections**. You can include a local PNG cover and use headings and quotations in the body. Open **Discussion** for [reactions and replies](../server/collaboration.md#discuss-a-material) or **Sources** to check the evidence. Offline discussions stay on this device. When signed in, reactions and replies use the matching server copy. Share the entry before starting a new server discussion.

[![The Hollow Beacon in Journal with its cover, account of the crossing and discussion](../images/workspace-knowledge.png)](../images/workspace-knowledge.png)

### Build a private record on desktop

Open a private Knowledge entry in the editor and expand **Private details**. Enter up to 32 aliases separated by commas. Add a detail per line with a colon between its label and value. Choose your own labels or use a **+** shortcut for your category, then type the value. For a character you can record affiliations, relationships and appearances. For an item you can track owners and acquisition. Quests have shortcuts for objectives, progress and rewards. Repeat a field to keep multiple values.

```text
Leader: Mira
Member: The boatwright
Member: Rowan
First appearance: The lighthouse
```

**Search campaign** finds these details and aliases. **Find links** also recognises aliases in the body of a draft. Choose a suggested record to link it by ID. Renaming the record keeps that connection intact. Keep a former name as an alias if you want it to stay clickable in the prose.

Each account keeps its own details and review status. For a change of ownership, add a new dated account and link to the original. Sharing or transferring an entry leaves its private details on this device.

### Trace changes to a claim

Save changes to a private entry, then expand **Claim history** in the Journal. **Previous** and **Next** step through earlier versions. The date shown is when you replaced that version. It is separate from any in-world event dates. Check the old review status, details, linked entries and original transcript citations. A removed source can be unavailable.

To cite an earlier version, choose the link icon beside its replacement date. Paste the link into [campaign search](search.md#copy-and-open-a-local-link). PWQ opens that version on a read-only page, separate from the current evidence and discussion. Use the back arrow to return to the current entry. Old snapshots saved without an identifier remain available inline but have no link button.

[A read-only link to the first of two earlier accounts of the Hollow Beacon (archived 0.6.6 view)](https://github.com/vechs/power-word-quill/blob/a55b253b249b16adca64dc5d656671114303d1af/docs/images/knowledge-revision.png)

Choose **Copy as unverified draft** to investigate an earlier account separately. The new draft links to the current entry and keeps the old evidence. Review its status before saving. History begins with the first change made in this version of PWQ. It stays in the local campaign notebook until you remove the entry. It excludes covers, map pins, tags, secret blocks, sharing permissions and discussions.

### Pin locations on a map

[![Atlas with labelled locations around Glass Harbour and the East pier](../images/atlas.png)](../images/atlas.png)

On desktop, create a private Knowledge entry for the map. Choose a PNG cover up to 2048 × 2048 and 512 KiB. Use **Link sources** to link the locations, people, encounters or private notes you want to place.

Select a linked title under the map, then click the image to place its pin. Select a pin to move it or choose **Remove pin** to leave the regular link intact. Save the entry and select a numbered pin or its label to read that record.

Pins follow the image when the window changes size. Replacing or removing the cover in the draft clears the pin positions. Removing a link clears its pin. Save to keep those changes. Cover images and their pins stay on this device.

### Explore nested maps

**Journal → Collections → Atlas** lists illustrated Locations and handouts, including scenes imported from Foundry before you add any pins. On desktop it includes private Knowledge covers with pins from any category. Use campaign search to narrow the list. A pin label ending in **› Atlas** leads to another map. For example, pin a town map on a regional map, then pin the tavern keeper’s entry on the town map.

Select a map title in the trail above the entry to retrace your steps. PWQ keeps up to 16 stops in memory. Choosing an earlier map again shortens the trail. If you opened an entry directly, **Pinned on** lists maps that point to it.

### Read a busy map

Use **Layers** above the map to hide or show collections of pins. Choose a tag to isolate matching targets within the visible collections. For instance, turn off **Characters** and select **#dock** to find tagged locations and quests. Tags come from the pinned entries. The count shows visible pins over total pins. **Reset** restores all pins. These controls also filter the numbered key under the map without renumbering it.

Use the eye beside **Layers** to hide the markers while keeping the numbered key available. **Pin labels** adds titles to the image. Select **2×** or **3×** and scroll the enlarged map to see details. Choose **1×** to fit the image again. PWQ remembers these view choices in memory for up to 16 maps per campaign. Editing always shows the full map with all linked targets.

### Browse shared maps

To mark a spot for everyone who can read a Location or handout, add a line such as `@map(25,40) Beacon Hill` to its ordinary text. The first number is the percentage from the left edge of the cover, the second from the top. Use whole numbers from 0 to 100 and a label of up to 80 characters. The line stays readable in plain text. In the desktop or hybrid Journal, load the cover with **View image** to see up to 32 markers and a numbered key. Replace or remove a line to change the marker. Check positions if you replace the cover.

In the hybrid browser editor, expand **Details, images and links → Map markers** and load the cover or select a PNG. Click or tap the map, or enter a position such as `25,40`. Enter a map label, choose **Place marker** and review the numbered key. Use the circled minus beside a numbered label (**Remove marker**) to edit only that annotation in your draft. Save the entry when ready. Anyone who can read the body will see these labels. Keep private discoveries off a shared map.

**Anyone who can read the text can see those labels and coordinates.** Keep private information in your local pins. Markers do not link private entries, and PWQ ignores secret blocks when placing them.

In the hybrid browser, open a shared Location or handout in **Knowledge → Journal**. Choose **Collections → Atlas** to see only entries with maps. Zoom works from either view. Select **View image** to load the current revision, then **1×**, **2×** or **3×** to read the uncropped cover. Scroll within the map to pan. In Atlas, use the linked map buttons to open another illustrated Location or handout without leaving the collection. A return arrow marks maps you visited along this route. Changing access or removing a link invalidates that part of the route. Follow **Connections** to other related entries. The browser shows authorised covers only. Private desktop pins, overlays and trails stay separate.

### Compare two versions of a map

To trace old roads, floor plans or changing borders, prepare a second PNG showing the same area at the same proportions. A transparent image works well for routes. Add it as the cover of another private entry. Link that entry from your map and save. You can leave the overlay entry unpinned as long as your map has another pin.

Open **Layers → Image overlay** on the original map and choose a linked cover. Only private covers with a matching aspect ratio appear. Set **Opacity** to 25, 50, 75 or 100 percent. The overlay scales with the base image beneath the pins. Select its title with **×** to hide it. Both original images stay unchanged. Changing either entry clears the overlay.

### Compare accounts

In **Journal → Evidence**, expand a comparison to see two private accounts, their review statuses and their sources side by side. PWQ finds titles or aliases that match in the same collection, including across sessions. **Possible duplicate** indicates matching text and private fields. **Different details** means a field such as Owner has different values. Both accounts could be true at different times.

**Combine in new draft** starts a separate unverified entry with the text, links to both originals and their sources. Identical text appears once. Check the evidence, write your interpretation and choose which details to keep before saving. The originals retain their own statuses, details, dates and images. PWQ never promotes the result to Confirmed automatically.

### Follow a thread

In a local draft, open **Link sources**. Cite a transcript line or link private Notebook and Knowledge entries, highlights and reference sections. Selecting a link again removes it. **Insert excerpt** also copies the selected text into the draft. Check that text before sharing.

**References**, **Highlights**, **Actors** and **Curate** also open directly in Knowledge. Use the session picker to set the scope for Actors and Curate. The same controls remain available under **Sessions → Session tools**.

### Save a Board or Timeline view

On desktop, filter the campaign and open **Board** or **Timeline**. Select the bookmark icon **Saved views**, give the view a unique name and choose **Save view**. Both tabs share the same private list on this device. Select a name to open that view. Remove it with the bin icon to forget the settings and leave the entries in place.

For example, focus the **Blocked** column under **Quests**, type a faction name into **Search campaign** and save this view. The next time you open it, PWQ shows the current matching quests. Board views keep the grouping, focus, card density and empty-column preference. Timeline views keep the subjects, clock, date order, bars and calendar selection. A saved day without any remaining matches falls back to the month or the first available date.

Views store your search and display preferences in the private campaign folder. Opening one uses the latest entries you can access. It never restores a withdrawn server copy.

### Compare accounts on the Board

**Board** groups cards under **Confirmed**, **Open questions** and **Player theories**. Open questions include unverified claims, character statements and contradictions. Switch to **Group by collection** to compare entries by subject. Open a card to read it in Journal or use **+** on a column to start a draft there.

On desktop, use **Compact cards** to scan titles, origins and claim status without image previews. **Hide empty columns** keeps a filtered board narrow. Use **Focus column** in a column header to work on just that list. It stays visible even if the last card moves out. Choose **Restore columns** or change the grouping to return.

Choose **Editorial** on desktop to review private Knowledge. Explicit contradictions and confirmed entries keep their own columns. Other claims appear under **Needs evidence** until they cite a source, then under **Needs review**. A relationship alone does not count as a citation. Moving between these columns never confirms a claim.

Use the link icon below a card to add evidence. **Claim history** opens earlier versions when available. When another private account in the same collection shares a title or alias, use **Compare**, **Different details** or **Possible duplicate** to open both accounts in Journal. The comparison also works when search hides the other account.

On desktop, the grouping menu also opens **Quests** and **Investigations**. A private Quest automatically appears under Quests. For any other private Knowledge entry, choose **Track investigation** in the editor and save it. The two boards track **To do**, **In progress**, **Blocked** and **Completed** independently of whether a claim is true.

Choose the arrow below a card to stage its next step, review and save. You can also select the progress directly while editing. The **Blocked** lane collects unfinished work with unmet **Depends on** links. A prerequisite quest or investigation must be completed. Other Knowledge prerequisites must be confirmed. A missing record stays unresolved until you repair or remove that link. Under **Prerequisites**, 2/3 means two of three requirements are satisfied. A blocked card names up to three outstanding requirements. Select one to open it in Journal. Select **Prerequisites** for the full chain or **Required by** for the reverse diagram of entries that depend on this one. Both diagrams include dependencies outside your current search.

[![The Lantern Coast grouped into Confirmed, Open questions and Player theories](../images/knowledge-board.png)](../images/knowledge-board.png)

### Explore connections

In a private draft, click **Link ▾** beside a linked entry. Choose **Member of**, **Leads**, **Owns**, **Appears in**, **Investigates** or **Depends on**. Read the relationship from the draft towards its target. For example, link a character to a faction using **Member of**. Use **Depends on** for a quest that needs another quest first. PWQ checks for circular prerequisites when saving, leaving ordinary two-way links available.

On narrow screens, the current Knowledge tab keeps its label. Hover over the other icons to see their names.

In the browser, choose **Clear filters** when your Journal or Graph search has no matches. In Journal this also clears the collection, unread filter and status. A campaign with no visible pages may still contain pages outside your access.

On desktop, use **List** or **Diagram** in the Graph toolbar to read the same filtered connections. Selecting a neighbour changes the focus in both layouts. Switching between layouts keeps the current entry, and PWQ remembers the layout on this device. Switch back to **Diagram** to arrange cards.

Open **Graph** to follow incoming and outgoing links. Narrow browser windows start in the reading list. Choose **Diagram** to pan across the same linked cards. **Details** opens the selected entry’s inspector and **List** returns to the reading layout. In the browser list, **← Incoming** means the other entry links here. **→ Outgoing** means the focused entry links there. **↔ Both directions** means each links to the other. A **Shared source** is evidence in common, with no direct link. Scroll across the diagram to explore beyond the window. **Recenter** returns to the entry you started from. Choose a neighbouring card to centre it, then **Read entry** or **Discuss**. The default graph shows up to eight neighbours at a time. **Shared evidence** identifies entries citing the same passage, highlight or reference section. A shared source does not imply that the accounts agree.

Choose a private entry in Graph or Timeline to check its **Sources** in the inspector. Open the original transcript, highlight or reference directly. Use the page controls for additional citations. Imported Foundry entries can open the source when it is available to your current account. Markdown imports show a label. In the recording view, select a citation time to jump to that recording.

On desktop, **Relationships** filters by direction and type. Choose **Outgoing → Depends on** to see prerequisites, or **Incoming → Depends on** for what they unlock. **Two hops** draws up to four direct neighbours per page and up to three additional neighbours through each of those. Select a neighbour to explore its connections in full.

In the browser, open **Edit links** on an existing **Only Me** Knowledge entry. Choose **None** to unlink, **Link** for a plain reference, or a relationship such as **Owns** or **Depends on**. Search and page through the list, then save. The server checks the original revision and links and rejects circular dependencies. Labels require your own private Knowledge entries on both sides. Save them separately from cover, citation and audience changes. Entries with a cover, attached source or shared links keep the ordinary link checklist.

Choose **Find path** to trace a private connection across up to eight links. Set **Relationships** first to limit direction or type. The destination list shows the nearest entries first and includes entries beyond the visible diagram. **Search campaign** filters the destinations while keeping intermediate records available. Select a destination to see one shortest path. Each arrow shows which record references the other. Read a step in Journal with the book icon or choose its graph icon to continue exploring from there. **Back** returns to the original diagram. Shared citations alone do not create a path.

Choose **Layers** for a scrollable diagram. Adjust the depth from one to eight links and use the percentage controls to widen or narrow the cards. **Outgoing** with **Depends on** traces prerequisites, with each step to the right. Choose **Incoming** to trace what the central entry unlocks. Arrows always point from an entry to the one it references.

Page through direct neighbours twelve at a time. Each diagram shows up to 64 entries. Choose any neighbour to continue exploring from there.

Use **← Back** and **Forward →** underneath the diagram to revisit up to 32 steps, including inspector links, path results and saved views. Each step restores the centre, relationship filters, zoom, layer count and neighbour page. Following a different link after going back starts a new path. This history stays in memory and skips missing entries. Save a view to return to it another day.

On a smaller screen, **Fit diagram** shows a compact overview of one or two hops. Hover over a shortened title to read the full name. Toggle **Fit diagram** in the inspector to switch between this overview and full-size cards. In narrow windows the controls under the diagram show icons with labels on hover. Layers stay scrollable. A saved custom layout opens at full size by default and the overview leaves it unchanged.

Choose **Arrange** below a diagram to reposition its cards. Drag a card to empty space or select two cards to swap them. In **Layers** each card stays in its column, so a prerequisite never jumps ahead of its dependants. PWQ rejects placements that would overlap at the minimum window size. **Undo** steps back through recent moves. Choose **Save layout** to keep the arrangement, or **Cancel** to discard the preview. To return to automatic placement, choose **Reset layout** and save.

Layouts are private to this campaign, centre, filter, page and scale. Returning to the same diagram restores the positions if the same cards still fit. Changed membership or layers can restore automatic placement. Save before switching tabs or changing your search.

On desktop, **Save view** keeps the centre, direction, relationship filter, layout, page and scale on this device for the current campaign. In the browser, **Save view** keeps up to 16 diagrams per campaign in this tab through reloads. It stores layout and direction settings with a fingerprint of the centre, leaving titles, search queries and content out of storage. The list uses your current access and the latest entry titles. Signing out clears the tab’s saved diagrams. Demo views expire with the tour. Open **Saved views** to switch between diagrams using the latest entries. Removing a view leaves the entries untouched.

[![The Hollow Beacon linked to Mira Vale and the missing ferry with a selection inspector](../images/knowledge-graph.png)](../images/knowledge-graph.png)

### Put events in order

To follow a character, place, quest or private note, choose the clock beside **Connections** in Journal or next to **Read entry** in Graph. You can also choose **Filter by linked entry** directly in Timeline. Search titles and aliases to pick a subject. The timeline includes the private record itself and any private entry directly linked in either direction, even when the text omits the subject’s name.

Use **Compare another entry** for a second subject. **Either subject** labels events by the subject they belong to. **Both subjects** finds intersections. For example, select a character and a port to see entries linked to both. The link records an association. Check the source before concluding who was present. A missing subject must be removed with **×** before results can reappear.

On desktop, enter an optional **End date** alongside the event date to cover multiple days. Both dates use the Gregorian calendar by default. Select **In-world dates** for just the story or **Recording dates** for the real dates of cited passages and highlights. Neither of these filters fills missing dates with the day you wrote the entry. In the recording view, each entry appears once per cited day. Select it and click a time in the inspector to return to that line.

To focus on part of a story arc, choose **Date range**, enter the first and last dates as `YYYY-MM-DD` and select **Apply dates**. The range includes both dates and any event that spans them. Choose the same date twice to isolate one day. Switch to **Recording dates** to use the same range against cited sessions. A saved Timeline view remembers the applied dates. **Clear** removes the date limit, and **Calendar** replaces it with the monthly view.

Turn on **Timeline bars** to compare overlapping events on the same scale. The ends of the scale follow the visible page, clipped to the selected dates. A story event includes its end date. When comparing recordings, the ticks mark actual citations. The line between ticks shows the time between the first and last citation on that day. Undated entries have no bar.

Choose **Calendar** for a monthly view. A multi-day event counts on each day it spans. Previous and Next skip months with no matching entries. Choose a numbered day to filter to its events. Choose it again to see the whole month. Toggle Calendar off to return to the entire timeline.

In the inspector for a private entry, use **New linked event** to start a related event draft. When you pick a day in **In-world dates**, the draft starts on that day. Review and save to add it to the timeline.

Open **Timeline** and choose **Oldest first** or **Newest first**. The event date takes precedence, followed by the cited transcript time and then the local creation date. Entries without any of these appear under **Undated**. Select a card to inspect the event and its connections, or double-click to read it.

[![October timeline with The keeper’s oath selected and the linked entries beside the calendar](../images/knowledge-timeline.png)](../images/knowledge-timeline.png)

### Create a fantasy calendar

In the hybrid portal, use **Timeline → Custom calendar** with the same names and month lengths as on desktop. Saving opens a grid of visible story events. Pick a day to filter the month, then pick it again to see the full month. **Filters → Date range** accepts fantasy dates beginning with `@`. Browser entry edits still use Gregorian dates. The browser calendar applies only to the current campaign in this tab. Reloading clears it. The portal never uploads the settings or changes the stored dates.

On desktop, choose **Timeline → Custom calendar**. Give the calendar a name, enter a month list such as `Dawn=32, Ember=40, Frost=30` and enter the weekdays in order, for example `Sun, Moon, Star, Tide, Sky`. Choose **Save calendar**. A year repeats the same 1–24 months of 1–60 days each. Weeks run continuously across month boundaries with 1–10 weekdays. Each name must be unique within its list and fit in 48 UTF-8 bytes.

Use **In-world dates → Calendar** to browse. Enter `@0012-02-35` in an entry or story date range for 35 Ember in year 12. The first weekday of year zero maps to Gregorian `0000-01-01`. Unprefixed dates still use the Gregorian calendar. Private calendars can store Gregorian years 0000 through 9999. Server entries and synced Timeline views require Gregorian years 0001 through 9999. If a fantasy date falls in Gregorian year 0000, keep it local or choose a different date before sharing. PWQ never shifts existing dates automatically. Changing the calendar changes the display of existing dates and saved ranges. **Use Gregorian** restores the original labels. Recording dates and the combined timeline stay Gregorian.

### Reuse a world in another campaign

On desktop, choose a private Knowledge entry in **Transfer**. Expand **World templates** and choose **Save entry to world**. Repeat for each entry others should be able to reuse in campaigns on this device. **Save calendar** adds a separate copy of the campaign calendar. Saving the same entry again updates its snapshot. **Remove from world** withdraws a snapshot. Existing copies stay in their campaigns.

Switch campaigns and open **Transfer → World templates**. Under **Other campaigns**, choose the original campaign to read its current snapshots. Choose **Use calendar** to replace this campaign’s calendar or **Inherit entry** to open a private draft. Check the text, then save. Only the title, body, collection and tags carry over. An illustration marker becomes a placeholder. Evidence, dates, linked entries, hidden blocks, attachments and permissions stay behind. The new entry starts unverified. Decide separately who should see it.

After you edit a copy, **Campaign override** identifies the local changes. Reopen the original campaign under **Other campaigns** to check for updates. Choose **Review world version** to stage the template fields in the current entry, or leave the override alone. Saving resets verification. Copies with inline illustrations keep their local version. No campaign is updated automatically. These templates and calendars stay in the local Notebook. Server and mobile readers do not receive the world settings.

### Copy between destinations

Open **Transfer** or choose **Copy** in Journal. Pick a source and destination. Use the swap button to reverse a supported route between different providers. **Choose another entry** lets you change the selection. Check the preview and choose **Review copy** before saving a private draft. You can also copy within the journal or within Notebook.

[![Transfer from PWQ to Notebook with The Hollow Beacon selected for review](../images/knowledge-transfer.png)](../images/knowledge-transfer.png)

| Starting point | Action |
| --- | --- |
| PWQ journal or Notebook | A new private copy of a private entry keeps title, body, tags, in-world dates, citations and ordinary links to existing private entries in this campaign. A typed relationship becomes an ordinary link if its target resolves. Server sources provide title and body only. To preserve a link to the original, use the separate **Copy to Knowledge** or **Copy to Notebook** action on a private entry. |
| Existing Obsidian vault or Markdown folder | Choose **Obsidian** as the source, then **Import Markdown** to pick one non-empty UTF-8 `.md` file up to 1 MiB. Use **Choose folder** to [review several notes together](#review-a-markdown-folder). As a destination, Markdown export writes the title and body to a new file. Existing files are protected. |
| [LegendKeeper](#legendkeeper-and-world-anvil-files) | Import Markdown pages into PWQ or Notebook. In the other direction, review a new Markdown file for manual import into LegendKeeper. |
| [World Anvil](#legendkeeper-and-world-anvil-files) | Import local JSON files into PWQ or Notebook, one article per file. This is an import-only source. |
| Curate | Choose **Knowledge** to [review a batch](#prepare-a-review) without a vault. In an **Obsidian Export** review you can also expand a suggestion and choose **Copy to Knowledge**. This creates a separate unverified draft with supporting passages. It leaves the approval decision unchanged and writes nothing to the vault. |
| Foundry | Copy a visible document to Notebook, then copy it to Knowledge. Publishing to Foundry requires review by the connected Foundry GM. |

**Included / available** shows how many links, citations, media items, tags, dates and relationships the new copy keeps when the source has them. For example, **Links 2/3** means two of three targets resolve. The destination preview lists the private titles that will remain linked. Only unique private targets in this campaign qualify. The preview lists covers, inline images and map pins separately. A zero beside **Relationships** means that typed labels stay behind, even when their targets count under **Links**. Private details, progress, discussions, tool access, approvals and audience settings stay with the original. For private sources, the preview counts omitted comments and secret blocks without showing their text. Server sources must still be available to the same signed-in account when you start the copy. A new Knowledge copy from a server source starts in Lore.

Ordinary Markdown travels in the text. Transfer and Markdown export replace standalone PWQ illustration markers with **[Image omitted]**. Neither image IDs from these markers nor image descriptions travel with them. Replacing the body of an illustrated note keeps its images below the new text. Updating just the title leaves the original body and image positions intact. Check the draft or file preview before saving.

**Review update** appears when the same private source entry or imported file has one previous Transfer copy in that destination and the title or body differs. Compare the current copy and incoming text side by side. Crossed-out words would be removed and underlined words added. Large rewrites may be marked as a single block. Choose **Use this change** separately for the title and body. Both start unselected.

- For one entry, choose **Prepare draft**, check the private editor and choose **Save**. Discard leaves the saved entry alone.
- For a reviewed folder, choose **Stage update**. The file list shows which fields will change. To revise the selection, reopen **Review update**. **Skip** leaves that note alone. Only **Save changes** writes the batch.

Saving updates the same entry, keeps local metadata and discussions, resets verification and removes tool access. **Review copy** always starts a separate draft. Duplicate warnings compare trimmed titles using Unicode lowercase, so “Côte” and “CÔTE” can trigger a warning. A matching title, an older copy without a source identity or multiple copies of the same source cannot select an update target. Moving a file changes its identity. PWQ keeps a local digest of the selected file path, without storing the path itself.

Changes to one copy do not automatically update the others. PWQ does not connect directly to LegendKeeper or World Anvil.

#### Export several Markdown pages

On desktop, choose **PWQ** or **Notebook** as the source and **Obsidian** or **LegendKeeper** as the destination. Choose **Review multiple entries**.

1. Find a saved private entry and select it to preview the exact Markdown. Review the whole body for sensitive text. Only the title and ordinary body are exported. Separate secret blocks, attachments, permissions and source pointers stay private.
2. Choose **Include in ZIP** for each page. The selection starts empty. Check the file list under **Included in this copy**. Select an included filename and choose **Remove** to leave it out. The limit is 24 entries, 1 MiB per page and 8 MiB total.
3. Choose **Export to ZIP** and select a new file. PWQ rechecks the saved notebook and will stop if the selection has gone stale. A number before each filename keeps identical titles separate.
4. Extract the ZIP locally. Review the resulting `.md` files before importing them into the destination. The ZIP contains Markdown pages only. PWQ does not upload it or write the pages into your vault.

#### LegendKeeper and World Anvil files

These desktop options work with local UTF-8 files, with or without a byte-order mark. Choose a provider under **Source**. The destination list shows the supported directions. No token or account connection is required in PWQ. Only select material you have permission to copy. Review the entire text, including any hidden information present in the body, before saving or sharing.

- In **LegendKeeper**, export an individual page as Markdown. In Transfer, choose **LegendKeeper → Import Markdown** and select the file. For the opposite direction, choose a private PWQ entry or Notebook note, select **LegendKeeper** as the destination and choose **Review copy → Export to Markdown**. Review the new file and [import it in LegendKeeper](https://www.legendkeeper.com/help/). The title and Markdown body travel as text. Project permissions, block identities, linked resources, images, maps and timelines do not round trip. Check the destination’s audience before importing.
- For **World Anvil**, if you have a [world export](https://www.worldanvil.com/learn/world/export), extract it locally first. Choose **World Anvil → Import article** and select one compatible `.json` file up to 1 MiB. The [Boromir article schema](https://www.worldanvil.com/api/external/boromir/swagger-documentation) at detail level 1 or higher supplies a UUID `id` and text fields `title` and `content`. If present, `world` must be an object with a UUID `id`. PWQ rejects positional arrays, duplicate ID fields and unsuccessful responses. PWQ imports just the title and content. BBCode stays as text. PWQ ignores extra fields, including private annotations, subscriber groups, template details and media. Whole archives, article lists, HTML and write-back are unsupported. An update requires the same file location, article ID and world identity.

**Review several exported files** with **Choose folder** under either provider. Pick the directory holding your exported pages or articles. Only matching filenames appear. Pick up to 24 files, each up to 1 MiB and together up to 8 MiB. Choose **Review**. If a file is unreadable or incompatible, correct it or choose **Deselect** and try again. PWQ keeps the rest of the selection.

Check each file, starting on **Skip**. Choose **New copy** or, for a matching earlier import with changed text, **Review update**. A previous single-file import and a folder import of the same file share an identity within that provider. The same filename imported through a different provider cannot replace it. Choose **Save changes** once for the reviewed batch. Only title and body travel. No provider links or images are resolved, even for Markdown. To map local Markdown links and PNG covers, use the [Obsidian workflow](#review-a-markdown-folder) instead.

The providers have different access models. [LegendKeeper’s API](https://www.legendkeeper.com/developers/guide/) uses a project key created by an administrator on a paid project. Effective access is constrained by both the key and its creator. The API supports reading and editing documents. Direct changes would need a fresh version check and permission review. [World Anvil’s Boromir API](https://www.worldanvil.com/api/external/boromir/documentation) requires an application key plus a personal token, limits eligibility for new applications and requires prior authorization for commercial use. Its [article endpoints](https://www.worldanvil.com/api/external/boromir/swagger-documentation) support reading, creating, updating and deleting articles subject to the token owner’s permissions. PWQ does not request these credentials or write to either service.

#### Review a Markdown folder

1. On desktop, choose **Transfer → Obsidian** as the source. Set the destination to **PWQ** or **Notebook**, then **Choose folder**. Pick a vault or just one subfolder. PWQ lists names under that folder, skipping dotfiles, hidden dot folders and symbolic links. Choose a smaller folder for trees over 10,000 entries or 32 levels deep.
2. Search by filename, select up to 24 notes and choose **Review**. Only selected notes are read. Use UTF-8 Markdown up to 1 MiB each and 8 MiB total. For both Obsidian and LegendKeeper files, an initial `# Heading` or a title underlined with `===` supplies the title when followed by body text. Otherwise PWQ uses the filename. Frontmatter stays in the text. Inspect it for private details before sharing or exporting later.
3. Each note starts on **Skip**. Select each row and choose **New copy** or, for a unique earlier copy, **Review update**. New copies start unverified. Updates replace only title and body. To reuse an existing entry without changing it, select its source file too and choose **Link existing**. This lets new notes link to the saved copy even if it has local edits. Changing the selection with **Back** clears these decisions.
4. New copies can link to notes marked **New copy**, **Review update** or **Link existing**. Check the mapped names after choosing all actions. For example, `[[Locations/Beacon#Lamp|tower]]` points to `Locations/Beacon.md` under the selected folder. A bare `[[Beacon]]` requires a unique name. Simple Markdown links such as `[tower](../Locations/Blue%20Beacon.md)` resolve relative to the note. Enclose a destination containing spaces or parentheses in angle brackets, as in `[tower](<../Locations/Beacon (West).md>)`. Use an explicit extension. A literal `../` in a Markdown link can go up one folder within the chosen root. PWQ checks the first 1,024 literal links and embeds per note, including examples. Missing or skipped targets, ambiguous names, encoded parent steps and URLs stay as text. Mapping adds local connections without rewriting the Markdown.
5. If a note embeds a PNG such as `![[Lantern.png]]` or `![Lamp](<./Lantern (West).png>)`, select its filename to preview and attach one optional cover. Select it again to remove it. PWQ accepts static PNGs up to 512 KiB and 2,048 pixels per side, strips metadata and checks the size again. Other attachments stay as text. PWQ never downloads linked files.
6. Choose **Save changes** to save the reviewed selection together. If the notebook changed or a target has an unfinished draft, finish the draft and review again. Cancel leaves everything untouched. For a Knowledge update, **Claim history** keeps the previous claim. Neither importing nor reviewing changes any source files, including player notes.

**Review a folder again** by choosing the same source, destination and folder. For Obsidian and LegendKeeper, **Saved copies** narrows the list to paths already imported into that private destination. PWQ compares a digest of each selected location with its saved origin. A file rename or move can break the match. Neither the title nor an ID in the file establishes identity. With nothing selected, **Select this page** selects up to 24 visible matches. You can deselect any before **Review**. Switching filters retains your selection.

**Preview** compares the selected titles and bodies with their saved copies. No files or entries change during this step.

- **New** has no matching source or competing title.
- **Current** matches the saved title and body. Leave it on **Skip**, or use **Link existing** if a new Obsidian note should link to it.
- **Changes** lists the differing fields. Choose **Review update** to compare both versions and stage only the fields you accept. Differences can include your local edits. Updating keeps the existing entry ID, links and backlinks. Choosing **New copy** deliberately makes a separate entry.
- **Conflict** can indicate a competing title, multiple copies or an unfinished destination draft. Finish the draft or resolve the duplicate before reviewing the update again.

[Obsidian Export](../assistant/obsidian.md) remains in early preview. Start with a new vault and keep regular backups or Git history.

### Ask about a subject

**Ask Assistant** opens the prompt. If it was empty, PWQ prepares a question about this subject. Check the question, selected session and history settings before sending it. This action does not submit the notebook or automatically confirm claims. [Sharing a claim](../server/collaboration.md#share-from-the-desktop) is optional.

## Trace a clue to its source

In the [Lantern Coast demo](../gallery.md), the lighthouse goes dark as the last ferry leaves port. A few seconds later, Finch notices a new seal on the tide key. How much can the party actually prove?

Open **Graph** in a fresh demo to see **The Hollow Beacon** surrounded by eight linked entries. Follow **The missing ferry** to **The harbour chart**, or **A bell in the fog** to **The keeper’s ledger**. All 13 entries are within two links of the lighthouse.

1. [Search the transcript](search.md) for `(tag:ic OR tag:narration) AND "key"`. Replay Finch’s line at **19:00:19** to hear what he saw. Search and playback work without an Assistant or vault.
2. Open the [Assistant](../assistant/overview.md) and ask “Who has the tide key? What did they notice on the ferry? Cite the speaker and time.” To compare the answer with the Coastal Almanac, enable **Include active references**. Check [what the provider receives](../assistant/overview.md#provider-and-sharing-scope) before asking.
3. Ask a tool-capable model to “Mark investigation clues in blue and suggest missing actors.” Check each passage and suggested role before accepting. Find accepted blue highlights later with `colour:7`.

[The Assistant proposes Captain Lark and an In Character tag for Robin’s line, plus a blue highlight on the seal (archived 0.6.6 view)](https://github.com/vechs/power-word-quill/blob/a55b253b249b16adca64dc5d656671114303d1af/docs/images/suggestions.png)

The seal links the key to the Lantern Guild. Nobody saw who put out the light. Keep that question open when reviewing the recap.

## Prepare a session

[![The midnight crossing with objectives, attendance and an opening scene](../images/preparation.png)](../images/preparation.png)

Use **Prepare** to choose the plan before changing attendance. Check the scheduled day in the calendar, then return to the plan to mark who came.

[![Scheduled Lantern Coast sessions in the calendar](../images/session-calendar.png)](../images/session-calendar.png)

Open **Knowledge → Prepare → Session plan** and choose **Next session**. Save the private Notebook draft when you are ready. Upcoming plans appear first, followed by undated drafts and past games. The counters beside Objectives and Attendance show progress for the open plan. The summary counts all plans that match your search. On desktop, the plan starts with the campaign roster. In the browser, the campaign owner can enter names in the plan. Mark attendance yourself at the table. Ticking a name does not send an invitation.

In an editable plan, **Prepare** lists any missing basics below the title. Give the session a valid time, add at least one objective and participant, and write a line under **Opening scene**. Unchecked boxes count towards planning. **Plan basics ready** does not mean everyone has attended or all objectives are complete. Examples inside fenced code blocks are ignored.

To use an existing note, add the `prep` tag. Keep the following headings and include a numeric UTC offset for reminders.

```markdown
When: 2027-02-07 19:30 +11:00

## Objectives
- [x] Trace the guild seal
- [ ] Prepare the harbour chart

## Attendance
- [x] Robin
- [ ] Alex

## Opening scene
A lantern glows at the end of the pier.
```

Select a plan to check off objectives and attendance. Desktop saves each change immediately. In the browser, review the changed note and save it. The summary counts all matching plans, so clear the campaign search to see the overall totals.

Choose **Use as template** on your own plan to start another session with the same objectives and participant names. The new draft resets all checkboxes and the date. Other text, illustrations and sharing choices stay behind.

### Draft a recap

[![A private recap draft with linked evidence and a review action](../images/draft-recap.png)](../images/draft-recap.png)

Open the evidence before sharing. If a note records a theory, keep that uncertainty in the recap. Check the audience separately.

[![Source excerpts for the private recap](../images/session-evidence.png)](../images/session-evidence.png)

Choose **Campaign recap** and select up to twelve Knowledge entries. **Review evidence** shows the selected sources together, including ones outside the current search. Check which passages will appear, which raise open questions and which were omitted, for example as duplicates. Select a title to remove it or toggle **Review evidence** again to add more sources. Use **Create draft** to open an editable private note with short excerpts, their status and links to the sources. The selection applies to the current revisions. Select changed entries again. The recap uses the main text of the selected entries and excludes separate secret blocks. Review names, spoilers and disputed accounts before [sharing the note](../server/collaboration.md). This step needs no model and sends no announcement.

### Review recordings and illustrations

[![The Hollow Beacon cover in Assets beside a list of other campaign illustrations](../images/session-assets.png)](../images/session-assets.png)

**Assets** gathers visible illustrated entries. Desktop also lists recorded sessions and opens maps with their existing pins. **Reuse cover** copies an illustration into a new private Knowledge draft. Changes to the draft leave the original alone.

**Statistics** shows attributed speech time and the number of lines. A dash indicates unavailable timing. Character counts show how many distinct sessions include that actor. Desktop scans the campaign on demand. In the browser, start with **Current session** and choose **Campaign** to count all the dialogue you can read. The campaign list shows up to 100 speakers and 100 actors. Foundry events do not count as speech. Use the refresh icon to request a new count.

### Notify the group

For a linked campaign, the fully signed-in campaign owner can open **Announcements** to review [configured Discord or webhook destinations](../server/deploy.md#optional-campaign-announcements-and-reminders). Select a destination's start, cancellation or recap notice to send it now. A dated plan also offers a reminder one hour before the next eligible start, up to 31 days ahead. Check the destination, message and delivery time before confirming.

The notice uses fixed wording. Plan text, the attendance list and recap contents stay out of it. If the date changes, cancel the queued reminder and schedule it again. Signing out does not cancel it. Check the destination before repeating a delivery marked unconfirmed.

## Curate session notes

Use **Curate** in Session tools or Knowledge to turn a finished session into journal entries. **Chapters** and scenes are below the review controls and work without a vault or model.

### Prepare a review

1. Choose a provider and model in **Settings → Assistant**. A [local inference server](../assistant/local.md) works too.
2. Select one finished session. Check names, [classifications](editing.md#classify-dialogue) and [chapter markers](notebook.md#mark-scenes-and-generate-notes) before you begin.
3. Open **Curate**. Under **Destination**, choose **Knowledge** (the default) to keep entries in PWQ, or **Obsidian Export** to write to a [linked campaign vault](../assistant/obsidian.md).
4. Check the model and sharing notice, then choose **Use Assistant to Review**. The destination stays fixed until you finish or discard the review.

This sends the visible session transcript, including public game events, together with the campaign name, roster, cast, tags and markers. **Include active references** adds relevant excerpts from active documents. A long session takes several requests and a cloud provider may charge for each one. This review is independent of the Review Queue, the Ask tool limit and the MCP listener. It does not send recordings, player pages or the entire vault.

[![Curate with the Knowledge destination and chapter controls beside the transcript](../images/curate.png)](../images/curate.png)

### Decide what to keep

Choose a section to open its proposed entries. **Session** is the recap. **Characters**, **Monsters**, **Lore**, **Locations**, **Factions**, **Items**, **Quests** and **Timeline** collect subject notes across sessions. An empty section has no suggestions for this review. You can switch sessions and come back. Switching campaigns, binning the session or quitting clears its draft.

- Expand one entry or use the collapse and expand controls for the whole section. Check the proposed text against its source times, speakers and actors. A citation identifies the evidence the model selected. Check whether the speaker was speculating or speaking in character.
- Double-click a suggestion or use the pencil to edit its prose. Save the edit and approve it again. An edit clears the earlier decision.
- Select a time and speaker under **Sources** to jump to the original transcript. Finish or cancel any open text edit first. Reopen the same Curate section to continue reviewing. The exported Markdown keeps the full entry IDs.
- Use the check mark to approve or the cross to reject. Repeat a decision to return the entry to pending. Close the dialog to review another section. All decisions and edits stay in memory.

[Finch’s character note is approved and Mara’s is pending. Each has a link to the cited time and speaker (archived 0.6.6 view)](https://github.com/vechs/power-word-quill/blob/a55b253b249b16adca64dc5d656671114303d1af/docs/images/knowledge.png)

### Save approved entries

Choose **Confirm** below the sections to save only approved entries. The other suggestions stay in the review. **Discard review** abandons remaining suggestions. Finish reviewing before quitting. If the transcript or destination files have changed, check those changes and run a new review.

**Knowledge** saves the batch privately in **Knowledge → Journal** with the source passages attached. Entries begin as **Unverified**. Approving the wording of a character’s statement does not establish it as fact. Identical suggestions with matching sources are skipped. Different accounts remain separate, and existing classifications and unrelated drafts stay intact. [Share an entry](../server/collaboration.md#share-from-the-desktop) separately to give it an audience.

### Curate an Obsidian export

**Obsidian Export** writes approved files to the selected campaign’s vault. It never replaces a player’s own notes.

The Session file includes the approved recap, cast, related links, markers and citations. Each generated subject page has a separate contribution per session. Reviewing a session again replaces that contribution while preserving other sessions. Keep your own writing in **Player Notes**. For a full copy of the dialogue, use [Export to File → Markdown (.md)](library.md#export-to-file).

In browser Graph and Timeline details, **Edit links** opens your own entry with related entries first. Search by title or show another 24 entries. Filtering leaves checked entries selected. Save to apply the changes, or discard to return to the same view.
