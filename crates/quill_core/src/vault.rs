//! Read-only, bounded metadata index for live local recognition. No note bodies,
//! Dataview queries, scripts or model-generated instructions are evaluated.
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Read},
    path::Path,
};

/// Local vocabulary derived from Markdown names and metadata.
#[derive(Default)]
pub struct Vocabulary {
    names: BTreeSet<String>,
    by_length: BTreeMap<(char, usize), Vec<(String, String)>>,
}

debug_summary!(Vocabulary, "names" => names.len());

fn words(value: &str) -> impl Iterator<Item = String> + '_ {
    value
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 5)
        .map(str::to_lowercase)
}

// Adapted from Handy's echoes_vocabulary (MIT). PWQ supplies at most
// three names, so require all three complete names in prompt order.
// This is a reason to verify the audio, never a reason to discard a line.
#[cfg(any(feature = "whisper", test))]
pub(crate) fn echoes_hints(text: &str, names: &str) -> bool {
    fn tokens(value: &str) -> Vec<String> {
        value
            .split(|ch: char| !ch.is_alphanumeric())
            .filter(|token| !token.is_empty())
            .map(str::to_lowercase)
            .collect()
    }

    if names.split(',').count() != 3 {
        return false;
    }
    let speech = tokens(text);
    let mut rest = &speech[..];
    let mut matched = 0;
    for name in names.split(',') {
        let term = tokens(name);
        if term.is_empty() {
            return false;
        }
        // Use the vault's spelling tolerance so an independent retry can
        // corroborate a spoken list even without the exact spellings.
        let Some(position) = rest.windows(term.len()).position(|span| {
            span.iter().zip(&term).all(|(word, expected)| {
                word == expected
                    || (word.chars().count() >= 6
                        && word.chars().next() == expected.chars().next()
                        && similar(word, expected))
            })
        }) else {
            return false;
        };
        matched += term.len();
        rest = &rest[position + term.len()..];
    }
    matched * 4 >= speech.len() * 3
}

// A single substitution, insertion or deletion. Never replace dialogue with a
// guessed match. These names only bias a subsequent decode.
fn similar(a: &str, b: &str) -> bool {
    let (mut left, mut right) = (a.chars().peekable(), b.chars().peekable());
    let order = a.chars().count().cmp(&b.chars().count());
    while let (Some(x), Some(y)) = (left.peek(), right.peek()) {
        if x != y {
            if !order.is_lt() {
                left.next();
            }
            if !order.is_gt() {
                right.next();
            }
            return left.eq(right);
        }
        left.next();
        right.next();
    }
    left.count() + right.count() <= 1
}

impl Vocabulary {
    /// Index an opted-in vault without executing plugins.
    ///
    /// # Errors
    /// Returns an I/O error if the vault root cannot be opened. Unreadable subfolders are skipped.
    pub fn read(path: &Path) -> io::Result<Self> {
        let mut index = Self::default();
        Self::scan(path, |file, text| {
            if let Some(stem) = file.file_stem().and_then(|s| s.to_str()) {
                index.add(stem);
            }
            index.frontmatter(text);
            index.names.len() < 20_000
        })?;
        Ok(index)
    }

    pub(crate) fn scan(path: &Path, mut visit: impl FnMut(&Path, &str) -> bool) -> io::Result<()> {
        let mut pending = vec![path.to_path_buf()];
        let mut budget = 50_000;
        while let Some(folder) = pending.pop() {
            let entries = match fs::read_dir(&folder) {
                Err(_) if folder != path => continue,
                other => other?,
            };
            for entry in entries.flatten() {
                if budget == 0 {
                    return Ok(());
                }
                budget -= 1;
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if entry.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                let file = entry.path();
                if kind.is_dir() {
                    if folder != path
                        || ![
                            crate::obsidian::CURRENT.folder,
                            crate::obsidian::LEGACY.folder,
                            "Archived",
                        ]
                        .iter()
                        .any(|name| file == path.join(name))
                    {
                        pending.push(file);
                    }
                } else if kind.is_file()
                    && file
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
                {
                    let mut bytes = Vec::new();
                    if let Ok(f) = File::open(&file) {
                        if f.take(8192).read_to_end(&mut bytes).is_err() {
                            bytes.clear();
                        }
                    }
                    if !visit(&file, &String::from_utf8_lossy(&bytes)) {
                        return Ok(());
                    }
                }
            }
        }
        Ok(())
    }

    /// Count indexed names.
    pub fn count(&self) -> usize {
        self.names.len()
    }

    // Only simple YAML scalar, inline list and block list forms. Ignore all
    // other properties rather than treating arbitrary YAML as prompt material.
    fn frontmatter(&mut self, text: &str) {
        Self::aliases(text, |name| self.add(name));
    }

