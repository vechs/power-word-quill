"""Synthetic v14 pack data only. Run from the repository root."""
import json
from pathlib import Path
import runpy
import tempfile
import unittest
from types import SimpleNamespace
from unittest.mock import patch

cache = runpy.run_path('scripts/pf2e-cache.py')


class PackTests(unittest.TestCase):
    def test_standalone_equipment_keeps_only_mechanics(self):
        item = dict(type="equipment",name="Lantern",system={
            "description":{"value":"private prose"}, "price":{"value":{"gp":2}},
            "bulk":{"value":0.1},"level":{"value":0},"traits":{"rarity":"common"},
            "rules":[{"key":"ignored"}]})
        draft=cache["project"](item)["draft"]
        self.assertEqual(draft["price_gp"],2)
        self.assertEqual(draft["bulk"],"L")
        self.assertEqual(draft["description"],"")
        self.assertNotIn("rules",draft)
        self.assertEqual(cache["project"](item)["omitted"], ["Lantern"])
        item["system"]["rules"] = [dict(key="Resistance", type="cold", value=3)]
        self.assertEqual(cache["project"](item)["draft"]["rules"], item["system"]["rules"])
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
        self.assertEqual(rows["actions"]["day guard"]["rules"][0]["predicate"], ["daylight"])
        source["predicate"] = [{"or": ["daylight", "sunlight"]}]
        action["name"] = "Complex guard"
        collect(rows, action)
        self.assertNotIn("rules", rows["actions"]["complex guard"])
        self.assertNotIn("private prose", json.dumps(rows))

    def test_extended_rules_are_atomic(self):
        rules = [dict(key="RollOption", domain="all", option="self:mobile"),
                 dict(key="DamageDice", selector="strike-damage", diceNumber=2, dieSize="d4", damageType="spirit",
                      predicate=["self:mobile"]),
                 dict(key="FlatModifier", selector="initiative", type="status", value="@actor.level")]
        self.assertEqual(cache["simple_rules"](dict(rules=rules)), rules)
        rules[-1]["value"] = "@actor.items"
        row = cache["component"](dict(type="effect", name="Salt spray", system=dict(rules=rules)))[1]
        self.assertNotIn("rules", row)

    def test_native_passives_preserve_their_rule_sets_atomically(self):
        aura = dict(key="Aura", radius=60, slug="frightful-presence", traits=["emotion", "fear", "mental"])
        saves = [dict(key="AdjustDegreeOfSuccess", selector=save, adjustment={"all": "one-degree-better"})
                 for save in ("will", "reflex")]
        healing = dict(key="ActiveEffectLike", mode="override", path="system.attributes.hp.negativeHealing", value=True)
        exception = dict(definition=["item:magical", "damage:type:bludgeoning"],
                         label="PF2E.IWR.Custom.MagicalBludgeoning")
        resistance = dict(key="Resistance", type="physical", value=10, exceptions=[exception])
        bonus = dict(key="FlatModifier", selector="saving-throw", type="status", predicate=["vitality"], value=1)
        groups = [[aura], saves, [healing, resistance], [bonus]]
        npc = self.monster()
        for i, rules in enumerate(groups):
            item = dict(type="action", name=f"Guard {i}", system=dict(actionType=dict(value="passive"), rules=rules))
            npc["items"].append(item)
            self.assertEqual(cache["component"](item)[1]["rules"], rules)
        row = cache["project"](npc)
        self.assertNotIn("omitted", row)
        self.assertEqual([part["rules"] for part in row["draft"]["passives"]], groups)
        bounds = [dict(aura, radius=1), dict(aura, radius=240), dict(saves[0], selector="fortitude"),
                  dict(resistance, value=1), dict(resistance, value=50)]
        self.assertEqual(cache["simple_rules"](dict(rules=bounds)), bounds)

        invalid = [
            dict(aura, radius=True), dict(aura, radius=0), dict(aura, radius=241),
            dict(aura, traits=["emotion", "mental", "fear"]), dict(aura, slug="other"),
            dict(saves[0], selector=["will"]), dict(saves[0], selector="ac"),
            dict(saves[0], adjustment={"all": "one-degree-better", "failure": "one-degree-worse"}),
            dict(healing, mode="add"), dict(healing, path="system.other"), dict(healing, value=1),
            dict(resistance, type=["physical"]), dict(resistance, value=0), dict(resistance, value=51),
            dict(resistance, value=True), dict(resistance, exceptions=[]),
            dict(resistance, exceptions=[dict(exception, definition=["item:magical"])]),
            dict(resistance, exceptions=[dict(exception, label="other")]),
            {k: v for k, v in resistance.items() if k != "exceptions"},
        ]
        for rule in (aura, saves[0], healing, resistance):
            invalid.extend([dict(rule, predicate=[]), dict(rule, predicate=["self:mobile"]), dict(rule, extra=True)])
        for rule in invalid:
            with self.subTest(rule=rule):
                self.assertEqual(cache["simple_rules"](dict(rules=[bonus, rule])), [])
        npc["items"][3]["system"]["rules"] = [healing, dict(resistance, exceptions=[])]
        row = cache["project"](npc)
        self.assertEqual(row["omitted"], ["Guard 2"])
        self.assertNotIn("rules", row["draft"]["passives"][2])

    def test_only_whitespace_around_damage_operators_is_normalized(self):
        damage = cache["damage_roll"]
        self.assertEqual(damage(dict(damage=" 1d6 + 3 ", damageType="cold"))["damage"], "1d6+3")
        self.assertEqual(damage(dict(damage="2d8 - 1", damageType="fire"))["damage"], "2d8-1")
        for unsupported in ("1 2d8", "1d6 + 2 0", "1d6 + @modifier", "3d8 + 1d4"):
            with self.assertRaises(ValueError):
                damage(dict(damage=unsupported, damageType="fire"))

    def test_strikes_preserve_range_mode_on_templates_and_component_lookups(self):
        npc = self.monster()
        strike = npc["items"][0]
        strike["system"]["range"] = dict(increment=60, max=None)
        ray = dict(strike, name="Beam", system=dict(strike["system"], range=dict(increment=None, max=120)))
        npc["items"].append(ray)
        draft = cache["project"](npc)["draft"]
        self.assertEqual(draft["range_increment"], 60)
        self.assertNotIn("range_max", draft)
        self.assertEqual(draft["attacks"][0]["range_max"], 120)
        self.assertNotIn("range_increment", draft["attacks"][0])
        rows = {k: {} for k in cache["KINDS"]}
        cache["collect"](rows, ray)
        self.assertEqual(rows["attacks"]["beam"]["range_max"], 120)
        for bad in ({"max": 10, "increment": 20}, {"max": 0}, {"max": True},
                    {"max": 10001}, {"increment": "60"}, {"unknown": 10}):
            ray["system"]["range"] = bad
            invalid = cache["project"](npc)
            self.assertNotIn("attacks", invalid["draft"])
            self.assertIn("Beam", invalid["omitted"])

    def test_conditional_strikes_require_known_structure(self):
        npc = self.monster()
        rolls = npc["items"][0]["system"]["damageRolls"]
        rolls["one"]["condition"] = "while swimming"
        rolls["two"] = dict(damage="1d6", damageType="cold", condition="on a critical hit")
        draft = cache["project"](npc)["draft"]
        self.assertEqual(draft["damage_condition"], "while swimming")
        self.assertEqual(draft["extra_damage"][0]["condition"], "on a critical hit")
        rolls["two"]["condition"] = {"unknown": True}
        self.assertNotIn("strike", cache["project"](npc)["draft"])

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

    def test_publication_is_source_metadata_and_only_exact_booleans_set_edition(self):
        npc = self.monster()
        title = "Harbour Adventures " + "X" * 70
        source = dict(title=title, authors="private", license="ORC")
        npc["system"]["details"]["publication"] = source
        for value in (True, False, 1, 0, "true", None):
            source["remaster"] = value
            row = cache["project"](npc)
            self.assertEqual(row["publication"], title)
            self.assertNotIn("private", json.dumps(row))
            self.assertNotIn("publication", row["draft"])
            self.assertNotIn("remaster", row["draft"])
            if type(value) is bool:
                self.assertIs(row["remaster"], value)
            else:
                self.assertNotIn("remaster", row)
        source.update(title="<script>", remaster=False)
        row = cache["project"](npc)
        self.assertNotIn("publication", row)
        self.assertIs(row["remaster"], False)
        self.assertNotIn("remaster", cache["project"](self.monster()))

    def test_old_format_or_mechanics_refresh_once_without_upstream_changes(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            output = root / "cache.json"
            rev = "a" * 40
            index = dict(system="pf2e", revision=rev, format=6, projection=cache["PROJECTION"],
                         review=cache["digest"]([]), entries=[cache["project"](self.monster())])
            args = SimpleNamespace(output=output, ref="v14-dev", container_readable=False, review=None, inventory=False)
            scenarios = [dict(index, format=5, projection="monster-range-v2"), index, dict(index, mechanics_revision=1)]
            for previous in scenarios:
                mock_git = patch("subprocess.check_output", side_effect=[rev, "", rev, "", rev])
                mock_build = patch.dict(cache["refresh"].__globals__, build=lambda *args: index.copy())
                with self.subTest(previous=previous), mock_git as git, mock_build:
                    cache["publish"](previous, output)
                    cache["refresh"](args)
                    expected = dict(index, mechanics_revision=cache["MECHANICS_REVISION"])
                    self.assertEqual(json.loads(output.read_bytes()), expected)
                    calls = git.call_count
                    cache["refresh"](args)
                    self.assertEqual(git.call_count, calls + 1)  # Only ls-remote on the next check.

    def test_public_monster_text_is_inert_and_excludes_hidden_subtrees(self):
        npc = self.monster()
        npc["system"]["details"].update(
            privateNotes="secret notes",
            publicNotes=('<p><strong>Gate</strong> &amp; bell.</p><section class="secret revealed">'
                         '<p>secret</p><section>nested</section>secret tail</section>'
                         '<p data-visibility="gm">secret</p><span hidden>secret</span>'
                         '<script>secret()</script><style>secret</style>'
                         '<p><a href="secret">Alarm</a> @Check[will|dc:21].</p>'
                         '<p>@Damage[2d8[fire]] damage.</p>'))
        npc["items"].append(dict(type="action", name="Watch", system={
            "actionType": {"value": "passive"},
            "description": {"value": "@Localize[PF2E.NPC.Abilities.Glossary.Guard]", "gm": "secret"}}))
        row = cache["project"](npc, {"Guard": "<p>Watch for danger.</p>"})
        self.assertNotIn("secret", json.dumps(row))
        self.assertEqual(row["draft"]["description"], "Gate & bell.\nAlarm DC 21 Will.\n2d8 fire damage.")
        self.assertEqual(row["draft"]["passives"][0]["description"], "Watch for danger.")
        npc["system"]["details"].update(publicNotes="", blurb="Watchman")
        self.assertEqual(cache["project"](npc)["draft"]["description"], "Watchman")

    def test_nested_damage_and_roll_labels_never_include_commands(self):
        text = ("<p>Resist [[/r 1d20+21 #Resist]]{+21} and gain @Damage[8[healing]]{8 HP}.</p>"
                "<p>Then [[/gmr 1d4 #duration]]{1d4 rounds}. [[/r 1d6[fire]]] @Macro[unused]</p>"
                "<p>A[[/r 1d6[fire]]]{B}@Damage[2[ice]]{C}D</p>")
        self.assertEqual(cache["description"](text, {}, {}), "Resist +21 and gain 8 HP.\nThen 1d4 rounds.\nABCD")
        for hidden in ("@Check[will|dc:21|options:secret]", "@Check[will|dc:18|visibility:gm]{hidden}",
                       "@Damage[8[healing]|visibility:gm]{hidden}", "[[/r 1d4]]{@UUID[Item.private]}",
                       "[[/r 1d4]]{[[/r 3d6]]}", "@Damage[([[/r 1d4]])]"):
            with self.subTest(hidden=hidden):
                self.assertEqual(cache["description"]("Text " + hidden, {}, {}), "Text")
        for invalid in ("[[/r 1d6]", "[[/r 1d6]broken]", "@Damage[8[healing]", "[[/r 1d6]]{open",
                        "@Damage[" + "[" * 16 + "x" + "]" * 17):
            with self.subTest(invalid=invalid):
                self.assertEqual(cache["description"]("Before " + invalid, {}, {}), "")

    def test_item_refs_use_actual_pack_types_and_discard_ids_and_raw_enrichers(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            packs = root / "packs/pf2e"
            (packs / "guards").mkdir(parents=True)
            (packs / "magic").mkdir()
            (root / "system.pf2e.json").write_text(json.dumps(dict(id="pf2e", packs=[
                dict(type="Actor", name="guards", path="packs/guards"),
                dict(type="Item", name="arcana", path="packs/magic")])))
            spell = dict(type="spell", name="Misty Light", _id="A123456789abcdef", system={})
            (packs / "magic/light.json").write_text(json.dumps(spell))
            npc = self.monster()
            npc["system"]["details"]["publicNotes"] = (
                "See @UUID[Compendium.pf2e.arcana.Item.Misty Light]. "
                "Cast @UUID[Compendium.pf2e.arcana.Item.A123456789abcdef]. "
                "@UUID[Item.A123456789abcdef]{Local item}. "
                "@UUID[Compendium.pf2e.other.Item.A123456789abcdef] "
                "@UUID[Compendium.pf2e.other.Item.A123456789abcdef.ActiveEffect.A123456789abcdef] "
                "[[/r 1d6]] @Macro[secret] {{template}}")
            (packs / "guards/guard.json").write_text(json.dumps(npc))
            npc["system"]["details"]["publication"]=dict(title="Test",license="ORC")
            (packs / "guards/guard.json").write_text(json.dumps(npc))
            approved=cache["build"](root,"test",inventory=True)["candidates"][-1]
            result=cache["build"](root,"test",[dict(publication="Test",license="ORC",attribution="Test by PWQ",
                ai=False,export=True,records=[approved["sha256"]])])
            doc = next(r["draft"] for r in result["entries"] if r["kind"] == "monster")
            self.assertTrue(doc["description"].startswith(
                "See [[Misty Light|Spell]]. Cast [[Misty Light|Spell]]. Local item."))
            for unsafe in ("A123456789abcdef", "Compendium", "@", "[[/", "/r 1d6", "{{", "secret"):
                self.assertNotIn(unsafe, json.dumps(result))

    def test_text_budget_preserves_mechanics_and_truncates_only_at_whole_links(self):
        npc = self.monster()
        npc["system"]["details"]["publicNotes"] = "ž" * 4000
        npc["items"].extend([
            dict(type="spellcastingEntry", name="Study", _id="entry", system=dict(
                prepared=dict(value="prepared"), tradition=dict(value="arcane"),
                spelldc=dict(dc=18, value=7), slots={"slot2": dict(max=2, prepared=[dict(id="spell")] * 2)})),
            dict(type="spell", name="Flash", _id="spell", system=dict(location=dict(value="entry"))),
        ])
        npc["items"].extend(dict(type="action", name=f"Move {i}", system={
            "actionType": {"value": "free"},
            "description": {"value": "é" * 493 + " @UUID[Compendium.pf2e.arcana.Item.Flash]"}})
            for i in range(64))
        row = cache["project"](npc, targets={("arcana", "Flash"): "[[Flash|Spell]]"})
        draft = row["draft"]
        self.assertEqual(len(draft["description"]), 3000)
        self.assertIn(npc["name"], row["omitted"])
        self.assertEqual(len(draft["actions"]), 64)
        self.assertEqual(draft["actions"][0]["description"], "é" * 493 + "…")
        self.assertEqual(draft["spellcasting"][0]["spells"], [dict(name="Flash", rank=2, uses=2)])
        self.assertLess(len(json.dumps(draft, ensure_ascii=False, separators=(',', ':')).encode()), 30000)

    def test_monster_retains_its_own_numeric_components(self):
        npc = self.monster()
        rule = dict(key="Resistance", type="cold", value=4)
        npc["items"].extend([
            dict(type="melee", name="Fist", system={
                "bonus": {"value": 8}, "damageRolls": {"one": {"damageType": "bludgeoning", "damage": "1d4"}}}),
            dict(type="action", name="Call", system={"actionType": {"value": "action"},
                 "actions": {"value": 3}, "description": {"value": "<p>Signal.</p>", "gm": "private prose"}, "rules": [rule]}),
            dict(type="action", name="Lookout", system={"actionType": {"value": "passive"}}),
            dict(type="lore", name="Harbour lore", system={"mod": {"value": 9}}),
            dict(type="weapon", name="Sword", system={"description": {"value": "Sharp.", "gm": "private prose"}}),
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
        self.assertEqual(d["skills"], [dict(name="stealth", modifier=5), dict(name="Harbour lore", modifier=9, kind="lore")])
        self.assertEqual(d["actions"], [dict(name="Call", cost=3, description="Signal.", rules=[rule])])
        self.assertEqual(d["passives"], [dict(name="Lookout", description="")])
        self.assertEqual(d["items"], [dict(name="Sword", description="Sharp.")])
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

    def test_strikeless_and_multiple_damage(self):
        npc = self.monster()
        npc["system"]["attributes"]["speed"]["value"] = None
        strike = npc["items"].pop()
        row = cache["project"](npc)["draft"]
        self.assertNotIn("strike", row)
        self.assertEqual(row["speed"], 0)
        strike["system"]["traits"] = {"value": ["agile", "deadly-d8"]}
        strike["system"]["damageRolls"]["two"] = {"damage": "3", "damageType": "acid", "category": "persistent"}
        strike["system"]["damageRolls"]["three"] = {"damage": "11d6-1", "damageType": "void"}
        npc["items"] = [strike, dict(strike, name="Dagger")]
        draft = cache["project"](npc)["draft"]
        self.assertEqual(draft["attack_traits"], ["agile", "deadly-d8"])
        self.assertEqual(draft["extra_damage"], [
            dict(damage="3", damage_type="acid", category="persistent"), dict(damage="11d6-1", damage_type="void")])
        self.assertEqual(draft["attacks"][0]["extra_damage"],draft["extra_damage"])
        strike["system"]["damageRolls"]["three"]["damage"] = "1d6+@level"
        row = cache["project"](npc)
        self.assertNotIn("strike", row["draft"])
        self.assertEqual(row["omitted"], ["Sword", "Dagger"])

    def test_spellcasting_uses_parent_ids_only_for_local_resolution(self):
        npc = self.monster()
        for mode in ("innate", "spontaneous", "focus", "prepared"):
            key = f"private-{mode}"
            quotas = {"slot3": dict(max=2, value=0)}
            if mode == "prepared":
                quotas["slot3"]["prepared"] = [dict(id="private-spell")] * 2
                quotas["slot1"] = dict(max=1, prepared=[dict(id="private-spell")])
            npc["items"].extend([
                dict(_id="private-spell", type="spell", name="Glow", system=dict(level=dict(value=1),
                     location=dict(value=key, heightenedLevel=2, uses=dict(max=3, value=0)))),
                dict(_id=key, type="spellcastingEntry", name="Magic", system=dict(prepared=dict(value=mode),
                     tradition=dict(value="primal"), spelldc=dict(dc=18, value=7), slots=quotas))])
        npc["items"].append(dict(type="spell", name="Spark", system=dict(level=dict(value=1),
                            traits=dict(value=["cantrip"]), location=dict(value="private-innate"))))
        npc["items"].append(dict(type="spell", name="Tide", system=dict(level=dict(value=5), ritual={"primary":{}})))
        row = cache["project"](npc)
        self.assertNotIn("private", json.dumps(row))
        self.assertNotIn("omitted", row)
        casts = row["draft"]["spellcasting"]
        self.assertEqual([r["mode"] for r in casts], ["innate", "spontaneous", "focus", "prepared", "ritual"])
        self.assertEqual(casts[0]["spells"], [dict(name="Glow", rank=2, uses=3), dict(name="Spark", rank=0)])
        self.assertEqual(casts[3]["slots"], [0, 1, 0, 2])
        self.assertEqual(casts[3]["spells"], [dict(name="Glow", rank=3, uses=2), dict(name="Glow", rank=1, uses=1)])
        self.assertEqual(casts[4], dict(name="Rituals", mode="ritual", dc=0, attack=0, spells=[dict(name="Tide", rank=5)]))

        innate = next(i for i in npc["items"] if i.get("_id") == "private-spell")
        innate["system"]["location"]["uses"]["max"] = 100
        self.assertEqual(cache["project"](npc)["draft"]["spellcasting"][0]["spells"][0]["uses"], 100)
        npc["system"]["spellcasting"] = {"rituals": {"dc": 48}}
        self.assertEqual(cache["project"](npc)["draft"]["spellcasting"][-1]["dc"], 48)
        for invalid in (True, -1, 101, "48"):
            npc["system"]["spellcasting"]["rituals"]["dc"] = invalid
            row = cache["project"](npc)
            self.assertIn("Ritual DC", row["omitted"])
            self.assertEqual(row["draft"]["spellcasting"][-1]["dc"], 0)

    def test_incomplete_slot_capacity_keeps_other_spells_without_inventing_uses(self):
        npc = self.monster()
        npc["items"].extend([
            dict(type="spellcastingEntry", name="Magic", _id="entry",
                 system=dict(prepared=dict(value="spontaneous"), tradition=dict(value="arcane"),
                             spelldc=dict(dc=18, value=7), slots={"slot1": {"max":"4"}, "slot2": {"value":3}})),
            dict(type="spell", name="Tide", system=dict(level=dict(value=1), location=dict(value="entry")))])
        result = cache["project"](npc)
        row = result["draft"]["spellcasting"][0]
        self.assertEqual(row["slots"], [0, 4, 0])
        self.assertEqual(row["spells"], [dict(name="Tide", rank=1)])
        self.assertIn("Magic · slot capacity", result["omitted"])

    def test_standalone_ritual_dc(self):
        npc = self.monster()
        npc["system"]["spellcasting"] = {"rituals": {"dc": 35}}
        self.assertEqual(cache["project"](npc)["draft"]["spellcasting"],
                         [dict(name="Rituals", mode="ritual", dc=35, attack=0)])

    def test_defenses_and_movement_are_never_silently_unqualified(self):
        npc = self.monster()
        attr = npc["system"]["attributes"]
        attr["immunities"] = [dict(type="fire")]
        attr["resistances"] = [dict(type="cold", value=5, exceptions=[]), dict(type="physical", value=8, exceptions=["silver"])]
        attr["weaknesses"] = [dict(type="water", value=2), dict(type="void", value=3, doubleVs=["magic"])]
        attr["speed"]["otherSpeeds"] = [dict(type="swim", value=40)]
        npc["system"]["perception"]["senses"] = [dict(type="darkvision"), dict(type="scent", acuity="imprecise", range=60)]
        npc["system"]["skills"]["stealth"]["special"] = [
            dict(base=8, label="while swimming", predicate=["swimming"]), dict(base=9, label="")]
        row = cache["project"](npc)
        draft = row["draft"]
        self.assertEqual(draft["immunities"], [dict(name="fire")])
        self.assertEqual(draft["resistances"], [dict(name="cold", value=5)])
        self.assertEqual(draft["weaknesses"], [dict(name="water", value=2)])
        self.assertEqual(draft["speeds"], [dict(name="swim", value=40)])
        self.assertEqual(draft["senses"], [dict(name="darkvision", acuity="precise"),
                                           dict(name="scent", acuity="imprecise", range=60)])
        self.assertEqual(draft["skill_modifiers"], [dict(name="stealth", modifier=8, condition="while swimming")])
        self.assertEqual(row["omitted"], ["physical", "void", "stealth"])

    def test_archives_only_literal_mechanical_facts(self):
        npc = self.monster()
        npc["system"]["abilities"] = dict(str=dict(mod=4, sourceId="hidden"))
        npc["system"]["attributes"]["resistances"] = [dict(type="physical", value=3, exceptions=["silver"])]
        npc["items"][0]["system"]["range"] = {"increment": 30}
        source = {"key": "Unsupported", "predicate": [{"or":["wet", "cold"]}],
                  "flags": {"value":"hidden"}, "macro": "hidden", "text":"hidden", "constructor": "hidden",
                  "script": "hidden", "password":"hidden", "token":"hidden", "sourceId":"hidden",
                  "traits":["javascript:alert", "data:text", "https://example.test", "a"*40, "ABCD1234ABCD1234",
                            "@UUID[hidden]", "private prose", "6dd494a5-1111-2222-3333-123456789abc"]}
        item = dict(type="action", name="Guard", system=dict(actionType=dict(value="passive"), rules=[source]))
        npc["items"].append(item)
        row = cache["project"](npc)
        self.assertNotIn("resistances", row["draft"])
        self.assertNotIn("rules", row["draft"]["passives"][0])
        self.assertEqual(row["draft"]["range_increment"], 30)
        self.assertEqual(row["draft"]["preserved"], [
            dict(name="Harbour watch",kind="npc",data=dict(abilities=dict(str=dict(mod=4)))),
            dict(name="physical",kind="resistances",data=dict(type="physical",value=3,exceptions=["silver"])),
            dict(name="Guard",kind="action",data=dict(rules=[dict(key="Unsupported",predicate=[{"or":["wet","cold"]}])]))])
        self.assertEqual(cache["component"](item), ("passives", dict(name="Guard")))
        self.assertNotIn("hidden", json.dumps(row))

    def test_archive_is_bounded_and_added_after_active_components(self):
        self.assertIsNone(cache["inert"]({"traits":["slug"]*257}))
        self.assertIsNone(cache["inert"]({"value":1000001}))
        self.assertIsNone(cache["inert"]({"value": True}, depth=8))
        self.assertEqual(cache["inert"]({"value": False}, depth=7), {"value":False})
        npc = self.monster()
        npc["items"].extend(dict(type="weapon", name=f"Arm {i}", system=dict(quantity=1, traits=dict(value=["agile"] * 30)))
                            for i in range(200))
        row = cache["project"](npc)
        self.assertLess(len(json.dumps(row["draft"], separators=(",", ":")).encode()), 30000)
        self.assertEqual(len(row["draft"]["items"]), 200)
        self.assertLess(len(row["draft"]["preserved"]), 200)
        self.assertTrue(row["omitted"])

    def test_attack_ceiling_includes_primary(self):
        npc = self.monster()
        npc["items"].extend(dict(npc["items"][0], name=f"Blade {i}") for i in range(10))
        row = cache["project"](npc)
        self.assertEqual(len(row["draft"]["attacks"]), 9)
        self.assertEqual(row["omitted"], ["Blade 9"])
        self.assertEqual(row["draft"]["preserved"], [dict(name="Blade 9", kind="attack", data=dict(
            attack=10, damage=dict(dice="1d8", modifier=2), damage_type="slashing"))])

    def test_frequency_uses_maximum_and_not_remaining_uses(self):
        npc = self.monster()
        npc["items"].append(dict(type="action", name="Signal", system={"actionType":{"value":"reaction"},
                            "frequency":{"max":2,"value":1,"per":"PT10M"}}))
        action = cache["project"](npc)["draft"]["actions"][0]
        self.assertEqual(action["frequency"], {"max":2,"per":"10-minutes"})

    def test_repeated_components_are_bounded_and_omissions_are_named(self):
        npc = self.monster()
        npc["items"].extend(dict(type="effect", name=f"Storm {i}", system={}) for i in range(32))
        npc["system"]["skills"] = {f"Skill {i}": {"base": 2} for i in range(14)}
        npc["system"]["traits"]["value"] = [f"Trait {i}" for i in range(20)]
        row = cache["project"](npc)
        self.assertEqual(len(row["draft"]["skills"]), 14)
        self.assertEqual(len(row["draft"]["traits"]), 20)
        self.assertEqual(len(row["draft"]["effects"]), 32)
        self.assertNotIn("omitted", row)
        npc["items"].extend(dict(type="effect", name=f"Storm {i}", system={}) for i in range(32, 300))
        row = cache["project"](npc)
        self.assertEqual(len(row["draft"]["effects"]), 256)
        self.assertEqual(len(row["omitted"]), 16)
        self.assertIn("Storm 256", row["omitted"])

    def test_projection_separates_prose_and_edition_from_rights(self):
        npc=self.monster()
        pack=dict(name="sample")
        npc["system"]["details"].update(publicNotes="Fiction",publication=dict(title="Test",remaster=True))
        project=cache["projection"]
        self.assertIsNone(project(npc,pack,{},{}))
        npc["system"]["details"]["publication"]["license"]="OGL"
        plain=project(npc,pack,{},{})
        self.assertEqual(plain["license"],"OGL")
        self.assertNotIn("Fiction",json.dumps(plain))
        self.assertIn("Fiction",json.dumps(project(npc,pack,{},{},True)))

    def test_atomic_publication_and_manifest_ids(self):
        with tempfile.TemporaryDirectory() as tmp:
            root=Path(tmp)
            pack=root/"packs/pf2e/class-features"
            pack.mkdir(parents=True)
            (root/"system.pf2e.json").write_text(json.dumps(dict(id="pf2e",packs=[
                dict(name="classfeatures",path="packs/class-features")])))
            record=pack/"feature.json"
            record.write_text(json.dumps(dict(_id="abc",name="Fog Sense",type="feat",system={"level":{"value":1}})))
            self.assertFalse(cache["build"](root,"test")["entries"])
            source=json.loads(record.read_text())
            source["system"]["publication"]=dict(title="Test reference",license="ORC")
            record.write_text(json.dumps(source))
            self.assertFalse(cache["build"](root,"test")["entries"])
            reviewed=cache["build"](root,"test",inventory=True)["candidates"][0]
            grant=dict(publication="Test reference",license="ORC",attribution="Test book, PWQ fixture",ai=False,export=True,records=[reviewed["sha256"]])
            index=cache["build"](root,"test",[grant])
            self.assertIn("ORC License",index["sources"][index["entries"][0]["source"]]["notice"])
            ogl=dict(grant,license="OGL",attribution="OPEN GAME LICENSE Version 1.0a Open Game Content 15. COPYRIGHT NOTICE Synthetic")
            self.assertEqual(cache["approved"]([ogl],"test")[reviewed["sha256"]]["notice"],ogl["attribution"])
            with self.assertRaises(ValueError):
                cache["build"](root,"test",[ogl])
            source["name"]="Changed"
            record.write_text(json.dumps(source))
            changed=cache["build"](root,"test",[grant])
            self.assertFalse(changed["entries"])
            self.assertFalse(any(changed["choices"].values()))
            with self.assertRaises(ValueError):
                cache["approved"]([dict(grant,license="OGL")],"test")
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
