//! Localise UI copy at the point of use. Never translate arbitrary values
//! such as a speaker called "Save", paths, feed fields or model input.
use std::{
    collections::HashMap,
    fmt::Display,
    sync::{
        OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
};

type Catalog = HashMap<String, String>;
pub const LANGUAGES: &[(&str, &str, &str)] = &[
    ("en", "English", include_str!("../locales/en.json")),
    ("de", "Deutsch", include_str!("../locales/de.json")),
    ("fr", "Français", include_str!("../locales/fr.json")),
    ("es", "Español", include_str!("../locales/es.json")),
    ("zh-CN", "简体中文", include_str!("../locales/zh-CN.json")),
    ("ja", "日本語", include_str!("../locales/ja.json")),
    ("ko", "한국어", include_str!("../locales/ko.json")),
];

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static CATALOGS: [OnceLock<Catalog>; LANGUAGES.len()] =
    [const { OnceLock::new() }; LANGUAGES.len()];

fn index(code: &str) -> usize {
    LANGUAGES
        .iter()
        .position(|(id, ..)| *id == code)
        .unwrap_or(0)
}

pub fn name(code: &str) -> &'static str {
    LANGUAGES[index(code)].1
}

pub fn select(code: &str) {
    CURRENT.store(index(code), Ordering::Relaxed);
}

pub fn language() -> &'static str {
    LANGUAGES[CURRENT.load(Ordering::Relaxed)].0
}

fn translate(i: usize, source: &str) -> &str {
    let lookup = |i: usize| {
        CATALOGS[i]
            .get_or_init(|| serde_json::from_str(LANGUAGES[i].2).unwrap_or_default())
            .get(source)
            .map(String::as_str)
            .filter(|v| !v.is_empty())
    };
    lookup(i).or_else(|| lookup(0)).unwrap_or(source)
}

pub fn tr(source: &str) -> &str {
    translate(CURRENT.load(Ordering::Relaxed), source)
}

// These formats are for compact labels only. Preserve ISO dates in fields,
// search syntax, imports and saved records.
#[derive(Clone, Copy)]
pub(crate) enum DateLabel {
    Month,
    Day,
    DayAndYear,
}

pub(crate) fn date_label(date: chrono::NaiveDate, style: DateLabel) -> String {
    localized_date(language(), date, style)
}

fn localized_date(locale: &str, date: chrono::NaiveDate, style: DateLabel) -> String {
    use DateLabel::{Day, DayAndYear, Month};
    use chrono::Datelike;
    let pattern = match (locale, style) {
        ("ja" | "zh-CN", Day) => "%-m月%-d日",
        ("ja" | "zh-CN", DayAndYear) => "%Y年%-m月%-d日",
        ("ko", Day) => "%-m월 %-d일",
        ("ko", DayAndYear) => "%Y년 %-m월 %-d일",
        ("de", Day) => "%d.%m.",
        ("de", DayAndYear) => "%d.%m.%Y",
        ("fr" | "es", Day) => "%d/%m",
        ("fr" | "es", DayAndYear) => "%d/%m/%Y",
        (_, Day) => "%d %b",
        (_, DayAndYear) => "%-d %b %Y",
        (_, Month) => {
            let key = date.format("%B").to_string();
            let month = translate(index(locale), &key);
            let year = date.year();
            let template = "{month} {year}";
            return interpolate(
                translate(index(locale), template),
                &[("month", &month), ("year", &year)],
                &[],
            )
            .unwrap_or_else(|| format!("{month} {year}"));
        }
    };
    date.format(pattern).to_string()
}

// Treat interpolation values as opaque. A value containing braces cannot
// introduce another placeholder. Named values can move within the sentence.
fn interpolate(
    mut text: &str,
    named: &[(&str, &dyn Display)],
    args: &[&dyn Display],
) -> Option<String> {
    use std::fmt::Write;
    let mut result = String::with_capacity(text.len());
    let mut args = args.iter();
    while let Some((prefix, after)) = text.split_once('{') {
        let (key, rest) = after.split_once('}')?;
        let value = if key.is_empty() {
            *args.next()?
        } else {
            named.iter().find(|(name, _)| *name == key)?.1
        };
        result.push_str(prefix);
        write!(result, "{value}").ok()?;
        text = rest;
    }
    result.push_str(text);
    args.next().is_none().then_some(result)
}

pub fn render(source: &str, named: &[(&str, &dyn Display)], args: &[&dyn Display]) -> String {
    interpolate(tr(source), named, args)
        .or_else(|| interpolate(source, named, args))
        .unwrap_or_else(|| source.to_owned())
}

macro_rules! tr_format {
    ($source:literal, [$($name:ident),*] $(, $arg:expr)* $(,)?) => {
        $crate::i18n::render($source, &[$((stringify!($name), &$name)),*], &[$(&$arg),*])
    };
}
pub(crate) use tr_format;

