"""Compile reviewed publication rules. No publisher or book is trusted by default."""
from collections import Counter, defaultdict
import hashlib
import re
import unicodedata

VERSION = 1
FILES = {"ORC": "ORCLicense.md", "OGL":"OpenGameLicense.md"}
HEX = re.compile("[a-f0-9]{64}")
LIMIT = 128 * 1024


def sha(data):
    return hashlib.sha256(data).hexdigest()


def normal(value):
    return " ".join(unicodedata.normalize("NFKC", value).casefold().split())


def require(ok, message="Invalid publication policy"):
    if not ok:
        raise ValueError(message)


def read(path):
    # YAML is needed only on the operator's machine.
    import yaml

    class Strict(yaml.SafeLoader):
        def compose_node(self, parent, index):
            require(not self.check_event(yaml.AliasEvent), "No YAML aliases in review policies")
            return super().compose_node(parent, index)

        def construct_mapping(self, node, deep=False):
            result = super().construct_mapping(node, deep)
            require(len(node.value) == len(result) and all(type(k) is str for k in result),
                    "Duplicate or invalid YAML key")
            return result

    require(path.stat().st_size <= 8 * 1024 * 1024)
    config = yaml.load(path.read_text(encoding="utf8"), Loader=Strict)
    require(type(config) is dict and set(config) == {"version","system","licenses","publications","reserved"})
    require(type(config["version"]) is int and config["version"] == VERSION and config["system"] == "pf2e")
    require(type(config["licenses"]) is dict and type(config["publications"]) is list)
    strings(config["reserved"])
    for name, spec in config["licenses"].items():
        require(name in FILES and type(spec) is dict and set(spec) == {"sha256","attribution"})
        require(type(spec["sha256"]) is str and HEX.fullmatch(spec["sha256"]))
        require(type(spec["attribution"]) is str and spec["attribution"].strip() and "\0" not in spec["attribution"])
    seen = set()
    for item in config["publications"]:
        require(type(item) is dict and set(item)-{"credit"} == {"title","license","approved","projection","ai","export","labels"})
        strings([item["title"]])
        if "credit" in item:
            strings([item["credit"]])
        require(item["license"] in config["licenses"] and item["projection"] == "mechanics-only")
        require(all(type(item[k]) is bool for k in ("approved","ai","export")))
        key = (item["license"], item["title"])
        require(key not in seen, "Duplicate publication and licence")
        seen.add(key)
        strings(item["labels"])
    return config


def strings(values):
    require(type(values) is list and all(type(v) is str and v.strip() == v and
            0 < len(v) <= 320 and v.isprintable() for v in values))


def declarations(root):
    result = {}
    for license_id, filename in FILES.items():
        path = root / "static" / "licenses" / filename
        if not path.is_file():
            continue
        require(not path.is_symlink() and path.resolve().is_relative_to(root.resolve())
                and path.stat().st_size <= LIMIT)
        raw = path.read_bytes()
        text = raw.decode("utf8")
        require("\0" not in text)
        lines = defaultdict(list)
        for line in text.splitlines():
            title, mark, _ = line.partition("©")
            if mark:
                lines[normal(title.lstrip(" *\t"))].append(line.strip())
        result[license_id] = (sha(raw), text, lines)
    return result


def complete(license_id, text, credit):
    if license_id == "ORC":
        require(all(tag in text for tag in ("TX 9-307-067", "ATTRIBUTION NOTICE", "RESERVED MATERIAL")),
                "Incomplete upstream ORC declaration")
        return text.strip() + "\n\nAttribution Notice\n" + credit + "\nReserved Material remains reserved."
    if license_id == "OGL":
        require(all(tag in text for tag in ("OPEN GAME LICENSE Version 1.0a", "15. COPYRIGHT NOTICE", "Open Game Content")),
                "Incomplete OGL or missing Section 15")
        require("Open Game Content" in credit, "Identify the contributed Open Game Content")
        return text.strip() + "\n\n" + credit
    raise ValueError("Unsupported licence")


# Text is checked independently of the book tag. Every non-enumerated string
# emitted by the existing mechanical projection needs an exact approved label.
FIXED = frozenset("""
pf2e monster item common uncommon rare L normal weak elite reaction prepared
spontaneous innate focus ritual arcane divine occult primal turn round minute
hour day week month year 10-minutes
""".split())


def labels(candidate, cache):
    words = {candidate["title"]}
    def walk(value, key=""):
        if isinstance(value, dict):
            for field, nested in value.items():
                walk(nested, field)
        elif isinstance(value, list):
            for child in value:
                walk(child, key)
        elif isinstance(value, str) and value:
            if key in ("name","strike","omitted"):
                words.add(value)
            elif key == "summary":
                words.update(part for part in value.split(" · ")
                             if not re.fullmatch(r"(?:LEVEL|HP|SPEED) -?[0-9]+|[0-9]+ cp", part))
            elif value not in FIXED and value not in cache["DAMAGE"] and not cache["DICE"].fullmatch(value):
                words.add(value)
    row = candidate["entry"] or {}
    walk(row.get("draft"))
    walk(row.get("summary"), "summary")
    walk(candidate["choices"])
    return words