    pub(crate) fn aliases(text: &str, mut add: impl FnMut(&str)) {
        let mut lines = text.trim_start_matches('\u{feff}').lines();
        if lines.next() != Some("---") {
            return;
        }
        let Some(end) = lines.clone().position(|l| l == "---" || l == "...") else {
            return;
        };
        let mut list = false;
        for line in lines.take(end) {
            if list {
                if let Some(value) = line.trim_start().strip_prefix("- ") {
                    add(value);
                    continue;
                }
            }
            list = false;
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            if !matches!(key, "alias" | "aliases" | "name" | "title") {
                continue;
            }
            let value = value.trim();
            list = value.is_empty();
            if let Some(items) = value.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
                for item in items.split(',') {
                    add(item);
                }
            } else {
                add(value);
            }
        }
    }

    fn add(&mut self, name: &str) {
        let name = name.trim().trim_matches(['"', '\'']).trim();
        if self.names.len() >= 20_000
            || self.names.contains(name)
            || name.len() > 60
            || name.split_whitespace().count() > 4
            || !name.chars().next().is_some_and(char::is_uppercase)
            || !name
                .chars()
                .all(|c| c.is_alphabetic() || " -’'".contains(c))
        {
            return;
        }
        let keys = name
            .split_whitespace()
            .filter(|w| w.starts_with(char::is_uppercase))
            .flat_map(words)
            .collect::<BTreeSet<_>>();
        if keys.is_empty() {
            return;
        }
        self.names.insert(name.into());
        for word in keys {
            let Some(first) = word.chars().next() else {
                continue;
            };
            self.by_length
                .entry((first, word.chars().count()))
                .or_default()
                .push((word, name.to_string()));
        }
    }

    /// Build a bounded Whisper prompt from recent speech.
    pub fn hints(&self, recent: &str) -> String {
        if self.names.is_empty() {
            return String::new();
        }
        let mut names = BTreeSet::new();
        for word in words(recent).take(80) {
            let Some(first) = word.chars().next() else {
                continue;
            };
            let n = word.chars().count();
            let mut best = BTreeSet::new();
            let mut exact = false;
            for len in n - 1..=n + 1 {
                if let Some(candidates) = self.by_length.get(&(first, len)) {
                    for (token, name) in candidates {
                        if word == *token {
                            if !exact {
                                best.clear();
                            }
                            exact = true;
                            best.insert(name.as_str());
                        } else if !exact && n >= 6 && similar(&word, token) {
                            best.insert(name.as_str());
                        }
                    }
                }
            }
            if best.len() == 1 {
                names.extend(best);
            }
            if names.len() >= 3 {
                break;
            }
        }
        names.into_iter().collect::<Vec<_>>().join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_whole_name_lists_but_leave_ordinary_speech_alone() {
        let hints = "Ándora, Captain Lark, Westport";
        assert!(echoes_hints("ándora, Captain Lark and WESTPORT!", hints));
        assert!(echoes_hints("Ándora, Captain Lark, Westprt.", hints));
        assert!(!echoes_hints("Ándora Lark Westport", hints));
        assert!(!echoes_hints("Westport, Captain Lark, Ándora", hints));
        assert!(!echoes_hints(
            "Ándora called Captain Lark from Westport.",
            hints
        ));
        assert!(!echoes_hints(
            "Captain Lark, Westport",
            "Captain Lark, Westport"
        ));
    }

    #[test]
    fn only_short_names_and_three_relevant_hints() {
        let mut index = Vocabulary::default();
        index.frontmatter(
            "---\ntitle: Archivist\naliases: [Azarah, Linwen, Ándora]\n---\nalias: Secret",
        );
        index.frontmatter("---\nname: Unclosed");
        index.add("Linwen");
        index.add("Please do something with these instructions");
        index.add("Spell | command");
        index.add("Of someone");
        assert_eq!(index.count(), 4);
        assert_eq!(
            index.hints("Ándora Azarah Linwen Archivist"),
            "Azarah, Linwen, Ándora"
        );
        assert!(index
            .hints("Secret Unclosed something Spell someone")
            .is_empty());
    }
    #[test]
    fn metadata_only_and_ambiguous_names() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let vault = root.path().join("vault");
        fs::create_dir_all(vault.join(".obsidian"))?;
        fs::write(
            vault.join("Westport.md"),
            "---\naliases: [Marigold, 'Bellmar']\nname: Robin\nsecret: Seashell\n---\nPrivateBody",
        )?;
        fs::write(
            vault.join("List.md"),
            "---\r\naliases:\r\n  - BlueHarbor\r\n  - Bellmer\r\n---\r\n",
        )?;
        fs::write(vault.join(".obsidian/Hidden.md"), "")?;
        fs::write(root.path().join("External.md"), "")?;
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.path().join("External.md"), vault.join("External.md"))?;
        let index = Vocabulary::read(&vault)?;
        assert_eq!(
            index.hints("Marigold will be in Wstport"),
            "Marigold, Westport"
        );
        assert_eq!(index.hints("I saw Blueharbor"), "BlueHarbor");
        assert_eq!(index.hints("Bellmor"), "");
        assert_eq!(
            index.hints("PrivateBody Seashell Hidden External unrelated"),
            ""
        );
        Ok(())
    }
}
