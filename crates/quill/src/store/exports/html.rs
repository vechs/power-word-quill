//! A self-contained, offline transcript. Only fixed code is executable.
//! Keep campaign content in escaped text nodes and timings in numeric attributes.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha256};
use std::io::Read;

const TRANSCRIPT_SCRIPT: &str = concat!(
    include_str!("../../../../quill_server/web/player.js"),
    include_str!("transcript.js")
);
const MUTED_SCRIPT: &str = include_str!("muted_player.js");

// Browsers normalise line endings before checking inline script hashes.
fn script_hash(script: &str) -> String {
    STANDARD.encode(Sha256::digest(script.replace("\r\n", "\n").as_bytes()))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

pub(super) fn write(
    out: &mut impl Write,
    title: &str,
    rows: &[Row],
    sources: &[PathBuf],
) -> StorageResult<()> {
    let title = escape(title);
    let hash = script_hash(TRANSCRIPT_SCRIPT);
    writeln!(
        out,
        r#"<!doctype html>
<html lang="{}"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'sha256-{hash}'; media-src blob:; base-uri 'none'; form-action 'none'">
<title>{title} · Power Word Quill</title>
<style>{}</style></head>
<body><header><small>POWER WORD QUILL</small><h1>{title}</h1>
<div><input type="search" id="query" aria-label="{2}" placeholder="{2}"><output id="count" aria-live="polite"></output></div>"#,
        crate::i18n::language(),
        concat!(
            include_str!("transcript.css"),
            include_str!("../../../../quill_server/web/controls.css")
        ),
        escape(tr("Search transcript"))
    )?;
    if !sources.is_empty() {
        let labels = [
            "Recording",
            "Play recording",
            "Pause recording",
            "Recording position",
            "Slower",
            "Reset playback speed",
            "Faster",
            "Muted",
            "{name} volume",
            "No audio recording is available for this entry.",
        ]
        .map(|key| (key, tr(key)));
        let labels = escape(&serde_json::to_string(&labels)?);
        writeln!(
            out,
            r#"<audio preload="none" data-labels="{labels}"></audio>"#
        )?;
    }
    writeln!(
        out,
        r#"</header><main><p id="empty" hidden>{}</p>"#,
        escape(tr("No matches"))
    )?;
    let mut previous = None;
    for row in rows {
        if previous != Some(row.line.session) {
            if previous.is_some() {
                writeln!(out, "</section>")?;
            }
            writeln!(out, "<section><h2>{}</h2>", escape(row.session))?;
            previous = Some(row.line.session);
        }
        let time = clock(row.line.time);
        write!(out, "<article>")?;
        if let Some(track) = row.track {
            write!(
                out,
                r#"<button data-source="{track}" data-ms="{}">▶ {time}</button>"#,
                row.offset
            )?;
        } else {
            write!(out, "<time>{time}</time>")?;
        }
        writeln!(
            out,
            "<strong>{}</strong><p>{}</p></article>",
            escape(&row.speaker()),
            escape(&row.line.text)
        )?;
    }
    writeln!(out, "</section></main>")?;
    embed_tracks(out, sources)?;
    writeln!(out, "<script>{}</script></body></html>", TRANSCRIPT_SCRIPT)?;
    Ok(())
}

fn embed_tracks(out: &mut impl Write, sources: &[PathBuf]) -> StorageResult<()> {
    if !sources.is_empty() {
        let staging = tempfile::tempdir()?;
        let mut buf = vec![0; 3 * 512 * 1024];
        for (index, path) in sources.iter().enumerate() {
            let temporary = staging.path().join(format!("{index}.mp3"));
            audio::mp3(path, &temporary)?;
            let mut file = fs::File::open(&temporary)?;
            embedded_chunks(out, &mut file, &mut buf, index)?;
            drop(file);
            fs::remove_file(temporary)?;
        }
    }
    Ok(())
}

fn embedded_chunks(
    out: &mut impl Write,
    audio: &mut impl Read,
    buf: &mut [u8],
    index: usize,
) -> io::Result<()> {
    loop {
        let n = audio.read(buf)?;
        if n == 0 {
            return Ok(());
        }
        writeln!(
            out,
            r#"<script type="application/octet-stream" data-part="{index}">{}</script>"#,
            STANDARD.encode(&buf[..n])
        )?;
    }
}

// Only the redacted PCM and generic, translated player controls. This path
// has no access to the private archive or ordinary export rows.
pub(super) fn muted_player(out: &mut impl Write, wav: &mut impl Read) -> io::Result<()> {
    let title = escape(tr("Muted recording"));
    let hash = script_hash(MUTED_SCRIPT);
    writeln!(
        out,
        r#"<!doctype html>
<html lang="{}"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; script-src 'sha256-{hash}'; media-src blob:; base-uri 'none'; form-action 'none'">
<title>{title} · Power Word Quill</title>
<style>{}</style></head>
<body><header><small>POWER WORD QUILL</small><h1>{title}</h1>
<audio controls aria-label="{title}" preload="metadata"></audio></header>
<main><noscript>{}</noscript><p role="status" hidden>{}</p><p id="failure" hidden>{}</p></main>"#,
        crate::i18n::language(),
        include_str!("transcript.css"),
        escape(tr("Open this file in a browser with JavaScript enabled.")),
        escape(tr("Loading…")),
        escape(tr("No recording is available for this selection.")),
    )?;
    embedded_chunks(out, wav, &mut vec![0; 3 * 512 * 1024], 0)?;
    writeln!(out, "<script>{}</script></body></html>", MUTED_SCRIPT)
}

// The hosted player needs no scripts. The server accepts exactly this
// page and its one fixed, relative WAV URL under the private link.
pub(super) fn hosted_muted_player() -> String {
    let title = escape(tr("Muted recording"));
    format!(
        r#"<!doctype html>
<html lang="{}"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; media-src 'self'; base-uri 'none'; form-action 'none'">
<title>{title} · Power Word Quill</title>
<style>{}</style></head>
<body><header><small>POWER WORD QUILL</small><h1>{title}</h1>
<audio controls aria-label="{title}" preload="metadata" src="muted.wav"></audio>
</header></body></html>"#,
        crate::i18n::language(),
        include_str!("transcript.css"),
    )
}
