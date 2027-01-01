"""Synthetic v14 pack data only. Run from the repository root."""
import json
from pathlib import Path
import runpy
import tempfile
import unittest

cache = runpy.run_path('scripts/pf2e-cache.py')


class PackTests(unittest.TestCase):
    def test_only_numeric_data_enters_cache(self):
        item = dict(type="equipment",name="Lantern",system={
            "description":{"value":"private prose"}, "price":{"value":{"gp":2}},
            "bulk":{"value":0.1},"level":{"value":0},"traits":{"rarity":"common"},
            "rules":[{"key":"ignored"}]})
        draft=cache["project"](item)["draft"]
        self.assertEqual(draft["price_gp"],2)
        self.assertEqual(draft["bulk"],"L")
        self.assertEqual(draft["description"],"")
        self.assertNotIn("rules",draft)
        item["system"]["price"]["value"]={"sp":5}
        self.assertEqual(cache["project"](item)["kind"],"reference")

    def test_v14_embedded_actions_and_conditional_rules(self):
        collect = cache["collect"]
        rows = {k:{} for k in cache["KINDS"]}
        source = dict(key="FlatModifier", selector=["ac"], type="status", value=1)
        action = dict(type="action",name="Guard",system=dict(actionType=dict(value="action"),
            actions=dict(value=1), description=dict(value="private prose"),rules=[source]))
        collect(rows,action)
        self.assertEqual(rows["actions"]["guard"],dict(name="Guard",cost=1,rules=[dict(source,selector="ac")]))
        source["predicate"]=["daylight"]
        action["name"]="Day guard"
        collect(rows,action)
        self.assertEqual(rows["actions"]["day guard"],dict(name="Day guard",cost=1))
        self.assertNotIn("private prose",json.dumps(rows))

    def test_only_explicit_free_actions_have_zero_cost(self):
        npc = self.monster()
        rows = {k: {} for k in cache["KINDS"]}
        for kind, value in (("free", None), ("reaction", None), ("action", 0), ("passive", None)):
            item = dict(type="action", name=kind, system={"actionType": {"value": kind},
                        "actions": {"value": value}})
            cache["collect"](rows, item)
            npc["items"].append(item)
        self.assertEqual(rows["actions"]["free"]["cost"], 0)
        self.assertNotIn("cost", rows["actions"]["action"])
        self.assertEqual(rows["actions"]["reaction"]["cost"], "reaction")
        self.assertNotIn("cost", rows["passives"]["passive"])
        row = cache["project"](npc)
        self.assertIn(dict(name="free", cost=0, description=""), row["draft"]["actions"])
        self.assertEqual(row["omitted"], ["action"])

    @staticmethod
    def monster():
        return dict(type="npc", name="Harbour watch", system={
            "attributes": {"hp": {"max": 60}, "ac": {"value": 18}, "speed": {"value": 20},
                           "adjustment": "weak"},
            "details": {"level": {"value": 2}, "languages": {"value": ["common"]}},
            "perception": {"mod": 8}, "traits": {"value": ["humanoid"]},
            "saves": {key: {"value": 7} for key in ("fortitude", "reflex", "will")},
            "skills": {"stealth": {"base": 5}},
        }, items=[dict(type="melee", name="Sword", system={
            "bonus": {"value": 10}, "damageRolls": {"one": {"damageType": "slashing", "damage": "1d8+2"}}
        })])

    def test_monster_retains_its_own_numeric_components(self):
        npc = self.monster()
        rule = dict(key="Resistance", type="cold", value=4)
        npc["items"].extend([
            dict(type="melee", name="Fist", system={
                "bonus": {"value": 8}, "damageRolls": {"one": {"damageType": "bludgeoning", "damage": "1d4"}}}),
            dict(type="action", name="Call", system={"actionType": {"value": "action"},
                 "actions": {"value": 3}, "description": {"value": "private prose"}, "rules": [rule]}),
            dict(type="action", name="Lookout", system={"actionType": {"value": "passive"}}),
            dict(type="lore", name="Harbour lore", system={"mod": {"value": 9}}),
            dict(type="weapon", name="Sword", system={"description": {"value": "private prose"}}),
            dict(type="effect", name="Salt spray", system={"rules": [rule]}, _id="source-id")
        ])
        row = cache["project"](npc)
        d = row["draft"]
        self.assertNotIn("omitted", row)
        self.assertNotIn("private prose", json.dumps(row))
        self.assertNotIn("source-id", json.dumps(row))
        self.assertEqual(d["strike"], "Sword")
        self.assertEqual(d["attacks"], [dict(name="Fist", attack=8, damage="1d4", damage_type="bludgeoning")])
        self.assertEqual(d["adjustment"], "weak")
        self.assertEqual(d["languages"], ["common"])
        self.assertEqual(d["traits"], ["humanoid"])
        self.assertEqual(d["skills"], [dict(name="stealth", modifier=5), dict(name="Harbour lore", modifier=9)])
        self.assertEqual(d["actions"], [dict(name="Call", cost=3, description="", rules=[rule])])
        self.assertEqual(d["passives"], [dict(name="Lookout", description="")])
        self.assertEqual(d["items"], [dict(name="Sword", description="")])
        self.assertEqual(d["effects"], [dict(name="Salt spray", description="", rules=[rule])])

    def test_unsupported_components_do_not_corrupt_other_fields(self):
        npc = self.monster()
        npc["items"].insert(0,dict(type="melee", name="Blast", system={"damageRolls": {"one": {}, "two": {}}}))
        rule = dict(key="FlatModifier", selector="ac", type="status", value=1)
        npc["items"].extend([
            dict(type="action", name="Riposte", system={"actionType":{"value":"reaction"},"actions":{"value":1}}),
            dict(type="action", name="Observe", system={"actionType":{"value":"action"},"actions":{"value":True}}),
            dict(type="action", name="Guard", system={"actionType":{"value":"passive"},
                 "rules":[rule, dict(rule, predicate=["private condition"])]}),
            dict(type="item", name="Compendium.pf2e.items.Item.abc", system={}),
            dict(type="spell", name="00112233-4455-6677-8899-aabbccddeeff", system={}),
            dict(type="weapon", name="Hidden <markup>", system={})
        ])
        row = cache["project"](npc)
        self.assertEqual(row["omitted"], ["Blast","Observe","Guard"])
        self.assertEqual(row["draft"]["strike"], "Sword")
        self.assertNotIn("attacks", row["draft"])
        self.assertEqual(row["draft"]["actions"], [dict(name="Riposte", cost="reaction", description="")])
        self.assertEqual(row["draft"]["passives"], [dict(name="Guard",description="")])
        self.assertFalse(any(s in json.dumps(row) for s in ("Compendium", "00112233", "markup", "condition")))

    def test_repeated_components_are_bounded_and_omissions_are_named(self):
        npc = self.monster()
        npc["items"].extend(dict(type="effect", name=f"Storm {i}", system={}) for i in range(32))
        npc["system"]["skills"] = {f"Skill {i}": {"base": 2} for i in range(14)}
        npc["system"]["traits"]["value"] = [f"Trait {i}" for i in range(20)]
        row = cache["project"](npc)
        self.assertEqual(len(row["draft"]["skills"]), 12)
        self.assertEqual(len(row["draft"]["traits"]), 16)
        self.assertEqual(len(row["draft"]["effects"]), 8)
        self.assertEqual(len(row["omitted"]), 16)
        self.assertIn("Storm 8", row["omitted"])
        self.assertIn("Trait 16", row["omitted"])
        self.assertIn("Skill 12", row["omitted"])

    def test_atomic_publication_and_manifest_ids(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            pack=root/"packs/pf2e/class-features"
            pack.mkdir(parents=True)
            (root/"system.pf2e.json").write_text(json.dumps(dict(id="pf2e",packs=[
                dict(name="classfeatures",path="packs/class-features")])))
            record=pack/"feature.json"
            record.write_text(json.dumps(dict(_id="abc",name="Fog Sense",type="feat",system={"level":{"value":1}})))
            index=cache["build"](root,"test")
            self.assertEqual(index["entries"][0]["pack"],"pf2e.classfeatures")
            output=root/"index.json"
            cache["publish"](index,output)
            self.assertEqual(output.stat().st_mode & 0o777, 0o600)
            cache["publish"](index,output,container_readable=True)
            self.assertEqual(output.stat().st_mode & 0o777, 0o644)
            record.write_text("incomplete")
            with self.assertRaises(ValueError):
                cache["publish"](cache["build"](root,"test2"),output)
            self.assertEqual(json.loads(output.read_bytes()),index)


if __name__=="__main__":
    unittest.main()
