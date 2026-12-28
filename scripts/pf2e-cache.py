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
FOLDERS = {"equipment", "pathfinder-monster-core", "pathfinder-monster-core-2", "ancestries",
           "classes", "feats", "spells", "actions", "heritages", "backgrounds", "class-features"}


def label(value):
    if not isinstance(value, str) or not 1 <= len(value) <= 80 or value.strip() != value or any(
            not c.isprintable() or c in '<>[]{}' for c in value):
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
        for attack in doc['items']:
            if attack['type'] != 'melee':
                continue
            system = attack['system']
            hits = list(system['damageRolls'].values())
            if len(hits) == 1 and hits[0]['damageType'] in DAMAGE and re.fullmatch(
                    r'(?:[1-9]|10)d(?:4|6|8|10|12)(?:\+(?:0|[1-9][0-9]?|100))?', hits[0]['damage']):
                draft.update(strike=label(attack['name']), attack=number(system['bonus']['value']),
                             damage=hits[0]['damage'], damage_type=hits[0]['damageType'])
                break
        else:
            return
    elif kind in REFERENCE:
        return reference(title, kind, data)
    else:
        return
    return dict(kind=draft['kind'], title=title, draft=draft)


def build(root, revision):
    manifest = json.loads((root/'system.pf2e.json').read_text(encoding='utf8'))
    if manifest['id'] != 'pf2e':
        raise ValueError('Expected PF2e')
    rows = []
    for pack in manifest['packs']:
        folder = pack['path'].removeprefix('packs/')
        if folder not in FOLDERS or pack['path'] != 'packs/' + folder:
            continue
        src = root/'packs'/'pf2e'/folder
        for path in sorted(src.rglob('*.json')):
            if path.is_symlink() or not path.resolve().is_relative_to(root.resolve()) or path.stat().st_size > 2**20:
                continue
            doc = json.loads(path.read_text(encoding='utf8'))
            try:
                row = project(doc)
                if row:
                    rows.append(dict(row, pack='pf2e.'+label(pack['name']), id=label(doc['_id'])))
            except (ValueError, KeyError, TypeError, AttributeError):
                continue
    if not rows or len(rows)>40000:
        raise ValueError('No compatible records or index too large')
    return dict(system='pf2e', revision=label(revision), entries=rows)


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
                    and current.get('revision') == rev and current.get('entries')
                    and (args.output.stat().st_mode & 0o777) == (0o644 if args.container_readable else 0o600)):
                return
        with tempfile.TemporaryDirectory() as folder:
            git('clone','--quiet','--depth=1','--filter=blob:none','--sparse','--branch',args.ref,upstream,folder)
            if git('-C',folder,'rev-parse','HEAD')!=rev:
                raise ValueError('Upstream revision changed during refresh')
            git('-C',folder,'sparse-checkout','set',*['packs/pf2e/'+p for p in sorted(FOLDERS)])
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
