mod editions;
mod preferences;
use crate::{archive, invalid, StorageResult};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    collections::{btree_map::Entry, BTreeMap, BTreeSet},
    fs::File,
    io::Read,
    path::Path,
    sync::LazyLock,
};
use uuid::Uuid;

static LABELED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)^(article|section|subsection|chapter|part|clause|appendix|rule|policy|schedule|item)\s+(\d+(?:\.\d+)*|[ivxlcdm]+|[a-z])(?:\s+\[[a-z]+\])?([\s]*[:–—.()-][\s]*|[ \t]+|$)(.*)$"
).expect("Valid built-in reference pattern")
});
static KEYWORD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)\b(articles?|sections?|subsections?|chapters?|parts?|clauses?|appendix|appendices|rules?|polic(?:y|ies)|schedules?|items?)\b"
).expect("Valid built-in reference pattern")
});
static CLAUSE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\d+(?:\.\d+)+)\s+").expect("Valid built-in reference pattern"));
static NUMBERED_HEADING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(\d+(?:\.\d+)*)(?:[.)]|:| –| —)\s+(.+)$")
        .expect("Valid built-in reference pattern")
});
static MARKDOWN_HEADING: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(#{1,6})[ \t]+(.+?)\s*#*\s*$").expect("Valid built-in reference pattern")
});
static JOINER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:,\s*(?:and\s+|or\s+)?|(?:and|or|through|to)\s+)")
        .expect("Valid built-in reference pattern")
});
static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    let single = UNITS[..10].join("|");
    let tens = format!("(?:{})(?:[-– ](?:{single}))?", TENS.join("|"));
    let small = format!("(?:{tens}|{})", UNITS.join("|"));
    let phrase = format!(r"(?:\d+|(?:{single})\s+hundred(?:\s+(?:and\s+)?{small})?|{small})\b");
    Regex::new(&format!(
        r"(?i)^\s*({phrase})(?:(?:\.|\s+(?:point|dot|subsection|section)\s+)({phrase}))?"
    ))
    .expect("Valid built-in reference pattern")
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

/// A reference imported into a campaign.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Document {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    edition: Option<editions::Edition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) vault: Option<crate::vault_refs::Source>,
    /// Whether this document contributes transcript suggestions.
    #[serde(default = "enabled")]
    pub active: bool,
    /// Stable identifier retained across renames.
    pub id: Uuid,
    /// Editable document title.
    pub title: String,
    /// Sections in reading order.
    pub sections: Vec<Section>,
}

/// A citable part of an imported document.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    /// Section title or identifier.
    pub heading: String,
    /// Text beneath the heading.
    pub body: String,
    /// Source page when available.
    pub page: Option<usize>,
    /// Nesting level in the document outline.
    pub depth: usize,
    citation: Option<String>,
    title: String,
}

/// Location of a matched section in the library.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Citation {
    /// Identifier of the containing document.
    pub document: Uuid,
    /// Zero-based index in the document.
    pub section: usize,
}

/// Evidence for a particular reference link, without guessing a probability.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Evidence {
    /// Matching heading text.
    Title,
    /// A recognised section number or identifier.
    Identifier,
    /// The specific subsection was absent, so the parent matched.
    Parent,
    /// Multiple indexed sections share the matched key.
    Ambiguous,
}

/// Campaign reference collection and lookup index.
#[derive(Clone, Debug, Default)]
pub struct Library {
    /// Imported documents, including inactive ones.
    pub documents: Vec<Document>,
    titles: BTreeMap<String, Vec<Citation>>,
    numbers: BTreeMap<String, Vec<Citation>>,
    title_lengths: BTreeSet<usize>,
}

fn enabled() -> bool {
    true
}

pub(crate) fn writer() -> StorageResult<std::sync::MutexGuard<'static, ()>> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .map_err(|_| invalid("Could not update references."))
}

impl Library {
    /// Build a lookup index for the supplied documents.
    pub fn new(documents: Vec<Document>) -> Self {
        Self::build(documents, false)
    }

    /// Build a separate citation index for named searches without changing
    /// active flags or enabling inactive chips in the original library.
    pub fn including_inactive(&self) -> Self {
        Self::build(self.documents.clone(), true)
    }

