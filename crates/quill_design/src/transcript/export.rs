//! Content counts for a reviewed snapshot. No dialogue or identifiers are retained.
/// Non-sensitive export counts for the selected session.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ExportInventory {
    total: usize,
    timed: usize,
}

impl ExportInventory {
    /// Only nonempty speech with an actual recording clock can become a cue.
    pub fn cue(text: &str, offset: Option<u64>) -> Option<u64> {
        offset.filter(|_| !text.trim().is_empty())
    }

    /// Count a whole approved session once, independently of the visible filters.
    pub fn count<'a>(rows: impl Iterator<Item = (&'a str, Option<u64>)>) -> Self {
        rows.fold(Self::default(), |mut counts, (text, offset)| {
            counts.total += 1;
            counts.timed += usize::from(Self::cue(text, offset).is_some());
            counts
        })
    }

    /// Included and omitted entries in the selected portable format.
    pub fn preview(self, extension: &str) -> Option<(usize, usize)> {
        match extension {
            "srt" | "vtt" => Some((self.timed, self.total - self.timed)),
            "html" | "md" | "csv" | "txt" => Some((self.total, 0)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subtitle_and_document_previews_count_different_rows() {
        let rows = [("Hi", Some(0)), ("  ", Some(6)), ("Untimed", None)];
        let count = ExportInventory::count(rows.into_iter());
        for ext in ["srt", "vtt"] {
            assert_eq!(count.preview(ext), Some((1, 2)));
        }
        for ext in ["txt", "md", "html", "csv"] {
            assert_eq!(count.preview(ext), Some((3, 0)));
        }
        assert_eq!(count.preview("other"), None);
    }
}
