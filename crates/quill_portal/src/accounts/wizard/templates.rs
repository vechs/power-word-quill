//! Read-only pack search and component selection. Only an explicit save in
//! the ordinary editor creates a new campaign entry.
use super::*;
use quill_design::{Glyph, pf2e_editor::sections};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Selection {
    query: String,
    kind: String,
    pub(super) remaster: bool,
    pub(super) selected: Option<usize>,
    excluded: BTreeSet<(&'static str, usize)>,
}

pub(super) fn source(t: &Value) -> String {
    let source = t["publication"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| s(t, "pack"));
    match t["remaster"].as_bool() {
        Some(true) => format!("{source} · Remaster"),
        Some(false) => format!("{source} · Legacy"),
        None => source.to_owned(),
    }
}
// No document IDs, raw HTML or copies of original descriptions travel with
// a draft. The connector uses these digests only to recognise unedited text.
// Name changes to the Actor itself should not break its source association.
fn origin(t: &Value, draft: &Value) -> Value {
    let mut value = json!({"name":draft["name"],"text":[]});
    let book = s(t, "publication");
    if !book.is_empty() && book.chars().count() <= 200 {
        value["publication"] = json!(book);
    }
    let max = 30_000_usize.saturating_sub(draft.to_string().len() + value.to_string().len() + 32);
    let limit = (max / 67).min(256);
    let mut hashes = Vec::new();
    for (group, part) in std::iter::once(("monster", draft)).chain(
        ["actions", "passives", "items", "effects"]
            .into_iter()
            .flat_map(|group| arr(draft, group).iter().map(move |part| (group, part))),
    ) {
        if hashes.len() >= limit {
            break;
        }
        let name = if group == "monster" {
            ""
        } else {
            s(part, "name").trim()
        };
        let description = s(part, "description").trim();
        if !description.is_empty() {
            let key = json!([group, name, description]).to_string();
            hashes.push(digest_hex(&key));
        }
    }
    // A passive may consist solely of a native link without a printable
    // label. Only mark blanks on an explicitly opted-in live pack read.
    // Keep this lower priority than the digests of visible descriptions.
    if shared_descriptions(t) {
        for part in arr(draft, "passives") {
            if hashes.len() >= limit {
                break;
            }
            if part["description"] == "" {
                let key = json!(["passives", s(part, "name").trim(), ""]).to_string();
                hashes.push(digest_hex(&key));
            }
        }
    }
    value["text"] = json!(hashes);
    value
}

fn shared_descriptions(template: &Value) -> bool {
    template["handle"].is_u64() && template["public_descriptions"] == true
}

// Some legacy indexes and incomplete source entries have no action text.
// Keep the option to exclude only those actions without discarding their peers.
fn blank_actions(draft: &Value) -> impl Iterator<Item = usize> + '_ {
    arr(draft, "actions")
        .iter()
        .enumerate()
        .filter_map(|(i, action)| s(action, "description").trim().is_empty().then_some(i))
}

impl App {
    fn current_results(&self) -> bool {
        let w = &self.accounts.wizard;
        w.templates.is_object()
            && w.pack.kind == self.get("wizard-pack-kind")
            && w.pack.query == self.get("wizard-q").trim()
    }

    fn search_templates(&mut self, page: u64) {
        let kind = self.get("wizard-pack-kind").to_owned();
        let query = self.get("wizard-q").trim().to_owned();
        if !matches!(
            kind.as_str(),
            "item" | "monster" | "encounter" | "reference"
        ) || page >= 2000
        {
            return;
        }
        if query.chars().count() > 80 || query.len() > 150 {
            self.notice = "Use a shorter template name.".into();
            return;
        }
        let mut path = format!("/templates?kind={kind}&q={}", pack_query(&query));
        let remaster = kind == "monster" && self.accounts.wizard.pack.remaster;
        if remaster {
            path.push_str("&remaster=true");
        }
        if page != 0 {
            use std::fmt::Write;
            write!(path, "&page={page}").expect("write to string");
        }
        let w = &mut self.accounts.wizard;
        w.pack = Selection {
            query,
            kind,
            remaster,
            ..Selection::default()
        };
        w.templates = Value::Null;
        if w.foundry() {
            if w.pack.kind == "encounter" {
                self.notice = "Create an encounter and choose its monsters from Foundry.".into();
                return;
            }
            let query = json!({"op":"search","kind":w.pack.kind,"component":"","page":page,"q":w.pack.query,"remaster":remaster});
            self.catalogue(catalogue::Job::Templates, query);
            return;
        }
        self.wizard_request("a:wizard-find", "GET", &path, Value::Null);
    }