    fn build(mut documents: Vec<Document>, include_inactive: bool) -> Self {
        for old in documents.iter_mut().filter(|d| d.archived()) {
            old.active = false;
        }
        let mut library = Self {
            documents,
            ..Self::default()
        };
        for document in library
            .documents
            .iter()
            .filter(|doc| include_inactive || doc.active)
        {
            for (index, section) in document.sections.iter().enumerate() {
                let citation = Citation {
                    document: document.id,
                    section: index,
                };
                if let Some(key) = &section.citation {
                    library
                        .numbers
                        .entry(key.clone())
                        .or_default()
                        .push(citation.clone());
                }
                let title = words(&section.title).join(" ");
                if title.chars().count() >= 4
                    && !matches!(
                        title.as_str(),
                        "overview" | "introduction" | "contents" | "summary" | "conclusion"
                    )
                {
                    library
                        .title_lengths
                        .insert(title.split_whitespace().count());
                    library
                        .titles
                        .entry(title)
                        .or_default()
                        .push(citation.clone());
                }
                // Index short definitions as phrases so quoting the text can also
                // find its subsection without matching isolated common words.
                let definition = section.body.lines().find_map(|line| {
                    let content = CLAUSE
                        .find(line)
                        .map_or(line, |marker| &line[marker.end()..]);
                    content.split(['.', '!', '?']).find_map(|sentence| {
                        let tokens = words(sentence);
                        (6..=22).contains(&tokens.len()).then_some(tokens)
                    })
                });
                if let Some(definition) = definition {
                    library.title_lengths.insert(definition.len());
                    library
                        .titles
                        .entry(definition.join(" "))
                        .or_default()
                        .push(citation);
                }
            }
        }
        library
    }

    // Replication only needs the source projection. Avoid rebuilding the
    // full phrase index every time a linked campaign is polled.
    pub(crate) fn for_replication(folder: &Path) -> StorageResult<Vec<Document>> {
        let value = archive::read_json(&folder.join("References.json"))?;
        if value.is_null() {
            return Ok(Self::load(folder)?.documents);
        }
        Ok(serde_json::from_value(value)?)
    }

    /// Load the campaign library and rebuild its index.
    ///
    /// # Errors
    /// Returns an error if the library cannot be read or decoded.
    pub fn load(folder: &Path) -> StorageResult<Self> {
        let value = archive::read_json(&folder.join("References.json"))?;
        if !value.is_null() {
            return Ok(Self::new(serde_json::from_value(value)?));
        }
        // Older Linux versions saved an index only when the user imported a PDF.
        let legacy = archive::read_json(&folder.join("Codex.json"))?;
        if legacy.is_null() {
            return Ok(Self::default());
        }
        #[derive(Deserialize)]
        struct LegacySection {
            title: String,
            body: String,
            page: usize,
        }
        let sections: BTreeMap<u32, LegacySection> =
            serde_json::from_value(legacy["articles"].clone())?;
        let mut document = Document {
            edition: None,
            vault: None,
            active: true,
            id: Uuid::new_v4(),
            title: "Imported PDF".into(),
            sections: Vec::new(),
        };
        for (number, old) in sections {
            let key = format!("article {number}");
            let section = Section {
                heading: format!("Article {number}: {}", old.title),
                body: old.body,
                page: Some(old.page),
                depth: 0,
                citation: Some(key),
                title: old.title,
            };
            document.sections.push(section);
        }
        document.sections = with_clauses(document.sections);
        // Persist the generated document ID so citation links stay stable across reloads.
        Self::save(folder, std::slice::from_ref(&document))?;
        Ok(Self::new(vec![document]))
    }

    /// Persist the supplied campaign documents.
    ///
    /// # Errors
    /// Fails if the documents cannot be serialized or the library file cannot be replaced.
    pub fn save(folder: &Path, documents: &[Document]) -> StorageResult<()> {
        archive::write_json(
            &folder.join("References.json"),
            &serde_json::to_value(documents)?,
        )
    }

