//! Typed NPCs. Primary attack can be absent, but never partially authored.
use super::{mechanics::*, *};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Monster {
    system: String,
    name: String,
    description: String,
    level: i32,
    hp: i32,
    ac: i32,
    fortitude: i32,
    reflex: i32,
    will: i32,
    perception: i32,
    speed: i32,
    #[serde(default, deserialize_with = "provided")]
    template_origin: Option<TemplateOrigin>,
    #[serde(default, deserialize_with = "provided")]
    strike: Option<String>,
    #[serde(default, deserialize_with = "provided")]
    attack: Option<i32>,
    #[serde(default, deserialize_with = "provided")]
    damage: Option<String>,
    #[serde(default, deserialize_with = "provided")]
    damage_type: Option<String>,
    #[serde(default)]
    adjustment: Adjustment,
    #[serde(default, deserialize_with = "nonempty")]
    actions: Vec<Action>,
    #[serde(default, deserialize_with = "nonempty")]
    traits: Vec<String>,
    #[serde(default, deserialize_with = "nonempty")]
    languages: Vec<String>,
    #[serde(default, deserialize_with = "nonempty")]
    skills: Vec<Skill>,
    #[serde(default, deserialize_with = "nonempty")]
    attacks: Vec<Attack>,
    #[serde(default, deserialize_with = "nonempty")]
    items: Vec<Feature>,
    #[serde(default, deserialize_with = "nonempty")]
    passives: Vec<Feature>,
    #[serde(default, deserialize_with = "nonempty")]
    effects: Vec<Feature>,
    #[serde(default, deserialize_with = "nonempty")]
    attack_traits: Vec<String>,
    #[serde(default, deserialize_with = "provided")]
    range_increment: Option<i32>,
    #[serde(default, deserialize_with = "provided")]
    range_max: Option<i32>,
    #[serde(default, deserialize_with = "nonempty")]
    extra_damage: Vec<ExtraDamage>,
    #[serde(default, deserialize_with = "provided")]
    damage_category: Option<String>,
    #[serde(default, deserialize_with = "provided")]
    damage_condition: Option<String>,
    #[serde(default, deserialize_with = "nonempty")]
    immunities: Vec<Immunity>,
    #[serde(default, deserialize_with = "nonempty")]
    resistances: Vec<Rating>,
    #[serde(default, deserialize_with = "nonempty")]
    weaknesses: Vec<Rating>,
    #[serde(default, deserialize_with = "nonempty")]
    speeds: Vec<Rating>,
    #[serde(default, deserialize_with = "nonempty")]
    senses: Vec<Sense>,
    #[serde(default, deserialize_with = "nonempty")]
    skill_modifiers: Vec<ConditionalSkill>,
    #[serde(default, deserialize_with = "nonempty")]
    spellcasting: Vec<Spellcasting>,
    #[serde(default, deserialize_with = "nonempty")]
    preserved: Vec<preservation::Preserved>,
}

// A hint for matching a compendium template inside the reviewing GM's client.
// No source document, URI, or executable expression crosses the wire.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TemplateOrigin {
    name: String,
    #[serde(default, deserialize_with = "provided")]
    publication: Option<String>,
    text: Vec<String>,
}

impl TemplateOrigin {
    fn valid(&self) -> bool {
        plain(&self.name, false)
            && self.publication.as_deref().is_none_or(|book| {
                !book.is_empty()
                    && book.trim() == book
                    && !book.contains('\n')
                    && book.chars().count() <= 200
                    && plain(book, true)
            })
            && self.text.len() <= 256
            && self.text.iter().all(|hash| {
                hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            })
    }
}