// Backend messages have an English wire representation. Localise only
// recognised diagnostics, preserving the path, HTTP status or system text.
pub fn diagnostic(text: &str) -> String {
    if let Some(path) = text.strip_prefix(
        "The generated transcript was edited. Move it aside before publishing again. ",
    ) {
        return tr_format!(
            "The generated transcript was edited. Move it aside before publishing again. {}",
            [],
            path
        );
    }
    if let Some(reason) = text.strip_prefix("Discord audio configuration failed. ") {
        return tr_format!("Discord audio configuration failed. {}", [], reason);
    }
    if let Some(code) = text
        .strip_prefix("Provider returned HTTP ")
        .and_then(|s| s.strip_suffix(". Check the model, API key and quota."))
    {
        return tr_format!(
            "Provider returned HTTP {code}. Check the model, API key and quota.",
            [code]
        );
    }
    tr(text).to_owned()
}

pub fn review_reason(reason: &str) -> String {
    if let Some(score) = reason
        .strip_prefix("Spelling score ")
        .and_then(|s| s.strip_suffix('%'))
    {
        return tr_format!("Spelling score {score}%", [score]);
    }
    if let Some((original, spelling)) = reason
        .strip_prefix("Learned spelling “")
        .and_then(|s| s.strip_suffix('”'))
        .and_then(|s| s.split_once("” → “"))
    {
        return tr_format!(
            "Learned spelling “{original}” → “{spelling}”",
            [original, spelling]
        );
    }
    if let Some((original, spelling)) = reason
        .strip_prefix("Possible campaign term: “")
        .and_then(|s| s.strip_suffix('”'))
        .and_then(|s| s.split_once("” → “"))
    {
        return tr_format!(
            "Possible campaign term: “{original}” → “{spelling}”",
            [original, spelling]
        );
    }
    tr(reason).to_owned()
}

pub fn revision_label(source: &str) -> String {
    match source.split_once(" #") {
        Some((action @ ("Undo" | "Redo" | "Restore"), seq)) => format!("{} #{seq}", tr(action)),
        _ => tr(source).to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knowledge_date_labels_follow_the_application_language() {
        use DateLabel::{Day, DayAndYear, Month};
        let date = chrono::NaiveDate::from_ymd_opt(2026, 10, 2).expect("sample");
        for (code, month, day, full) in [
            ("en", "October 2026", "02 Oct", "2 Oct 2026"),
            ("de", "Oktober 2026", "02.10.", "02.10.2026"),
            ("fr", "octobre 2026", "02/10", "02/10/2026"),
            ("es", "octubre de 2026", "02/10", "02/10/2026"),
            ("ja", "2026年10月", "10月2日", "2026年10月2日"),
            ("zh-CN", "2026年10月", "10月2日", "2026年10月2日"),
            ("ko", "2026년 10월", "10월 2일", "2026년 10월 2일"),
        ] {
            assert_eq!(localized_date(code, date, Month), month);
            assert_eq!(localized_date(code, date, Day), day);
            assert_eq!(localized_date(code, date, DayAndYear), full);
        }
    }

    #[test]
    fn placeholders_are_not_reinterpreted() {
        assert_eq!(
            interpolate(
                "{speaker}: {} {}",
                &[("speaker", &"{}")],
                &[&"{speaker}", &5]
            )
            .as_deref(),
            Some("{}: {speaker} 5")
        );
        assert_eq!(translate(index("unknown"), "Settings"), "Settings");
        assert_eq!(translate(index("fr"), "missing message"), "missing message");
    }

    #[test]
    fn diagnostics_preserve_dynamic_values() {
        let term = "Possible campaign term: “{speaker}” → “Save”";
        assert_eq!(review_reason(term), term);
        assert_eq!(revision_label("Undo #102"), "Undo #102");
        let path =
            "The generated transcript was edited. Move it aside before publishing again. /{a}/b";
        assert_eq!(diagnostic(path), path);
        assert_eq!(translate(index("de"), "Settings"), "Einstellungen");
        assert_eq!(translate(index("fr"), "Settings"), "Paramètres");
    }

    #[test]
    fn bundled_translations_match_the_english_catalog() {
        let english: Catalog = serde_json::from_str(LANGUAGES[0].2).expect("valid JSON fixture");
        let placeholders = |text: &str| {
            let mut names: Vec<_> = text
                .split('{')
                .skip(1)
                .map(|v| {
                    v.split_once('}')
                        .expect("closed translation placeholder")
                        .0
                        .to_owned()
                })
                .collect();
            names.sort();
            names
        };
        for &(code, _, json) in LANGUAGES {
            let catalog: Catalog = serde_json::from_str(json).expect("valid JSON fixture");
            for (key, source) in &english {
                let value = catalog
                    .get(key)
                    .unwrap_or_else(|| panic!("{code}: missing {key}"));
                assert!(!value.trim().is_empty(), "{code}: {key}");
                assert_eq!(placeholders(source), placeholders(value), "{code}: {key}");
            }
            assert_eq!(catalog.len(), english.len(), "{code}");
        }
    }
}
