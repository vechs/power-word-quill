//! Campaign Library paths. These organise GM creations within their category.
//! They are display labels, never filesystem paths or Foundry identifiers.

/// The empty path is the category root. Keep relative paths short, unambiguous
/// and identical after a detached transfer. Never silently truncate a name.
pub fn valid(path: &str) -> bool {
    path.is_empty()
        || (path.len() <= 256
            && path.split('/').count() <= 6
            && path.split('/').all(|name| {
                !matches!(name, "" | "." | "..")
                    && name.trim() == name
                    && name.chars().count() <= 48
                    && !name.contains('\\')
                    && !name.chars().any(char::is_control)
            }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_relative_collections() {
        for path in ["", "Coast", "Côte/Îles & récifs", "1/2/3/4/5/6"] {
            assert!(valid(path));
        }
        for path in [
            "/a",
            "a/",
            "a//b",
            "a/..",
            ".",
            "a/ b",
            "a /b",
            "a\nb",
            "a\\b",
            "1/2/3/4/5/6/7",
        ] {
            assert!(!valid(path));
        }
        assert!(!valid(&"a".repeat(49)));
        assert!(!valid(&["🌊".repeat(40), "🌊".repeat(40)].join("/")));
    }
}
