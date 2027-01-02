# Build an encounter on Beacon Hill

The last ferry has left. Someone is watching the unlit beacon. Prepare a guardian, check the fight and decide whether it belongs in the live world.

These examples use synthetic PF2e records in the macOS capture fixture. The yellow banner identifies the fixture. Use a **linked campaign you own** for real work. The public demo does not publish to Foundry.

## Open the library

Choose [Campaign wizard](index.md#find-the-campaign-wizard) for the linked campaign. Select the PF2e system. Check the campaign name before opening or saving anything. A saved creature can stay in the Campaign Library indefinitely without being exported.

[![The Campaign Library with saved creations and actions to create a monster, item or encounter](../images/wizard.png)](../images/wizard.png)

## Pick a starting point

Use the approved index or search the live catalogue in the hybrid browser. For live content the connected Foundry GM chooses sources in **Configure Compendiums**. [Check source access](index.md#start-from-an-indexed-monster) if a book is missing.

[![Monster search with scope filters and Remaster Only](../images/wizard-bestiary.png)](../images/wizard-bestiary.png)

With public descriptions enabled, the preview keeps the visible labels of inline rolls and damage expressions. For example, a healing action can show **8 HP** without running the roll. If an older preview lost a description, reselect the template after updating the connector or refreshing the operator index. Existing saved copies stay unchanged.

Try the Windwatch Guardian. Inspect the selected components before choosing **Use as template**. Complete missing descriptions or explicitly exclude the affected actions. Excluding an action can also drop its rules. The original template stays intact.

[![Windwatch Guardian template with a missing description warning and selectable components](../images/wizard-template.png)](../images/wizard-template.png)

## Save a creature

Give the copy its own name. Check the attack bonus, damage and traits, then read actions and triggers. The example below shows a different saved creature, the Tidewatch Sentinel. A hollow diamond means a free action. A curved arrow means a reaction. Review [Rule Elements](index.md#choose-rule-elements) and conditional damage before relying on automation.

[![Tidewatch Sentinel with its primary strike, additional attack and action costs](../images/wizard-monster.png)](../images/wizard-monster.png)

Save to the library. Reopen the saved version before using it in an encounter. Keep the collection and status meaningful for other sessions. To reuse a creature elsewhere, [check the destination and permissions](../server/collaboration.md#prepare-a-campaign-draft) before copying it.

### Add a rollable Lore skill

Open **Skills**, add a row and set **Skill type** to **Lore**. Enter a name such as *Harbour Lore* and the base modifier. After saving, look for **Lore** in the GM review. Foundry creates an embedded Lore item on the NPC. **Standard** uses the system skill list. Unknown standard skills remain in GM notes, even when their names end in “Lore”.

New templates identify Lore automatically. For an older saved draft, change the affected rows to **Lore** and save again. Refresh an older server index before making new copies. Both the relay and the active GM’s module must support typed Lore.

The editor preserves unusual printed modifiers up to +200 and labels up to 160 characters for Lore. Check those values before export. A uniquely matched local PF2e template can restore variants and conditional rules. Those extra mechanics stay in Foundry.

### Check a template before export

In Foundry, check the matched system pack in the GM review. Unchanged abilities can regain their native formatting, buttons and links. A separate trigger or requirement keeps the original body intact. Your own description edits take precedence. A passive consisting entirely of unlabelled Item links may appear blank in PWQ. The GM review identifies links that can be restored while the source pack and its public descriptions are still shared.

Check the ritual DC separately from innate spellcasting. An NPC can have a ritual DC without a spell list. Only a matching, unchanged skill modifier can recover its original condition. Inspect manual conditions, language details and perception notes in the creation review. A missing slot maximum prompts a review of capacity. Unsupported movement types and out-of-range defences appear as omissions.

## Check the fight

Create an encounter. Confirm party size and level against the characters attending. Choose creatures from the permitted sources, set counts, then choose **Check balance**. In this example one Lantern Warden and two Tide crabs face four characters.

[![Ambush on Beacon Hill with two rows of creatures and a party of four](../images/wizard-encounter.png)](../images/wizard-encounter.png)

[![The encounter budget and difficulty for the selected party](../images/wizard-balance.png)](../images/wizard-balance.png)

Recheck after changing a count, adjustment or level. Terrain, surprise and exhausted players can change the danger even at the same budget.

## Publish only when ready

1. Save your work. In the hybrid browser confirm the campaign, world and exact saved revision. Keep the active full GM connected in Foundry.
2. [Review the encounter](index.md#prepare-an-encounter) in Foundry. Check the selected actors, private journal, inactive Scene and unstarted Combat. A supported Monk’s Encounter sheet is optional.
3. Review token placement separately before staging combatants. Check [PWQ Exports](index.md#find-your-exports) in the relevant directories. If the receipt is uncertain, inspect the world before sending anything again.

The examples stop before publication. No live world is required to follow the design steps with an available index.