    /// Add documents and return the updated library.
    ///
    /// # Errors
    /// Returns an error if the library cannot be loaded or the additions cannot be saved.
    pub fn append(folder: &Path, documents: Vec<Document>) -> StorageResult<Self> {
        let _guard = writer()?;
        let mut all = Self::load(folder)?.documents;
        Self::extend_unique(&mut all, documents);
        Self::save(folder, &all)?;
        Ok(Self::new(all))
    }

    pub(crate) fn extend_unique(
        all: &mut Vec<Document>,
        additions: impl IntoIterator<Item = Document>,
    ) {
        let mut additions = additions.into_iter().peekable();
        if additions.peek().is_none() {
            return;
        }
        // Each occupied title stores the next suffix to try if reused as a base.
        let mut titles: BTreeMap<_, usize> = all.iter().map(|doc| (doc.title.clone(), 2)).collect();
        for mut document in additions {
            match titles.entry(document.title.clone()) {
                Entry::Vacant(slot) => {
                    slot.insert(2);
                }
                Entry::Occupied(slot) => {
                    let original = document.title;
                    let mut next = *slot.get();
                    loop {
                        let candidate = format!("{original} ({next})");
                        next += 1;
                        if !titles.contains_key(&candidate) {
                            titles.insert(candidate.clone(), 2);
                            document.title = candidate;
                            break;
                        }
                    }
                    // Titles only accumulate during this batch, so no skipped suffix can free up.
                    titles.insert(original, next);
                }
            }
            all.push(document);
        }
    }

    /// Switch citation suggestions for a document on or off.
    ///
    /// # Errors
    /// Fails if the document is missing or the updated library cannot be read or saved.
    pub fn toggle(folder: &Path, id: Uuid) -> StorageResult<Self> {
        let _guard = writer()?;
        let mut documents = Self::load(folder)?.documents;
        let doc = documents
            .iter_mut()
            .find(|doc| doc.id == id)
            .ok_or_else(|| invalid("The reference document could not be found."))?;
        if doc.archived() {
            return Err(invalid("Earlier editions are read-only."));
        }
        doc.active = !doc.active;
        Self::save(folder, &documents)?;
        Ok(Self::new(documents))
    }

    /// Change a document title without replacing its sections.
    ///
    /// # Errors
    /// Rejects invalid titles and missing documents. Reading or saving the library may also
    /// fail.
    pub fn rename(folder: &Path, id: Uuid, title: &str) -> StorageResult<Self> {
        let title = title.trim();
        if title.is_empty() || title.contains(['\n', '\r']) {
            return Err(invalid("Enter a reference name on one line."));
        }
        let _guard = writer()?;
        let mut documents = Self::load(folder)?.documents;
        if documents
            .iter()
            .any(|doc| doc.id != id && doc.title == title)
        {
            return Err(invalid("A reference with that name already exists."));
        }
        let document = documents
            .iter_mut()
            .find(|doc| doc.id == id)
            .ok_or_else(|| invalid("The reference document could not be found."))?;
        if document.archived() {
            return Err(invalid("Earlier editions are read-only."));
        }
        if document.title != title {
            document.title = title.into();
            Self::save(folder, &documents)?;
        }
        Ok(Self::new(documents))
    }

    /// Resolve a citation to its document and section.
    pub fn get(&self, citation: &Citation) -> Option<(&Document, &Section)> {
        let document = self
            .documents
            .iter()
            .find(|doc| doc.id == citation.document)?;
        Some((document, document.sections.get(citation.section)?))
    }

    /// Check for an active chip (None) or a named document in the current index.
    /// Supply the lower-case title from Find, using [Self::including_inactive]
    /// for local named searches that may include disabled documents.
    pub fn matches_reference(&self, text: &str, name: Option<&str>) -> bool {
        self.matches(text)
            .iter()
            .filter_map(|item| self.get(item))
            .any(|(doc, _)| name.map_or(doc.active, |title| doc.title.to_lowercase() == title))
    }

    /// Find citations from documents indexed by this library (active by default).
    pub fn matches(&self, text: &str) -> Vec<Citation> {
        self.matches_with_evidence(text)
            .into_iter()
            .map(|(item, _)| item)
            .collect()
    }

