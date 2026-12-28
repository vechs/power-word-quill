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

pub(crate) fn format(value: &str, start: usize, end: usize, mark: &str) -> String {
    let offset = |index| {
        let mut utf16 = 0;
        for (i, ch) in value.char_indices() {
            if utf16 >= index {
                return i;
            }
            utf16 += ch.len_utf16();
        }
        value.len()
    };
    let (mut a, mut b) = (offset(start.min(end)), offset(start.max(end)));
    let inline = mark.starts_with('*');
    if !inline {
        a = value[..a].rfind('\n').map_or(0, |i| i + 1);
        b += value[b..].find('\n').unwrap_or(value.len() - b);
    }
    let mut out = value[..a].to_owned();
    let suffix = if inline { mark } else { "" };
    for (i, line) in value[a..b].split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        if line.starts_with("![[image:") {
            out.push_str(line);
        } else if let Some(inner) = line
            .strip_prefix(mark)
            .and_then(|rest| rest.strip_suffix(suffix))
        {
            out.push_str(inner);
        } else {
            out.push_str(mark);
            out.push_str(line);
            out.push_str(suffix);
        }
    }
    out.push_str(&value[b..]);
    out
}
#[test]
fn handles_utf16_and_blocks() {
    assert_eq!(format("🔥 hero", 3, 7, "**"), "🔥 **hero**");
    assert_eq!(
        format("quest\n![[image:id]]", 1, 19, "- "),
        "- quest\n![[image:id]]"
    );
    assert_eq!(paragraph("> **Hero**").children[0].kind, "strong");
}
