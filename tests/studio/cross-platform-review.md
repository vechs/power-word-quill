# PWQ navigation and interface review

The feature branch removes all 12 previously observed same-action pairs in the owner inventory. Those were 12 appearances across two widths. The same control can appear on several pages. A shared path can still serve different purposes.

## Repeat review

| Role | Width | Pages | Visible controls | Mapped links | Redundant pairs | Contextual pairs |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Owner | 1360 | 19 | 483 | 229 | 0 | 13 |
| Owner | 390 | 19 | 350 | 142 | 0 | 12 |
| Editor | 1360 | 17 | 403 | 166 | 0 | 10 |
| Editor | 390 | 17 | 294 | 101 | 0 | 10 |
| Player | 1360 | 16 | 354 | 143 | 0 | 10 |
| Player | 390 | 16 | 271 | 98 | 0 | 10 |

The account and campaign menus and compact drawer contributed 15 separate checks with 79 mapped actions. These are inventories within each open surface. The page test activated each suspected pair from fresh state. Scope choices, returning to a named session, resuming Knowledge versus opening Journal and browsing saved Wizard creations versus starting one remain intentional. A regression now fails the portal parity workflow. New labels must be added to the mapping. Record-specific links and keyboard alternatives are outside the count.

## What changed

1. Campaign settings opens on Characters on desktop. Browser General leads with Characters and separates membership. Android offers levels and an owner link to campaign administration.
2. The Wizard shows campaign and system. Creation actions wrap into a two-by-two group on small screens.
3. Browser Library and Live events use distinct actions. Recorded events stay in the transcript view. Native owners can open the server Wizard for catalogue review and publication.
4. Sessions preserves the current campaign selection where still available. Android exposes search, review and the session picker beside the title.
5. Transfer pairs a source scope with permitted destinations before confirmation.
6. Graph remembers the layout and rechecks focus. Android restores the previous Knowledge view when leaving Notebook.
7. Empty Notebook offers direct creation. Android separates Handouts and indicates shared copies.
8. Prepare distinguishes absent announcement configuration from no matching events. Android offers private checklists and read-only shared plans.
9. Browser theme previews are selectable. Android offers preference switches. Zoom stays local.
10. Jobs shows personal active work in other authorised sessions, with up to 64 session summaries. Sessions keeps playback and upload progress with the selected recording.
11. Shortcuts stack on small screens. The campaign picker provides the full title where the phone header truncates it.
12. Classic remains a recovery path. Sign-in, prefixed navigation and classic session selection were exercised separately.
13. Ownership controls on native platforms open server management pages. Verify the active campaign in the browser. Opening the inbox does not accept an offer.
14. All 343 browser combinations passed the layout assertions. The review also included 45 macOS and 14 Android captures. A missed theme colour and an unavailable Android glyph were fixed.
15. The browser no longer repeats Home, Libraries, Campaign settings and generic Wizard actions on the affected screens.
16. Android consolidates account, picker and drawer routes. Desktop Foundry goes to saved creations. Knowledge no longer repeats the main Wizard action.
17. Parent, scope and return actions preserve context and recheck availability.
18. The shared Rust registry and the role-aware browser inventory cover page names, glyphs, host support, access requirements, routes and activation.

## Limits and reproduction

