//! Dynamic child lists are keyed by stable editor handles, never display names.
use super::*;
use quill_design::pf2e_editor::COMPONENT_LIMIT;

impl Parts {
    fn child_kind(&self, owner: &str) -> Option<(&'static str, &'static str)> {
        if owner == "primary" && self.primary {
            return Some(("extra_damage", "damage_row"));
        }
        match self.rows.iter().find(|p| p.prefix == owner)?.section.key {
            "spellcasting" => Some(("spells", "spell")),
            "attacks" => Some(("extra_damage", "damage_row")),
            _ => None,
        }
    }
    pub(super) fn children(&self, owner: &str) -> &[String] {
        self.nested.get(owner).map_or(&[], Vec::as_slice)
    }
}
impl App {
    pub(super) fn child_seed(&mut self, owner: &str, v: &Value) {
        if let Some((property, kind)) = self.accounts.wizard.parts.child_kind(owner) {
            for child in arr(v, property) {
                self.child_add(owner, kind, child);
            }
        }
    }
    fn child_add(&mut self, owner: &str, kind: &str, v: &Value) {
        let parts = &mut self.accounts.wizard.parts;
        if parts.children(owner).len() >= COMPONENT_LIMIT {
            return;
        }
        let id = parts.prefix(kind);
        parts
            .nested
            .entry(owner.into())
            .or_default()
            .push(id.clone());
        self.wizard_seed(kind, &id, v);
    }
    pub(super) fn child_action(&mut self, op: &str, target: &str) {
        let (owner, id) = target.split_once(':').unwrap_or((target, ""));
        let parts = &mut self.accounts.wizard.parts;
        let Some((_, kind)) = parts.child_kind(owner) else {
            return;
        };
        if owner != "primary"
            && !parts
                .rows
                .iter()
                .any(|p| p.prefix == owner && Some(p.section.key) == parts.open)
        {
            return;
        }
        if op == "child" && id.is_empty() {
            self.child_add(owner, kind, &Value::Null);
        } else if op == "unchild"
            && let Some(list) = parts.nested.get_mut(owner)
        {
            list.retain(|v| v != id);
        }
    }
    pub(super) fn child_save(&self, owner: &str, row: &mut Value) -> Result<(), String> {
        let parts = &self.accounts.wizard.parts;
        if let Some((property, kind)) = parts.child_kind(owner)
            && !parts.children(owner).is_empty()
        {
            row[property] = Value::Array(
                parts
                    .children(owner)
                    .iter()
                    .map(|id| self.wizard_values(kind, id))
                    .collect::<Result<_, _>>()?,
            );
        }
        Ok(())
    }
    pub(super) fn child_form(&self, rows: &mut Vec<Node>, owner: &str) {
        let parts = &self.accounts.wizard.parts;
        let Some((_, kind)) = parts.child_kind(owner) else {
            return;
        };
        let children = parts.children(owner);
        let (title, add, remove) = if kind == "spell" {
            rows.push(caption("small","Enter slot counts separated by commas from rank 0. Use the exact spell name so the connector can find it in Foundry."));
            ("Spell", "Add spell", "Remove spell")
        } else {
            rows.push(caption(
                "small",
                "Set one range in feet for a ranged attack. Leave both blank for melee.",
            ));
            rows.push(caption("small","Leave “Only when” blank for automatic damage. The GM resolves conditional rolls manually."));
            (
                "Additional damage",
                "Add damage component",
                "Remove damage component",
            )
        };
        for (i, id) in children.iter().enumerate() {
            rows.push(row(vec![
                text("strong", format!("{title} {}", i + 1)),
                tool_icon(
                    remove,
                    format!("a:wizard-pf:unchild:{owner}:{id}"),
                    Glyph::Remove,
                ),
            ]));
            rows.push(self.wizard_grid(kind, id));
        }
        if children.len() < COMPONENT_LIMIT {
            rows.push(command(add, format!("a:wizard-pf:child:{owner}")).glyph(Glyph::Add.path()));
        }
    }
}
pub(super) fn strike_details(rows: &mut Vec<Node>, v: &Value) {
    if let Some(feet) = v["range_increment"].as_u64() {
        rows.push(text("small", format!("Ranged · {feet} ft increment")));
    } else if let Some(feet) = v["range_max"].as_u64() {
        rows.push(text("small", format!("Ranged · {feet} ft maximum")));
    }
    let traits = arr(v, "attack_traits")
        .iter()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    if !traits.is_empty() {
        rows.push(text("small", traits));
    }
    for (roll, category, condition) in std::iter::once((v, "damage_category", "damage_condition"))
        .chain(
            arr(v, "extra_damage")
                .iter()
                .map(|r| (r, "category", "condition")),
        )
    {
        let mut parts = Vec::new();
        if category == "category" {
            parts.push(format!(
                "+ {} {}",
                s(roll, "damage"),
                s(roll, "damage_type")
            ));
        }
        if !s(roll, category).is_empty() {
            parts.push(s(roll, category).to_string());
        }
        if !s(roll, condition).is_empty() {
            parts.push(format!("Manual · {}", s(roll, condition)));
        }
        if parts.is_empty() {
            continue;
        }
        let desc = parts.join(" · ");
        rows.push(text("small", desc));
    }
}
