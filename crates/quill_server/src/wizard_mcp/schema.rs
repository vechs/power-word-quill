//! Model-facing subset of the v14 editor. Archive metadata has no input
//! schema. Reuse the server's limits, domains and selectors at discovery.
use super::tools::{list, number, object};
use super::*;
use wizard::pf2e::mechanics::{
    CATEGORIES, DAMAGE_TYPES, DOMAINS, MAX_COMPONENTS, MAX_RULES, MAX_STRIKE_FEET, PERIODS,
    SELECTORS, rule_profile_examples,
};

pub(super) fn rules() -> Value {
    let slug = json!({"type":"string","pattern":"^[a-z0-9][a-z0-9:_-]{0,79}$"});
    let value = |range: Value| json!({"oneOf":[range,{"const":"@actor.level"}]});
    let mut modifier = number(-20, 20);
    modifier["not"] = json!({"const":0});
    let mut variants = vec![
        object(
            json!({"key":{"const":"FlatModifier"},"selector":{"enum":SELECTORS},
            "type":{"enum":["status","circumstance","item","untyped"]},"value":value(modifier)}),
        ),
        object(
            json!({"key":{"enum":["Resistance","Weakness"]},"type":{"enum":DAMAGE_TYPES,"not":{"const":"untyped"}},
            "value":value(number(1,50))}),
        ),
        object(json!({"key":{"const":"RollOption"},"domain":{"enum":DOMAINS},"option":slug})),
        object(
            json!({"key":{"const":"DamageDice"},"selector":{"enum":["damage","strike-damage"]},
            "diceNumber":number(1,20),"dieSize":{"enum":["d4","d6","d8","d10","d12"]},"damageType":{"enum":DAMAGE_TYPES}}),
        ),
    ];
    for variant in &mut variants {
        variant["properties"]["predicate"] = list(slug.clone(), 16);
    }
    // Profiles cannot inherit a predicate. Keep nested values exact, including
    // the resistance exception and the one permitted ActiveEffectLike path.
    variants.extend(rule_profile_examples().map(|mut example| {
        for (key, value) in example.as_object_mut().expect("profile object") {
            *value = match key.as_str() {
                "radius" => number(1, 240),
                "selector" => json!({"enum":["fortitude","reflex","will"]}),
                "value" if value.is_u64() => number(1, 50),
                _ => json!({"const":value}),
            };
        }
        object(example)
    }));
    list(json!({"oneOf":variants}), MAX_RULES)
}

fn text(max: usize) -> Value {
    json!({"type":"string","minLength":1,"maxLength":max})
}

fn component(fields: Value) -> Value {
    list(object(fields), MAX_COMPONENTS)
}

fn attacks(schema: &mut Value, label: &Value) {
    // The legacy primary strike is optional, but has the same mechanics as a
    // named attack and shares its overall count limit.
    let roll = json!({"type":"string","pattern":"^([1-9][0-9]{0,2}|([1-9]|[1-4][0-9]|50)d(4|6|8|10|12)([+-](0|[1-9][0-9]?|100))?)$"});
    let mut extra = object(json!({"damage":roll,"damage_type":{"enum":DAMAGE_TYPES}}));
    extra["properties"]["category"] = json!({"enum":CATEGORIES});
    extra["properties"]["condition"] = text(160);
    let mut attack = object(
        json!({"name":label,"attack":number(-10,60),"damage":roll,"damage_type":{"enum":DAMAGE_TYPES}}),
    );
    let fields = &mut attack["properties"];
    fields["damage_category"] = json!({"enum":CATEGORIES});
    fields["damage_condition"] = text(160);
    fields["attack_traits"] = list(
        json!({"type":"string","pattern":"^[a-z0-9][a-z0-9_-]{0,79}$"}),
        MAX_COMPONENTS,
    );
    fields["extra_damage"] = list(extra, MAX_COMPONENTS);
    for key in ["range_increment", "range_max"] {
        fields[key] = number(1, MAX_STRIKE_FEET);
        fields[key]["description"] = json!(
            "Feet. Supply either an increment or a fixed maximum for ranged attacks. Omit both for melee."
        );
    }
    let mut absent = json!({});
    for (field, definition) in fields.as_object().expect("attack object") {
        let key = if field == "name" { "strike" } else { field };
        schema["properties"][key] = definition.clone();
        absent[key] = json!(false);
    }
    attack["not"] = json!({"required":["range_increment","range_max"]});
    schema["not"] = attack["not"].clone();
    schema["properties"]["attacks"] = list(attack, 10);
    schema["if"] = json!({"required":["strike"]});
    schema["then"] = json!({"required":["attack","damage","damage_type"],"properties":{"attacks":{"maxItems":9}}});
    schema["else"] = json!({"properties":absent});
}

