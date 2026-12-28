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
    # Fixed swatch names also serve as accessible labels in the Rust portal.
    labels.update({"Theme quill", "Reset", "Yellow", "Orange", "Red", "Pink", "Purple",
                   "Indigo", "Blue", "Turquoise", "Green", "Lime"})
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
