#!/usr/bin/env python3
"""Build an optional PWQ numeric index from an authorised PF2e source checkout.

Use a local source tree or an explicit upstream Git ref. Never execute game code.
"""
import argparse
import json
import os
from pathlib import Path
import re
import tempfile
import time

LIMIT = 16 * 1024 * 1024
REFERENCE = {"ancestry", "class", "feat", "spell", "action", "heritage", "background"}
DAMAGE = {"slashing", "piercing", "bludgeoning", "fire", "cold", "electricity"}
PHYSICAL = {"ammo", "armor", "backpack", "book", "consumable", "equipment", "shield", "treasure", "weapon"}
FORMAT = 4
CAPS = dict(actions=8, passives=8, effects=8, items=8, attacks=6, traits=16, languages=16, skills=12)
KINDS = tuple(CAPS)
# Match the public draft contract. Never use the first damage roll as a stand-in
# for a more complex strike, or a numeric action cost for a reaction.
DICE = re.compile(r'(?:[1-9]|10)d(?:4|6|8|10|12)(?:[+](?:0|[1-9][0-9]?|100))?')
PRIVATE = re.compile(r'(?:[0-9a-f]{64}|[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}|@uuid|compendium[.])', re.I)
INVALID = (ValueError, TypeError, AttributeError, KeyError)


def label(value):
    if (not isinstance(value, str) or not 1 <= len(value) <= 80 or value.strip() != value
            or PRIVATE.search(value) or any(not c.isprintable() or c in '<>[]{}' for c in value)):
        raise ValueError
    return value


def number(value, low=-10, high=60):
    if type(value) is not int or not low <= value <= high:
        raise ValueError
    return value


def reference(title, kind, data):
    facts = [kind.title()]
    for key in ('level', 'hp', 'speed', 'size'):
        value = data.get(key)
        if isinstance(value, dict):
            value = value.get('value')
        if type(value) is int:
            facts.append(f'{key.upper()} {value}')
    for key in ('traits', 'keyAbility', 'boosts'):
        field = data.get(key)
        values = field.get('value') if isinstance(field, dict) else None
        if isinstance(values, list):
            facts.extend(label(v) for v in values[:8] if isinstance(v, str))
    return dict(kind="reference", title=title, summary=' · '.join(facts)[:320])


