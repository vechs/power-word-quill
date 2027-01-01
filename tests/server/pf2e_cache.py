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
