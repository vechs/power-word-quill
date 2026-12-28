//! Plain text and style spans for authorised excerpts.
use std::ops::Range;

/// Resolve Notebook emphasis and translate link offsets from source bytes
/// to visible UTF-8 bytes. Each returned span is bold (true) or italic (false).
pub fn emphasis<K>(
    text: &str,
    links: &mut Vec<(Range<usize>, K)>,
) -> (String, Vec<(Range<usize>, bool)>) {
    let mut spans = vec![];
    let mut output = String::new();
    let mut removed = Vec::new();
    let mut tail = text;
    while let Some(i) = tail.find('*') {
        output.push_str(&tail[..i]);
        tail = &tail[i..];
        let bold = tail.starts_with("**");
        let delim = if bold { "**" } else { "*" };
        let Some((value, rest)) = tail[delim.len()..].split_once(delim) else {
            break;
        };
        if value.is_empty() {
            output.push_str(delim);
            tail = &tail[delim.len()..];
            continue;
        }
        // Link ranges refer to the original UTF-8 text, including Markdown.
        // Track removed ASCII delimiter bytes to keep click targets aligned.
        let start = output.len();
        let marker = text.len() - tail.len();
        removed.extend(marker..marker + delim.len());
        let closing = marker + delim.len() + value.len();
        removed.extend(closing..closing + delim.len());
        output.push_str(value);
        spans.push((start..output.len(), bold));
        tail = rest;
    }
    output.push_str(tail);
    for (link, _) in links.iter_mut() {
        link.start -= removed.partition_point(|&i| i < link.start);
        link.end -= removed.partition_point(|&i| i < link.end);
    }
    links.retain(|(range, _)| !range.is_empty());
    (output, spans)
}

/// First visible line of a Markdown body, bounded by Unicode scalar count.
pub fn preview_text(body: &str, limit: usize) -> String {
    let line = body
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .trim_start_matches(['#', '>', ' ']);
    let visible;
    let line = if line.contains('*') {
        visible = emphasis::<()>(line, &mut Vec::new()).0;
        visible.as_str()
    } else {
        line
    };
    if let Some((end, _)) = line.char_indices().nth(limit) {
        format!("{}…", &line[..end])
    } else {
        line.to_owned()
    }
}
