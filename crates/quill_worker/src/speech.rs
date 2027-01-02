//! Keep only reviewable speech from whisper.cpp's full JSON. In particular,
//! the decoder's system information and paths must never leave this host.
use serde::{Deserialize, Serialize};
use std::{fs::File, io::BufReader, path::Path};
use uuid::Uuid;

#[derive(Deserialize)]
struct Output {
    transcription: Vec<Line>,
}
#[derive(Deserialize)]
struct Line {
    text: String,
    offsets: Span,
    #[serde(default)]
    tokens: Vec<Token>,
}
#[derive(Deserialize)]
struct Span {
    from: u32,
    to: u32,
}
#[derive(Deserialize)]
struct Token {
    text: String,
    offsets: Option<Span>,
    p: Option<f32>,
}

#[derive(Serialize)]
pub(super) struct Speech {
    upload_id: Uuid,
    segments: Vec<Segment>,
}
mod turns;
impl Speech {
    // The decoder sees just the selected clip. Every reported offset must use
    // the original recording clock, including the confidence word seeks.
    pub(super) fn rebase(mut self, window: Option<(u32, u32)>) -> Option<Self> {
        if let Some((start, end)) = window {
            for segment in &mut self.segments {
                segment.start_ms = start.checked_add(segment.start_ms)?;
                segment.end_ms = start.checked_add(segment.end_ms)?.min(end);
                if segment.start_ms >= end {
                    return None;
                }
                for word in &mut segment.words {
                    word.start_ms = start.checked_add(word.start_ms)?;
                    word.end_ms = start.checked_add(word.end_ms)?.min(end);
                    if word.start_ms >= end {
                        return None;
                    }
                }
            }
        }
        Some(self)
    }
}

#[derive(Serialize)]
struct Segment {
    start_ms: u32,
    end_ms: u32,
    text: String,
    words: Vec<Word>,
    #[serde(skip_serializing_if = "Option::is_none")]
    speaker_number: Option<u8>,
}
#[derive(Serialize)]
struct Word {
    start_ms: u32,
    end_ms: u32,
    text: String,
    confidence: Option<f32>,
}

// English words can span several tokens, including punctuation. Do not offer
// word seeks when the tokens don't account for the entire displayed phrase.
fn words(line: &Line) -> Option<Vec<Word>> {
    let mut words: Vec<Word> = Vec::new();
    let mut space = true;
    for token in &line.tokens {
        if token.text.starts_with("[_") && token.text.ends_with(']') {
            continue;
        }
        let Some(text) = token.text.split_whitespace().next() else {
            space |= !token.text.is_empty();
            continue;
        };
        if text != token.text.trim() {
            return None;
        }
        let span = token.offsets.as_ref()?;
        let start_ms = span.from.max(line.offsets.from);
        let end_ms = span.to.min(line.offsets.to);
        if start_ms > end_ms || words.last().is_some_and(|w| start_ms < w.start_ms) {
            return None;
        }
        let confidence = token.p.filter(|p| (0.0..=1.0).contains(p));
        if space || token.text.starts_with(char::is_whitespace) {
            words.push(Word {
                start_ms,
                end_ms,
                text: text.to_owned(),
                confidence,
            });
        } else {
            let word = words.last_mut()?;
            word.end_ms = word.end_ms.max(end_ms);
            word.text.push_str(text);
            word.confidence = word.confidence.zip(confidence).map(|(a, b)| a.min(b));
        }
        space = token.text.ends_with(char::is_whitespace);
    }
    (words.len() <= 512
        && line
            .text
            .split_whitespace()
            .eq(words.iter().map(|w| w.text.as_str())))
    .then_some(words)
}

fn parse(upload_id: Uuid, output: Output, result: &str) -> Option<Speech> {
    let mut segments = Vec::new();
    let mut last = 0;
    for line in output.transcription {
        if line.text.trim().is_empty() {
            continue;
        }
        let start_ms = line.offsets.from;
        let end_ms = line.offsets.to;
        if start_ms < last
            || start_ms > end_ms
            || line.text.len() > 16384
            || segments.len() >= 16384
        {
            return None;
        }
        last = start_ms;
        segments.push(Segment {
            start_ms,
            end_ms,
            words: words(&line).unwrap_or_default(),
            speaker_number: None,
            text: line.text.trim().to_owned(),
        });
    }
    if segments.is_empty()
        || !segments
            .iter()
            .flat_map(|s| s.text.split_whitespace())
            .eq(result.split_whitespace())
    {
        return None;
    }
    Some(Speech {
        upload_id,
        segments,
    })
}

