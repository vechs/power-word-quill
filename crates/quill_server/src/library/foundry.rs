//! The public session envelope matches desktop recovery::EventDetails.
//! The server build has no GPUI, core, relay or world document dependency.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Event<'a> {
    kind: &'a str,
    total: Option<i32>,
    d20: Option<u8>,
    die_style: Option<Style>,
    #[serde(borrow)]
    dice: Option<Dice<'a>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Style {
    body: u32,
    edge: Option<u32>,
    label: Option<u32>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Dice<'a> {
    #[serde(borrow)]
    faces: Vec<Face<'a>>,
    keep: Option<&'a str>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Face<'a> {
    sides: u8,
    value: u8,
    state: &'a str,
}

impl Dice<'_> {
    fn valid(&self, d20: Option<u8>) -> bool {
        if !(2..=16).contains(&self.faces.len())
            || self.faces.iter().any(|die| {
                !(2..=20).contains(&die.sides)
                    || !(1..=die.sides).contains(&die.value)
                    || !matches!(die.state, "kept" | "dropped" | "rerolled")
                    || (d20.is_some() && die.sides != 20)
            })
        {
            return false;
        }
        let mut kept = self.faces.iter().filter(|die| die.state == "kept");
        let Some(first) = kept.next() else {
            return false;
        };
        if d20.is_some_and(|n| n != first.value || kept.next().is_some()) {
            return false;
        }
        let Some(keep) = self.keep else { return true };
        let Some(drop) = self.faces.iter().find(|die| die.state == "dropped") else {
            return false;
        };
        self.faces.len() == 2
            && d20.is_some()
            && match keep {
                "highest" => first.value >= drop.value,
                "lowest" => first.value <= drop.value,
                _ => false,
            }
    }
}

pub(super) fn validate(line: &Value) -> ApiResult<()> {
    let details = &line["event_details"];
    // A legacy event may have just a boolean marker or source.
    if details.is_null() {
        return Ok(());
    }
    if line["foundry"] != true
        || line["source"] != "Foundry"
        || details["dice"]["faces"]
            .as_array()
            .is_some_and(|faces| faces.len() > 16)
    {
        return Err(INVALID);
    }
    let event = Event::deserialize(details).map_err(|_| INVALID)?;
    if !matches!(
        event.kind,
        "chat"
            | "roll"
            | "attack"
            | "damage"
            | "spell"
            | "check"
            | "save"
            | "initiative"
            | "healing"
            | "action"
            | "hero_point"
            | "encounter_start"
            | "encounter_end"
            | "round"
            | "turn"
    ) || (event.total.is_none() && (event.d20.is_some() || event.dice.is_some()))
        || (event.total.is_some()
            && matches!(
                event.kind,
                "chat" | "encounter_start" | "encounter_end" | "round" | "turn"
            ))
        || event.d20.is_some_and(|n| !(1..=20).contains(&n))
        || event.dice.is_some_and(|dice| !dice.valid(event.d20))
        || event.die_style.is_some_and(|s| {
            event.d20.is_none()
                || [Some(s.body), s.edge, s.label]
                    .into_iter()
                    .flatten()
                    .any(|n| n > 0xffffff)
        })
    {
        return Err(INVALID);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_public_rolls_without_accepting_world_data() {
        let mut row = json!({"source":"Foundry","foundry":true,"event_details":{
            "kind":"check","total":43,"d20":13,"die_style":{"body":123456},
            "dice":{"keep":"highest","faces":[{"sides":20,"value":13,"state":"kept"},
                {"sides":20,"value":6,"state":"dropped"}]}
        }});
        assert!(validate(&row).is_ok());
        row["event_details"]["dice"]["keep"] = json!("lowest");
        assert!(validate(&row).is_err());
        for bad in [
            json!({"kind":"check","d20":21,"total":43}),
            json!({"kind":"chat","html":"private"}),
            json!({"kind":"roll","total":1,"d20":1,"die_style":{"body":16777216}}),
            json!({"kind":"roll","total":1,"d20":1,"die_style":{"body":7,"url":"private"}}),
            json!({"kind":"turn","token":"private"}),
        ] {
            row["event_details"] = bad;
            assert!(validate(&row).is_err());
        }
        assert!(validate(&json!({"foundry":true})).is_ok());
        assert!(validate(&json!({"event_details":{"kind":"chat"}})).is_err());
    }
}
