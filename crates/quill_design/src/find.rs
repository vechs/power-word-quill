//! Find completions shared by the desktop toolbar and browser session toolbar.

/// Work on the final unquoted term only. Completing a name must never replace a
/// preceding condition or text to the right of the caret.
pub fn term(input: &str) -> Option<(&str, usize, &str)> {
    let mut start = 0;
    let mut grouped = None;
    let mut quoted = false;
    let mut escaped = false;
    for (i, c) in input.char_indices() {
        if escaped {
            escaped = false;
        } else if quoted && c == '\\' {
            escaped = true;
        } else if c == '"' {
            quoted = !quoted;
        } else if !quoted && (c.is_whitespace() || matches!(c, '(' | ')')) {
            if c == '(' {
                grouped = input[start..i].trim_start_matches('-').strip_suffix(':');
            } else if c == ')' {
                grouped = None;
            }
            start = i + c.len_utf8();
        }
    }
    let (field, value) = match grouped {
        Some(field) => (field, &input[start..]),
        None => input[start..].trim_start_matches('-').split_once(':')?,
    };
    if quoted || value.contains('"') {
        return None;
    }
    Some((field, input.len() - value.len(), value))
}

/// Only offer the subset of the parser's vocabulary supported by this host.
pub fn keywords<'a>(available: impl Iterator<Item = &'a str>) -> Vec<(String, String)> {
    available
        .map(|field| {
            let syntax = format!("{field}:");
            (syntax.clone(), syntax)
        })
        .collect()
}

/// Complete a standalone question mark or the active filter's value.
pub fn completion(input: &str, start: usize, value: &str) -> Option<String> {
    if input.trim() == "?" {
        return Some(value.to_string());
    }
    let prefix = input.get(..start)?;
    // Keep an open list ready for another choice or its closing parenthesis.
    let separator = if prefix.ends_with(':') { "" } else { " " };
    Some(format!("{prefix}{value}{separator}"))
}

/// Move through a nonempty result list, including wrapping at either end.
pub fn menu_index(selected: Option<usize>, count: usize, down: bool) -> usize {
    let Some(last) = count.checked_sub(1) else {
        return 0;
    };
    if down {
        selected.filter(|i| *i < last).map_or(0, |i| i + 1)
    } else {
        selected
            .filter(|i| *i <= last)
            .and_then(|i| i.checked_sub(1))
            .unwrap_or(last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_and_browser_follow_the_same_group_and_keyboard_rules() {
        assert_eq!(menu_index(None, 2, true), 0);
        assert_eq!(menu_index(None, 2, false), 1);
        assert_eq!(menu_index(Some(1), 2, true), 0);
        assert_eq!(menu_index(Some(0), 2, false), 1);
        let stem = completion("  ? ", 0, "tag:").expect("keyword");
        assert_eq!(term(&stem), Some(("tag", 4, "")));
        let input = r#"speaker:"海" -tag:(ooc na"#;
        let (field, offset, _) = term(input).expect("second tag");
        assert_eq!(field, "tag");
        assert_eq!(
            completion(input, offset, "narration").as_deref(),
            Some(r#"speaker:"海" -tag:(ooc narration "#)
        );
        assert!(term(r#"speaker:"?""#).is_none());
    }
}
