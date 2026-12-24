//! Resolve optional word data only on demand, by the exact visible IDs in
//! the original snapshot. Never hold a database read lock while serving bytes.
use super::*;
use quill_core::timing::Word;
use std::{borrow::Cow, collections::HashMap, ops::Range};

pub(super) struct Timed {
    pub(super) id: Uuid,
    pub(super) seq: usize,
    // Read the projected text back only when needed, without retaining a
    // second transcript or exposing a corrected line's old words.
    pub(super) span: Range<usize>,
}

impl Site {
    pub(super) async fn confidence(&self) -> Result<&[u8], &'static str> {
        self.confidence
            .get_or_init(|| async {
                let snapshot = Arc::clone(&self.snapshot);
                tokio::task::spawn_blocking(move || snapshot.word_data())
                    .await
                    .unwrap_or(Err("500 Internal Server Error"))
            })
            .await
            .as_deref()
            .map_err(|code| *code)
    }
}

impl Snapshot {
    fn word_data(&self) -> Result<Vec<u8>, &'static str> {
        if self.timed.is_empty() {
            return Ok(Vec::new());
        }
        if !self.current() {
            return Err("409 Conflict");
        }
        let folder = &self.library.folder;
        let session = self.session.id;
        let result = Index::session_snapshot(folder, session, &self.revision)
            .and_then(|index| {
                let mut output = Vec::new();
                for batch in self.timed.chunks(256) {
                    let ids = batch.iter().map(|t| t.id).collect::<Vec<_>>();
                    self.write_words(&mut output, batch, &index.words_batch(&ids)?)?;
                }
                Ok(output)
            })
            .or_else(|_| -> StorageResult<_> {
                let data = Library::from_archive(folder, Some(session))?;
                let words = data
                    .lines
                    .into_iter()
                    .filter(|l| {
                        l.session == session && l.foundry.is_none() && !data.binned.contains(&l.id)
                    })
                    .map(|l| (l.id, l.words))
                    .collect();
                let mut output = Vec::new();
                self.write_words(&mut output, &self.timed, &words)?;
                Ok(output)
            });
        if !self.current() {
            return Err("409 Conflict");
        }
        result.map_err(|_| "500 Internal Server Error")
    }

    fn write_words(
        &self,
        output: &mut Vec<u8>,
        timed: &[Timed],
        words: &HashMap<Uuid, Vec<Word>>,
    ) -> StorageResult<()> {
        #[derive(Deserialize)]
        struct Speech<'a> {
            #[serde(borrow)]
            text: Cow<'a, str>,
        }
        #[derive(Serialize)]
        struct Details<'a> {
            seq: usize,
            words: &'a [Word],
        }
        for row in timed {
            let Some(words) = words.get(&row.id).filter(|w| !w.is_empty()) else {
                continue;
            };
            let line: Speech<'_> = serde_json::from_slice(&self.feed[row.span.clone()])?;
            if line
                .text
                .split_whitespace()
                .eq(words.iter().map(|word| word.text.trim()))
            {
                serde_json::to_writer(
                    &mut *output,
                    &Details {
                        seq: row.seq,
                        words,
                    },
                )?;
                output.push(b'\n');
                if output.len() > MAX_BYTES {
                    return Err(io::Error::other("Word data exceeds 32 MiB.").into());
                }
            }
        }
        Ok(())
    }
}
