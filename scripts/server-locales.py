"""Bundle only fixed PWQ Server browser labels from the shared catalogues."""
import argparse
import json
from pathlib import Path
import re
import sys

CRATES = Path(__file__).resolve().parents[1] / "crates"
WEB = CRATES / "quill_server" / "web"
ASSET = WEB / "messages.json"


def generate():
    # Dynamic values emitted by the typed review endpoint. Never translate
    # free-form labels, participant names or generated prose.
    labels = {"Editor", "Owner", "Correction", "Highlight", "unverified", "contradictory",
              "statement", "theory", "Queued", "Running", "Failed", "Completed", "Cancelled"}
    # Browser destinations are now macro rows instead of literal command() calls.
    pages = (CRATES / "quill_design/src/navigation/pages.rs").read_text(encoding="utf-8")
    titles = re.findall(r'^    \w+, "([^"]+)", [^;]+\[[^\]]*\bBrowser\b[^\]]*\];', pages, re.M)
    if "Campaign settings" not in titles:
        sys.exit("Update the shared navigation registry label extraction")
    labels.update(titles)
    labels.add("Campaign details")
    # Presentation copy also shared with the native Notebook.
    journal = (CRATES / "quill_design/src/journal.rs").read_text()
    labels.update(re.findall(r'Self::\w+ => \(\s*"([^"]+)"\s*,\s*Glyph::', journal))
    # Dynamic editor and demo labels also used by the portal.
    labels.update({"Bold", "Callout", "Changes in this tab disappear when the demo resets.",
                   "Demo · Campaign", "Demo · Private", "Edit entry", "Edit handout", "Edit note",
                   "Heading", "Italic", "New handout", "New note", "Save entry", "Save handout", "Save note"})
    # Include only literal display keys declared by typed Rust constructors
    # and already translated in the desktop catalogue. Never scan dynamic
    # content, arbitrary strings, user names or wire-level field values.
    english = json.loads((CRATES / "quill" / "locales" / "en.json").read_text(encoding="utf-8"))
    # Native and browser guidance now shares the Rust navigation registry.
    wizard = (CRATES / "quill_design/src/navigation/wizard.rs").read_text(encoding="utf-8")
    labels.update(label for label in re.findall(r'"([^"\\\n]+)"', wizard.split("#[cfg(test)]")[0])
                  if label in english)
    fixed = re.compile(r'\b(?:caption\(\s*"\w+",\s*|(?:command|labelled|refresh_button|tool_icon)\(\s*)"([^"\\\n]+)"')
    labels.update({  # Offline drafts, workspace management and billing
        'Browser drafts',
        'Browser draft',
        'Use draft',
        'Stage choices',
        'Replace the selected fields in this editor?',
        'Save the original and edited title and text on this browser. Signing out clears these drafts.',
        'Workers',
        'Membership',
        'Session access',
        'Pending invitations',
        'Readers and invitations',
        'Workspace activity',
        'Expire all invitations',
        'Payment overdue. Grace period ends',
        'Payment overdue. Check your billing details.',
        'Subscription ends',
        'Active through',
        'Active',
        'Trial ends',
        'Subscription expired',
        'Current plan',
        'Managed Foundry relay',
        'Campaign wizard',
        'Developer API',
    })
    labels.update({  # Playback, draft recovery and worker status
        'Ready',
        'Buffering…',
        'Previous save interrupted. Review this destination before confirming. Unlinking keeps any server copy.',
        'A matching worker checked in within the last two minutes. It may be busy.',
        'No recent worker matches these settings. The job can still be queued.',
        'Revision {}',
        'Attempt {}',
        '{} earlier jobs in this session',
        '{} min estimated processing',
    })
    labels.update({  # Session readiness, link editing and reader changes
        'Set a session time',
        'Add objectives',
        'Add participants',
        'Add an opening scene',
        'Plan basics ready',
        'Gain access',
        'Lose access',
        'Keep access',
        'Reader list unavailable. Check the audience before saving.',
        'Previously revealed blocks stay visible to all readers.',
        'Every reader can access all attached images.',
        'The draft or its permissions changed. Review it before saving.',
        'Edit links',
    })
    labels.update({  # Clip adjustment, Atlas markers and evidence review
        'Insert table',
        'Column',
        'Map markers',
        'Map label',
        'Place marker',
        'Remove marker',
        'Review evidence',
        'Open question',
        'Included',
        'Not included',
        'Adjust selection',
        'No shared links',
        'Save typed relationships separately between Only Me knowledge entries.',
        'Position (%)',
        'Choose a spot on the map or enter percentages from the left and top. Labels are visible to all readers.',
        'Check the coordinates (0–100), label (1–80 characters), code fences and 32-marker limit.',
    })
    for source in (CRATES / "quill_portal" / "src").rglob("*.rs"):
        if source.name != "tests.rs":
            portal = source.read_text(encoding="utf-8").split("#[cfg(test)]")[0]
            labels.update(key for key in fixed.findall(portal) if key in english)
            # Explicit message requests must have a translation in every catalogue.
            labels.update(re.findall(r'\bmessage(?:_with)?\(\s*"([^"\\\n]+)"', portal))
    # PF2e section names, scope toggles and conditional wizard captions.
    labels.update({
        'Choose a monster', 'PF2e index', 'Return to encounter', 'Share with workspace GMs',
        'No selection includes every source. Remaster Only applies to the index.',
        'No selection includes both collections.',
        'No matching monsters. Try clearing the filters or enter a creature manually.',
        'No matching monsters. Create a monster and save it to Personal or Workspace.',
        'Monster saved to its collection.', 'Monster removed from its collection.',
        'Use a shorter monster name.', 'Additional attacks', 'Conditional skills', 'Effects', 'Free action',
        'Immunities', 'Languages', 'Movement', 'Passives', 'Preserved mechanics', 'Reaction', 'Resistance',
        'Resistances', 'Senses', 'Skills', 'Spellcasting', 'Weakness', 'Weaknesses', '1 action',
        '2 actions', '3 actions', 'Trigger', 'Requirements', 'Flat modifier', 'Damage dice', 'Roll option',
        'Additional damage', 'Only when', 'Add spell', 'Remove spell', 'Add damage component',
        'Remove damage component',
    })
    # Foundry export destinations, token label and conditional receipts.
    labels.update({
        'Items → PWQ Exports · New private item',
        'Actors → PWQ Exports · New private NPC',
        'Scenes and Journals → PWQ Exports · An inactive scene links to a private journal and an unstarted combat.',
        'Check for duplicate names or a changed destination in Foundry before sending again.',
        'Export incomplete. Check PWQ Exports and the pwq-artwork folder in Foundry before sending again.',
        'Some documents may already exist. Check Scenes, Journals and the combat tracker in Foundry before sending again.',
        'GM library token',
        'Created in Foundry. Your campaign library entry is unchanged.',
        'The GM declined the request.',
        'Could not connect. Check the relay and GM library token.',
        'Creation was not confirmed. Check Foundry before sending another request.',
        'Your creations stay in PWQ. Sending a copy to Foundry requires a separate review.',
    })
    # Dynamic choices and counts use fixed labels too. Values remain in their
    # original language for search, user content and round trips to the server.
    labels.update({
        "Both directions", "Incoming", "Outgoing", "Shared source", "Indirect link",
        "{} linked · {} shared sources", "Event", "Locations", "Monsters", "Factions", "Items",
        "Details", "Hide details", "Diagram", "Two hops", "Layers", "Relationships",
        "Fit diagram", "Fewer layers", "More layers", "Zoom in", "Zoom out",
        "Server copy", "All entries", "Pending", "Group by", "Show column", "All columns",
        "Unlimited", "Focus column", "Restore columns",
        "Blocked", "In progress", "To do", "Editorial", "Investigations", "Contradictions",
        "Needs evidence", "Needs review", "Show empty columns", "Hide empty columns",
        "Transcription", "Text prompt", "Worker task",
        "Worker availability unknown. Jobs wait for a matching workspace worker.",
        "A worker for this task checked in during the last two minutes. Availability depends on your model and device selection.",
        "No recent worker for this task. Your job will wait in the queue.",
        "Advanced", "Audio range", "Any worker", "Full track", "Check times",
        "As soon as available", "Schedule", "Mute", "Unmute", "Restart", "Pause",
    })
    labels.update({"Journals", "Actors", "Scenes", "Compendiums", "Library", "Events"})
    labels.update({
        'No eligible announcements. Check the event settings and upcoming session time.',
        'No announcement destinations configured for this campaign.',
    })
    # Fixed swatch names also serve as accessible labels in the Rust portal.
    labels.update({"Theme quill", "Reset", "Yellow", "Orange", "Red", "Pink", "Purple",
                   "Indigo", "Blue", "Turquoise", "Green", "Lime"})
    labels.update({'Campaign connection', 'Connected', 'Offline', 'Sync paused',
                   'Uploading', 'Downloading', 'Uploading and downloading', 'Work offline', 'Resume sync'})
    # Browser hotkey labels shared with the session toolbar.
    labels.update({'Find', 'Review', 'Campaign home'})
    # Shared action definitions and fields whose display names are passed by key.
    labels.update({'All', 'In-world dates', 'Recording dates', 'Order', 'Dates', 'Oldest first',
                   'Newest first', 'Filters', 'Quick navigation', 'Find a page', 'Table of contents',
                   'Link', 'Member of', 'Leads', 'Owns', 'Appears in', 'Investigates', 'Depends on',
                   'Storage', 'Monthly AI budget', 'Monthly AI input', 'Owned campaigns', 'Usage unavailable',
                   'Backups', 'Nearing limit', 'Not included', 'Limit reached', 'Over limit', 'Unlimited',
                   'Library and recordings', 'Assets', 'Next AI reset', 'Remaining', 'Add to calendar', 'Use as template', 'Next session',
                   'Expand player', 'Collapse player'})
    # Dynamic outline, evidence, workflow and shortcut labels.
    labels.update({
        'Abilities',
        'Acquisition',
        'Affiliations',
        'Aliases',
        'Allies and enemies',
        'Appearances',
        'Campaign role',
        'Classify turn (then 1–6)',
        'Compact cards',
        'Consequences',
        'Decisions',
        'Detailed cards',
        'Fits current storage and campaigns',
        'History',
        'Leadership',
        'Next turn',
        'Source terms prevent copying or exporting this entry.',
        'No review destination. Check the campaign relay and GM access, then refresh.',
        'Objectives',
        'Owned campaigns exceed this plan',
        'Participants',
        'Previous turn',
        'Properties',
        'Read entry',
        'Recording tracks added / removed',
        'Related documents',
        'Review the cited sources before copying or sending.',
        'Review your offline corrections before sending the server transcript.',
        'Rewards',
        'Select a classification with spoken dialogue.',
        'Select fewer classifications or review a smaller range.',
        'Selected lines · {} · at least {} B input',
        'Selected lines · {} · {} B input',
        'Shorten the question to 4096 bytes or fewer.',
        'Storage and campaigns exceed this plan',
        'Storage exceeds this plan',
        'Summary',
        'Transcripts added / removed',
        'Use HTTPS to request Foundry review. You can still save drafts.',
        'Workspace role',
    })
    # Fixed preferences and account actions in the Rust browser hosts.
    labels.update({
        'General', 'Theme', 'Hotkeys', 'Playback',
        'Language', 'Default sharing', 'Submit edits with', 'Accessibility',
        'Colour vision', 'Standard', 'Interface text zoom', 'Transcript text zoom',
        'Show confidence', 'Larger classification buttons', 'High contrast', 'Reduce motion',
        'Colour theme', 'Action', 'Primary Hotkey', 'Alternate Hotkey', 'Skip back',
        'Skip forward', 'Session tools', 'Light', 'Dark',
        'Custom', 'Monochrome', 'Preferences', 'Saving…',
        'Browser default', 'Appearance', 'Play or pause', 'Text zoom applies only to this browser.',
        'Paper', 'Text', 'D20', 'Quill',
        'High contrast overrides the theme colours.',
        'Deuteranopia', 'Tritanopia', 'Protanopia', 'Or continue with',
        'Sign up', "Don't have an account?", 'Sign in with Google', 'Sign in with Discord',
        'Sign in with Facebook', 'Single sign-on', 'QR login', 'Recipient email',
        'Send invitation', 'Invitation accepted by the mail relay.', 'Email delivery unconfirmed. Share the link manually.', 'GM only falls back to Only me outside your GM campaigns.',
        'Applies to dialogue edits and discussions. The other key combination adds a new line.', 'Use one letter, number, Space, ArrowLeft or ArrowRight. Leave a field empty to remove a shortcut. Shortcuts pause while typing.', 'Choose how many seconds to skip during playback, from 1 to 300.',
    })
    for source in ("app.js", "invitations.js", "home.js", "foundry.js", "intelligence.js", "search.js", "annotations.js", "demo/demo.js", "player.js", "confirm.js", "emoji.js", "account.js", "players.js", "collections.js", "transfers.js", "knowledge.js", "turns.js"):
        labels.update(re.findall(r"\btr\(\s*'([^'\\\n]+)'\s*\)", (WEB / source).read_text(encoding="utf-8")))
    for shell in ("index.html", "demo/index.html"):
        labels.update(re.findall(r'data-message="([^"]+)"', (WEB / shell).read_text(encoding="utf-8")))
    messages = {}
    for path in sorted((CRATES / "quill" / "locales").glob("*.json")):
        source = json.loads(path.read_text(encoding="utf-8"))
        if labels - source.keys():
            sys.exit(f"Add missing labels in {path.name}: {sorted(labels - source.keys())}")
        messages[path.stem] = {label: source[label] for label in sorted(labels)}
    return json.dumps(messages, indent=2, ensure_ascii=False) + "\n"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="verify the bundled labels")
    result = generate()
    if parser.parse_args().check:
        if ASSET.read_text(encoding="utf-8") != result:
            sys.exit("Regenerate PWQ Server labels with python3 scripts/server-locales.py")
    else:
        ASSET.write_text(result, encoding="utf-8")