def project(doc):
    title, kind, data = label(doc['name']), doc['type'], doc['system']
    draft = dict(system='pf2e', name=title, description='')
    omitted = []
    if kind == 'equipment':
        price = data['price']['value']
        # The initial editor accepts integral gold prices only.
        if set(price) - {'gp', 'sp', 'cp', 'pp'}:
            return
        copper = sum(number(price.get(unit, 0), 0, 100000000) * rate
                     for unit, rate in [('pp', 1000), ('gp', 100), ('sp', 10), ('cp', 1)])
        if copper % 100:
            row = reference(title,kind,data)
            row["summary"] += f" · {copper} cp"
            return row
        rarity = data['traits']['rarity']
        if rarity not in ('common','uncommon','rare','unique'):
            return
        bulk = data['bulk']['value']
        draft.update(kind="item", level=number(data['level']['value'], 0, 30),
                     price_gp=number(copper//100, 0, 1000000), rarity=rarity,
                     bulk='L' if bulk == 0.1 else str(number(bulk, 0, 5)))
    elif kind == 'npc':
        attr = data['attributes']
        draft.update(kind="monster", level=number(data['details']['level']['value'], -1, 25),
                     hp=number(attr['hp']['max'], 1, 5000), ac=number(attr['ac']['value'], 1, 80),
                     speed=number(attr['speed']['value'], 0, 200), perception=number(data['perception']['mod']),
                     **{key:number(data['saves'][key]['value']) for key in ('fortitude','reflex','will')})
        monster_components(doc, draft, omitted)
        if "strike" not in draft:
            return
    elif kind in REFERENCE:
        return reference(title, kind, data)
    else:
        return
    row = dict(kind=draft['kind'], title=title, draft=draft)
    if omitted:
        row["omitted"] = omitted
    return row


def simple_rules(data):
    # Never turn a conditional modifier into an unconditional one by dropping fields.
    source = data.get("rules")
    if not isinstance(source, list) or not 1 <= len(source) <= 6:
        return []
    result = []
    for raw in source:
        if not isinstance(raw, dict):
            return []
        rule = raw.copy()
        for key in ("selector", "type"):
            if isinstance(rule.get(key), list) and len(rule[key]) == 1:
                rule[key] = rule[key][0]
        if rule.get("key") == "FlatModifier" and set(rule) == {"key", "selector", "type", "value"}:
            if (rule["selector"] not in ("ac","fortitude","reflex","will","perception","attack-roll","damage")
                    or rule["type"] not in ("item","status","circumstance","untyped")
                    or not number(rule["value"], -20, 20)):
                return []
        elif (rule.get("key") in ("Resistance", "Weakness") and set(rule) == {"key","type","value"}
              and rule["type"] in DAMAGE):
            number(rule["value"], 1, 50)
        else:
            return []
        result.append(rule)
    return result


def component(doc):
    """Build one allowlisted component. The choice index can also hold names alone."""
    kind, data = doc["type"], doc["system"]
    row = dict(name=label(doc["name"]))
    if kind == "melee":
        hits = list(data["damageRolls"].values())
        if len(hits) != 1 or hits[0]["damageType"] not in DAMAGE or not DICE.fullmatch(hits[0]["damage"]):
            raise ValueError
        row.update(attack=number(data["bonus"]["value"]), damage=hits[0]["damage"], damage_type=hits[0]["damageType"])
        return "attacks", row
    if kind == "lore":
        row["modifier"] = number(data["mod"]["value"])
        return "skills", row
    if kind == "action":
        action = data["actionType"]["value"]
        group = "passives" if action == "passive" else "actions"
        cost = (data.get("actions") or {}).get("value")
        if action == "free":
            row["cost"] = 0
        elif action == "reaction":
            row["cost"] = "reaction"
        elif action == "action" and type(cost) is int and 1 <= cost <= 3:
            row["cost"] = cost
    elif kind == "effect":
        group = "effects"
    elif kind in PHYSICAL:
        group = "items"
    else:
        raise ValueError
    try:
        rules = simple_rules(data)
        if rules:
            row["rules"] = rules
    except INVALID:
        # A variable, conditional or out-of-bounds rule excludes the whole set.
        pass
    return group, row


def monster_components(doc, draft, omitted):
    """Preserve embedded variants, never a name match from another pack."""
    def skip(name):
        if len(omitted) < 16 and name not in omitted:
            omitted.append(name)

    # Leave room under the 30,000-byte server limit for base stats, the
    # primary strike, and the GM's first edits even for non-ASCII labels.
    budget = 26000

    def add(group, row, name):
        nonlocal budget
        size = len(json.dumps(row, ensure_ascii=False, separators=(',',':')).encode()) + 1
        if len(draft.get(group, ())) >= CAPS[group] or size > budget:
            skip(name)
            return
        budget -= size
        draft.setdefault(group, []).append(row)

    data = doc["system"]
    adjustment = data["attributes"].get("adjustment")
    if adjustment in ("elite", "weak", "normal"):
        draft["adjustment"] = adjustment
    for key, section in [("traits", data), ("languages", data["details"])]:
        field = section.get(key)
        values = field.get("value") if isinstance(field, dict) else None
        if isinstance(values, list):
            for entry in values:
                try:
                    add(key, label(entry), entry)
                except ValueError:
                    continue
    skills = data.get("skills")
    if isinstance(skills, dict):
        for key, skill in skills.items():
            try:
                name = label(key)
            except ValueError:
                continue
            try:
                add("skills", dict(name=name, modifier=number(skill["base"])), name)
                if skill.get("special"):
                    skip(name)
            except INVALID:
                skip(name)
    for item in doc["items"]:
        try:
            name = label(item["name"])
        except INVALID:
            continue
        try:
            group, row = component(item)
        except INVALID:
            skip(name)
            continue
        if item["system"].get("rules") and "rules" not in row:
            skip(name)
        if group == "attacks" and "strike" not in draft:
            draft.update(strike=row.pop("name"), **row)
        elif group == "actions" and "cost" not in row:
            skip(name)
        else:
            if group in ("items", "actions", "passives", "effects"):
                row["description"] = ""
            add(group, row, name)


def collect(by_kind, doc):
    """Index labels and supported numeric facts, never secrets, UUIDs or source prose."""
    try:
        data, name = doc["system"], label(doc["name"])
        for key, field in [("traits", data.get("traits")), ("languages", data.get("details", {}).get("languages"))]:
            if isinstance(field, dict):
                for entry in field.get("value", []):
                    if isinstance(entry, str):
                        by_kind[key][label(entry).casefold()] = entry
        for skill in data.get("skills", {}):
            by_kind["skills"][label(skill).casefold()] = {"name":skill}
        group, row = component(doc)
        if group == "skills":
            row.pop("modifier")
        by_kind[group].setdefault(name.casefold(), row)
    except INVALID:
        return


def build(root, revision):
    manifest = json.loads((root/'system.pf2e.json').read_text(encoding='utf8'))
    if manifest['id'] != 'pf2e':
        raise ValueError('Expected PF2e')
    rows = []
    by_kind = {key: {} for key in KINDS}
    # Prefer standalone documents to embedded NPC variants with the same name.
    for pack in sorted(manifest["packs"], key=lambda p: p.get("type") == "Actor"):
        folder = pack['path'].removeprefix('packs/')
        if (not re.fullmatch(r"[A-Za-z0-9_-]+", folder) or pack["path"] != "packs/" + folder
                or pack.get("type", "Item") not in ("Item", "Actor")):
            continue
        src = root/'packs'/'pf2e'/folder
        for path in sorted(src.rglob('*.json')):
            if path.is_symlink() or not path.resolve().is_relative_to(root.resolve()) or path.stat().st_size > 2**20:
                continue
            doc = json.loads(path.read_text(encoding='utf8'))
            if not isinstance(doc, dict):
                continue
            collect(by_kind, doc)
            if isinstance(doc.get("items"), list):
                for item in doc["items"]:
                    collect(by_kind, item)
            try:
                row = project(doc)
                if row:
                    rows.append(dict(row, pack='pf2e.'+label(pack['name']), id=label(doc['_id'])))
            except (ValueError, KeyError, TypeError, AttributeError):
                continue
    if not rows or len(rows)>40000:
        raise ValueError('No compatible records or index too large')
    choices = {key: [values[k] for k in sorted(values)] for key, values in by_kind.items()}
    return dict(system='pf2e', revision=label(revision), entries=rows, choices=choices, format=FORMAT)


def publish(index, path, *, container_readable=False):
    blob=json.dumps(index, ensure_ascii=False, separators=(',',':'), allow_nan=False).encode()
    if len(blob)>LIMIT:
        raise ValueError('Index size exceeds limit')
    path.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as f:
        temp=Path(f.name)
        try:
            f.write(blob)
            f.flush()
            if container_readable:
                os.fchmod(f.fileno(), 0o644)
            os.fsync(f.fileno())
            os.replace(temp, path)
        finally:
            temp.unlink(missing_ok=True)


def refresh(args):
    if args.ref:
        import subprocess
        def git(*params):
            return subprocess.check_output(['git', *params], text=True).strip()
        if not re.fullmatch(r'[a-zA-Z0-9][a-zA-Z0-9._-]{0,79}',args.ref):
            raise ValueError('Use a release tag or branch name')
        upstream='https://github.com/foundryvtt/pf2e.git'
        refs=git('ls-remote','--exit-code',upstream,'refs/heads/'+args.ref,'refs/tags/'+args.ref,'refs/tags/'+args.ref+'^{}').splitlines()
        rev=refs[-1].split()[0]
        if args.output.is_file() and args.output.stat().st_size <= LIMIT:
            try:
                current = json.loads(args.output.read_bytes())
            except (ValueError, RecursionError):
                current = None
            # Replace a damaged cache or one produced for a different deployment mode.
            if (isinstance(current, dict) and current.get('system') == 'pf2e'
                    and current.get('format') == FORMAT and current.get('revision') == rev and current.get('entries')
                    and (args.output.stat().st_mode & 0o777) == (0o644 if args.container_readable else 0o600)):
                return
        with tempfile.TemporaryDirectory() as folder:
            git('clone','--quiet','--depth=1','--filter=blob:none','--sparse','--branch',args.ref,upstream,folder)
            if git('-C',folder,'rev-parse','HEAD')!=rev:
                raise ValueError('Upstream revision changed during refresh')
            git('-C',folder,'sparse-checkout','set','packs/pf2e')
            index=build(Path(folder),rev)
    else:
        index=build(args.source, args.revision)
    publish(index,args.output,container_readable=args.container_readable)
    print('PF2e cache updated',len(index['entries']),flush=True)


if __name__ == '__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    group=parser.add_mutually_exclusive_group(required=True)
    group.add_argument('--source',type=Path)
    group.add_argument('--ref')
    parser.add_argument('--revision',default='local')
    parser.add_argument('--output',type=Path,required=True)
    parser.add_argument('--container-readable', action='store_true',
                        help='Make the generated pack index readable by the container UID (0644)')
    parser.add_argument('--daily',action='store_true')
    options=parser.parse_args()
    while True:
        try:
            refresh(options)
        except Exception:
            if not options.daily:
                raise
            print('PF2e refresh failed. Retaining the previous index.',flush=True)
        if not options.daily:
            break
        time.sleep(86400)
