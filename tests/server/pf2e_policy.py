"""Exercise the publisher-to-registry boundary without installing real book data."""
import json
from pathlib import Path
import runpy
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

cache = runpy.run_path("scripts/pf2e-cache.py")
policy = runpy.run_path("scripts/pf2e_policy.py")


class PublicationReview(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = root = Path(temporary.name)
        (root/"system.pf2e.json").write_text(json.dumps(dict(id="pf2e",packs=[
            dict(path="packs/tools", name="tools",type="Item")])))
        self.packs = root/"packs/pf2e/tools"
        self.packs.mkdir(parents=True)
        self.licenses = root/"static/licenses"
        self.licenses.mkdir(parents=True)
        orc = "TX 9-307-067\nATTRIBUTION NOTICE\n* Example © 2026 Test\nRESERVED MATERIAL"
        (self.licenses/"ORCLicense.md").write_text(orc)
        self.rules = dict(version=1,system="pf2e",reserved=["Secret"],licenses={
            "ORC":dict(sha256=policy["sha"](orc.encode()),attribution="Synthetic credit")},
            publications=[dict(title="Example",license="ORC",projection="mechanics-only",
              approved=True,labels=["Lantern","Secret Lantern"],ai=False,export=True)])
        self.item()
        self.args = SimpleNamespace(source=root,output=root/"cache.json",policy=root/"review.yaml",
            ref=None,revision="synthetic",inventory=False,discover=False,review=None,
            manifest=root/"manifest.json",daily=False,container_readable=False)

    def item(self,name="Lantern",level=1,book="Example",license_id="ORC",key="A"):
        item=dict(_id=key,type="equipment",name=name,system=dict(publication=dict(title=book,license=license_id),
            price=dict(value=dict(gp=2)),level=dict(value=level),traits=dict(rarity="common"),
            bulk=dict(value=1),description=dict(value="Reserved narrative")))
        (self.packs/(key+".json")).write_text(json.dumps(item))

    def process(self):
        self.args.policy.write_text(json.dumps(self.rules))
        cache["refresh"](self.args)
        return json.loads(self.args.output.read_bytes())

    def test_distributed_example_has_no_grants(self):
        self.args.policy=Path("deployment/compose/pf2e-policy.example.yaml")
        self.assertEqual(self.args.policy.resolve(),Path("docs/server/examples/pf2e-policy.example.yaml").resolve(strict=True))
        sample=policy["read"](self.args.policy)
        self.assertEqual(set(sample["licenses"]),{"ORC","OGL"})
        self.assertFalse(any(rule["approved"] or rule["ai"] or rule["export"] for rule in sample["publications"]))
        cache["refresh"](self.args)
        self.assertEqual(json.loads(self.args.manifest.read_bytes())["grants"],[])

    def test_changed_between_passes_cannot_replace_an_approval(self):
        real_build=cache["build"]
        def mutate(*args,**kwargs):
            if "registered" in kwargs:
                self.item(level=3)
            return real_build(*args,**kwargs)
        with self.assertRaisesRegex(ValueError,"records changed"):
            policy["compile_index"](self.root,"test",self.rules,dict(cache,build=mutate))

    def test_discover_and_compile(self):
        report, _ = policy["compile_index"](self.root,"r",{},cache,discover=True)
        self.assertEqual(report["publications"][0]["credits"],["* Example © 2026 Test"])
        data=self.process()
        self.assertEqual(len(data["entries"]),1)
        self.assertNotIn("Reserved narrative",json.dumps(data))
        source=data["sources"][data["entries"][0]["source"]]
        self.assertFalse(source["ai"])
        self.assertTrue(source["export"])
        self.assertIn("Synthetic credit",data["notices"][source["notice_id"]])
        self.assertEqual(len(json.loads(self.args.manifest.read_bytes())["grants"][0]["records"]),1)
        self.assertEqual(self.args.manifest.stat().st_mode & 0o777,0o600)
        self.assertEqual(self.process()["game_review"]["changes"]["unchanged"],1)
        self.item(level=4)
        modified=self.process()
        self.assertEqual(modified["game_review"]["changes"]["changed"],1)
        self.assertEqual(modified["entries"][0]["draft"]["level"],4)
        self.item(name="Unknown")
        self.assertFalse(self.process()["entries"])
        self.item(name="Secret Lantern")
        self.assertEqual(self.process()["game_review"]["pending"][0]["reasons"],{"reserved":1})
        (self.packs/"A.json").unlink()
        self.assertEqual(self.process()["game_review"]["changes"]["removed"],1)

    def test_large_ogl_and_distinct_groups(self):
        text="OPEN GAME LICENSE Version 1.0a Open Game Content 15. COPYRIGHT NOTICE\n"+("x"*65000)
        (self.licenses/"OpenGameLicense.md").write_text(text)
        self.rules["licenses"]["OGL"]=dict(sha256=policy["sha"](text.encode()),attribution="Open Game Content designation. Sample credit")
        self.item(key="B",license_id="OGL")
        self.item(key="C",license_id="OGL",level=4)
        self.rules["publications"].append(dict(self.rules["publications"][0],license="OGL"))
        self.assertEqual(self.process()["game_review"]["pending"][0]["reasons"],{"credit":2})
        self.rules["publications"][-1]["credit"]="Sample credit"
        data=self.process()
        self.assertEqual(len(data["sources"]),2)
        self.assertEqual(len(data["entries"]),3)
        self.assertEqual(len(data["notices"]),2)
        self.assertTrue(any(text in v for v in data["notices"].values()))
        self.assertNotIn("notice",next(iter(data["sources"].values())))

    def test_identical_statistics_do_not_bypass_embedded_rights(self):
        self.item(key="B")
        doc=json.loads((self.packs/"B.json").read_text())
        nested=dict(publication=dict(title="Other",license="OGL"))
        doc["items"]=[dict(type="unexpected",system=nested)]
        (self.packs/"B.json").write_text(json.dumps(doc))
        data=self.process()
        self.assertEqual(data["game_review"]["approved"],1)
        self.assertEqual(data["game_review"]["pending"][0]["reasons"],dict(embedded=1))
        self.assertEqual(len(data["entries"]),1)
        nested.update(traits=dict(rarity="unique"))
        (self.packs/"B.json").write_text(json.dumps(doc))
        self.assertEqual(self.process()["game_review"]["pending"][0]["reasons"],dict(unique=1))

    def test_daily_reuse_requires_exact_private_manifest(self):
        self.process()
        self.args.ref="v14-dev"
        with patch("subprocess.check_output",return_value="synthetic refs/heads/v14-dev") as git:
            cache["refresh"](self.args)
            self.assertEqual(git.call_count,1)
            self.args.manifest.write_text("{}")
            with self.assertRaisesRegex(ValueError,"revision changed"):
                cache["refresh"](self.args)
            self.assertGreater(git.call_count,2)

    def test_unapproved_and_changed_notice(self):
        self.item(book="Other",key="B")
        self.item(license_id="unknown",key="C")
        initial=self.process()
        self.assertEqual(len(initial["game_review"]["pending"]),2)
        (self.licenses/"ORCLicense.md").write_text("Changed")
        self.assertEqual(self.process()["entries"],[])
        self.rules["publications"][0]["approved"]="false"
        with self.assertRaises(ValueError):
            self.process()
        self.args.policy.write_text("system: pf2e\nsystem: pf2e")
        with self.assertRaises(ValueError):
            policy["read"](self.args.policy)


if __name__ == "__main__":
    unittest.main()
