"""Run the same synthetic records through the authorized operator and live paths."""
import json
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
from time import perf_counter

root = Path(__file__).resolve().parents[2]
connector = Path(os.environ["PWQ_CONNECTOR_DIR"])
publication = dict(title="Synthetic", remaster=True, license="ORC")
npc = dict(name="Guard 0", type="npc", img="private.webp", system=dict(
    details=dict(level=dict(value=3), publication=publication, privateNotes="GM ONLY",
                 languages=dict(value=["common"])), traits=dict(value=["humanoid"]),
    perception=dict(mod=8, senses=[dict(type="darkvision")]),
    attributes=dict(ac=dict(value=19), hp=dict(max=33), speed=dict(value=25),
                    resistances=[dict(type="fire", value=2)]),
    saves={k:dict(value=7) for k in ["reflex","fortitude","will"]},
    spellcasting=dict(rituals=dict(dc=48)),
    skills={"stealth":dict(base=11)}), items=[
    dict(type="lore",name="Tide Lore",system=dict(mod=dict(value=170))),
    dict(type="lore",name="<Deity> Lore",system=dict(mod=dict(value=0))),
    dict(type="action",name="Ward",system=dict(actionType=dict(value="reaction"))),
    dict(type="action",name="Step aside",system=dict(actionType=dict(value="free"))),
    dict(type="melee",name="Blade",system=dict(bonus=dict(value=10),damageRolls=dict(
        hit=dict(damage="1d8 + 3",damageType="slashing"), extra=dict(damage="1d4",damageType="fire",condition="In daylight")))),
    dict(type="melee",name="Bolt",system=dict(bonus=dict(value=8),range=dict(increment=60),
        damageRolls=dict(hit=dict(damage="1d6",damageType="piercing")))),
    dict(type="spellcastingEntry",name="Arcane",_id="synthetic-id-caster",system=dict(
        prepared=dict(value="prepared"),tradition=dict(value="arcane"),spelldc=dict(dc=18,value=8),
        slots={f"slot{rank}":dict(max="2",prepared=[dict(id="synthetic-id-spell")]*rank) for rank in (1,2)})),
    dict(type="spell",name="Gather",_id="synthetic-ritual",system=dict(level=dict(value=4),
        location=dict(value="rituals"))),
    dict(type="spell",name="Tide",_id="synthetic-id-spell",system=dict(level=dict(value=1),
        location=dict(value="synthetic-id-caster")))])
item = dict(name="Key",type="equipment",system=dict(publication=publication,level=dict(value=1),
    price=dict(value=dict(gp=3)),bulk=dict(value=0.1),traits=dict(rarity="common"),
    rules=[dict(key="Resistance",type="fire",value=1,predicate=["self:outdoors"])]))
fixture = Path("crates/quill_portal/src/accounts/wizard/pf2e-rule-profiles.json")
profiles = json.loads((root/fixture).read_text())["passives"]
assert profiles == json.loads((connector/"tests/pf2e-rule-profiles.json").read_text())["passives"]
npc["items"].extend(dict(type="action", name=part["name"], system=dict(
    actionType=dict(value="passive"), rules=part["rules"])) for part in profiles)
count = 10000
project = runpy.run_path(str(root/"scripts/pf2e-cache.py"))["projection"]
def operator(doc):
    return project(doc,dict(name="npcs"),{}, {})["entry"]

start = perf_counter()
entries = [operator(dict(npc,name=f"Guard {i}")) for i in range(count)]
print("Operator Python projection ms",round(1000*(perf_counter()-start),2))
print("Operator 20 full entry bytes",len(json.dumps(entries[:20],separators=(",",":")).encode()))
expected = [entries[0]["draft"],operator(item)["draft"]]
assert expected[0]["spellcasting"][-1]["dc"] == 48
assert expected[0]["skills"][-2:] == [dict(name="Tide Lore",kind="lore",modifier=170),
                                     dict(name="‹Deity› Lore",kind="lore",modifier=0)]
assert [p["rules"] for p in expected[0]["passives"]] == [p["rules"] for p in profiles]
live = json.loads(subprocess.check_output(["node",connector/"tests/bench-catalogue.mjs"],
    input=json.dumps(dict(npc=npc,item=item,count=count)),text=True))
print("Connector",live["stats"])
with tempfile.TemporaryDirectory() as folder:
    sample = Path(folder)/"synthetic.json"
    sample.write_text(json.dumps(dict(actual=live["project"],expected=expected)))
    subprocess.run(["cargo","test","--locked","-p","quill_portal","cross_provider_parity","--","--ignored"],
                   env=dict(os.environ,PWQ_SYNTHETIC_PARITY=str(sample)),check=True,cwd=root)
