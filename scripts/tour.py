"""Register reviewed synthetic screenshots and prepare responsive documentation."""
import argparse
import csv
import hashlib
from html.parser import HTMLParser
from pathlib import Path
import re
import shutil
import sys
from urllib.parse import unquote, urlsplit


ROOT = Path(__file__).resolve().parents[1]
IMAGES = ROOT / "docs/images"
INDEX = ROOT / "scripts/tour.csv"
FIELDS = "file version platform fixture pixels source sha256".split()
SITE = ROOT / "site"
PREFIX = "/power-word-quill/"


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def index():
    if not INDEX.exists():
        return {}
    with INDEX.open(newline="") as stream:
        rows = list(csv.DictReader(stream))
    table = {row["file"]: row for row in rows}
    if len(table) != len(rows):
        raise ValueError("Repeated screenshot")
    return table


def record(args):
    from PIL import Image

    rows = index()
    for pair in args.files:
        name, source = pair.split("=", 1)
        if not re.fullmatch(r"[a-z0-9-]+", name):
            raise ValueError(name)
        path = (ROOT / "dist" / source).resolve()
        if not path.is_relative_to(ROOT / "dist") or not path.is_file():
            raise ValueError(f"Expected a reviewed fixture under dist/ for {name}")
        with Image.open(path, formats=["PNG"]) as img:
            img.load()
            size = f"{img.width}x{img.height}"
        target = IMAGES / (name + ".png")
        shutil.copyfile(path, target)
        rows[target.name] = [target.name, args.version, args.platform, args.fixture,
                             size, str(path.relative_to(ROOT / "dist")), digest(target)]
    with INDEX.open("w", newline="") as stream:
        writer = csv.writer(stream, lineterminator="\n")
        writer.writerow(FIELDS)
        for key in sorted(rows):
            row = rows[key]
            writer.writerow(row.values() if isinstance(row, dict) else row)


def changes():
    """Review prompts only. The PR merge ref has the target branch as its first parent."""
    surfaces = {
        "macOS": ("quill/src/ui",),
        "Android": ("quill_mobile/src/",),
        "hybrid": ("quill_studio/", "quill_portal/src/"),
        "mobile-web": ("quill_studio/", "quill_portal/src/"),
        "classic": ("quill_server/web/",),
        "operator": ("quill_server/src/operator/",),
    }
    files = set(sys.stdin.read().splitlines())
    updated = {row["platform"] for name, row in index().items() if f"docs/images/{name}" in files}
    for platform, sources in surfaces.items():
        paths = tuple("crates/" + path for path in (*sources, "quill_design/src/"))
        if platform not in updated and any(name.startswith(paths) for name in files):
            print(f"::warning::{platform} UI sources changed. Review the corresponding tour images "
                  "and mention unchanged visuals in the PR or record new synthetic captures.")


def check():
    from PIL import Image

    rows = index()
    pngs = {path.name for path in IMAGES.glob("*.png")}
    if pngs != rows.keys():
        raise ValueError(f"Update tour.csv for {sorted(pngs ^ rows.keys())}")
    texts = [f.read_text() for f in (ROOT / "docs").rglob("*.md")]
    readme = (ROOT / "README.md").read_text()
    if readme.count("![") > 3:
        raise ValueError("Keep the README to three screenshots")
    links = set(re.findall(r"\]\((?:\.\./|docs/)?images/([\w-]+\.png)\)", "\n".join(texts + [readme])))
    if links != pngs:
        raise ValueError(f"Missing or unused screenshots: {sorted(links ^ pngs)}")
    for name, row in rows.items():
        path = IMAGES / name
        with Image.open(path, formats=["PNG"]) as img:
            size = f"{img.width}x{img.height}"
            img.verify()
        if not all(row.get(k) for k in FIELDS) or row["pixels"] != size or row["sha256"] != digest(path):
            raise ValueError(f"Review and record {name} again")
    print(f"{len(rows)} documented screenshots verified")


class Page(HTMLParser):
    def __init__(self, path):
        super().__init__()
        self.links = set()
        self.ids = set()
        self.feed(path.read_text())
        self.close()

    def handle_starttag(self, tag, attrs):
        values = dict(attrs)
        if "id" in values:
            self.ids.add(values["id"])
        if tag in ("a", "img", "source"):
            self.links.add(values.get("href") or values.get("src", ""))
            for part in values.get("srcset", "").split(","):
                if part.strip():
                    self.links.add(part.strip().split()[0])


def links():
    pages = {f: Page(f) for f in SITE.rglob("*.html")}
    if SITE / "gallery/index.html" not in pages:
        raise ValueError("Build the manual first")
    errors = []
    for page, data in pages.items():
        for href in data.links:
            url = urlsplit(href)
            if url.netloc or url.scheme or not href:
                continue
            path = unquote(url.path)
            if path.startswith(PREFIX):
                dest = SITE / path.removeprefix(PREFIX)
            else:
                dest = (page.parent / path) if path else page
            dest = dest.resolve()
            if dest.is_dir():
                dest /= "index.html"
            if (not dest.is_relative_to(SITE) or not dest.is_file()
                    or (url.fragment and dest in pages and unquote(url.fragment) not in pages[dest].ids)):
                errors.append(f"{page.relative_to(SITE)} → {href}")
    if errors:
        raise ValueError("\n".join(sorted(errors)))
    print(f"Checked internal links, fragments and images across {len(pages)} pages")


def prepare():
    from PIL import Image

    check()
    out = SITE / "images/previews"
    out.mkdir(exist_ok=True)
    sizes = {}
    for name in index():
        with Image.open(SITE / "images" / name) as img:
            widths = sorted({min(img.width, w) for w in (480, 960, 1440)})
            sizes[name] = (img.width, img.height, widths)
            for width in widths:
                height = round(img.height * width / img.width)
                img.resize((width, height), Image.Resampling.LANCZOS).save(
                    out / f"{Path(name).stem}-{width}.webp", quality=88, method=4)

    for page in SITE.rglob("*.html"):
        def render(match):
            tag, prefix, name = match.group(0, 1, 2)
            if 'alt="' not in tag or 'alt=""' in tag:
                raise ValueError(f"Missing alt text for {name} in {page}")
            w, h, widths = sizes[name]
            srcset = ", ".join(f"{prefix}previews/{Path(name).stem}-{n}.webp {n}w" for n in widths)
            length = "min(100vw, 320px)" if h > w else "min(100vw, 960px)"
            props = f'data-tour="true" width="{w}" height="{h}" decoding="async" loading="lazy"'
            return (f'<picture><source type="image/webp" sizes="{length}" srcset="{srcset}">'
                    + tag.replace("<img ", f"<img {props} ", 1) + "</picture>")

        original = page.read_text()
        updated = re.sub(r'<img (?!data-tour=)[^>]*?src="((?:\.\./)*images/)([\w-]+\.png)"[^>]*>', render, original)
        if updated != original:
            page.write_text(updated)
    links()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    actions = parser.add_subparsers(required=True)
    add = actions.add_parser("record", help="Import only reviewed synthetic captures")
    for key in ("version", "platform", "fixture"):
        add.add_argument("--" + key, required=True)
    add.add_argument("files", nargs="+", metavar="name=path-under-dist")
    add.set_defaults(run=record)
    for action in (changes, check, prepare, links):
        actions.add_parser(action.__name__).set_defaults(run=lambda _, fn=action: fn())
    options = parser.parse_args()
    options.run(options)
