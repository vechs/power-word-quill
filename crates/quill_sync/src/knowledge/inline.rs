//! Explicit links shared by Journal readers on desktop, phone and browser.
use std::ops::Range;

/// Resolve ordinary mentions and wiki aliases against the explicitly linked titles.
/// Pass longest titles first. Ambiguous names stay inert. Output ranges index the
/// rendered UTF-8 text, never the source Markdown.
pub fn inline_links<K: Copy>(
    mut text: &str,
    entries: &[(&str, K)],
) -> (String, Vec<(Range<usize>, K)>) {
    if entries.is_empty() {
        return (text.to_owned(), Vec::new());
    }
    let mut plain = String::with_capacity(text.len());
    let mut spans = Vec::new();
    let mut boundary = true;
    let mut wiki = true;
    while !text.is_empty() {
        if wiki && let Some(rest) = text.strip_prefix("[[") {
            let Some((inside, after)) = rest.split_once("]]") else {
                // A malformed import can contain a long run of open brackets.
                // There is no closing delimiter anywhere in the remaining text.
                wiki = false;
                continue;
            };
            let (target, label) = inside.split_once('|').unwrap_or((inside, inside));
            let mut matches = entries.iter().filter(|(name, _)| *name == target);
            if let Some((_, key)) = matches.next()
                && matches.next().is_none()
                && !label.is_empty()
            {
                let start = plain.len();
                plain.push_str(label);
                spans.push((start..plain.len(), *key));
            } else {
                plain.push_str(&text[..text.len() - after.len()]);
            }
            text = after;
            boundary = true;
            continue;
        }
        if boundary {
            let mut matching = entries.iter().filter(|(name, _)| {
                !name.is_empty()
                    && text
                        .strip_prefix(*name)
                        .is_some_and(|rest| !rest.starts_with(char::is_alphanumeric))
            });
            if let Some((name, key)) = matching.next() {
                let start = plain.len();
                plain.push_str(name);
                if !matching.any(|(other, _)| other == name) {
                    spans.push((start..plain.len(), *key));
                }
                text = &text[name.len()..];
                boundary = false;
                continue;
            }
        }
        let Some(next) = text.chars().next() else {
            break;
        };
        plain.push(next);
        boundary = !next.is_alphanumeric();
        text = &text[next.len_utf8()..];
    }
    (plain, spans)
}