    /// Resolve each link together with the first reason it was selected.
    pub fn matches_with_evidence(&self, text: &str) -> Vec<(Citation, Evidence)> {
        let mut found = Vec::new();
        let mut seen = BTreeSet::new();
        let mut add = |citations: &[Citation], evidence: Evidence| {
            let evidence = if citations.len() > 1 {
                Evidence::Ambiguous
            } else {
                evidence
            };
            found.extend(
                citations
                    .iter()
                    .filter(|item| seen.insert((*item).clone()))
                    .cloned()
                    .map(|item| (item, evidence)),
            );
        };
        for keyword in KEYWORD.find_iter(text) {
            let kind = canonical_kind(keyword.as_str());
            let mut remaining = &text[keyword.end()..];
            if NUMBER.captures(remaining).is_none() {
                if let Some(identifier) = remaining
                    .trim_start()
                    .split(|chr: char| !chr.is_ascii_alphanumeric())
                    .next()
                {
                    if let Some(items) = self
                        .numbers
                        .get(&format!("{kind} {}", identifier.to_ascii_lowercase()))
                    {
                        add(items, Evidence::Identifier);
                    }
                }
                continue;
            }
            while let Some(captures) = NUMBER.captures(remaining) {
                let Some(main) = number(&captures[1]) else {
                    break;
                };
                let key = format!("{kind} {main}");
                let mut specific = key.clone();
                if let Some(second) = captures.get(2).and_then(|value| number(value.as_str())) {
                    specific.push_str(&format!(".{second}"));
                }
                remaining = &remaining[captures[0].len()..];
                while let Some((suffix, rest)) = decimal_suffix(remaining) {
                    specific.push_str(suffix);
                    remaining = rest;
                }
                if let Some(items) = self.numbers.get(&specific) {
                    add(items, Evidence::Identifier);
                } else if let Some(items) = self.numbers.get(&key) {
                    add(items, Evidence::Parent);
                }
                let Some(separator) = JOINER.find(remaining) else {
                    break;
                };
                remaining = &remaining[separator.end()..];
            }
        }
        let tokens = words(text);
        for length in self
            .title_lengths
            .iter()
            .copied()
            .filter(|length| *length <= tokens.len())
        {
            for window in tokens.windows(length) {
                if let Some(items) = self.titles.get(&window.join(" ")) {
                    add(items, Evidence::Title);
                }
            }
        }
        let specific: BTreeSet<_> = found
            .iter()
            .filter_map(|(citation, _)| {
                let (_, section) = self.get(citation)?;
                let (parent, _) = section.citation.as_deref()?.rsplit_once('.')?;
                Some((citation.document, parent.to_owned()))
            })
            .collect();
        found.retain(|(citation, _)| {
            self.get(citation).is_none_or(|(_, section)| {
                section
                    .citation
                    .as_ref()
                    .is_none_or(|key| !specific.contains(&(citation.document, key.clone())))
            })
        });
        found
    }
}

impl Section {
    /// Return the display label for this section.
    pub fn label(&self) -> &str {
        self.heading
            .split_once(": ")
            .filter(|_| self.citation.is_some())
            .map_or(&self.heading, |(label, _)| label)
    }

    /// Return a compact excerpt for the citation tooltip.
    pub fn preview(&self) -> String {
        let summary = self.body.split_whitespace().collect::<Vec<_>>().join(" ");
        if summary.chars().count() <= 215 {
            return summary;
        }
        let prefix: String = summary.chars().take(215).collect();
        format!(
            "{}…",
            prefix
                .rsplit_once(' ')
                .map_or(prefix.as_str(), |(head, _)| head)
        )
    }
}

fn decimal_suffix(text: &str) -> Option<(&str, &str)> {
    let digits = text
        .strip_prefix('.')?
        .bytes()
        .take_while(u8::is_ascii_digit)
        .count();
    (digits > 0).then(|| text.split_at(digits + 1))
}

fn canonical_kind(kind: &str) -> String {
    match kind.to_lowercase().as_str() {
        "appendices" => "appendix".into(),
        "policies" => "policy".into(),
        kind => kind.trim_end_matches('s').to_owned(),
    }
}