fn spellcasting(label: &Value) -> Value {
    let mut spell = object(json!({"name":label,"rank":number(0,10)}));
    spell["properties"]["uses"] = number(1, 100);
    let mut group = object(
        json!({"name":label,"mode":{"enum":["prepared","spontaneous","innate","focus","ritual"]},
        "dc":number(0,100),"attack":number(-10,60)}),
    );
    group["properties"]["tradition"] = json!({"enum":["arcane","divine","occult","primal"]});
    group["if"] = json!({"properties":{"mode":{"const":"ritual"}}});
    group["else"] = json!({"required":["tradition"]});
    group["properties"]["slots"] = list(number(0, 99), 11);
    group["properties"]["slots"]["description"] = json!("Slots by rank, beginning at rank 0.");
    group["properties"]["spells"] = list(spell, MAX_COMPONENTS);
    group["properties"]["spells"]["description"] =
        json!("Spell names only. Do not assume the spell has been resolved in the world.");
    list(group, MAX_COMPONENTS)
}

pub(super) fn components(kind: &str, schema: &mut Value, label: &Value) {
    if kind == "encounter" {
        return;
    }
    schema["properties"]["traits"] = list(label.clone(), MAX_COMPONENTS);
    if kind == "item" {
        schema["properties"]["item_type"] = json!({"enum":["equipment","treasure"]});
        schema["properties"]["rules"] = rules();
        return;
    }
    attacks(schema, label);
    let props = &mut schema["properties"];
    props["adjustment"] = json!({"enum":["weak","normal","elite"]});
    props["languages"] = list(label.clone(), MAX_COMPONENTS);
    props["skills"] = list(
        json!({"oneOf":[
            object(json!({"name":label,"modifier":number(-10,60)})),
            object(json!({"kind":{"const":"lore"},"name":text(160),"modifier":number(-10,200)}))
        ]}),
        MAX_COMPONENTS,
    );
    props["skill_modifiers"] =
        component(json!({"name":label,"modifier":number(-50,100),"condition":text(160)}));
    props["immunities"] = component(json!({"name":label}));
    for key in ["resistances", "weaknesses"] {
        props[key] = component(json!({"name":label,"value":number(1,999)}));
    }
    props["speeds"] =
        component(json!({"name":{"enum":["fly","swim","climb","burrow"]},"value":number(1,500)}));
    let mut sense = object(json!({"name":label,"acuity":{"enum":["precise","imprecise","vague"]}}));
    sense["properties"]["range"] = number(1, 5000);
    props["senses"] = list(sense, MAX_COMPONENTS);
    props["spellcasting"] = spellcasting(label);
    for key in ["actions", "items", "passives", "effects"] {
        let mut fields = json!({"name":label,"description":{"type":"string","maxLength":500}});
        if key == "actions" {
            fields["cost"] = json!({"enum":[0,1,2,3,"reaction"],"description":"0 is free. Supply the trigger for a reaction when known."});
            fields["description"] = text(500);
        }
        let mut entry = object(fields);
        if key == "actions" {
            entry["properties"]["trigger"] = text(500);
            entry["properties"]["requirements"] = text(500);
            entry["properties"]["frequency"] =
                object(json!({"max":number(1,100),"per":{"enum":PERIODS}}));
        }
        // One local definition per tool avoids repeating a full rules catalogue
        // in the four independently editable component lists.
        entry["properties"]["rules"] = json!({"$ref":"#/$defs/rules"});
        props[key] = list(entry, MAX_COMPONENTS);
    }
}
