//! Bounded, inert controls. No HTML, colours, class names or URLs from a world.
use super::*;
use std::collections::HashMap;

struct Article<'a> {
    links: HashMap<&'a str, usize>,
    remaining: usize,
}
impl Article<'_> {
    fn runs(&mut self, v: &Value) -> Option<Vec<Node>> {
        let runs = arr(v, "runs");
        self.remaining = self.remaining.checked_sub(runs.len())?;
        let mut out = Vec::new();
        for r in runs {
            let label = s(r, "text");
            let mut style = String::from("journal-text");
            for (key, class) in [
                ("bold", " bold"),
                ("italic", " italic"),
                ("code", " code"),
                ("strike", " strike"),
                ("underline", " underline"),
            ] {
                if r[key] == true {
                    style.push_str(class);
                }
            }
            if let Some(i) = self.links.get(s(r, "uuid")) {
                out.push(button(label, format!("a:relay-library-read:{i}")).class(style));
            } else {
                out.push(text("span", label).class(style));
            }
        }
        Some(out)
    }
    fn block(&mut self, b: &Value) -> Option<Node> {
        let kind = match s(b, "kind") {
            "table" => {
                let mut body = node("tbody");
                for r in arr(b, "rows") {
                    let cells = r.as_array()?;
                    self.remaining = self.remaining.checked_sub(cells.len() + 1)?;
                    let mut row = node("tr");
                    for cell in cells {
                        let mut content = self.runs(cell)?;
                        if cell["header"] == true {
                            content = vec![node("strong").children(content)];
                        }
                        row = row.child(node("td").children(content));
                    }
                    body = body.child(row);
                }
                return Some(group("journal-table", vec![node("table").child(body)]));
            }
            "rule" => return Some(node("hr")),
            "heading" => {
                if b["level"] == 1 {
                    "h2"
                } else {
                    "h3"
                }
            }
            "quote" => "blockquote",
            "paragraph" | "bullet" | "number" => "p",
            _ => return None,
        };
        let mut content = self.runs(b)?;
        if b["kind"] == "bullet" {
            content.insert(0, text("span", "• "));
        }
        if b["kind"] == "number" {
            content.insert(
                0,
                text("span", format!("{}. ", b["number"].as_u64().unwrap_or(1))),
            );
        }
        Some(node(kind).children(content))
    }
}
pub(super) fn render(directory: &Value, doc: &Value) -> Option<Node> {
    let blocks = arr(doc, "blocks");
    if blocks.is_empty() || blocks.len() > 512 {
        return None;
    }
    let mut a = Article {
        links: arr(directory, "docs")
            .iter()
            .enumerate()
            .filter_map(|(i, d)| {
                let id = s(d, "uuid");
                (!id.is_empty()).then_some((id, i))
            })
            .collect(),
        remaining: 2048,
    };
    let content = blocks
        .iter()
        .map(|b| a.block(b))
        .collect::<Option<Vec<_>>>()?;
    Some(group("journal-article-live", content))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_current_siblings_can_be_opened_and_markup_is_inert() {
        let d = json!({"docs":[{"uuid":"Actor.crew"}]});
        let doc = json!({"blocks":[{"kind":"heading","runs":[{"text":"Harbour","bold":true}]},{"kind":"paragraph","runs":[{"text":"Mira","uuid":"Actor.crew"},{"text":"<img>","uuid":"Actor.hidden","href":"file:///future"}]}]});
        let tree = render(&d, &doc).expect("article");
        assert!(tree.children[0].children[0].class.contains("bold"));
        assert_eq!(
            tree.children[1].children[0].action,
            "a:relay-library-read:0"
        );
        assert!(tree.children[1].children[1].action.is_empty());
        assert_eq!(tree.children[1].children[1].kind, "span");
        assert!(render(&d, &json!({"blocks":[{"kind":"html"}]})).is_none());
    }
}
