//! Compute a bounded, display-only diff once per reviewed revision.
//! Both full texts remain visible. Nothing here supplies the publication body.
use super::*;
use gpui::{HighlightStyle, StyledText};
use std::ops::Range;

type Ranges = Vec<Range<usize>>;

pub(super) struct Comparison {
    pub before: String,
    removed: Ranges,
    added: Ranges,
}

impl Comparison {
    pub fn new(before: String, after: &str) -> Self {
        let (removed, added) = changes(&before, after);
        Self {
            before,
            removed,
            added,
        }
    }

    pub fn changed(&self) -> bool {
        !self.removed.is_empty() || !self.added.is_empty()
    }

    pub fn text(&self, proposal: Option<&str>) -> StyledText {
        let (text, ranges) = match proposal {
            Some(text) => (text, &self.added),
            None => (self.before.as_str(), &self.removed),
        };
        let style = HighlightStyle {
            background_color: Some(color(SELECTED).into()),
            strikethrough: proposal.is_none().then_some(gpui::StrikethroughStyle {
                thickness: px(1.),
                ..Default::default()
            }),
            underline: proposal.is_some().then_some(gpui::UnderlineStyle {
                thickness: px(1.),
                ..Default::default()
            }),
            ..Default::default()
        };
        StyledText::new(text.to_owned()).with_highlights(ranges.iter().cloned().map(|r| (r, style)))
    }
}

fn mark(ranges: &mut Ranges, offset: &mut usize, length: usize) {
    let start = *offset;
    *offset += length;
    if let Some(previous) = ranges.last_mut().filter(|r| r.end == start) {
        previous.end = *offset;
    } else if length > 0 {
        ranges.push(start..*offset);
    }
}

// Include each delimiter to retain byte offsets and avoid slicing a formatted
// word or an emoji sequence. Trim identical ends before allocating the table.
fn changes(before: &str, after: &str) -> (Ranges, Ranges) {
    // Trim equal edges as streams. Even an all-space 1 MiB note must
    // never require a separate allocation for every delimiter.
    let prefix: usize = before
        .split_inclusive(char::is_whitespace)
        .zip(after.split_inclusive(char::is_whitespace))
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len())
        .sum();
    let mut i = prefix;
    let mut j = prefix;
    let suffix: usize = before[prefix..]
        .split_inclusive(char::is_whitespace)
        .rev()
        .zip(after[prefix..].split_inclusive(char::is_whitespace).rev())
        .take_while(|(a, b)| a == b)
        .map(|(a, _)| a.len())
        .sum();
    let old_text = &before[prefix..before.len() - suffix];
    let new_text = &after[prefix..after.len() - suffix];
    let old: Vec<_> = old_text
        .split_inclusive(char::is_whitespace)
        .take(257)
        .collect();
    let new: Vec<_> = new_text
        .split_inclusive(char::is_whitespace)
        .take(257)
        .collect();
    let (mut removed, mut added) = (Vec::new(), Vec::new());
    if old.is_empty() || new.is_empty() || old.len().max(new.len()) > 256 {
        mark(&mut removed, &mut i, old_text.len());
        mark(&mut added, &mut j, new_text.len());
        return (removed, added);
    }
    let width = new.len() + 1;
    let mut matches = vec![0_u16; width * (old.len() + 1)];
    for a in (0..old.len()).rev() {
        for b in (0..new.len()).rev() {
            let cell = a * width + b;
            matches[cell] = if old[a] == new[b] {
                1 + matches[cell + width + 1]
            } else {
                matches[cell + width].max(matches[cell + 1])
            };
        }
    }
    let (mut a, mut b) = (0, 0);
    while a < old.len() || b < new.len() {
        let cell = a * width + b;
        if a < old.len() && b < new.len() && old[a] == new[b] {
            i += old[a].len();
            j += new[b].len();
            a += 1;
            b += 1;
        } else if b == new.len() || (a < old.len() && matches[cell + width] >= matches[cell + 1]) {
            mark(&mut removed, &mut i, old[a].len());
            a += 1;
        } else {
            mark(&mut added, &mut j, new[b].len());
            b += 1;
        }
    }
    (removed, added)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_insertions_and_removals_keep_unicode_boundaries() {
        let old = "港で 👩🏽‍🚀 meets Robin the guide.\nGo south now.";
        let new = "港で 🧭 meets Robin.\nGo east now.";
        let (removed, added) = changes(old, new);
        assert_eq!(
            removed.iter().map(|r| &old[r.clone()]).collect::<Vec<_>>(),
            ["👩🏽‍🚀 ", "Robin the guide.\n", "south "]
        );
        assert_eq!(
            added.iter().map(|r| &new[r.clone()]).collect::<Vec<_>>(),
            ["🧭 ", "Robin.\n", "east "]
        );
        assert_eq!(changes(old, old), (vec![], vec![]));
        let (removed, added) = changes("a b", "a c b");
        assert!(removed.is_empty() && added.len() == 1);
        assert_eq!(added[0], 2..4);
        assert_eq!(changes("a c b", "a b"), (added, removed));
        assert_eq!(changes("", ""), (vec![], vec![]));
    }

    #[test]
    fn repeated_words_keep_the_same_unmarked_text_on_both_sides() {
        let samples: Vec<String> = (0..64)
            .map(|mask| {
                (0..6)
                    .map(|bit| {
                        if mask & (1 << bit) == 0 {
                            "海 "
                        } else {
                            "bay\n"
                        }
                    })
                    .collect()
            })
            .collect();
        let unmarked = |text: &str, ranges: Ranges| {
            let mut result = text.to_owned();
            for range in ranges.into_iter().rev() {
                result.replace_range(range, "");
            }
            result
        };
        for before in &samples {
            for after in &samples {
                let (removed, added) = changes(before, after);
                assert_eq!(unmarked(before, removed), unmarked(after, added));
            }
        }
    }

    #[test]
    fn large_rewrites_collapse_to_one_band_but_local_edits_stay_precise() {
        let old = "a ".repeat(16000);
        let new = "b ".repeat(16000);
        let (removed, added) = changes(&old, &new);
        assert_eq!(removed.len(), 1);
        assert_eq!(added.len(), 1);
        assert_eq!(removed[0], 0..old.len());
        assert_eq!(added[0], 0..new.len());
        let change = format!("{old}new word");
        let (_, added) = changes(&old, &change);
        assert_eq!(added.len(), 1);
        assert_eq!(&change[added[0].clone()], "new word");
    }
}
