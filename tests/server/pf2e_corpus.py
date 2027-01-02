"""Offline v14 coverage. No content grants or Foundry writes are produced.

PWQ_PF2E_SOURCE=/path/to/pf2e python3 tests/server/pf2e_corpus.py
Set PWQ_CONNECTOR_DIR to include the local connector round trip (Node 22+).
Set PWQ_CORPUS_FULL=1 to add the Rust editor, server and relay in a private scratch directory.
Only use a public source checkout. Never point this at a private Foundry world.
"""
from collections import Counter
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
CACHE = runpy.run_path(str(HERE.parents[1] / "scripts/pf2e-cache.py"))


def survey(root, stream=None):
    """Use the cache's own manifest, path and size filters. Measure before publication policy."""
    counts, identities = Counter(), Counter()
    packs, targets = set(), {}
    glossary = CACHE["glossary_for"](root)

    def visit(doc, pack, candidate):
        if pack.get("type", "Item") == "Item":
            CACHE["remember_item"](targets, pack["name"], doc)
            return
        if doc.get("type") != "npc":
            return
        counts["source_npcs"] += 1
        packs.add(pack["name"])
        if not candidate or not candidate.get("entry"):
            counts["excluded"] += 1
            data = doc.get("system") or {}
            attrs = data.get("attributes") or {}
            limits = {
                "hp": ((attrs.get("hp") or {}).get("max"), 1, 5000),
                "ac": ((attrs.get("ac") or {}).get("value"), 1, 80),
                "perception": ((data.get("perception") or {}).get("mod"), -10, 60),
            }
            for key, (value, low, high) in limits.items():
                if type(value) is not int or not low <= value <= high:
                    counts["invalid_" + key] += 1
                    break
            else:
                counts["other_exclusions"] += 1
            return
        counts["eligible"] += 1
        identities[candidate["title"], candidate["publication"]] += 1
        row = candidate["entry"]
        if row.get("omitted"):
            counts["with_projection_warnings"] += 1
        for component in ("items", "actions", "effects", "passives", "attacks", "spellcasting"):
            if row["draft"].get(component) or (component == "attacks" and row["draft"].get("strike")):
                counts["with_" + component] += 1
        if stream is not None:
            # Exercise the prose-enabled path locally without publishing a cache.
            entry = CACHE["projection"](doc, pack, glossary, targets, prose=True)["entry"]
            stream.write(json.dumps({"npc": doc, "entry": entry}, separators=(",", ":")) + "\n")

    CACHE["build"](root, "test", observer=visit)
    counts["actor_packs"] = len(packs)
    counts["ambiguous_names_with_publication"] = sum(n for n in identities.values() if n > 1)
    print(json.dumps(counts, sort_keys=True), flush=True)
    if not counts["eligible"] or not counts["with_spellcasting"] or not counts["with_items"]:
        raise ValueError("Use a complete PF2e v14 checkout containing NPCs, casters and equipment")


def full_roundtrip(root, scratch):
    """Compile with Cargo, then validate the exact edited payload received at each boundary."""
    with (scratch / "corpus.jsonl").open("x", encoding="utf-8") as out:
        survey(root, out)
    env = dict(os.environ, QUILL_TEST_PF2E_CORPUS=str(scratch))
    for target, name in [(["-p", "quill_portal"], "template_corpus_roundtrip"),
                         (["--manifest-path", "crates/quill_server/Cargo.toml"], "validate_reviewed_corpus")]:
        if name == "validate_reviewed_corpus" and os.environ.get("PWQ_SERVER_TARGET_DIR"):
            env["CARGO_TARGET_DIR"] = os.environ["PWQ_SERVER_TARGET_DIR"]
        subprocess.run(["cargo", "test", "--locked", *target, name, "--", "--ignored", "--nocapture"],
                       env=env, cwd=HERE.parents[1], check=True)
    connector = Path(os.environ["PWQ_CONNECTOR_DIR"]).resolve()
    sys.path.insert(0, str(connector))
    from relay.server import valid_wizard
    with subprocess.Popen(["node", str(HERE / "pf2e_corpus.mjs")], stdin=subprocess.PIPE,
                          text=True, encoding="utf-8") as child:
        with child.stdin as out, (scratch / "reviewed.jsonl").open(encoding="utf-8") as rows:
            for i, line in enumerate(rows):
                sample = json.loads(line)
                draft = sample["entry"]["draft"]
                draft.pop("preserved", None)
                if not valid_wizard({"op":"wizard", "draft":draft}):
                    raise ValueError(f"Relay rejected reviewed draft {i}")
                out.write(json.dumps(sample, separators=(",", ":")) + "\n")
        return child.wait()


def main():
    root = Path(os.environ["PWQ_PF2E_SOURCE"]).resolve()
    if os.environ.get("PWQ_CORPUS_FULL") == "1":
        with tempfile.TemporaryDirectory() as folder:
            return full_roundtrip(root, Path(folder))
    if not os.environ.get("PWQ_CONNECTOR_DIR"):
        survey(root)
        return
    with subprocess.Popen(["node", str(HERE / "pf2e_corpus.mjs")], stdin=subprocess.PIPE,
                          text=True, encoding="utf-8") as child:
        with child.stdin as stream:
            survey(root, stream)
        return child.wait()


if __name__ == "__main__":
    sys.exit(main())
