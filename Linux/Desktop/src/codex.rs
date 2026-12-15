use crate::{media, store, store::Library};
use call_notes_backend::StorageResult;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::Path,
    process::Command,
    sync::LazyLock,
};

static HEADING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^Article (\d+)(?:\s+\[[A-Z]+\])?\s*:\s*(.+)$").unwrap());
static PART: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^Parts? [IVXLCDM]+(?:\s+to\s+[IVXLCDM]+)?[: (]").unwrap());
static KEYWORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\barticles?\b").unwrap());
static JOINER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:,\s*(?:and\s+|or\s+)?|(?:and|or|through|to)\s+)").unwrap()
});
static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    let single = UNITS[..10].join("|");
    let tens = format!("(?:{})(?:[-– ](?:{single}))?", TENS.join("|"));
    let small = format!("(?:{tens}|{})", UNITS.join("|"));
    let phrase = format!(r"(?:\d+|(?:{single})\s+hundred(?:\s+(?:and\s+)?{small})?|{small})\b");
    Regex::new(&format!(
        r"(?i)^\s*({phrase})(?:(?:\.|\s+(?:point|dot|subsection|section)\s+)({phrase}))?"
    ))
    .unwrap()
});
const UNITS: [&str; 20] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];
const TENS: [&str; 8] = [
    "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];

#[derive(Clone, Default, Deserialize, Serialize)]
pub struct Codex {
    articles: BTreeMap<u32, Article>,
}

#[derive(Clone, Deserialize, Serialize)]
struct Article {
    title: String,
    body: String,
    page: usize,
}

pub struct Reference {
    pub label: String,
    pub preview: String,
    pub body: String,
}

impl Codex {
    pub fn load(library: &Library) -> StorageResult<Self> {
        let file = library.folder.join("Codex.json");
        if let Some(data) = store::read(&file)? {
            return Ok(data);
        }
        let original = library.folder.join("Codex.pdf");
        if original.is_file() {
            return Self::from_pdf(&original);
        }
        if let Some(default) = media::packaged_file("resources/Codex.json") {
            return Ok(store::read(&default)?.unwrap_or_default());
        }
        Ok(Self::default())
    }

    fn from_pdf(file: &Path) -> StorageResult<Self> {
        let result = Command::new(media::tool("pdftotext"))
            .args(["-layout"])
            .arg(file)
            .arg("-")
            .output()
            .map_err(|error| io::Error::other(format!("Could not start pdftotext. {error}")))?;
        if !result.status.success() {
            return Err(io::Error::other("Could not read this PDF.").into());
        }
        let document = String::from_utf8_lossy(&result.stdout);
        let mut articles = BTreeMap::<u32, Article>::new();
        let mut active = None;
        for (page, text) in document.split('\u{c}').enumerate() {
            for line in text.lines().map(str::trim) {
                if let Some(fields) = HEADING.captures(line) {
                    let id = fields[1].parse()?;
                    articles.insert(
                        id,
                        Article {
                            title: fields[2].to_owned(),
                            body: String::new(),
                            page: page + 1,
                        },
                    );
                    active = Some(id);
                } else if PART.is_match(line) {
                    active = None;
                } else if let Some(article) = active.and_then(|id| articles.get_mut(&id)) {
                    article.body.push_str(line);
                    article.body.push('\n');
                }
            }
        }
        if articles.is_empty() {
            return Err(io::Error::other("No Article headings were found in the PDF.").into());
        }
        Ok(Self { articles })
    }

    pub fn import(file: &Path, library: &Library) -> StorageResult<Self> {
        let parsed = Self::from_pdf(file)?;
        call_notes_backend::archive::directory(&library.folder)?;
        let out = library.folder.join("Codex.pdf");
        let temporary = tempfile::NamedTempFile::new_in(&library.folder)?;
        std::fs::copy(file, temporary.path())?;
        temporary.persist(out)?;
        store::write(&library.folder.join("Codex.json"), &parsed)?;
        Ok(parsed)
    }

    pub fn len(&self) -> usize {
        self.articles.len()
    }

    pub fn references(&self, text: &str) -> Vec<Reference> {
        let mut numbers = BTreeSet::new();
        for keyword in KEYWORD.find_iter(text) {
            let mut remaining = &text[keyword.end()..];
            while let Some(found) = NUMBER.captures(remaining) {
                if let Some(id) = number(&found[1]) {
                    numbers.insert((id, found.get(2).and_then(|field| number(field.as_str()))));
                }
                remaining = &remaining[found.get(0).unwrap().end()..];
                let Some(joiner) = JOINER.find(remaining) else {
                    break;
                };
                remaining = &remaining[joiner.end()..];
            }
        }
        let lower = text.to_lowercase();
        for (id, article) in &self.articles {
            if article.title.split_whitespace().count() >= 3
                && lower.contains(&article.title.to_lowercase())
            {
                numbers.insert((*id, None));
            }
        }
        let specific: BTreeSet<_> = numbers
            .iter()
            .filter_map(|(id, section)| section.map(|_| *id))
            .collect();
        numbers
            .into_iter()
            .filter_map(|(id, section)| {
                if section.is_none() && specific.contains(&id) {
                    return None;
                }
                let article = self.articles.get(&id)?;
                let label = section.map_or_else(
                    || format!("Article {id}"),
                    |section| format!("Article {id}.{section}"),
                );
                let clause = section.and_then(|section| {
                    let marker = format!("{id}.{section}");
                    let prefix = format!("{id}.");
                    let mut lines = article.body.lines().skip_while(|line| {
                        !line
                            .strip_prefix(&marker)
                            .is_some_and(|rest| rest.starts_with(char::is_whitespace))
                    });
                    let first = lines.next()?;
                    Some(
                        std::iter::once(first)
                            .chain(lines.take_while(|line| !line.starts_with(&prefix)))
                            .collect::<Vec<_>>()
                            .join("\n"),
                    )
                });
                let body = clause.as_deref().unwrap_or(&article.body).trim();
                let summary = body.split_whitespace().collect::<Vec<_>>().join(" ");
                let preview = if summary.chars().count() > 215 {
                    let prefix: String = summary.chars().take(215).collect();
                    format!(
                        "{}…",
                        prefix
                            .rsplit_once(' ')
                            .map_or(prefix.as_str(), |(head, _)| head)
                    )
                } else {
                    summary
                };
                Some(Reference {
                    label,
                    preview,
                    body: format!("{} · Page {}\n\n{body}", article.title, article.page),
                })
            })
            .collect()
    }
}

fn number(value: &str) -> Option<u32> {
    if let Ok(number) = value.parse() {
        return Some(number);
    }
    let mut sum = 0;
    for word in value
        .to_lowercase()
        .split([' ', '-', '–'])
        .filter(|word| !word.is_empty())
    {
        match word {
            "and" => {}
            "hundred" => sum *= 100,
            _ => {
                sum += UNITS
                    .iter()
                    .position(|n| *n == word)
                    .map(|n| n as u32)
                    .or_else(|| {
                        TENS.iter()
                            .position(|n| *n == word)
                            .map(|n| (n as u32 + 2) * 10)
                    })?;
            }
        }
    }
    Some(sum)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_spoken_references_and_specific_subsections() {
        let codex = Codex { articles: BTreeMap::from([
            (23, Article { title: "False Declaration and Concealment".into(), page: 2, body: "23.4 One condition\n23.5 The specific condition\n23.6 Another condition".into() }),
            (64, Article { title: "Other case".into(), page: 4, body: "The other definition".into() }),
        ]) };
        let references = codex.references(
            "Articles twenty-three point five and sixty-four. False Declaration and Concealment.",
        );
        assert_eq!(
            references
                .iter()
                .map(|reference| reference.label.as_str())
                .collect::<Vec<_>>(),
            ["Article 23.5", "Article 64"]
        );
        assert!(references[0].body.contains("The specific condition"));
        assert!(!references[0].body.contains("Another condition"));
    }
}
