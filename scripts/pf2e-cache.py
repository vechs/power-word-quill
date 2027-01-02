#!/usr/bin/env python3
"""Build an optional PWQ template index from an authorised PF2e source checkout.

Use a local source tree or an explicit upstream Git ref. Never execute game code.
"""
import argparse
import hashlib
from html.parser import HTMLParser
import json
import os
from pathlib import Path
import re
import tempfile
import time
import unicodedata

LIMIT = 48 * 1024 * 1024
REFERENCE = {"ancestry", "class", "feat", "spell", "action", "heritage", "background"}
DAMAGE = {"bludgeoning", "piercing", "slashing", "bleed", "acid", "cold", "electricity",
          "fire", "sonic", "force", "vitality", "void", "mental", "poison", "spirit", "untyped"}
SLUG = re.compile(r'[a-z0-9][a-z0-9:_-]{0,79}')
PERIODS = {"turn", "round", "minute", "hour", "day", "week", "month", "year", "10-minutes"}
ISO_PERIODS = {"PT1M": "minute", "PT10M": "10-minutes", "PT1H": "hour", "P1D": "day",
               "P1W": "week", "P1M": "month", "P1Y": "year"}
PHYSICAL = {"ammo", "armor", "backpack", "book", "consumable", "equipment", "shield", "treasure", "weapon"}
FORMAT = 6
PROJECTION = "reviewed-content-v1"
# Bump when the generated mechanics change independently of either reader format.
MECHANICS_REVISION = 3
MAX_LIST = 256
KINDS = ("actions", "passives", "effects", "items", "attacks", "traits", "languages", "skills")
# Match the public draft contract. Never use the first damage roll as a stand-in
# for a more complex strike, or a numeric action cost for a reaction.
DICE = re.compile(r'(?:[1-9][0-9]{0,2}|(?:[1-9]|[1-4][0-9]|50)d(?:4|6|8|10|12)(?:[+-](?:0|[1-9][0-9]?|100))?)')
PRIVATE = re.compile(r'(?:[0-9a-f]{64}|[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}|@uuid|compendium[.])', re.I)
INVALID = (ValueError, TypeError, AttributeError, KeyError)