impl Monster {
    pub(super) fn validate(mut self, template: bool) -> ApiResult<Value> {
        match (self.strike, self.attack, self.damage, self.damage_type) {
            (None, None, None, None)
                if self.attack_traits.is_empty()
                    && self.range_increment.is_none()
                    && self.range_max.is_none()
                    && self.extra_damage.is_empty()
                    && self.damage_category.is_none()
                    && self.damage_condition.is_none() => {}
            (Some(name), Some(attack), Some(damage), Some(damage_type)) => {
                self.attacks.push(Attack {
                    name,
                    attack,
                    damage,
                    damage_type,
                    attack_traits: self.attack_traits,
                    range_increment: self.range_increment,
                    range_max: self.range_max,
                    extra_damage: self.extra_damage,
                    damage_category: self.damage_category,
                    damage_condition: self.damage_condition,
                })
            }
            _ => return Err(INVALID),
        }
        if self.system == "pf2e"
            && plain(&self.name, false)
            && self
                .template_origin
                .as_ref()
                .is_none_or(TemplateOrigin::valid)
            && prose(&self.description)
            && (-1..=25).contains(&self.level)
            && (1..=5000).contains(&self.hp)
            && (1..=80).contains(&self.ac)
            && (0..=200).contains(&self.speed)
            && [self.fortitude, self.reflex, self.will, self.perception]
                .into_iter()
                .all(|x| (-10..=60).contains(&x))
            && matches!(
                self.adjustment,
                Adjustment::Elite | Adjustment::Normal | Adjustment::Weak
            )
            && labels(&self.traits)
            && labels(&self.languages)
            && self.skills.iter().all(Skill::valid)
            && self.attacks.len() <= combat::ATTACK_LIMIT
            && self.attacks.iter().all(Attack::valid)
            && [&self.items, &self.passives, &self.effects]
                .into_iter()
                .flatten()
                .all(Feature::valid)
            && self.actions.iter().all(|a| a.valid(template))
            && self.immunities.iter().all(|i| plain(&i.name, false))
            && self
                .resistances
                .iter()
                .chain(&self.weaknesses)
                .all(|i| plain(&i.name, false) && (1..=999).contains(&i.value))
            && self.speeds.iter().all(|s| {
                matches!(s.name.as_str(), "fly" | "swim" | "climb" | "burrow")
                    && (1..=500).contains(&s.value)
            })
            && self.senses.iter().all(|s| {
                plain(&s.name, false)
                    && matches!(s.acuity.as_str(), "precise" | "imprecise" | "vague")
                    && s.range.is_none_or(|r| (1..=5000).contains(&r))
            })
            && self.skill_modifiers.iter().all(|s| {
                plain(&s.name, false)
                    && (-50..=100).contains(&s.modifier)
                    && detail(&s.condition, 160)
            })
            && self.spellcasting.iter().all(Spellcasting::valid)
            && self.preserved.iter().all(preservation::Preserved::valid)
        {
            Ok(Value::Null)
        } else {
            Err(INVALID)
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Immunity {
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rating {
    name: String,
    value: u16,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sense {
    name: String,
    acuity: String,
    #[serde(default, deserialize_with = "provided")]
    range: Option<u16>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConditionalSkill {
    name: String,
    modifier: i32,
    condition: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spellcasting {
    name: String,
    mode: String,
    #[serde(default, deserialize_with = "provided")]
    tradition: Option<String>,
    dc: u8,
    attack: i32,
    #[serde(default, deserialize_with = "nonempty")]
    slots: Vec<u8>,
    #[serde(default, deserialize_with = "nonempty")]
    spells: Vec<Spell>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spell {
    name: String,
    rank: u8,
    #[serde(default, deserialize_with = "provided")]
    uses: Option<u8>,
}

impl Spellcasting {
    fn valid(&self) -> bool {
        plain(&self.name, false)
            && matches!(
                self.mode.as_str(),
                "prepared" | "spontaneous" | "innate" | "focus" | "ritual"
            )
            && self
                .tradition
                .as_deref()
                .map_or(self.mode == "ritual", |s| {
                    matches!(s, "arcane" | "divine" | "occult" | "primal")
                })
            && self.dc <= 100
            && (-10..=60).contains(&self.attack)
            && self.slots.len() <= 11
            && self.slots.iter().all(|n| *n <= 99)
            && self.spells.iter().all(|spell| {
                plain(&spell.name, false)
                    && spell.rank <= 10
                    && spell.uses.is_none_or(|uses| (1..=100).contains(&uses))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn npc() -> Value {
        json!({"system":"pf2e","kind":"monster","name":"Sentinel","description":"",
               "level":2,"hp":24,"ac":18,"fortitude":6,"reflex":5,"will":8,
               "perception":6,"speed":0})
    }

    #[test]
    fn template_origin_only_carries_bounded_names_and_text_digests() {
        let mut draft = npc();
        let field = "template_origin";
        draft[field] = json!({"name":"Wave", "text":[]});
        assert!(validate(&draft).is_ok());
        let full =
            json!({"name":"Wave", "publication":"W".repeat(200), "text":vec!["b".repeat(64);256]});
        draft[field] = full.clone();
        assert!(validate(&draft).is_ok());
        for (key, bad) in [
            ("name", json!("")),
            ("name", json!("@UUID[invalid]")),
            ("publication", Value::Null),
            ("publication", json!("W".repeat(201))),
            ("publication", json!("a\nb")),
            ("text", json!(["A".repeat(64)])),
            ("text", json!(["0".repeat(63)])),
            ("text", json!(vec!["a".repeat(64); 257])),
            ("uuid", json!("Actor.unexpected")),
        ] {
            draft[field] = full.clone();
            draft[field][key] = bad;
            assert!(validate(&draft).is_err(), "{key}");
        }
        for invalid in [Value::Null, json!({"name":"Rose"}), json!({"text":[]})] {
            draft[field] = invalid;
            assert!(validate(&draft).is_err());
        }
    }

    #[test]
    fn no_strike_is_valid_and_the_primary_counts_towards_ten() {
        let mut draft = npc();
        assert!(validate(&draft).is_ok());
        for (field, value) in [
            ("strike", json!("Beak")),
            ("range_max", json!(30)),
            ("attack", json!(4)),
            ("damage", json!(null)),
            ("damage_category", json!("splash")),
            ("damage_condition", json!("Only at dusk")),
            ("attack_traits", json!(["agile"])),
        ] {
            let mut invalid = draft.clone();
            invalid[field] = value;
            assert!(validate(&invalid).is_err());
        }
        let attack = json!({"name":"Beak","attack":5,"damage":"2d6-2","damage_type":"piercing",
            "attack_traits":["agile"],"damage_category":"precision","damage_condition":"Against prey",
            "extra_damage":[{"damage":"3","damage_type":"bleed","category":"persistent","condition":"On a critical hit"}]});
        for t in DAMAGE_TYPES {
            let mut row = attack.clone();
            row["damage_type"] = json!(t);
            assert!(valid_attack(&row));
        }
        for (field, value) in [
            ("damage_type", json!("all")),
            ("attack_traits", json!(["agile:bad"])),
            ("damage_category", json!("energy")),
            ("damage_condition", json!("a".repeat(161))),
            (
                "extra_damage",
                json!([{"damage":"1d6","damage_type":"cold","condition":""}]),
            ),
        ] {
            let mut bad = attack.clone();
            bad[field] = value;
            assert!(!valid_attack(&bad));
        }
        draft["attacks"] = json!(vec![&attack; 10]);
        assert!(validate(&draft).is_ok());
        for (key, value) in attack.as_object().expect("attack") {
            draft[if key == "name" { "strike" } else { key }] = value.clone();
        }
        assert!(validate(&draft).is_err());
        draft["attacks"] = json!(vec![&attack; 9]);
        assert!(validate(&draft).is_ok());
    }

    #[test]
    fn range_is_optional_but_never_ambiguous_on_either_attack_shape() {
        let mut draft = npc();
        let mut beam =
            json!({"name":"Beam","attack":9,"damage":"1d8","damage_type":"fire","range_max":40});
        for (key, value) in beam.as_object().expect("attack") {
            draft[if key == "name" { "strike" } else { key }] = value.clone();
        }
        draft["attacks"] = json!([beam]);
        assert!(validate(&draft).is_ok());
        for v in [
            json!(60),
            json!(0),
            json!(null),
            json!(-1),
            json!(10001),
            json!("60"),
        ] {
            draft["range_increment"] = v.clone();
            beam["range_increment"] = v;
            assert!(validate(&draft).is_err());
            assert!(!valid_attack(&beam));
        }
        beam.as_object_mut().expect("attack").remove("range_max");
        beam["range_increment"] = json!(60);
        assert!(valid_attack(&beam));
        for v in [json!(0), json!(null), json!(-1), json!(10001), json!("60")] {
            beam["range_increment"] = v;
            assert!(!valid_attack(&beam));
        }
    }

    #[test]
    fn fields_and_groups_are_bounded_and_validated_individually() {
        let mut draft = npc();
        let action = json!({"name":"Flash","cost":"reaction","trigger":"An ally falls.","requirements":"In dim light.","frequency":{"max":1,"per":"10-minutes"},"description":"Flash."});
        draft["actions"] = json!(vec![action; 17]);
        draft["traits"] = json!(vec!["beast"; 256]);
        draft["speeds"] = json!([{"name":"climb","value":40}]);
        draft["immunities"] = json!([{"name":"fire"}]);
        draft["weaknesses"] = json!([{"name":"cold","value":4}]);
        draft["resistances"] = json!([{"name":"bleed","value":10}]);
        draft["senses"] = json!([{"name":"scent","acuity":"imprecise","range":30}]);
        draft["skill_modifiers"] =
            json!([{"name":"stealth","modifier":25,"condition":"In dim light"}]);
        draft["spellcasting"] = json!([{"name":"Rites","mode":"ritual","dc":0,"attack":0}]);
        for mode in ["prepared", "spontaneous", "innate", "focus"] {
            draft["spellcasting"].as_array_mut().expect("list").push(json!({"name":"Storm","mode":mode,"tradition":"primal","dc":20,"attack":8,"slots":[0,2,3],"spells":[{"name":"Light","rank":0,"uses":1}]}));
        }
        assert!(validate(&draft).is_ok());
        for (field, value) in [
            ("/actions/16/frequency/per", json!("forever")),
            ("/actions/0/requirements", json!("@Check[Will]")),
            ("/traits", json!(vec!["beast"; 257])),
            ("/speeds/0/value", json!(501)),
            ("/immunities/0/name", json!("")),
            ("/weaknesses/0/value", json!(0)),
            ("/resistances/0/value", json!(1000)),
            ("/senses/0/range", json!(null)),
            ("/skill_modifiers/0/condition", json!("<script>")),
            ("/spellcasting/0/mode", json!("prepared")),
            ("/spellcasting/1/spells/0/rank", json!(11)),
            ("/spellcasting/2/spells/0/uses", json!(0)),
            ("/spellcasting/3/slots", json!(vec![0; 12])),
            ("/spellcasting/4/tradition", json!("other")),
        ] {
            let mut invalid = draft.clone();
            *invalid.pointer_mut(field).expect("field") = value;
            assert!(validate(&invalid).is_err(), "{field}");
        }
    }

    #[test]
    fn profile_rules_preserve_only_exact_native_automation() {
        let rows = json!([
            {"key":"Aura","slug":"frightful-presence","radius":60,"traits":["emotion","fear","mental"]},
            {"key":"AdjustDegreeOfSuccess","selector":"reflex","adjustment":{"all":"one-degree-better"}},
            {"key":"ActiveEffectLike","mode":"override","path":"system.attributes.hp.negativeHealing","value":true},
            {"key":"Resistance","type":"physical","value":15,"exceptions":[{"definition":["item:magical","damage:type:bludgeoning"],"label":"PF2E.IWR.Custom.MagicalBludgeoning"}]},
            {"key":"RollOption","domain":"all","option":"self:warded"}
        ]);
        assert!(validate_rules(&rows));
        for (field, value) in [
            ("/0/radius", json!(241)),
            ("/0/traits", json!(["mental"])),
            ("/1/selector", json!("ac")),
            (
                "/1/adjustment",
                json!({"all":"one-degree-better","success":"to-critical-success"}),
            ),
            ("/2/path", json!("system.attributes.hp.max")),
            ("/2/value", json!(false)),
            ("/3/value", json!("@actor.level")),
            ("/3/exceptions/0/definition", json!(["item:magical"])),
        ] {
            let mut invalid = rows.clone();
            *invalid.pointer_mut(field).expect("field") = value;
            assert!(!validate_rules(&invalid), "{field}");
        }
        for index in 0..4 {
            let mut conditional = rows.clone();
            conditional[index]["predicate"] = json!(["self:warded"]);
            assert!(!validate_rules(&conditional));
        }
        assert!(!validate_rules(
            &json!([{"key":"Resistance","type":"physical","value":15}])
        ));
    }

    #[test]
    fn restricted_rules_accept_literals_and_reject_unsupported_predicates_atomically() {
        let mut rows = json!([
            {"key":"FlatModifier","selector":"strike-attack-roll","type":"status","value":"@actor.level","predicate":["self:trait:fire"]},
            {"key":"RollOption","domain":"attack-roll","option":"self:trait:fire"},
            {"key":"DamageDice","selector":"strike-damage","diceNumber":2,"dieSize":"d6","damageType":"spirit"},
            {"key":"Resistance","type":"sonic","value":"@actor.level"}
        ]);
        assert!(validate_rules(&rows));
        for (field, value) in [
            ("/0/value", json!("@actor.level+1")),
            ("/0/predicate", json!([{"not":"hasted"}])),
            ("/0/predicate", json!(vec!["hasted"; 17])),
            ("/1/option", json!(":")),
            ("/2/dieSize", json!("d20")),
            ("/3/type", json!("untyped")),
        ] {
            let mut invalid = rows.clone();
            *invalid.pointer_mut(field).expect("field") = value;
            assert!(!validate_rules(&invalid), "{field}");
        }
        rows[0]["script"] = json!("x");
        assert!(!validate_rules(&rows));
        assert!(validate_rules(&json!(vec![&rows[1]; 32])));
        assert!(!validate_rules(&json!(vec![&rows[1]; 33])));
    }
}
