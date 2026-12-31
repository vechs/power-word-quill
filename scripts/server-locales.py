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
    # Dynamic editor and demo labels also used by the portal.
    labels.update({"Bold", "Callout", "Changes in this tab disappear when the demo resets.",
                   "Demo · Campaign", "Demo · Private", "Edit entry", "Edit handout", "Edit note",
                   "Heading", "Italic", "New handout", "New note", "Save entry", "Save handout", "Save note"})
    # Include only literal display keys declared by typed Rust constructors
    # and already translated in the desktop catalogue. Never scan dynamic
    # content, arbitrary strings, user names or wire-level field values.
    english = json.loads((CRATES / "quill" / "locales" / "en.json").read_text(encoding="utf-8"))
    fixed = re.compile(r'\b(?:caption\(\s*"\w+",\s*|(?:command|labelled|refresh_button|tool_icon)\(\s*)"([^"\\\n]+)"')
    for source in (CRATES / "quill_portal" / "src").rglob("*.rs"):
        if source.name != "tests.rs":
            portal = source.read_text(encoding="utf-8").split("#[cfg(test)]")[0]
            labels.update(key for key in fixed.findall(portal) if key in english)
            # Explicit message requests must have a translation in every catalogue.
            labels.update(re.findall(r'\bmessage(?:_with)?\(\s*"([^"\\\n]+)"', portal))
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
    # Fixed swatch names also serve as accessible labels in the Rust portal.
    labels.update({"Theme quill", "Reset", "Yellow", "Orange", "Red", "Pink", "Purple",
                   "Indigo", "Blue", "Turquoise", "Green", "Lime"})
    labels.update({'Campaign connection', 'Connected', 'Offline', 'Sync paused',
                   'Uploading', 'Downloading', 'Uploading and downloading', 'Work offline', 'Resume sync'})
    # Browser hotkey labels shared with the session toolbar.
    labels.update({'Find', 'Review', 'Campaign home'})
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