fn words(text: &str) -> Vec<String> {
    text.split(|character: char| !character.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect()
}

struct Block {
    text: String,
    page: Option<usize>,
    heading: Option<usize>,
}

impl Document {
    /// Parse a reference file, using extracted page text for PDFs.
    ///
    /// # Errors
    /// Rejects unsupported formats and documents without usable text. Reading or parsing a
    /// document can also fail.
    pub fn import(path: &Path, pdf_pages: Option<Vec<String>>) -> StorageResult<Self> {
        let title = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or("Reference")
            .to_owned();
        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let blocks = match ext.as_str() {
            "pdf" => pdf_pages
                .ok_or_else(|| invalid("This PDF has no extracted text."))?
                .iter()
                .enumerate()
                .flat_map(|(page, text)| {
                    text.lines().map(move |line| Block {
                        text: line.trim().to_owned(),
                        page: Some(page + 1),
                        heading: None,
                    })
                })
                .collect(),
            "md" | "markdown" => markdown_blocks(&std::fs::read_to_string(path)?),
            "docx" => docx_blocks(path)?,
            _ => return Err(invalid("Choose a PDF, DOCX or Markdown file.")),
        };
        let sections = parse_blocks(blocks);
        if sections.is_empty() {
            return Err(invalid("The document contains no readable text."));
        }
        Ok(Self {
            edition: None,
            vault: None,
            active: true,
            id: Uuid::new_v4(),
            title,
            sections,
        })
    }
}

fn markdown_blocks(text: &str) -> Vec<Block> {
    // Keep Obsidian YAML out of the searchable body and heading detector.
    let text = text.trim_start_matches('\u{feff}');
    let mut lines = text.split_inclusive('\n');
    let mut text = text;
    if lines.next().is_some_and(|l| l.trim_end() == "---") {
        let mut offset = text.find('\n').map_or(text.len(), |i| i + 1);
        for line in lines {
            offset += line.len();
            if matches!(line.trim_end(), "---" | "...") {
                text = &text[offset..];
                break;
            }
        }
    }
    let mut blocks: Vec<Block> = Vec::new();
    let mut fence = None;
    for text in text.lines().map(str::trim) {
        if let Some(marker) = ["```", "~~~"]
            .into_iter()
            .find(|marker| text.starts_with(marker))
        {
            if fence == Some(marker) {
                fence = None;
            } else if fence.is_none() {
                fence = Some(marker);
            }
            blocks.push(Block {
                text: text.to_owned(),
                page: None,
                heading: None,
            });
            continue;
        }
        if fence.is_none()
            && text.len() >= 2
            && (text.bytes().all(|byte| byte == b'=') || text.bytes().all(|byte| byte == b'-'))
        {
            if let Some(previous) = blocks
                .last_mut()
                .filter(|block| !block.text.is_empty() && block.heading.is_none())
            {
                previous.heading = Some(usize::from(text.starts_with('-')));
                continue;
            }
        }
        let heading = fence
            .is_none()
            .then(|| MARKDOWN_HEADING.captures(text))
            .flatten();
        let (value, depth) = heading.as_ref().map_or((text, None), |fields| {
            (&fields[2], Some(fields[1].len() - 1))
        });
        blocks.push(Block {
            text: value.into(),
            page: None,
            heading: depth,
        });
    }
    blocks
}

fn docx_blocks(path: &Path) -> StorageResult<Vec<Block>> {
    const WORD: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
    const STRICT_WORD: &str = "http://purl.oclc.org/ooxml/wordprocessingml/main";
    const MAX_DOCX_BYTES: usize = 32 * 1024 * 1024;
    const TOO_LARGE: &str = "The DOCX document text is too large.";
    let mut archive = zip::ZipArchive::new(File::open(path)?)?;
    let mut xml = String::new();
    let mut document = archive.by_name("word/document.xml")?;
    if document.size() > MAX_DOCX_BYTES as u64 {
        return Err(invalid(TOO_LARGE));
    }
    document.read_to_string(&mut xml)?;
    let document = roxmltree::Document::parse(&xml)?;
    let is = |node: roxmltree::Node<'_, '_>, tag: &str| {
        node.has_tag_name((WORD, tag)) || node.has_tag_name((STRICT_WORD, tag))
    };
    let mut blocks = Vec::new();
    let mut remaining = MAX_DOCX_BYTES;
    for paragraph in document.descendants().filter(|node| is(*node, "p")) {
        // Text boxes can contain their own paragraphs. Skip those subtrees here;
        // the outer iterator will visit each nested paragraph separately.
        let owned_nodes = || {
            std::iter::successors(paragraph.first_child(), |node| {
                let child = if is(*node, "p") {
                    None
                } else {
                    node.first_child()
                };
                child.or_else(|| {
                    node.ancestors()
                        .take_while(|ancestor| *ancestor != paragraph)
                        .find_map(|ancestor| ancestor.next_sibling())
                })
            })
            .filter(|node| !is(*node, "p"))
        };
        let value = |tag| {
            owned_nodes()
                .find(|child| is(*child, tag))
                .and_then(|child| {
                    child
                        .attribute((WORD, "val"))
                        .or_else(|| child.attribute((STRICT_WORD, "val")))
                })
        };
        let depth = value("outlineLvl")
            .and_then(|level| level.parse().ok())
            .filter(|level: &usize| *level < 9)
            .or_else(|| {
                let style = value("pStyle")?.to_ascii_lowercase();
                let level = style
                    .strip_prefix("heading")?
                    .trim()
                    .parse::<usize>()
                    .ok()?;
                level.checked_sub(1)
            });
        let mut text = String::new();
        for part in owned_nodes().filter_map(|node| {
            if is(node, "t") {
                node.text()
            } else if is(node, "tab") {
                Some("\t")
            } else if is(node, "br") {
                Some("\n")
            } else {
                None
            }
        }) {
            remaining = remaining
                .checked_sub(part.len())
                .ok_or_else(|| invalid(TOO_LARGE))?;
            text.push_str(part);
        }
        if !text.trim().is_empty() {
            blocks.push(Block {
                text,
                page: None,
                heading: depth,
            });
        }
    }
    Ok(blocks)
}

fn parse_blocks(blocks: Vec<Block>) -> Vec<Section> {
    let mut sections: Vec<Section> = Vec::new();
    let mut previous_blank = true;
    for block in blocks {
        let text = block.text.trim();
        let labeled = LABELED.captures(text).filter(|fields| {
            block.heading.is_some()
                || (block.page.is_some()
                    && (!fields[3].trim().is_empty()
                        || (previous_blank
                            && fields[4].chars().next().is_some_and(char::is_uppercase)
                            && fields[4].split_whitespace().count() <= 10
                            && !fields[4].ends_with('.'))))
        });
        let heading = if let Some(fields) = labeled {
            let title = fields[4].trim().to_owned();
            let kind = canonical_kind(&fields[1]);
            let number = &fields[2];
            let label = format!("{}{} {number}", kind[..1].to_uppercase(), &kind[1..]);
            let heading = if title.is_empty() {
                label
            } else {
                format!("{label}: {title}")
            };
            Some((
                heading,
                title,
                Some(format!("{kind} {}", number.to_lowercase())),
                block.heading.unwrap_or(0),
            ))
        } else if let Some(depth) = block.heading {
            Some((text.to_owned(), text.to_owned(), None, depth))
        } else if previous_blank
            && block.page.is_some()
            && sections.last().is_none_or(|item| item.citation.is_none())
        {
            NUMBERED_HEADING
                .captures(text)
                .map(|fields| {
                    (
                        text.to_owned(),
                        fields[2].to_owned(),
                        Some(format!("section {}", &fields[1])),
                        0,
                    )
                })
                .or_else(|| {
                    let word_count = text.split_whitespace().count();
                    ((2..=10).contains(&word_count)
                        && text
                            .chars()
                            .all(|chr| !chr.is_alphabetic() || chr.is_uppercase()))
                    .then(|| (text.to_owned(), text.to_owned(), None, 0))
                })
        } else {
            None
        };
        previous_blank = text.is_empty();
        if let Some((heading, title, citation, depth)) = heading {
            sections.push(Section {
                heading,
                title,
                citation,
                depth,
                page: block.page,
                body: String::new(),
            });
        } else if !text.is_empty() || !sections.is_empty() {
            let section = if let Some(last) = sections.last_mut() {
                last
            } else {
                sections.push_mut(Section {
                    heading: "Overview".into(),
                    title: String::new(),
                    citation: None,
                    depth: 0,
                    page: block.page,
                    body: String::new(),
                })
            };
            section.body.push_str(text);
            section.body.push('\n');
        }
    }
    with_clauses(sections)
}

fn with_clauses(sections: Vec<Section>) -> Vec<Section> {
    let mut result = Vec::new();
    for mut section in sections {
        section.body = section.body.trim().to_owned();
        let mut children = Vec::<Section>::new();
        if let Some(parent) = section
            .citation
            .as_deref()
            .and_then(|key| key.split_once(' '))
        {
            let prefix = format!("{}.", parent.1);
            for line in section.body.lines() {
                if let Some(fields) = CLAUSE
                    .captures(line)
                    .filter(|fields| fields[1].starts_with(&prefix))
                {
                    let key = format!("{} {}", parent.0, &fields[1]);
                    let label = format!(
                        "{}{} {}",
                        parent.0[..1].to_uppercase(),
                        &parent.0[1..],
                        &fields[1]
                    );
                    let content = line[fields[0].len()..].trim_start();
                    let title = [('“', '”'), ('"', '"')]
                        .into_iter()
                        .find_map(|(open, close)| {
                            content
                                .strip_prefix(open)?
                                .split_once(close)
                                .map(|(term, _)| term.to_owned())
                        })
                        .unwrap_or_default();
                    children.push(Section {
                        heading: label,
                        title,
                        citation: Some(key),
                        depth: section.depth + 1,
                        page: None,
                        body: line.to_owned(),
                    });
                } else if let Some(child) = children.last_mut() {
                    child.body.push('\n');
                    child.body.push_str(line);
                }
            }
        }
        result.push(section);
        result.extend(children);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn append_preserves_first_available_titles() -> StorageResult<()> {
        let folder = tempfile::tempdir()?;
        let document = |title: &str| {
            Document::import(
                &folder.path().join(format!("{title}.pdf")),
                Some(vec!["# Rules\nUse permits.".into()]),
            )
        };
        Library::append(folder.path(), vec![document("Rules (3)")?])?;
        let library = Library::append(
            folder.path(),
            vec![
                document("Rules")?,
                document("Rules")?,
                document("Rules (2)")?,
                document("Rules")?,
                document("rules")?,
            ],
        )?;
        let titles: Vec<_> = library
            .documents
            .iter()
            .map(|doc| doc.title.as_str())
            .collect();
        assert_eq!(
            titles,
            [
                "Rules (3)",
                "Rules",
                "Rules (2)",
                "Rules (2) (2)",
                "Rules (4)",
                "rules"
            ]
        );
        Ok(())
    }

    #[test]
    fn docx_text_box_owns_its_text_and_heading() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("Text box.docx");
        let mut zip = zip::ZipWriter::new(File::create(&path)?);
        zip.start_file(
            "word/document.xml",
            zip::write::SimpleFileOptions::default(),
        )?;
        zip.write_all(br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:v="urn:schemas-microsoft-com:vml"><w:body>
          <w:p><w:r><w:t>Before</w:t><w:pict><v:shape><v:textbox><w:txbxContent>
            <w:p><w:pPr><w:pStyle w:val="Heading2"/></w:pPr><w:r><w:t>Text box heading</w:t></w:r></w:p>
          </w:txbxContent></v:textbox></v:shape></w:pict><w:tab/><w:t>after</w:t><w:br/><w:t>next line</w:t></w:r></w:p>
        </w:body></w:document>"#)?;
        zip.finish()?;

        let blocks = docx_blocks(&path)?;
        assert_eq!(blocks.len(), 2);
        assert_eq!(blocks[0].text, "Before\tafter\nnext line");
        assert_eq!(blocks[0].heading, None);
        assert_eq!(blocks[1].text, "Text box heading");
        assert_eq!(blocks[1].heading, Some(1));
        Ok(())
    }

    #[test]
    fn imported_documents_keep_separate_sections_and_citations() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let markdown = root.path().join("Adventure.md");
        std::fs::write(&markdown, "# Prologue\n\n## Trade Routes\nEvery merchant needs a written permit before crossing.\n\n### Night Protocol\nWait for the bell.\n")?;
        let docx = root.path().join("House Rules.docx");
        let mut zip = zip::ZipWriter::new(File::create(&docx)?);
        zip.start_file(
            "word/document.xml",
            zip::write::SimpleFileOptions::default(),
        )?;
        zip.write_all(br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
          <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Trade Routes</w:t></w:r></w:p>
          <w:p><w:r><w:t>This rule applies to the capital.</w:t></w:r></w:p>
          <w:p><w:pPr><w:outlineLvl w:val="1"/></w:pPr><w:r><w:t>After Hours</w:t></w:r></w:p>
          <w:p><w:r><w:t>Report to the guard.</w:t></w:r></w:p>
        </w:body></w:document>"#)?;
        zip.finish()?;
        let pdf = root.path().join("Handbook.pdf");
        let documents = vec![
            Document::import(&markdown, None)?,
            Document::import(&docx, None)?,
            Document::import(&pdf, Some(vec![
                "Article 23: Registration\n23.1 Give written notice.\n23.5 Every new registration needs a ticket number.\nArticle 64: Other Matters\nMake a report.".into()
            ]))?,
        ];
        let folders = root.path().join(".callnotes");
        Library::append(&folders, documents)?;
        let library = Library::load(&folders)?;
        assert_eq!(library.documents.len(), 3);
        assert_eq!(library.documents[0].sections[2].depth, 2);
        assert_eq!(library.documents[1].sections[1].heading, "After Hours");
        assert_eq!(
            library.matches("We should check the trade routes.").len(),
            2
        );
        assert_eq!(
            library.matches_with_evidence("Trade Routes")[0].1,
            Evidence::Ambiguous
        );
        assert_eq!(
            library.matches_with_evidence("Article 23.5")[0].1,
            Evidence::Identifier
        );
        assert_eq!(
            library.matches_with_evidence("Article 23.9")[0].1,
            Evidence::Parent
        );
        let citations = library.matches("Articles twenty-three point five and sixty-four.");
        let first = library.get(&citations[0]).expect("resolvable citation").1;
        assert_eq!(first.label(), "Article 23.5");
        assert!(first.body.contains("ticket number"));
        assert_eq!(
            library
                .get(&citations[1])
                .expect("resolvable citation")
                .1
                .label(),
            "Article 64"
        );
        assert_eq!(
            library
                .matches("Every merchant needs a written permit before crossing.")
                .len(),
            1
        );
        let inactive = Library::toggle(&folders, citations[0].document)?;
        assert!(inactive.matches("Article 64").is_empty());
        let searchable = inactive.including_inactive();
        let title = inactive
            .get(&citations[0])
            .expect("book")
            .0
            .title
            .to_lowercase();
        assert!(searchable.matches_reference("Article 64", Some(&title)));
        assert!(!searchable.matches_reference("Article 64", None));
        assert!(!inactive.matches_reference("Article 64", Some(&title)));
        assert!(searchable.matches_reference("Trade routes", None));
        assert!(Library::load(&folders)?.get(&citations[0]).is_some());
        Library::toggle(&folders, citations[0].document)?;
        let renamed = Library::rename(&folders, citations[0].document, "  Campaign Handbook  ")?;
        let loaded = Library::load(&folders)?;
        assert_eq!(
            renamed
                .get(&citations[0])
                .expect("resolvable citation")
                .0
                .title,
            "Campaign Handbook"
        );
        assert_eq!(
            loaded
                .get(&citations[0])
                .expect("resolvable citation")
                .0
                .title,
            "Campaign Handbook"
        );
        assert_eq!(
            loaded.matches("Articles twenty-three point five and sixty-four."),
            citations
        );
        assert!(Library::rename(&folders, citations[0].document, "Adventure").is_err());
        assert!(Library::rename(&folders, citations[0].document, " ").is_err());
        Ok(())
    }
}