def compile_index(root, revision, config, cache, previous=None, discover=False):
    upstream = declarations(root)
    rules = {(p["license"], p["title"]): p for p in config.get("publications", [])}
    reserved = {normal(v) for v in config.get("reserved", [])}
    approved_labels = {key:set(rule["labels"]) for key,rule in rules.items()}
    registry, approvals, queue = {}, {}, defaultdict(Counter)
    audited, vocabulary = defaultdict(list), defaultdict(set)
    reports, changes = {}, Counter()
    old = (previous or {}).get("fingerprints", {})
    records = {}
    for license_id, spec in config.get("licenses", {}).items():
        if license_id not in upstream or upstream[license_id][0] != spec["sha256"]:
            continue
        notice = complete(license_id, upstream[license_id][1], spec["attribution"])
        require(len(notice.encode()) <= LIMIT, "Complete notice exceeds registry limit")
        approvals[license_id] = sha(notice.encode()), notice

    def visit(doc, pack, candidate):
        if not candidate:
            system = doc.get("system")
            if type(system) is dict:
                meta = (system.get("details") or {}).get("publication") if type(system.get("details")) is dict else None
                meta = meta or system.get("publication")
                if not isinstance(meta, dict) or meta.get("license") not in FILES or not meta.get("title"):
                    queue[("unknown","Unidentified publication")]["metadata"] += 1
            return
        license_id, title = key = candidate["license"], candidate["publication"]
        fingerprint = cache["record_digest"](doc,candidate)
        identity = cache["digest"]([pack["name"],doc.get("_id") or doc.get("name")])
        require(identity not in records, "Duplicate document identity")
        records[identity] = fingerprint
        changes["new" if identity not in old else "unchanged" if old[identity]==fingerprint else "changed"] += 1
        words = labels(candidate, cache)
        if discover:
            vocabulary[key].update(words)
        spec = rules.get(key)
        reason = None
        if not spec or not spec["approved"]:
            reason = "publication"
        elif license_id not in approvals:
            reason = "notice"
        elif (len(upstream[license_id][2].get(normal(title),[]))!=1 and
              ("credit" not in spec or spec["credit"] not in config["licenses"][license_id]["attribution"])):
            reason = "credit"
        elif any(normal(word).find(term) >= 0 for term in reserved for word in [title,*words]):
            reason = "reserved"
        elif any(word not in approved_labels[key] for word in words):
            reason = "labels"
        elif (doc["system"].get("traits") or {}).get("rarity") == "unique":
            reason = "unique"
        else:
            for item in doc.get("items", []):
                inner_system = item.get("system",{})
                if (inner_system.get("traits") or {}).get("rarity") == "unique":
                    reason = "unique"
                    break
                inner = inner_system.get("publication")
                if inner and (inner.get("title"),inner.get("license")) != (title,license_id):
                    reason = "embedded"
                    break
        if reason:
            queue[key][reason] += 1
        else:
            audited[key].append(fingerprint)
        if discover:
            reports.setdefault(key,Counter())[reason or "approved"] += 1

    cache["build"](root,revision,observer=visit)
    changes["removed"] = len(set(old)-set(records))
    report = dict(revision=revision, changes=dict(changes),
          pending=[dict(license=k[0],publication=k[1],reasons=dict(v)) for k,v in sorted(queue.items())],
          approved=sum(map(len,audited.values())))
    if discover:
        report["licenses"] = {k:v[0] for k,v in upstream.items()}
        report["publications"] = [dict(title=k[1],license=k[0],counts=dict(v),
            labels=sorted(vocabulary[k]),credits=upstream[k[0]][2].get(normal(k[1]),[]) if k[0] in upstream else [])
            for k,v in sorted(reports.items())]
        return report, None
    grants = []
    for key, hashes in sorted(audited.items()):
        spec = rules[key]
        notice_id, notice = approvals[key[0]]
        registry[notice_id] = notice
        grants.append(dict(license=key[0],publication=key[1],ai=spec["ai"],export=spec["export"],
                           notice_id=notice_id,records=sorted(set(hashes))))
    manifest = dict(version=VERSION,system="pf2e",revision=revision,notices=registry,grants=grants)
    index = cache["build"](root,revision,registered=manifest)
    index.update(format=7,projection="policy-mechanics-v1",review=cache["digest"](config),
                 fingerprints=records,game_review=report,notices=registry)
    return index, manifest