Use the [shared UI guide](../../docs/development/shared-ui.md#check-navigation-and-handoffs) and fresh synthetic fixtures. The seven-width Chromium sweep covers 49 states between 320 and 1920 CSS pixels. The visual comparison exercises both GPUI and hybrid browser hosts in Chrome and Firefox. No real user accounts, live Foundry worlds or payment services were used. Physical Android, Linux and Windows renders remain unverified. Android has no native Jobs dashboard or full Foundry document tree. The Android review link needs a live owner grant and does not appear in the synthetic capture.

---

# Historical baseline before the navigation changes

The following observations and proposed actions describe the original review. Use the repeat review above for current status.

The largest inconsistency is what opens after a familiar action. The campaign pencil edits the local roster on desktop, manages the campaign in the browser and now edits character levels on Android. Keep the pencil, then align the sections and the first screen. A player who cannot edit needs an honest details action.

## Delivered on the feature branches

- Configure Compendiums lives in PW: Quill module settings. Select all and Deselect all affect eligible packs only. World Actors, world Items and public descriptions are independent choices. The GM saves these per world. Descriptions start off. Changes invalidate the live directory.
- The current campaign owner can open the paired GM’s selected sources from the hybrid Wizard while the GM is active. No second catalogue code or fixed sharing window applies with the matching connector. Existing signed-in desktop and Android devices can open the editor directly. GM authority still gates publication, MCP access and transfer. The old exchange remains available to older clients.
- The campaign picker uses the shared edit or details action. Android can stage and save a level against the current roster. Settings stays in the drawer. On the web, campaign details no longer reopens cloud status.
- Quick navigation now opens campaign Transfer from Personal and Workspace. The previous tab comparison treated all three destinations as identical.

## Counted browser routes

A signed-in synthetic campaign owner with GM authority and a session visited 19 routes at each width. Counts are appearances across those routes. They include visible enabled controls in the main view and navigation. The route map uses known accessible labels. Closed menus, keyboard shortcuts, record links and alternative grant states are outside this count. Each suspected pair was opened twice from fresh state, once per button, and the resulting path checked. The same path can still have a different purpose.

| Browser width | Controls | Mapped navigation | Pages with overlap | Pairs | Same action | Contextual |
| --- | --- | --- | --- | --- | --- | --- |
| 1360 | 493 | 239 | 12 of 19 | 23 | 11 | 12 |
| 390 | 351 | 143 | 10 of 19 | 13 | 1 | 12 |

## Which links to consolidate

| Controls | Wide | Phone | Recommendation |
| --- | --- | --- | --- |
| Campaign wizard in header and body | 3 | 0 | On Home, Foundry and Campaign settings keep one when both are visible. Keep the body action on narrow screens or before the first session if navigation is hidden. |
| Campaign wizard and Campaign Library | 1 | 0 | Under Transfer, open a specific collection or remove the second link. Both currently open the Wizard root. |
| Libraries and My knowledge | 3 | 0 | Keep the scope switcher. Hide the global alias within Transfer, Personal and Workspace. Use the same label elsewhere. |
| Home twice | 3 | 0 | Remove the extra Home glyph in the three scope views when the header already provides it. |
| Campaign settings twice | 1 | 1 | Keep the campaign pencil. In Workspace settings link directly to Membership if needed. |
| Knowledge and Journal | 8 | 8 | Keep both hierarchy levels. Restore the last Knowledge subview on parent activation and keep Journal explicit. |
| Transfer and Campaign scope | 3 | 3 | Keep the source selector separate from the page switch. Preserve pending source and destination state. |
| Sessions and Return to session | 1 | 1 | Preserve resume. Include the session title on the action so the distinction is visible. |

## Native entry points

These are source and screenshot observations across multiple states. They cannot be added to the browser click counts.

| Destination | Entry points observed | Recommendation |
| --- | --- | --- |
| Android PWQ Server | 5 across drawer, avatar, Settings, picker and Local Sync onboarding | Keep account status on the avatar and necessary onboarding. Remove Settings footer duplication first. |
| Android Local Sync | 2 across Settings and drawer | Keep the drawer destination. |
| Android Campaigns | 3 across drawer, Server and Local Sync, plus the embedded picker | Use the picker for switching. Keep management separate only where edits are possible. |
| Android Knowledge | 3 across drawer, Sessions and onboarding | Retain onboarding until a first campaign exists. Replace the full-width Sessions jump with a main tab. |
| Android Wizard | 2 across drawer and Knowledge | Keep the drawer and replace the permanent Knowledge banner with a contextual creation action. |
| Desktop Wizard | 3 visible entry surfaces across main navigation, Foundry and Knowledge | Keep the main tab and shortcut. Let Foundry open the relevant collection. Hide the Knowledge anvil when it only repeats the tab. Keep the browser handoff for review and publishing. |

## Visual and functional priorities

| Area | Observed difference | Proposed next step |
| --- | --- | --- |
| P1 · Campaign | Desktop groups speakers, aliases and learning in a modal. Browser separates membership, characters, VTT and workspace. Android edits levels only. | Use a shared overview with Characters first and capability-specific tabs. Keep local corrections and device capture separate. |
| P1 · Wizard | Desktop uses compact action buttons. Web stretches four across a row. Android wraps three plus one. Mobile web has a clear two-by-two group. | Share the two-by-two layout at narrow widths. Use one action order and show the current campaign, system and return destination. |
| P1 · Foundry | Desktop opens a document tree and journal pages. Browser opens a session events view with library, Wizard and roll controls. Android design still depends on a visible server campaign. | Split Library and Events explicitly. Open Library by default for connected world browsing. Expose the live catalogue and review handoff from native clients with the campaign visible. |
| P1 · Sessions | Wide clients group speech and place tools around the transcript. Phone web uses an overflow menu. Android opens a campaign session list with a large Knowledge shortcut. | Share a selected-session header, search, review and track controls. Restore the last session and show the list on request. Keep native capture on desktop. |
| P1 · Transfer | Desktop and Android show two endpoints. Web starts on a scoped library and has a Campaign Library shortcut that leads to Wizard. | Show source and destination before asking for content. Reuse one preview and preserve Back, permission and provenance checks. |
| P2 · Knowledge | Journal, Board, Graph and Timeline agree closely in populated wide fixtures. Phones stack cards and Graph starts in list view. Android has five tabs while web and desktop include Prepare. | Keep the phone list. Remember Diagram or List and selection. Add Prepare on Android when its data is available. |
| P2 · Notebook | Desktop uses an editor and a list. The empty server view leaves most of the body blank. Android groups journal and note creation under Knowledge. | Give the empty reader an inline create action. Expose Notes and Handouts with predictable Back behaviour and the same audience badges. |
| P2 · Prepare | Desktop includes announcements. Web shows plan, recap, assets and statistics in the tested campaign. The two fixtures differ in available data. | Test the same grants and fixture before treating missing controls as a capability gap. Distinguish unavailable and empty. |
| P2 · Preferences | Desktop has theme tiles and toggles. Web uses a select, previews and checkboxes. Android uses compact buttons and a swatch grid. | Share theme preview, switch states and accessibility names. Keep zoom, devices and system hotkeys local. |
| P2 · Jobs and audio | Web has separate Audio and Jobs destinations, including worker submission. Desktop groups local work around a recording. | Keep Jobs as a cross-session queue. Open audio from Sessions with the current track selected. Show progress beside the initiating action. |
| P3 · Density | Account, campaign and workspace actions compete on wide screens. The Android campaign title truncates early. A narrow hotkey table consumes nearly the full width. | Move account actions to the avatar. Show full campaign and workspace names in the picker. Stack shortcut bindings on compact screens. |
| P3 · Fallback | Classic uses a persistent sessions sidebar and different labels. The optional full GPUI portal is a separate renderer. | Keep classic as a recovery path. Test deep links and sign-in separately. Avoid introducing another independent feature menu. |

## Reproduce and interpret

Build the server and hybrid portal following the shared UI guide. Point PWQ_SERVER at the server binary and run node tests/studio/link-review.mjs from the repository root. See dist/review/link-review.json for the route inventory. Repeat after changes and compare contextual shortcuts independently. Exercise Quick navigation, campaign picker and VTT workflow tests as well. Test separate owner, GM and ordinary member accounts before removing any fallback destination.

The review used synthetic macOS GPUI captures, an Android ARM64 emulator, Chromium and Firefox workflows. The browser layout sweep covered 49 states at seven widths from 320 to 1920 pixels. The Wizard and connector tests used a simulated relay or Foundry environment. A live Foundry instance, physical Android, Linux and Windows were outside this run. A missing control in one fixture alone cannot establish that the platform lacks the feature.