pub(super) fn read(path: &Path, upload_id: Uuid, result: &str) -> Option<Speech> {
    let file = File::open(path).ok()?;
    if file.metadata().ok()?.len() > 64 * 1024 * 1024 {
        return None;
    }
    parse(
        upload_id,
        serde_json::from_reader(BufReader::new(file)).ok()?,
        result,
    )
}

#[derive(Default, Serialize)]
pub(super) struct Completion {
    result: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) usage: Option<super::language::Usage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    speech: Option<Speech>,
}
impl Completion {
    pub(super) fn new(text: String, speech: Option<Speech>) -> Self {
        Self {
            result: Some(text),
            usage: None,
            speech,
        }
    }
    pub(super) fn body(mut self, limit: usize) -> serde_json::Result<Vec<u8>> {
        let mut bytes = serde_json::to_vec(&self)?;
        if bytes.len() > limit
            && let Some(speech) = &mut self.speech
        {
            for segment in &mut speech.segments {
                segment.words.clear();
            }
            bytes = serde_json::to_vec(&self)?;
            if bytes.len() > limit {
                self.speech = None;
                bytes = serde_json::to_vec(&self)?;
            }
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn speech_wire_contract() {
        let case: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/server/fixtures/speech-wire.json"
        ))
        .expect("synthetic decoder and completion");
        let upload = serde_json::from_value(case["upload"].clone()).expect("upload");
        let window = serde_json::from_value(case["window"].clone()).expect("window");
        let expected = &case["completion"];
        let text = expected["result"].as_str().expect("decoder text");
        let dir = tempfile::tempdir().expect("isolated output");
        let decoder = dir.path().join("decoder.json");
        let turns = dir.path().join("turns.json");
        std::fs::write(&decoder, case["decoder"].to_string()).expect("decoder");
        std::fs::write(&turns, case["turns"].to_string()).expect("turns");
        let mut detail = read(&decoder, upload, text).expect("decoder output");
        detail.attribute(&turns).expect("speaker labels");
        let body = Completion::new(text.to_owned(), detail.rebase(Some(window)))
            .body(8 * 1024 * 1024)
            .expect("completion");
        let wire: serde_json::Value = serde_json::from_slice(&body).expect("wire JSON");
        assert_eq!(&wire, expected);
    }

    fn sample() -> Output {
        serde_json::from_value(json!({
            "params":{"model":"/private/model.bin"},
            "transcription":[{
                "text":" Café docked!", "offsets":{"from":100,"to":700},
                "tokens":[
                    {"text":"[_BEG_]"},
                    {"text":" Caf","offsets":{"from":80,"to":200},"p":0.88},
                    {"text":"é","offsets":{"from":200,"to":250},"p":0.61},
                    {"text":" docked","offsets":{"from":260,"to":580}},
                    {"text":"!","offsets":{"from":580,"to":740},"p":1.0},
                    {"text":"[_TT_1]"}
                ]
            }]
        }))
        .expect("fixture")
    }
    const TEXT: &str = " Café docked!\n";
    #[test]
    fn groups_tokens_preserves_missing_scores_and_discards_paths() {
        let speech = parse(Uuid::nil(), sample(), TEXT).expect("speech");
        let words = &speech.segments[0].words;
        assert_eq!(words[0].text, "Café");
        assert_eq!((words[0].start_ms, words[0].end_ms), (100, 250));
        assert_eq!(words[0].confidence, Some(0.61));
        assert_eq!(words[1].confidence, None);
        assert_eq!(words[1].end_ms, 700);
        assert!(
            !serde_json::to_string(&speech)
                .expect("JSON")
                .contains("private")
        );
    }

    #[test]
    fn degrade_missing_inconsistent_or_oversized_timing() {
        assert!(parse(Uuid::nil(), sample(), "wrong text").is_none());
        let mut output = sample();
        output.transcription[0].tokens[1].offsets = None;
        let speech = parse(Uuid::nil(), output, TEXT).expect("segment");
        assert!(speech.segments[0].words.is_empty());
        let body = |limit| {
            let value = Completion::new(TEXT.into(), parse(Uuid::nil(), sample(), TEXT));
            serde_json::from_slice::<serde_json::Value>(&value.body(limit).expect("body"))
                .expect("JSON")
        };
        assert_eq!(body(250)["speech"]["segments"][0]["words"], json!([]));
        assert_eq!(body(100), json!({"result":TEXT}));
    }
}
