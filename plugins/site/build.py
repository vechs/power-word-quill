"""Publish only the validated index and static catalogue, never a submission layout."""
from pathlib import Path
from html import escape
import json
import re
import shutil

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
OUT = ROOT / "site/plugins"
INDEX = HERE.parent / "library/index.json"
GLYPHS = (ROOT / "crates/quill_design/src/glyphs.rs").read_text()
ICONS = {"book":"Book", "receipt":"Checklist", "credit-card":"Cloud", "spark":"Spark"}


def glyph(key):
    source = re.search(r'outline!\(\s*Glyph::'+key+r'\.path\(\),\s*r#"(.*?)"#', GLYPHS, re.S)
    if not source:
        raise ValueError("Unknown glyph")
    return ('<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" '
            'stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">'
            + source.group(1) + '</svg>')


def card(item):
    data = json.loads(item["manifest"])
    page = data["pages"][0]
    first = data.get("components", {}).get(page.get("extends"), {}) | page
    badge = "Official" if item["official"] else "Community"
    title = escape(item["name"])
    return f'''<article data-kind="{badge}">
        <div class="heading"><span class="icon">{glyph(ICONS[first.get("icon", "book")])}</span>
        <span class="badge">{badge}</span></div>
        <h2>{title}</h2>
        <small>{escape(item["publisher"])} · v{escape(item["version"])}</small>
        <p>{escape(item["description"])}</p>
        <details><summary>How to install<span class="sr"> {title}</span></summary>
        <p>In PWQ, open <b>Plugin library</b> from your desktop avatar or Android menu.
        Choose <b>{title}</b> and select <b>Install</b>. Use Refresh if it’s missing.</p>
        <p>Settings stay on this device. Remove deletes this plugin’s saved fields.</p></details>
    </article>'''


def build():
    entries = json.loads(INDEX.read_bytes())["entries"]
    html = (HERE / "index.html").read_text().replace("<!--search-->", glyph("Search"))
    html = html.replace("<!--cards-->", "\n".join(map(card, entries)))
    OUT.mkdir(exist_ok=True, parents=True)
    (OUT / "index.html").write_text(html, encoding="utf-8")
    shutil.copyfile(INDEX, OUT / "index.json")
    shutil.copyfile(ROOT / "docs/assets/quill.svg", OUT / "quill.svg")
    for file in ("library.css", "library.js"):
        shutil.copyfile(HERE / file, OUT / file)


if __name__ == "__main__":
    build()
