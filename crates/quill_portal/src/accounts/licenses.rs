//! Public, build-specific notices. Fetch only when requested, never via the account API.
use super::*;

#[derive(serde::Deserialize)]
pub(super) struct License {
    name: String,
    license: String,
    role: String,
    text: String,
}

impl App {
    pub(super) fn license_action(&mut self, action: &str, value: &str) -> bool {
        if action == "a:licenses" && self.modal.is_empty() {
            // This overlay must not discard the underlying Preferences draft.
            self.accounts.menu = false;
            self.modal = "a:licenses".into();
            self.effect(json!({"kind":"licenses"}));
            return true;
        }
        if self.modal != "a:licenses" {
            return action == "a:license-data";
        }
        match action {
            "a:license-data" => {
                self.accounts.licenses = Some(serde_json::from_str(value).unwrap_or_default());
            }
            "a:escape" => {
                self.clear_licenses();
                self.modal.clear();
            }
            _ => {
                let Some(index) = action.strip_prefix("a:notice:") else {
                    return false;
                };
                let next = if self.get("license-open") == index {
                    ""
                } else {
                    index
                };
                self.set("license-open", next);
            }
        }
        true
    }

    pub(crate) fn clear_licenses(&mut self) {
        self.accounts.licenses = None;
        self.fields.remove("license-search");
        self.fields.remove("license-open");
    }

    pub(super) fn licenses_sheet(&self) -> Node {
        let Some(notices) = &self.accounts.licenses else {
            return sheet("Licenses", vec![caption("p", "Loading…")]);
        };
        if notices.is_empty() {
            return sheet(
                "Licenses",
                vec![caption(
                    "p",
                    "Could not load licenses. Reopen to try again.",
                )],
            );
        }
        let search = self.get("license-search");
        let query = search.trim().to_lowercase();
        let mut rows = vec![labelled(
            "Search by project or license",
            field("search", "license-search", search),
        )];
        for (i, notice) in notices.iter().enumerate() {
            if ![&notice.name, &notice.license, &notice.role]
                .iter()
                .any(|part| part.to_lowercase().contains(&query))
            {
                continue;
            }
            let open = self.get("license-open") == i.to_string();
            let mut title = notice.name.clone();
            if !notice.license.is_empty() {
                title.push_str(" · ");
                title.push_str(&notice.license);
            }
            rows.push(
                button(title, format!("a:notice:{i}"))
                    .class("license-title")
                    .checked(open),
            );
            if open {
                if !notice.role.is_empty() {
                    rows.push(text("strong", &notice.role));
                }
                rows.push(if notice.text.is_empty() {
                    caption("p", "This package did not include a license file.")
                } else {
                    text("p", &notice.text).class("license-text")
                });
            }
        }
        if rows.len() == 1 {
            rows.push(caption("p", "No matching licenses."));
        }
        sheet("Licenses", rows).class("licenses")
    }
}