def label(value, limit=80):
    if (not isinstance(value, str) or not 1 <= len(value) <= limit or value.strip() != value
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


# Transport only the visible, plain-language part of an NPC description.
# Raw Foundry enrichers, rolls, secret sections and document IDs never cross
# into an editable draft. Rebuild optional links from named PF2e Item targets.
ENRICHER = re.compile(r'@(\w+)\[|\[\[')
SECRET = re.compile(r'(?i)\b(?:secret|gm-only|gm-notes|hidden)\b')
GLOSSARY = re.compile(r'@Localize\[PF2E\.NPC\.Abilities\.Glossary\.(\w+)\]')


class PublicText(HTMLParser):
    """Extract visible text, ignoring all attributes and opaque subtrees."""
    blocks = {"p", "div", "li", "section", "tr", "hr", "br", "h1", "h2", "h3", "h4"}
    void = {"br", "hr", "img", "input", "source", "link", "meta", "wbr"}
    opaque = {"script", "style", "template", "iframe", "object", "svg", "noscript", "head"}

    def __init__(self):
        super().__init__()
        self.text = []
        self.hidden = []

    def handle_starttag(self, tag, attrs):
        if not self.hidden and tag in self.blocks:
            self.text.append("\n")
        if tag in self.void:
            return
        if self.hidden or tag in self.opaque or any(
            key in ("hidden", "data-secret", "style") or
            key == "class" and SECRET.search(value or "") or
            key in ("data-visibility", "data-whose") and value not in ("all", "public") or
            key == "aria-hidden" and value == "true" for key, value in attrs
        ):
            self.hidden.append(tag)

    def handle_endtag(self, tag):
        if self.hidden:
            if tag == self.hidden[-1]:
                self.hidden.pop()
        elif tag in self.blocks:
            self.text.append("\n")
        elif tag in ("td", "th"):
            self.text.append(" ")

    def handle_data(self, data):
        if not self.hidden:
            self.text.append(data)


def plain_text(text):
    return ''.join(' ' if c in '<>[]{}@' or (c != '\n' and not c.isprintable()) else c for c in text)


def remember_item(targets, pack, doc):
    """Resolve PF2e source names and built IDs locally, before reading NPC packs."""
    kind, name = doc.get('type'), doc.get('name')
    if not (isinstance(kind, str) and re.fullmatch('[A-Za-z][A-Za-z0-9-]{0,31}', kind)
            and isinstance(name, str) and 1 <= len(name) <= 80 and name.strip() == name
            and name[0].isalpha() and not re.match(r'[dD]\d', name)
            and all(unicodedata.category(c)[0] in 'LMN' or c in " '’‘-–—&.,:()" for c in name)):
        return
    link = f'[[{name}|{kind.capitalize()}]]'
    for key in (name, doc.get('_id')):
        if isinstance(key, str) and key:
            # Conflicting identities must not silently pick one type.
            if targets.setdefault((pack, key), link) != link:
                targets[pack, key] = ''


def enriched_text(kind, body, caption, targets):
    if kind and ('visibility:' in body.lower() or
                 kind == 'Check' and re.search(r'secret|hidden|private', body, re.I)):
        return ''
    if caption and re.search(r'[{}]|@\w+\s*\[|\[\[|\]\]|https?:|data:|javascript:|compendium\.', caption, re.I):
        return ''
    if not kind:
        # Inline rolls can contribute a printed caption only. Never include
        # the command, its arguments, or an unlabelled formula.
        return plain_text(caption)
    if ENRICHER.search(body):
        return ''
    if kind == 'UUID':
        target = re.fullmatch(r'Compendium\.pf2e\.([\w-]+)\.Item\.(.{1,80})', body)
        if target:
            pack, key = target.groups()
            link = targets.get((pack, key))
            if link:
                return link
            if not caption and not re.match(r'[a-zA-Z0-9]{16}(?:\.|$)', key):
                return plain_text(key)
        return plain_text(caption or '')
    if caption:
        return plain_text(caption)
    if kind == 'Check':
        check, *options = body.split('|')
        dc = next((s[3:] for s in options if s.startswith('dc:') and s[3:].isdigit()), None)
        return plain_text((f'DC {dc} ' if dc else '') + check.title())
    if kind in ('Template', 'Damage'):
        return plain_text(body.split('|')[0])
    return ''


def description(source, glossary, targets):
    if not isinstance(source, str) or not source or len(source) > 65536:
        return ''
    parser = PublicText()
    try:
        parser.feed(GLOSSARY.sub(lambda m: glossary.get(m[1], ''), source, count=12))
        parser.close()
    except (AssertionError, ValueError):
        return ''
    text = ''.join(parser.text)
    parts, start = [], 0
    # Mirror the live catalogue scanner. Brackets in damage components
    # and inline rolls belong to the enclosing token, including its label.
    while match := ENRICHER.search(text, start):
        kind = match[1]
        depth = 1 if kind else 2
        end = match.end()
        while depth and end < len(text):
            if text[end] == '[':
                depth += 1
                if depth > 16:
                    return ''
            elif text[end] == ']':
                depth -= 1
            end += 1
        if depth or (not kind and text[end-2] != ']'):
            return ''
        body = text[match.end():end-1]
        caption = ''
        if text.startswith('{', end):
            close = text.find('}', end+1)
            if close < 0:
                return ''
            caption = text[end+1:close]
            end = close+1
        parts.extend((plain_text(text[start:match.start()]), enriched_text(kind, body, caption, targets)))
        start = end
    parts.append(plain_text(text[start:]))
    lines = (' '.join(line.split()) for line in ''.join(parts).splitlines())
    result = '\n'.join(line for line in lines if line)
    return '' if PRIVATE.search(result) else result


def glossary_for(root):
    # PF2e stores common NPC abilities as references to its English glossary.
    path = root / 'static/lang/en.json'
    if (path.is_file() and not path.is_symlink() and path.resolve().is_relative_to(root.resolve())
            and path.stat().st_size <= 2**20):
        data = json.loads(path.read_text(encoding='utf8'))
        try:
            rows = data['PF2E']['NPC']['Abilities']['Glossary']
            return {k: v for k, v in rows.items() if isinstance(v, str) and len(v) <= 8192}
        except INVALID:
            pass
    return {}


def project(doc, glossary=None, targets=None):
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
        if data.get("rules"):
            try:
                rules = simple_rules(data)
                if rules:
                    draft["rules"] = rules
            except INVALID:
                pass
            if "rules" not in draft:
                omitted.append(title)
    elif kind == 'npc':
        attr = data['attributes']
        # In v14 a null land speed (e.g. an aquatic creature) has no land movement.
        land = attr["speed"]["value"]
        draft.update(kind="monster", level=number(data['details']['level']['value'], -1, 25),
                     hp=number(attr['hp']['max'], 1, 5000), ac=number(attr['ac']['value'], 1, 80),
                     speed=0 if land is None else number(land, 0, 200), perception=number(data['perception']['mod']),
                     **{key:number(data['saves'][key]['value']) for key in ('fortitude','reflex','will')})
        monster_components(doc, draft, omitted, glossary or {}, targets or {})
    elif kind in REFERENCE:
        return reference(title, kind, data)
    else:
        return
    row = dict(kind=draft['kind'], title=title, draft=draft)
    if kind == "npc":
        # Book and rules edition describe the source, never the editable draft.
        # Do not infer an edition from a pack, licence or book title.
        source = data["details"].get("publication")
        if isinstance(source, dict):
            if isinstance(source.get("remaster"), bool):
                row["remaster"] = source["remaster"]
            try:
                row["publication"] = label(source.get("title"), 160)
            except ValueError:
                pass  # Keep the monster even when the book title is unsafe.
    if omitted:
        row["omitted"] = omitted
    return row


def native_passive_rule(rule):
    """Only exact v14 shapes supported by the wizard and connector."""
    key = rule.get("key")
    if key == "Aura":
        radius = rule.get("radius")
        return (set(rule) == {"key", "radius", "slug", "traits"}
                and type(radius) is int and 1 <= radius <= 240
                and rule["slug"] == "frightful-presence"
                and rule["traits"] == ["emotion", "fear", "mental"])
    if key == "AdjustDegreeOfSuccess":
        return (set(rule) == {"key", "selector", "adjustment"}
                and rule["selector"] in ("will", "reflex", "fortitude")
                and rule["adjustment"] == {"all": "one-degree-better"})
    if key == "ActiveEffectLike":
        return (set(rule) == {"key", "mode", "path", "value"}
                and rule["mode"] == "override"
                and rule["path"] == "system.attributes.hp.negativeHealing"
                and rule["value"] is True)
    if key == "Resistance":
        value = rule.get("value")
        return (set(rule) == {"key", "type", "value", "exceptions"}
                and rule["type"] == "physical" and type(value) is int and 1 <= value <= 50
                and rule["exceptions"] == [{
                    "definition": ["item:magical", "damage:type:bludgeoning"],
                    "label": "PF2E.IWR.Custom.MagicalBludgeoning",
                }])
    return False


def simple_rules(data):
    # Never turn a conditional modifier into an unconditional one by dropping fields.
    source = data.get("rules")
    if not isinstance(source, list) or not 1 <= len(source) <= 32:
        return []
    result = []
    for raw in source:
        if not isinstance(raw, dict):
            return []
        rule = raw.copy()
        # Check before normalizing legacy fields. No predicates or array selectors here.
        if native_passive_rule(rule):
            result.append(rule)
            continue
        for key in ("selector", "type"):
            if isinstance(rule.get(key), list) and len(rule[key]) == 1:
                rule[key] = rule[key][0]
        predicate = rule.pop("predicate", [])
        if (not isinstance(predicate, list) or len(predicate) > 16
                or not all(SLUG.fullmatch(label(term)) for term in predicate)):
            return []
        if rule.get("key") == "FlatModifier" and set(rule) == {"key", "selector", "type", "value"}:
            if (rule["selector"] not in ("ac", "fortitude", "reflex", "will", "perception", "attack-roll",
                                         "damage", "saving-throw", "skill-check", "initiative", "speed",
                                         "strike-attack-roll", "strike-damage")
                    or rule["type"] not in ("item", "status", "circumstance", "untyped")
                    or (rule["value"] != "@actor.level" and not number(rule["value"], -20, 20))):
                return []
        elif (rule.get("key") in ("Resistance", "Weakness") and set(rule) == {"key", "type", "value"}
              and rule["type"] in DAMAGE and rule["type"] != "untyped"):
            if rule["value"] != "@actor.level":
                number(rule["value"], 1, 50)
        elif rule.get("key") == "RollOption" and set(rule) == {"key", "domain", "option"}:
            if (rule["domain"] not in ("all", "attack-roll", "damage", "skill-check")
                    or not SLUG.fullmatch(label(rule["option"]))):
                return []
        elif rule.get("key") == "DamageDice" and set(rule) == {"key", "selector", "diceNumber", "dieSize", "damageType"}:
            if (rule["selector"] not in ("damage", "strike-damage") or rule["damageType"] not in DAMAGE
                    or rule["dieSize"] not in ("d4", "d6", "d8", "d10", "d12")):
                return []
            number(rule["diceNumber"], 1, 20)
        else:
            return []
        if predicate:
            rule["predicate"] = predicate
        result.append(rule)
    return result


def damage_roll(hit):
    # v14 strings include both “1d6+3” and “1d6 + 3”. Only trim around
    # operators. Joining digit groups or evaluating arbitrary rolls is unsafe.
    damage = hit["damage"]
    if not isinstance(damage, str) or len(damage) > 80:
        raise ValueError
    damage = re.sub(r" *([+-]) *", r"\1", damage.strip(" "))
    if (hit["damageType"] not in DAMAGE or not DICE.fullmatch(damage)
            or set(hit) - {"damage", "damageType", "category", "condition"}):
        raise ValueError
    row = dict(damage=damage, damage_type=hit["damageType"])
    if "condition" in hit:
        row["condition"] = label(hit["condition"], 160)
    if hit.get("category") is not None:
        if hit["category"] not in ("persistent", "precision", "splash"):
            raise ValueError
        row["category"] = hit["category"]
    return row


def strike(data):
    hits = list(data["damageRolls"].values())
    if not 1 <= len(hits) <= MAX_LIST + 1:
        raise ValueError
    attack = dict(attack=number(data["bonus"]["value"]), **damage_roll(hits[0]))
    # PF2e v14 stores melee and ranged strikes as the same Item type.
    # Never project an unsupported range as a melee attack.
    distance = data.get("range")
    if distance is not None:
        if not isinstance(distance, dict) or set(distance) - {"increment", "max"}:
            raise ValueError
        modes = [key for key, value in distance.items() if value is not None]
        if len(modes) != 1:
            raise ValueError
        key = modes[0]
        attack["range_" + key] = number(distance[key], 1, 10000)
    if "condition" in attack:
        attack["damage_condition"] = attack.pop("condition")
    if "category" in attack:
        attack["damage_category"] = attack.pop("category")
    if len(hits) > 1:
        attack["extra_damage"] = [damage_roll(hit) for hit in hits[1:]]
    traits = data.get("traits", {}).get("value", [])
    if traits:
        if (not isinstance(traits, list) or len(traits) > MAX_LIST
                or not all(re.fullmatch(r"[a-z0-9][a-z0-9_-]{0,79}", label(t)) for t in traits)):
            raise ValueError
        attack["attack_traits"] = traits
    return attack


def frequency(data):
    source = data["frequency"]
    per = ISO_PERIODS.get(source["per"], source["per"])
    if per not in PERIODS:
        raise ValueError
    return dict(max=number(source["max"], 1, 100), per=per)


def component_name(doc):
    if doc["type"] == "lore":
        # Represent the printed placeholder without sending markup.
        name = doc["name"]
        return label("‹Deity› Lore" if name == "<Deity> Lore" else name, 160)
    return label(doc["name"])


def component(doc):
    """Build one allowlisted component. The choice index can also hold names alone."""
    kind, data = doc["type"], doc["system"]
    row = dict(name=component_name(doc))
    if kind == "melee":
        row.update(strike(data))
        return "attacks", row
    if kind == "lore":
        row.update(kind="lore", modifier=number(data["mod"]["value"], -10, 200))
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
        if group == "actions" and data.get("frequency"):
            try:
                row["frequency"] = frequency(data)
            except INVALID:
                pass  # Display a partial-mechanics warning on the template.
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


# This is an archive of safe mechanical facts for the GM, never another
# execution format. Copy only known fields and literal tokens at every depth.
# Do not walk the entire source document or copy arbitrary dictionary keys.
INERT_KEYS = frozenset("""
    abilities str dex con int wis cha mod size rarity hardness initiative statistic
    focus max frequency per increment range reach acuity speed type value doubleVs
    attackEffects subjectToMAP category traits rules key outcome selector selectors
    option toggleable predicate mode radius slug adjustment domain diceNumber dieSize
    property exceptions alwaysActive attackModifier damage baseType critical damageType
    attribute baseModifier deactivatedBy definition group itemType placement suppress
    override damageCategory priority phase keep add range required remove level types
    force affects events rollOption and or not nor nand xor if then eq gt gte lt lte
    attack attack_traits extra_damage damage_type damage_category dice faces modifier
    signature autoHeightenLevel heightenedLevel uses rank prepared flexible validItems
    acBonus baseItem bonus bonusDamage checkPenalty dexCap grade hp material quantity
    reload runes splashDamage speedPenalty strength potency striking property resilient
    equipped carryType handsHeld invested usage persistent active actions actionType
""".split())
INERT_BLOCKED = re.compile(r'actor[.]|item[.]|journalentry[.]|scene[.]|macro[.]|javascript:|data:|www[.]|[0-9a-f]{32}', re.I)


def inert(value, depth=0):
    if depth > 8:
        return None
    if type(value) is bool or type(value) is int and -1000000 <= value <= 1000000:
        return value
    if isinstance(value, str):
        if (re.fullmatch(r'[A-Za-z0-9][A-Za-z0-9:_-]{0,79}', value)
                and not PRIVATE.search(value) and not INERT_BLOCKED.search(value)
                and not re.search(r'(?<![a-zA-Z0-9])[a-zA-Z0-9]{16}(?![a-zA-Z0-9])', value)):
            return value
        # Preserve the sign of a positive damage offset without accepting
        # arbitrary expressions or changing the literal-string boundary.
        if DICE.fullmatch(value) and "+" in value:
            dice, modifier = value.split("+")
            return inert(dict(dice=dice, modifier=int(modifier)), depth)
    if isinstance(value, dict) and len(value) <= MAX_LIST:
        return {k: v for k, raw in value.items()
                if k in INERT_KEYS and (v := inert(raw, depth + 1)) is not None} or None
    if isinstance(value, list) and len(value) <= MAX_LIST:
        return [v for raw in value if (v := inert(raw, depth + 1)) is not None] or None
    return None


def component_facts(item, row):
    data = item["system"]
    kind = item["type"]
    facts = {}
    if data.get("rules") and "rules" not in row:
        facts["rules"] = data["rules"]
    if kind == "melee":
        if not row and data.get("range"):
            facts["range"] = data["range"]
        if data.get("subjectToMAP") is not None:
            facts["subjectToMAP"] = data["subjectToMAP"]
        if (data.get("attackEffects") or {}).get("value"):
            facts["attackEffects"] = data["attackEffects"]["value"]
        if not row:
            # The damageRolls keys are opaque IDs. Use ordered values instead.
            facts.update(bonus=data.get("bonus"), traits=data.get("traits"),
                         damage=list(data.get("damageRolls", {}).values()))
    else:
        if kind in PHYSICAL:
            facts.update({k: data[k] for k in ("baseItem", "bonus", "bonusDamage", "category", "damage", "equipped",
                          "grade", "hardness", "hp", "level", "material", "quantity", "range", "reload", "runes",
                          "size", "splashDamage", "acBonus", "checkPenalty", "dexCap", "speedPenalty", "strength")
                          if data.get(k) is not None})
        if (data.get("traits") or {}).get("value"):
            facts["traits"] = data["traits"]["value"]
        if data.get("frequency") and "frequency" not in row:
            facts["frequency"] = data["frequency"]
        if not row:
            for key in ("active", "persistent", "value", "actionType", "actions"):
                if key in data:
                    facts[key] = data[key]
    return facts


def defenses(data, add, skip, archive):
    attr = data["attributes"]
    sources = {group: attr.get(group, []) for group in ("immunities", "resistances", "weaknesses")}
    sources["speeds"] = attr["speed"].get("otherSpeeds", [])
    sources["senses"] = data["perception"].get("senses", [])
    for group, entries in sources.items():
        if not isinstance(entries, list):
            skip(group)
            continue
        for entry in entries:
            name = group
            try:
                name = label(entry["type"])
                row = dict(name=name)
                if group == "speeds":
                    if name not in ("fly", "swim", "climb", "burrow"):
                        raise ValueError
                    row["value"] = number(entry["value"], 1, 500)
                elif group == "senses":
                    # The v14 data model omits fixed visual acuities.
                    acuity = entry.get("acuity")
                    if acuity is None and name in ("darkvision", "greater-darkvision", "low-light-vision", "see-invisibility"):
                        acuity = "precise"
                    if acuity not in ("precise", "imprecise", "vague"):
                        raise ValueError
                    row["acuity"] = acuity
                    if entry.get("range") is not None:
                        row["range"] = number(entry["range"], 1, 5000)
                else:
                    # Never upgrade a qualified defense to an unconditional one.
                    if (entry.get("exceptions") or entry.get("doubleVs")
                            or set(entry) - {"type", "exceptions", "doubleVs", "value"}):
                        raise ValueError
                    if group != "immunities":
                        row["value"] = number(entry["value"], 1, 999)
                add(group, row, name)
            except INVALID:
                skip(name)
                archive(name, group, entry)


def casting_entry(item, skip):
    system = item["system"]
    mode = system["prepared"]["value"]
    tradition = system["tradition"]["value"]
    if (mode not in ("prepared", "spontaneous", "innate", "focus")
            or tradition not in ("arcane", "divine", "occult", "primal")):
        raise ValueError
    row = dict(name=label(item["name"]), mode=mode, tradition=tradition,
               dc=number(system["spelldc"]["dc"], 0, 100), attack=number(system["spelldc"]["value"]))
    # Resolve prepared slots by embedded id locally. A spell may appear at
    # multiple ranks, and a single rank may prepare the same spell repeatedly.
    prepared = {}
    slots = []
    for key, slot in system.get("slots", {}).items():
        if not re.fullmatch(r"slot(?:[0-9]|10)", key):
            raise ValueError
        rank = int(key[4:])
        slots.extend([0] * (rank + 1 - len(slots)))
        # Older v14 packs can omit the capacity on a stale slot or store it
        # as decimal text. Never invent uses from the remaining daily value.
        maximum = slot.get("max")
        if isinstance(maximum, str) and re.fullmatch(r"[0-9]{1,2}", maximum):
            maximum = int(maximum)
        if maximum is None:
            skip(row["name"] + " · slot capacity")
            maximum = 0
        slots[rank] = number(maximum, 0, 99)
        if mode == "prepared":
            for chosen in slot.get("prepared", []):
                if chosen.get("id"):
                    ranks = prepared.setdefault(chosen["id"], {})
                    ranks[rank] = number(ranks.get(rank, 0) + 1, 1, 99)
    if slots:
        row["slots"] = slots
    return row, prepared


def spellcasting(doc, add, skip, archive):
    items = doc["items"]
    entries = {}
    rituals = dict(name="Rituals", mode="ritual", dc=0, attack=0)
    for item in items:
        if not isinstance(item, dict) or item.get("type") != "spellcastingEntry":
            continue
        name = "Spellcasting"
        try:
            name = label(item["name"])
            key = item["_id"]
            if not isinstance(key, str) or not key or key in entries:
                raise ValueError
            entries[key] = casting_entry(item, skip)
            if item["system"]["prepared"].get("flexible"):
                archive(name, "casting", {"flexible": True})
        except INVALID:
            skip(name)
            if isinstance(item.get("system"), dict):
                archive(name, "casting", {"prepared": item["system"].get("prepared")})
    for item in items:
        if not isinstance(item, dict) or item.get("type") != "spell":
            continue
        try:
            name = label(item["name"])
        except INVALID:
            continue
        try:
            system = item["system"]
            loc = system.get("location", {})
            if loc.get("signature") or loc.get("autoHeightenLevel"):
                archive(name, "spell", {k: loc[k] for k in ("signature", "autoHeightenLevel") if k in loc})
            if system.get("ritual") or loc.get("value") == "rituals":
                entry, ranks = rituals, {}
            else:
                entry, prepared = entries[loc["value"]]
                ranks = prepared.pop(item.get("_id"), {})
            if not ranks:
                rank = loc.get("heightenedLevel") or system["level"]["value"]
                if "cantrip" in system.get("traits", {}).get("value", []):
                    rank = 0
                ranks = {number(rank, 0, 10): (loc.get("uses") or {}).get("max")}
            for rank, uses in ranks.items():
                spell = dict(name=name, rank=rank)
                if uses is not None:
                    spell["uses"] = number(uses, 1, 100)
                if len(entry.get("spells", ())) >= MAX_LIST:
                    raise ValueError
                entry.setdefault("spells", []).append(spell)
        except INVALID:
            skip(name)
            if isinstance(item.get("system"), dict):
                archive(name, "spell", {"level": item["system"].get("level")})
    for entry, unmatched in entries.values():
        if unmatched:
            skip(entry["name"])
        add("spellcasting", entry, entry["name"])
    # Some actors define a ritual DC without listing any individual rituals.
    try:
        dc = doc["system"].get("spellcasting", {}).get("rituals", {}).get("dc")
        if dc is not None:
            rituals["dc"] = number(dc, 0, 100)
    except INVALID:
        skip("Ritual DC")
    if "spells" in rituals or rituals["dc"]:
        add("spellcasting", rituals, rituals["name"])


def monster_components(doc, draft, omitted, glossary, targets):
    """Preserve embedded variants, never a name match from another pack."""
    def skip(name):
        if len(omitted) < 16 and name not in omitted:
            omitted.append(name)

    # Leave room for field names and GM edits under the 30,000 byte draft ceiling.
    budget = 26000
    def fits(row, name):
        nonlocal budget
        size = len(json.dumps(row, ensure_ascii=False, separators=(',',':')).encode()) + 1
        if size > budget:
            skip(name)
            return False
        budget -= size
        return True

    def add(group, row, name):
        if len(draft.get(group, ())) >= MAX_LIST:
            skip(name)
        elif fits(row, name):
            draft.setdefault(group, []).append(row)

    # Keep the active fields first when a large NPC approaches the byte limit.
    retained = []

    def archive(name, kind, facts):
        safe = inert(facts)
        if isinstance(safe, dict):
            retained.append(dict(name=name, kind=kind, data=safe))

    data = doc["system"]
    traits = data.get("traits") or {}
    if isinstance(traits, dict):
        archive(draft["name"], "npc", dict(abilities=data.get("abilities"), size=traits.get("size"),
                rarity=traits.get("rarity"), hardness=data["attributes"].get("hardness"),
                initiative=data.get("initiative")))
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
    defenses(data, add, skip, archive)
    skills = data.get("skills")
    if isinstance(skills, dict):
        for key, skill in skills.items():
            try:
                name = label(key)
            except ValueError:
                continue
            try:
                add("skills", dict(name=name, modifier=number(skill["base"])), name)
                specials = skill.get("special", [])
                if not isinstance(specials, list):
                    raise ValueError
            except INVALID:
                skip(name)
                continue
            for special in specials:
                try:
                    if special.get("predicate"):
                        archive(name, "skill", dict(predicate=special["predicate"], modifier=special.get("base")))
                    add("skill_modifiers", dict(name=name, modifier=number(special["base"], -50, 100),
                                                 condition=label(special["label"], 160)), name)
                except INVALID:
                    skip(name)
    spellcasting(doc, add, skip, archive)
    details = data['details']
    descriptions = [(draft, details.get("publicNotes") or details.get("blurb"), 3000)]
    for item in doc["items"]:
        try:
            if item["type"] in ("spellcastingEntry", "spell"):
                continue
            name = component_name(item)
        except INVALID:
            continue
        try:
            group, row = component(item)
        except INVALID:
            skip(name)
            if item["type"] in ("melee", "condition", "action"):
                try:
                    archive(name, item["type"], component_facts(item, {}))
                except INVALID:
                    pass
            continue
        try:
            archive(name, item["type"], component_facts(item, row))
        except INVALID:
            skip(name)
        if item["system"].get("rules") and "rules" not in row:
            skip(name)
        if item["system"].get("frequency") and "frequency" not in row:
            skip(name)
        if group == "attacks" and "strike" not in draft:
            if fits(row, name):
                draft.update(strike=row.pop("name"), **row)
        elif group == "attacks" and len(draft.get("attacks", ())) >= 9:
            skip(name)
            archive(name, "attack", row)
        elif group == "actions" and "cost" not in row:
            skip(name)
        else:
            if group in ("items", "actions", "passives", "effects"):
                row["description"] = ""
                source = item["system"].get("description")
                if isinstance(source, dict):
                    descriptions.append((row, source.get("value"), 500))
            add(group, row, name)
    for row in retained:
        add("preserved", row, row["name"])

    # Add text last. Even a verbose template must never displace mechanics.
    remaining = 29000 - len(json.dumps(draft, ensure_ascii=False, separators=(',', ':')).encode())
    for row, source, limit in descriptions:
        body = description(source, glossary, targets)
        if len(body) > limit:
            body = body[:limit - 1]
            if body.rfind("[[") > body.rfind("]]"):
                body = body[:body.rfind("[[")]
            body = body.rstrip("[ ") + "…"
            skip(row["name"])
        size = len(json.dumps(body, ensure_ascii=False).encode()) - 2
        if size <= remaining:
            row["description"] = body
            remaining -= size
        elif size:
            skip(row["name"])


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


def digest(value):
    return hashlib.sha256(json.dumps(value, sort_keys=True, ensure_ascii=False,
                                     separators=(',', ':'), allow_nan=False).encode()).hexdigest()


def approved(policy, revision):
    """Validate operator decisions, never infer rights from an edition or date."""
    decisions = {}
    for grant in policy:
        if (not isinstance(grant, dict) or
                set(grant) != {'publication','license','attribution','export','ai','records'} or
                grant['license'] not in ('ORC', 'OGL') or
                any(type(grant[k]) is not bool for k in ('export', 'ai')) or
                not isinstance(grant['records'],list) or not grant['records']):
            raise ValueError('Incomplete catalogue review')
        book = label(grant['publication'],160)
        credit = grant['attribution']
        if not isinstance(credit,str) or not credit.strip() or len(credit.encode())>20000:
            raise ValueError('Supply a complete attribution')
        if grant['license']=='ORC':
            notice = ("This product is licensed under the ORC License located at the Library of Congress "
                      "at TX 9-307-067 and available online at various locations. All warranties are "
                      "disclaimed as set forth therein.\nAttribution Notice\n" + credit +
                      "\nReserved Material: All elements reserved under the ORC License.\n"
                      "Expressly Designated Licensed Material: None.")
        else:
            if not all(s in credit for s in ('OPEN GAME LICENSE Version 1.0a','15. COPYRIGHT NOTICE','Open Game Content')):
                raise ValueError('Supply OGL 1.0a, identification and complete Section 15')
            notice = credit
        source = dict(system='pf2e',publication=book,revision=revision,license=grant['license'],
                      notice=notice,ai=grant['ai'],export=grant['export'])
        source['id'] = digest(source)
        for fingerprint in grant['records']:
            if not re.fullmatch('[a-f0-9]{64}',fingerprint) or fingerprint in decisions:
                raise ValueError('Invalid or duplicate approved record')
            decisions[fingerprint] = source
    return decisions


def record_digest(doc, candidate):
    # Identical public statistics can have distinct embedded provenance.
    # Bind both passes to the exact source without storing any source prose.
    return digest([doc, candidate])


def projection(doc, pack, glossary, targets, prose=False):
    try:
        data = doc['system']
        meta = data.get('details',{}).get('publication') or data.get('publication') or {}
        book = label(meta.get('title'), 160)
        license_id = meta.get('license')
        if license_id not in ('ORC','OGL'):
            return
        row = project(doc, glossary, targets)
        if row:
            row.update(pack='pf2e.'+label(pack['name']),publication=book,license=license_id)
            draft = row.get('draft', {})
            # Archived mechanics have no place in a redistributable catalogue.
            draft.pop('preserved',None)
            if not prose:
                for part in [draft, *draft.get('actions',[]), *draft.get('passives',[]),
                             *draft.get('effects',[]), *draft.get('items',[])]:
                    if 'description' in part:
                        part['description']=''
        parts = {key:{} for key in KINDS}
        collect(parts, doc)
        for item in doc.get('items',[]):
            collect(parts,item)
        choices = {k:list(v.values()) for k,v in parts.items() if v}
        if row or choices:
            return dict(publication=book,license=license_id,pack=pack['name'],
                        title=label(doc['name']),entry=row,choices=choices)
    except INVALID:
        return


def build(root, revision, policy=(), inventory=False, *, observer=None, registered=None):
    decisions = approved(policy,revision)
    if registered:
        for grant in registered["grants"]:
            source = dict(system="pf2e", revision=revision,
                          **{k:v for k,v in grant.items() if k!="records"})
            source["id"] = digest(source)
            for key in grant["records"]:
                if key in decisions:
                    raise ValueError("Duplicate generated approval")
                decisions[key] = source
    sources = {}
    candidates = []

    manifest = json.loads((root/'system.pf2e.json').read_text(encoding='utf8'))
    if manifest['id'] != 'pf2e':
        raise ValueError('Expected PF2e')
    rows = []
    glossary = glossary_for(root)
    targets = {}
    by_kind = {key: {} for key in KINDS}
    # Index standalone Item names and types before converting NPC links.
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
            if pack.get("type", "Item") == "Item":
                remember_item(targets, pack["name"], doc)
            for prose in (False,True):
                candidate = projection(doc,pack,glossary,targets,prose)
                if observer:
                    observer(doc, pack, candidate)
                    break
                if not candidate:
                    break
                key = record_digest(doc,candidate) if registered else digest(candidate)
                if inventory:
                    if not candidates or candidates[-1]['sha256']!=key:
                        candidates.append(dict(sha256=key,prose=prose,**candidate))
                    continue
                grant = decisions.pop(key,None) if registered else decisions.get(key)
                if grant is None:
                    if registered:
                        break
                    continue
                if any(grant[k]!=candidate[k] for k in ('publication','license')):
                    raise ValueError('Record does not match the reviewed publication')
                sid = grant['id']
                sources[sid]=grant
                if candidate['entry']:
                    rows.append(dict(candidate['entry'],source=sid))
                for kind,parts in candidate['choices'].items():
                    for part in parts:
                        name = part if isinstance(part,str) else part['name']
                        by_kind[kind].setdefault(name.casefold(),dict(value=part,source=sid))
                break
    if inventory:
        return dict(revision=revision,candidates=candidates)
    if registered and decisions:
        raise ValueError("Approved records changed during compilation")
    if len(rows)>40000:
        raise ValueError('Too many imported records')
    choices = {key: [values[k] for k in sorted(values)] for key, values in by_kind.items()}
    return dict(system='pf2e', revision=label(revision), entries=rows, choices=choices,
                sources=sources,review=digest(policy),format=FORMAT, projection=PROJECTION)


def publish(index, path, *, container_readable=False):
    blob=json.dumps(index, ensure_ascii=False, separators=(',',':'), allow_nan=False).encode()
    if len(blob)>(4*LIMIT if 'candidates' in index else LIMIT):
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
    return hashlib.sha256(blob).hexdigest()


def refresh(args):
    mode = getattr(args, "policy", None)
    discover = getattr(args, "discover", False)
    manifest = getattr(args, "manifest", None)
    if manifest and not mode:
        raise ValueError("--manifest requires --policy")
    if discover and (args.container_readable or args.daily):
        raise ValueError("Discovery is a private, one-shot report")
    paths = [path.resolve() for path in (args.output, mode, args.review, manifest) if path]
    if len(paths)!=len(set(paths)):
        raise ValueError("Keep review inputs, manifest and cache separate")
    if mode or discover:
        import runpy
        compiler = runpy.run_path(str(Path(__file__).with_name("pf2e_policy.py")))
        config = compiler["read"](mode) if mode else {}
    def manifest_matches(current):
        if not manifest:
            return True
        if (manifest.is_symlink() or not manifest.is_file() or manifest.stat().st_size > LIMIT
                or manifest.stat().st_mode & 0o777 != 0o600):
            return False
        try:
            return current.get("manifest_sha256") == hashlib.sha256(manifest.read_bytes()).hexdigest()
        except OSError:
            return False

    def generate(root, revision):
        if not (mode or discover):
            return build(root,revision,policy,args.inventory)
        old = None
        if mode and args.output.is_file() and args.output.stat().st_size<=LIMIT:
            try:
                old=json.loads(args.output.read_bytes())
            except (ValueError, RecursionError):
                pass
            if not isinstance(old,dict) or not isinstance(old.get("fingerprints"),dict):
                old=None
        data, grants=compiler["compile_index"](root,revision,config,globals(),old,discover)
        if manifest:
            data["manifest_sha256"]=publish(grants,manifest)
        return data
    policy=json.loads(args.review.read_text(encoding='utf8')) if args.review else []
    if not isinstance(policy,list):
        raise ValueError('Expected a JSON array of reviewed publications')
    if args.inventory and (args.daily or args.container_readable):
        raise ValueError('Keep review inventories private and separate from the published cache')

    if args.ref:
        import subprocess
        def git(*params):
            return subprocess.check_output(['git', *params], text=True).strip()
        if not re.fullmatch(r'[a-zA-Z0-9][a-zA-Z0-9._-]{0,79}',args.ref):
            raise ValueError('Use a release tag or branch name')
        upstream='https://github.com/foundryvtt/pf2e.git'
        refs=git('ls-remote','--exit-code',upstream,'refs/heads/'+args.ref,'refs/tags/'+args.ref,'refs/tags/'+args.ref+'^{}').splitlines()
        rev=refs[-1].split()[0]
        if not args.inventory and args.output.is_file() and args.output.stat().st_size <= LIMIT:
            try:
                current = json.loads(args.output.read_bytes())
            except (ValueError, RecursionError):
                current = None
            # Replace a damaged cache or one produced for a different deployment mode.
            if (not discover and isinstance(current, dict) and manifest_matches(current) and current.get('system') == 'pf2e'
                    and current.get('format') == (7 if mode else FORMAT) and current.get('projection') == ('policy-mechanics-v1' if mode else PROJECTION)
                    and current.get('mechanics_revision') == MECHANICS_REVISION
                    and current.get('revision') == rev and current.get('review')==digest(config if mode else policy)
                    and (args.output.stat().st_mode & 0o777) == (0o644 if args.container_readable else 0o600)):
                return
        with tempfile.TemporaryDirectory() as folder:
            git('clone','--quiet','--depth=1','--filter=blob:none','--sparse','--branch',args.ref,upstream,folder)
            if git('-C',folder,'rev-parse','HEAD')!=rev:
                raise ValueError('Upstream revision changed during refresh')
            git('-C',folder,'sparse-checkout','set','packs/pf2e','static/lang','static/licenses')
            index=generate(Path(folder),rev)
    else:
        index=generate(args.source, args.revision)
    if discover:
        publish(index,args.output)
        print("Private publication groups",len(index["publications"]))
        return
    if args.inventory:
        publish(index,args.output)
        print('Private review candidates',len(index['candidates']))
        return
    index["mechanics_revision"] = MECHANICS_REVISION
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
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--policy",type=Path,help="Reviewed PF2e publication policy in YAML")
    mode.add_argument("--discover",action="store_true",help="Private publication, credit and label inventory")
    parser.add_argument("--manifest",type=Path,help="Write the exact private generated approval manifest")
    mode.add_argument('--review',type=Path,help='Approved publication and content manifest')
    mode.add_argument('--inventory',action='store_true',help='Private review candidates only. Never mount this file.')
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