    pub(super) fn template_action(&mut self, action: &str) {
        let w = &self.accounts.wizard;
        if action == "a:wizard-remaster"
            && w.pack.selected.is_none()
            && self.get("wizard-pack-kind") == "monster"
        {
            let flag = !w.pack.remaster;
            self.accounts.wizard.pack.remaster = flag;
            self.accounts.wizard.templates = Value::Null;
            self.search_templates(0);
            return;
        }
        if w.pack.selected.is_none() && action == "a:wizard-find" {
            self.search_templates(0);
            return;
        }
        if !self.current_results() {
            return;
        }
        let templates = arr(&w.templates, "templates");
        if let Some(index) = w.pack.selected {
            let Some(t) = templates.get(index) else {
                return;
            };
            let draft = &t["draft"];
            if action == "a:wizard-results" {
                if t["handle"].is_u64() {
                    self.accounts.wizard.templates["templates"][index]["draft"] = Value::Null;
                }
                let pack = &mut self.accounts.wizard.pack;
                pack.selected = None;
                pack.excluded.clear();
            } else if action == "a:wizard-skip-blank-actions" {
                let missing = blank_actions(draft)
                    .map(|i| ("actions", i))
                    .collect::<Vec<_>>();
                self.accounts.wizard.pack.excluded.extend(missing);
            } else if action == "a:wizard-use-template" && t["handle"].is_u64() {
                let q = json!({"op":"verify","version":t["version"],"handle":t["handle"]});
                self.catalogue(catalogue::Job::UseTemplate, q);
            } else if matches!(
                action,
                "a:wizard-use-template" | "a:wizard-verified-template"
            ) {
                let mut copy = draft.clone();
                for section in sections("monster") {
                    let Some(parts) = copy[section.key].as_array() else {
                        continue;
                    };
                    let kept = parts
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| !w.pack.excluded.contains(&(section.key, *i)))
                        .map(|(_, v)| v.clone())
                        .collect::<Vec<_>>();
                    if kept.is_empty() {
                        if let Some(obj) = copy.as_object_mut() {
                            obj.remove(section.key);
                        }
                    } else {
                        copy[section.key] = Value::Array(kept);
                    }
                }
                if copy["system"] == "pf2e"
                    && copy["kind"] == "monster"
                    && w.data["wizard_template_origin"] == true
                {
                    copy["template_origin"] = origin(t, &copy);
                }
                let missing_text = blank_actions(&copy).next().is_some();
                let sources = Wizard::provenance(t);
                self.accounts.wizard.selected = None;
                self.library_edit("monster", &copy);
                self.accounts.wizard.remember(sources);
                if missing_text {
                    self.pf_action("open:actions");
                }
            } else if let Some((key, i)) = action
                .strip_prefix("a:wizard-keep:")
                .and_then(|s| s.split_once(':'))
                && let Some(section) = sections("monster").iter().find(|s| s.key == key)
                && let Ok(i) = i.parse::<usize>()
                && i < arr(draft, key).len()
            {
                let excluded = &mut self.accounts.wizard.pack.excluded;
                if !excluded.remove(&(section.key, i)) {
                    excluded.insert((section.key, i));
                }
            }
            return;
        }
        let page = w.templates["page"].as_u64().unwrap_or_default();
        match action {
            "a:wizard-next" if w.templates["more"] == true && page < 1999 => {
                self.search_templates(page + 1)
            }
            "a:wizard-prev" if page > 0 => self.search_templates(page - 1),
            a => {
                let Some(index) = a
                    .strip_prefix("a:wizard-template:")
                    .and_then(|v| v.parse::<usize>().ok())
                else {
                    return;
                };
                let Some(t) = templates.get(index) else {
                    return;
                };
                if t["handle"].is_u64() && t["draft"].is_null() {
                    let query = json!({"op":"read","handle":t["handle"],"version":t["version"]});
                    self.catalogue(catalogue::Job::Template(index), query);
                    return;
                }
                let draft = &t["draft"];
                if draft["system"] != "pf2e" || draft["kind"] != w.pack.kind {
                    return;
                }
                if w.pack.kind == "monster" {
                    self.accounts.wizard.pack.selected = Some(index);
                } else if matches!(w.pack.kind.as_str(), "item" | "encounter") {
                    let draft = draft.clone();
                    let sources = Wizard::provenance(t);
                    self.accounts.wizard.selected = None;
                    self.library_edit(s(&draft, "kind"), &draft);
                    self.accounts.wizard.remember(sources);
                }
            }
        }
    }

    pub(super) fn template_panel(&self, rows: &mut Vec<Node>) {
        let w = &self.accounts.wizard;
        let entries = arr(&w.templates, "templates");
        if let Some(t) = w.pack.selected.and_then(|i| entries.get(i)) {
            let draft = &t["draft"];
            rows.push(command("Back to results", "a:wizard-results").glyph(Glyph::Back.path()));
            let mut picker = vec![
                text("h3", s(t, "title")),
                text("small", source(t)),
                caption(
                    "small",
                    "Choose components to copy. You can edit the base statistics and attacks afterwards.",
                ),
            ];
            // Show a bounded preview, but pass the complete original to wizard_edit.
            let description = s(draft, "description").trim();
            if !description.is_empty() {
                let mut chars = description.chars();
                let mut preview = chars.by_ref().take(200).collect::<String>();
                if chars.next().is_some() {
                    preview.push('…');
                }
                picker.push(text("p", preview).class("foundry-body"));
            }
            let omitted = arr(t, "omitted")
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>();
            if !omitted.is_empty() {
                picker.push(caption("strong", "Missing or partial mechanics"));
                picker.push(text("p", omitted.join(" · ")));
            }
            if shared_descriptions(t)
                && arr(draft, "passives").iter().enumerate().any(|(i, part)| {
                    part["description"] == "" && !w.pack.excluded.contains(&("passives", i))
                })
            {
                picker.push(caption(
                    "small",
                    "Some passives have no visible text. Check their original descriptions in Foundry before approving export.",
                ));
            }
            let missing = blank_actions(draft)
                .filter(|i| !w.pack.excluded.contains(&("actions", *i)))
                .count();
            if missing > 0 {
                picker.push(text(
                    "strong",
                    format!("Action descriptions needed · {missing}"),
                ));
                picker.push(caption("small", "Some actions have no description. Add the missing text after copying, or skip those actions and their rules."));
                picker.push(command(
                    "Skip undescribed actions",
                    "a:wizard-skip-blank-actions",
                ));
            }
            for section in sections("monster") {
                let parts = arr(draft, section.key);
                if parts.is_empty() {
                    continue;
                }
                picker.push(caption("strong", section.label));
                picker.push(row(parts
                    .iter()
                    .enumerate()
                    .map(|(i, part)| {
                        let name = part.as_str().unwrap_or_else(|| s(part, "name"));
                        let keep = !w.pack.excluded.contains(&(section.key, i));
                        let label = if section.key == "spellcasting" {
                            self.casting_label(name, arr(part, "spells").len())
                        } else {
                            name.to_owned()
                        };
                        button(label, format!("a:wizard-keep:{}:{i}", section.key))
                            .checked(keep)
                            .class("template-component")
                            .glyph(if keep { Glyph::Check } else { Glyph::Add }.path())
                    })
                    .collect()));
            }
            picker.push(primary("Use as template", "a:wizard-use-template"));
            rows.push(group("wizard-template-pick", picker));
            return;
        }
        rows.push(command("Back to library", "a:wizard-back").glyph(Glyph::Back.path()));
        rows.push(labelled(
            "Type",
            select(
                "wizard-pack-kind",
                self.get("wizard-pack-kind"),
                if w.foundry() {
                    options(&["monster", "item", "reference"])
                } else {
                    options(&["monster", "item", "encounter", "reference"])
                },
            ),
        ));
        rows.push(labelled(
            "Template name",
            field("textinput", "wizard-q", self.get("wizard-q")),
        ));
        let mut controls = vec![primary("Search packs", "a:wizard-find")];
        if self.get("wizard-pack-kind") == "monster" {
            controls.push(
                command("Remaster Only", "a:wizard-remaster")
                    .class("template-component")
                    .checked(w.pack.remaster)
                    .glyph(
                        if w.pack.remaster {
                            Glyph::Check
                        } else {
                            Glyph::Checklist
                        }
                        .path(),
                    ),
            );
        }
        rows.push(row(controls));
        if !self.current_results() {
            return;
        }
        if entries.is_empty() {
            rows.push(caption("p", "No templates found."));
        }
        let page = w.templates["page"].as_u64().unwrap_or_default();
        if page > 0 || w.templates["more"] == true {
            rows.push(row(vec![
                command("Previous page", "a:wizard-prev")
                    .glyph(Glyph::Previous.path())
                    .disabled(page == 0),
                text("strong", (page.saturating_add(1)).to_string()),
                command("Next page", "a:wizard-next")
                    .glyph(Glyph::Next.path())
                    .disabled(w.templates["more"] != true),
            ]));
        }
        for (i, t) in entries.iter().take(20).enumerate() {
            if let Some(summary) = t["summary"].as_str() {
                rows.push(group(
                    "card",
                    vec![
                        text("small", s(t, "pack")),
                        text("strong", s(t, "title")),
                        text("p", summary).class("foundry-body"),
                    ],
                ));
            } else {
                rows.push(
                    button(
                        format!("{} · {}", s(t, "title"), source(t)),
                        format!("a:wizard-template:{i}"),
                    )
                    .class("foundry-entry"),
                );
            }
        }
    }
}
