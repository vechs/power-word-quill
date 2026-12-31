//! Offline interchange is limited to three public text fields. Never resolve
//! links, interpret YAML, import permissions or copy a document identifier.
use super::editor::{CATEGORIES, valid};
use super::*;

pub(super) fn read(file: &str) -> Option<Value> {
    let input: Value = serde_json::from_str(file).ok()?;
    let (stem, extension) = s(&input, "name").rsplit_once('.')?;
    let content = s(&input, "text");
    if content.is_empty() || content.len() > 2_097_152 {
        return None;
    }
    let (title, body, category) = match extension.to_ascii_lowercase().as_str() {
        "json" => {
            let doc: Value = serde_json::from_str(content).ok()?;
            (
                s(&doc, "title").to_owned(),
                s(&doc, "text").to_owned(),
                s(&doc, "category").to_owned(),
            )
        }
        "md" | "markdown" => {
            let content = content.replace("\r\n", "\n").replace('\r', "\n");
            let mut title = stem.to_owned();
            let mut category = String::new();
            let mut body = content.as_str();
            if content.starts_with("---\n") {
                let (header, rest) = content[3..].split_once("\n---\n")?;
                for line in header.lines() {
                    let Some((key, raw)) = line.split_once(':') else {
                        continue;
                    };
                    let field = match key {
                        "title" => &mut title,
                        "category" => &mut category,
                        _ => continue,
                    };
                    let raw = raw.trim();
                    *field = if raw.starts_with('"') {
                        serde_json::from_str(raw).ok()?
                    } else {
                        raw.to_owned()
                    };
                }
                body = rest;
            } else if let Some((heading, rest)) = content
                .strip_prefix("# ")
                .and_then(|text| text.split_once('\n'))
            {
                heading.clone_into(&mut title);
                body = rest;
            }
            (title, body.to_owned(), category)
        }
        _ => return None,
    };
    let category = if CATEGORIES.contains(&category.as_str()) {
        &category
    } else {
        "Lore"
    };
    valid(&title, &body).then(|| json!({"title":title.trim(),"text":body,"category":category}))
}

pub(super) fn output(doc: &Value, format: &str) -> String {
    let title = s(doc, "title");
    let category = s(doc, "category");
    let body = s(doc, "text");
    match format {
        "json" => format!(
            "{:#}\n",
            json!({"title":title,"category":category,"text":body})
        ),
        "obsidian" => format!(
            "---\ntitle: {}\ncategory: {}\n---\n{body}",
            json!(title),
            json!(category)
        ),
        _ => format!("# {title}\n{body}"),
    }
}
fn filename(title: &str, format: &str) -> String {
    let stem = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || " _-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .take(64)
        .collect::<String>();
    let stem = stem.trim();
    format!(
        "PWQ-{}.{}",
        if stem.is_empty() { "entry" } else { stem },
        if format == "json" { "json" } else { "md" }
    )
}
impl App {
    pub(super) fn read_transfer(&mut self, value: &str) {
        self.fields.remove("c:import");
        let Some(doc) = read(value) else {
            self.notice = "Choose a valid UTF-8 Markdown or JSON file.".into();
            return;
        };
        self.modal = "c:import".into();
        self.notice.clear();
        for key in ["title", "text", "category"] {
            self.set(&format!("c:{key}"), s(&doc, key));
        }
    }
    pub(super) fn can_transfer(&self, page: &Value) -> bool {
        page["clone"] == true
            && (self.collections.scope != Campaign || self.selected["access"]["copy"] != false)
    }
    pub(super) fn request_export(&mut self, step: &str) {
        let scope = self.collections.scope;
        let mut body = json!({"action":"export","base":self.get("c:base").parse::<u64>().ok(),"id":self.get("c:id")});
        if scope != Personal {
            body["workspace"] = self.workspace["id"].clone();
        }
        if scope == Campaign {
            body["campaign"] = self.selected["campaign_id"].clone();
        }
        self.set("c:busy", true);
        self.set("c:requested", self.get("c:format").to_owned());
        self.request(&format!("c:export:{step}"), "POST", "/collections", body);
    }
    pub(super) fn export_reply(&mut self, tag: &str, data: &Value) {
        if self.modal != "c:export" || !self.draft_current() {
            return;
        }
        self.fields.remove("c:busy");
        if tag == "c:export:preview" {
            self.set("c:format", "md");
            for key in ["title", "text", "category"] {
                self.set(&format!("c:{key}"), s(data, key));
            }
        } else if tag == "c:export:download" {
            let format = self.get("c:format");
            if self.get("c:requested") != format {
                return;
            }
            if ["title", "text", "category"]
                .into_iter()
                .any(|key| self.get(&format!("c:{key}")) != s(data, key))
            {
                self.close();
                self.notice = "The reviewed document changed. Reopen it to export.".into();
                return;
            }
            self.effect(json!({"kind":"download","name":filename(s(data,"title"),format),"text":output(data,format)}));
            self.close();
        }
    }
    pub(super) fn export_form(&self) -> Node {
        let format = self.get("c:format");
        if format.is_empty() {
            return sheet(
                "Review export",
                vec![caption("p", "Checking export access…")],
            );
        }
        let doc = json!({"title":self.get("c:title"),"text":self.get("c:text"),"category":self.get("c:category")});
        let mut preview = field("textarea", "c:output", output(&doc, format));
        preview.readonly = true;
        sheet(
            "Review export",
            vec![
                self.transfer_context("Local file", "Anyone who receives the file"),
                labelled(
                    "Export to File",
                    select(
                        "c:format",
                        format,
                        vec![
                            ("md".into(), "Markdown (.md)".into()),
                            ("obsidian".into(), "Obsidian (.md)".into()),
                            ("json".into(), "JSON (.json)".into()),
                        ],
                    ),
                ),
                caption(
                    "small",
                    "Check links, email addresses, file paths and credentials. Remove private details before sharing.",
                ),
                labelled("Reviewed text only", preview),
                command("Download", "c:submit")
                    .class("primary")
                    .disabled(self.get("c:busy") == "true"),
            ],
        )
    }
}
