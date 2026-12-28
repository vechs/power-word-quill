use super::*;
impl App {
    pub(super) fn note_image(&self, item: &Value, image: Option<&Value>) -> Node {
        let (alt, slot) = image.map_or_else(
            || (s(item, "title"), "cover"),
            |i| (s(i, "alt"), s(i, "id")),
        );
        let png = s(image.unwrap_or(item), "png");
        let key = image_key(item, slot);
        let value = if !png.is_empty() {
            format!("data:image/png;base64,{png}")
        } else if self.demo && image.is_none() && matches!(s(item, "cover"), "beacon" | "chart") {
            format!("/demo/{}.png", s(item, "cover"))
        } else if let Some(png) = self.notebook.images.get(&key) {
            format!("data:image/png;base64,{png}")
        } else {
            return button(format!("View image · {alt}"), format!("n:image:{key}"));
        };
        text("img", alt).value(value)
    }
    pub(crate) fn note_prose(&self, item: &Value) -> Vec<Node> {
        let mut images = arr(item, "images").iter().collect::<Vec<_>>();
        let mut out = vec![];
        for line in s(item, "text").lines() {
            if let Some(i) = images
                .iter()
                .position(|v| line.trim() == format!("![[image:{}]]", s(v, "id")))
            {
                out.push(self.note_image(item, Some(images.remove(i))));
            } else if !line.trim().is_empty() {
                out.push(paragraph(line));
            }
        }
        out.extend(images.into_iter().map(|i| self.note_image(item, Some(i))));
        out
    }
}
fn paragraph(line: &str) -> Node {
    let (kind, mut body) = [
        ("# ", "h2"),
        ("## ", "h2"),
        ("### ", "h3"),
        ("> ", "blockquote"),
        ("- ", "li"),
    ]
    .into_iter()
    .find_map(|(mark, k)| line.strip_prefix(mark).map(|v| (k, v)))
    .unwrap_or(("p", line));
    let mut parts = vec![];
    while let Some((before, rest)) = body.split_once('*') {
        let mark = if rest.starts_with('*') { "**" } else { "*" };
        let Some((span, tail)) = rest[mark.len() - 1..].split_once(mark) else {
            break;
        };
        if !before.is_empty() {
            parts.push(text("text", before));
        }
        parts.push(text(if mark == "**" { "strong" } else { "em" }, span));
        body = tail;
    }
    if parts.is_empty() {
        return text(kind, body);
    }
    if !body.is_empty() {
        parts.push(text("text", body));
    }
    node(kind).children(parts)
}

pub(crate) fn toolbar(prefix: &str, preview: bool) -> Node {
    let toggle = format!("{prefix}:preview");
    if preview {
        return command("Edit", toggle).glyph("edit");
    }
    let mut tools = quill_design::composer::FORMATS
        .iter()
        .map(|format| {
            command(format.label, format!("{prefix}:{}", format.action))
                .glyph(format.glyph.path())
                .class("format-tool")
        })
        .collect::<Vec<_>>();
    tools.push(command("Preview", toggle).glyph("eye"));
    group("note-toolbar", tools)
}

#[test]
fn handles_blocks() {
    assert_eq!(paragraph("> **Hero**").children[0].kind, "strong");
}
