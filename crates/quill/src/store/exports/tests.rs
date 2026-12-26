use super::*;
use quill_core::{chapters, recording};
use tempfile::TempDir;

struct Fixture {
    root: TempDir,
    library: Library,
    campaign: campaigns::Campaign,
    session: Uuid,
    entries: Vec<Line>,
}

impl Fixture {
    fn new() -> StorageResult<Self> {
        let root = tempfile::tempdir()?;
        let campaign = campaigns::create(root.path(), "Ferry Night", "Test")?;
        let library = Library {
            folder: root.path().join(&campaign.name).join(".callnotes"),
        };
        let session = Uuid::new_v4();
        let mut feed = Feed::open(&library, session)?;
        let mut entries = Vec::new();
        for (index, text) in [
            "=1+2, \"hello\"\n</script><img onerror=x>",
            "Hidden meeting",
            "Café 船旅",
            "A safe arrival",
        ]
        .iter()
        .enumerate()
        {
            let line: Line = serde_json::from_value(json!({
                "id":Uuid::new_v4(),"session":session,"sessionStart":100.,"time":150.+index as f64,
                "speaker":"Taylor","actor":"Sailor","source":"Discord","text":text,
                "recordingOffset":0.125+0.25*index as f64,"durationMs":100
            }))?;
            feed.speech(&line, 0.)?;
            entries.push(line);
        }
        feed.publish_due(1.)?;
        library.set_line_bin(&entries[1], true)?;
        let package = library.package(session)?;
        write(&package.join("recording-start.json"), &100.)?;
        let mut recorder = recording::Recorder::new(package.join("recording.wav"), 0.)?;
        recorder.ingest(&vec![0.25; 16000], true, 0.);
        recorder.ingest(&vec![0.5; 16000], false, 0.);
        assert!(recorder.finish()?);
        Ok(Self {
            root,
            library,
            campaign,
            session,
            entries,
        })
    }

    fn export(&self, format: Format, selected: &[usize]) -> StorageResult<PathBuf> {
        let request = Request {
            format,
            session: Some(self.session),
            clips: selected.iter().map(|&i| self.entries[i].id).collect(),
            multi_track: false,
        };
        let path = self
            .root
            .path()
            .join(format!("Shared.{}", request.extension()));
        request.save(
            &self.library,
            &path,
            self.campaign.clone(),
            &quill_core::references::Library::default(),
        )?;
        Ok(path)
    }
}

#[test]
fn share_formats_use_recording_time_escape_data_and_exclude_the_bin() -> StorageResult<()> {
    let fixture = Fixture::new()?;
    for format in [
        Format::Srt,
        Format::WebVtt,
        Format::Text,
        Format::Markdown,
        Format::Html(false),
        Format::Csv,
    ] {
        let text = fs::read_to_string(fixture.export(format, &[])?)?;
        assert!(!text.contains("Hidden meeting"));
        assert!(text.contains("Taylor"));
        match format {
            Format::Srt => assert!(text.starts_with("1\n00:00:00,125 --> 00:00:00,225")),
            Format::WebVtt => {
                assert!(text.starts_with("WEBVTT\n\n1\n00:00:00.125 --> 00:00:00.225"));
                assert!(!text.contains("<img"));
            }
            Format::Csv => assert!(text.contains("\"'=1+2, \"\"hello\"\"")),
            Format::Html(_) => {
                assert!(text.contains("&lt;/script&gt;&lt;img onerror=x&gt;"));
                assert!(!text.contains("<img"));
                assert!(!text.contains("<audio"));
            }
            _ => assert!(text.contains("Café 船旅")),
        }
    }
    assert_eq!(stamp(44_013_014, false), "12:13:33,014");
    Ok(())
}

#[test]
fn pdf_paginates_and_preserves_unicode_text_maps() -> StorageResult<()> {
    let fixture = Fixture::new()?;
    let row = Row {
        line: &fixture.entries[2],
        session: "Le voyage",
        offset: 625,
        track: None,
    };
    let mut pdf = std::io::Cursor::new(Vec::new());
    let rows = std::iter::repeat_with(|| Row { ..row })
        .take(80)
        .collect::<Vec<_>>();
    pdf::write(&mut pdf, "Northbound", &rows)?;
    let bytes = pdf.into_inner();
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.starts_with("%PDF-1.7") && text.ends_with("%%EOF\n"));
    assert!(text.matches("/Type /Page ").count() > 1);
    assert!(text.contains("<00E9>") && text.contains("<8239>"));
    let offset = text
        .lines()
        .rev()
        .nth(1)
        .expect("xref offset")
        .parse::<usize>()?;
    assert!(bytes[offset..].starts_with(b"xref\n"));
    Ok(())
}

#[test]
fn audio_uses_compact_clock_for_clips_and_ignores_scenes_for_chapter_ends() -> StorageResult<()> {
    let fixture = Fixture::new()?;
    let single = fs::read(fixture.export(Format::Clips, &[0])?)?;
    assert_eq!(single.len(), 80 + 3200);
    assert_eq!(&single[72..76], b"data");
    assert!(i16::from_le_bytes([single[80], single[81]]) > 16_000);
    let zip = fs::read(fixture.export(Format::Clips, &[0, 2])?)?;
    assert!(zip.starts_with(b"PK"));
    assert!(fixture.export(Format::Clips, &[0, 1]).is_err());
    let marker = |index: usize, kind: &str| {
        chapters::request(json!({
            "action":"save","folder":fixture.library.folder, "session":fixture.session,
            "kind":kind,"title":"Route","lineID":fixture.entries[index].id
        }))
    };
    let snapshot = marker(0, "chapter")?;
    let id = serde_json::from_value(snapshot["markers"][0]["id"].clone())?;
    marker(2, "scene")?;
    marker(3, "chapter")?;
    let chapter = fs::read(fixture.export(Format::Chapter(id), &[])?)?;
    assert_eq!(chapter.len(), 80 + 24_000);
    assert_eq!(
        fs::metadata(fixture.export(Format::Recording, &[])?)?.len(),
        80 + 32_000
    );
    Ok(())
}

#[test]
fn html_can_embed_one_local_mp3_and_seek_multiple_rows() -> StorageResult<()> {
    if crate::media::command("ffmpeg")
        .arg("-version")
        .output()
        .is_err()
    {
        return Ok(());
    }
    let fixture = Fixture::new()?;
    let text = fs::read_to_string(fixture.export(Format::Html(true), &[])?)?;
    assert_eq!(text.matches("data-part=\"0\"").count(), 1);
    assert!(text.contains("data-ms=\"625\""));
    assert_eq!(text.matches("data-source=\"0\"").count(), 3);
    assert!(!text.contains("Hidden meeting"));
    assert!(!text.contains(fixture.root.path().to_string_lossy().as_ref()));
    Ok(())
}

fn read_share(share: &web::Share, name: &str, extra: &str) -> StorageResult<Vec<u8>> {
    use std::{io::Read, net::TcpStream, time::Duration};
    let (host, key) = share
        .url
        .trim_start_matches("http://")
        .split_once('/')
        .expect("private URL");
    let addr = host.parse::<std::net::SocketAddr>()?;
    assert!(addr.ip().is_loopback());
    let mut client = TcpStream::connect(addr)?;
    client.set_read_timeout(Some(Duration::from_secs(5)))?;
    write!(
        client,
        "GET /{key}{name} HTTP/1.1\r\nHost: {host}\r\n{extra}\r\n"
    )?;
    let mut result = Vec::new();
    client.read_to_end(&mut result)?;
    Ok(result)
}

fn body_bytes(response: &[u8]) -> &[u8] {
    let split = response
        .windows(4)
        .position(|s| s == b"\r\n\r\n")
        .expect("HTTP headers");
    &response[split + 4..]
}

#[cfg(pwq_web)]
#[test]
fn editor_link_denies_changed_audio_and_private_highlights_on_new_requests() -> StorageResult<()> {
    let f = Fixture::new()?;
    let runtime = tokio::runtime::Runtime::new()?;
    let (share, publish) = web::Share::start(runtime.handle(), false)?;
    publish.ready(web::SnapshotCache::default().prepare(
        &f.library,
        f.session,
        true,
        web::SearchContext::default(),
    )?);
    let audio = || read_share(&share, "audio/0.wav", "Range: bytes=90-99\r\n");
    assert!(audio()?.starts_with(b"HTTP/1.1 206"));
    assert!(read_share(&share, "search.json", "")?.starts_with(b"HTTP/1.1 200"));
    let (source, _) = f.library.recording(f.session, false)?.expect("source");
    let path = &recording::track_paths(&source)[1];
    let original = fs::read(path)?;
    assert!(!share.expired());
    fs::write(path, b"replacement")?;
    assert!(audio()?.starts_with(b"HTTP/1.1 409"));
    assert!(share.expired());
    fs::write(path, original)?;
    for name in ["", "session.jsonl", "search.json", "audio/0.wav"] {
        let response = read_share(&share, name, "")?;
        assert!(response.starts_with(b"HTTP/1.1 409"));
        assert!(body_bytes(&response).is_empty());
    }
    let (share, publish) = web::Share::start(runtime.handle(), false)?;
    publish.ready(web::SnapshotCache::default().prepare(
        &f.library,
        f.session,
        true,
        web::SearchContext::default(),
    )?);
    assert!(
        read_share(&share, "audio/0.wav", "Range: bytes=90-99\r\n")?.starts_with(b"HTTP/1.1 206")
    );
    assert!(!share.expired());
    f.library.add_local_highlight(&f.entries[0], 0..1)?;
    for name in ["session.jsonl", "search.json"] {
        assert!(read_share(&share, name, "")?.starts_with(b"HTTP/1.1 409"));
    }
    Ok(())
}

#[cfg(pwq_web)]
#[test]
fn stale_editor_interrupts_an_open_audio_transfer() -> StorageResult<()> {
    use std::{io::Read, net::TcpStream, time::Duration};

    let f = Fixture::new()?;
    let (source, _) = f.library.recording(f.session, false)?.expect("source");
    // Both sources are sparse. With the first client waiting after its
    // header, the entire response cannot fit in the socket buffers.
    let length = 32 << 20;
    let header = recording::wav_header(length);
    for path in recording::track_paths(&source) {
        let mut file = fs::File::create(path)?;
        file.write_all(&header)?;
        file.set_len(length + header.len() as u64)?;
    }
    let runtime = tokio::runtime::Runtime::new()?;
    let (share, publish) = web::Share::start(runtime.handle(), false)?;
    let expiry = share.expiry_watch();
    publish.ready(web::SnapshotCache::default().prepare(
        &f.library,
        f.session,
        true,
        web::SearchContext::default(),
    )?);
    let (host, key) = share
        .url
        .trim_start_matches("http://")
        .split_once('/')
        .expect("URL");
    let addr = host.parse::<std::net::SocketAddr>()?;
    assert!(addr.ip().is_loopback());
    let mut client = TcpStream::connect(addr)?;
    client.set_read_timeout(Some(Duration::from_secs(5)))?;
    write!(
        client,
        "GET /{key}audio/0.wav HTTP/1.1\r\nHost: {host}\r\n\r\n"
    )?;
    let mut first = [0; 1024];
    client.read_exact(&mut first)?;
    assert!(first.starts_with(b"HTTP/1.1 200"));
    assert!(body_bytes(&first).starts_with(&header));
    assert!(!*expiry.borrow());

    f.library.set_line_bin(&f.entries[2], true)?;
    let denied = read_share(&share, "session.jsonl", "")?;
    assert!(denied.starts_with(b"HTTP/1.1 409"));
    assert!(*expiry.borrow());
    let remaining = match io::copy(&mut client, &mut io::sink()) {
        Err(e) if e.kind() == io::ErrorKind::ConnectionReset => return Ok(()),
        result => result?,
    };
    assert!(remaining + (first.len() as u64) < length);
    Ok(())
}

#[cfg(pwq_web)]
#[test]
fn browser_revokes_warm_search_results_after_reference_changes() -> StorageResult<()> {
    use quill_core::references;
    let f = Fixture::new()?;
    let reference = f.root.path().join("Sailing.md");
    fs::write(&reference, "# A safe arrival\nThis body stays private.\n")?;
    let mut doc = references::Document::import(&reference, None)?;
    let mut unrelated = doc.clone();
    unrelated.id = Uuid::new_v4();
    unrelated.title = "Never selected".into();
    references::Library::save(&f.library.folder, &[doc.clone(), unrelated])?;
    let runtime = tokio::runtime::Runtime::new()?;
    let cache = web::SnapshotCache::default();
    let open = |id| -> StorageResult<_> {
        let (share, publish) = web::Share::start(runtime.handle(), false)?;
        publish.ready(cache.prepare(
            &f.library,
            f.session,
            false,
            web::SearchContext {
                reference_ids: [id].into_iter().collect(),
                ..Default::default()
            },
        )?);
        Ok(share)
    };
    let share = open(doc.id)?;
    let search = String::from_utf8(read_share(&share, "search.json", "")?)?;
    assert!(search.contains("Sailing"));
    assert!(!search.contains("Never selected"));
    assert!(!search.contains("This body stays private"));
    doc.active = false;
    references::Library::save(&f.library.folder, std::slice::from_ref(&doc))?;
    for route in ["search.json", "flags.json", "session.jsonl"] {
        assert!(read_share(&share, route, "")?.starts_with(b"HTTP/1.1 409"));
    }
    // Even a stale desktop selection cannot make an inactive reference public.
    let fresh = open(doc.id)?;
    let search = String::from_utf8(read_share(&fresh, "search.json", "")?)?;
    assert!(search.starts_with("HTTP/1.1 200"));
    assert!(!search.contains("Sailing"));
    Ok(())
}

#[test]
fn muted_share_serves_only_the_approved_mix_even_across_range_boundaries() -> StorageResult<()> {
    let f = Fixture::new()?;
    let (source, _) = f.library.recording(f.session, false)?.expect("source");
    let before = fs::read(&source)?;
    let plan = MutedCopy::prepare(f.library.clone(), f.session, source.clone(), (0.125, 0.375))?
        .include(Some((0.625, 0.75)))?;
    let out = f.root.path().join("expected.wav");
    plan.save(&out)?;
    let expected = fs::read(out)?;
    let runtime = tokio::runtime::Runtime::new()?;
    let share = web::Share::muted(runtime.handle(), false, plan.render()?)?;
    assert_eq!(fs::read(&source)?, before);
    let page = String::from_utf8(read_share(&share, "", "")?)?;
    assert!(page.contains("src=\"muted.wav\""));
    assert!(page.contains("media-src 'self'"));
    for private in [
        f.campaign.name.as_str(),
        &f.session.to_string(),
        &f.entries[0].speaker,
        "Hidden meeting",
        "Café",
        "<script",
        ".callnotes",
        "recording.",
        "session.json",
    ] {
        assert!(!page.contains(private));
    }
    for route in [
        "audio/0.wav",
        "session.json",
        "session.jsonl",
        "confidence.jsonl",
        "search.json",
        "flags.json",
        "snapshot.js",
        "../muted.wav",
        "quill_web_bg.wasm",
    ] {
        assert!(read_share(&share, route, "")?.starts_with(b"HTTP/1.1 404"));
    }
    // A replacement source must never become reachable via a range request.
    fs::write(&source, b"private replacement")?;
    let full = read_share(&share, "muted.wav", "")?;
    assert!(full.starts_with(b"HTTP/1.1 200"));
    assert_eq!(body_bytes(&full), expected);
    for index in [125, 375, 625, 750] {
        let edge = 80 + index * 32;
        let start = edge - 7;
        let end = edge + 8;
        let partial = read_share(
            &share,
            "muted.wav",
            &format!("Range: bytes={start}-{end}\r\n"),
        )?;
        assert!(partial.starts_with(b"HTTP/1.1 206"));
        assert_eq!(body_bytes(&partial), &expected[start..=end]);
    }
    assert!(
        expected[80 + 125 * 32..80 + 375 * 32]
            .iter()
            .all(|&b| b == 0)
    );
    assert!(
        expected[80 + 375 * 32..80 + 625 * 32]
            .iter()
            .any(|&b| b != 0)
    );
    assert!(
        expected[80 + 625 * 32..80 + 750 * 32]
            .iter()
            .all(|&b| b == 0)
    );
    Ok(())
}

#[test]
fn reviewed_web_share_has_no_editor_metadata_or_media_endpoints() -> StorageResult<()> {
    use std::{io::Read, net::TcpStream, time::Duration};
    let f = Fixture::new()?;
    let scope = reviewed::Scope {
        campaign: f.campaign.id,
        library: f.library.clone(),
        session: Some(f.session),
        selection: None,
        audience: reviewed::Audience::Public,
        speaker_label: "Speaker",
    };
    let original = scope.load()?;
    let runtime = tokio::runtime::Runtime::new()?;
    let page = scope
        .approve(&original, "Only this page <script>alert(1)</script>")?
        .html();
    let share = web::Share::reviewed(runtime.handle(), false, page)?;
    let (host, key) = share
        .url
        .trim_start_matches("http://")
        .split_once('/')
        .expect("private URL");
    let addr = host.parse::<std::net::SocketAddr>()?;
    assert!(addr.ip().is_loopback());
    let request = |method: &str, path: &str, authority: &str| -> StorageResult<String> {
        let mut client = TcpStream::connect(addr)?;
        client.set_read_timeout(Some(Duration::from_secs(5)))?;
        write!(
            client,
            "{method} /{path} HTTP/1.1\r\nHost: {authority}\r\n\r\n"
        )?;
        let mut result = String::new();
        client.read_to_string(&mut result)?;
        Ok(result)
    };
    let response = request("GET", key, host)?;
    assert!(response.starts_with("HTTP/1.1 200"));
    assert!(response.contains("Cache-Control: no-store"));
    assert!(response.contains("Only this page &lt;script&gt;"));
    for hidden in [
        "Café",
        "Taylor",
        "Sailor",
        "Speaker 1",
        "<script>",
        "Ferry Night",
        &f.session.to_string(),
    ] {
        assert!(!response.contains(hidden));
    }
    assert!(request("HEAD", &format!("{key}index.html"), host)?.ends_with("\r\n\r\n"));
    for name in [
        "session.json",
        "session.jsonl",
        "flags.json",
        "confidence.jsonl",
        "search.json",
        "audio/0.wav",
        "editor.js",
        "quill_web_bg.wasm",
        "../index.html",
    ] {
        assert!(request("GET", &format!("{key}{name}"), host)?.starts_with("HTTP/1.1 404"));
    }
    assert!(request("GET", "", host)?.starts_with("HTTP/1.1 404"));
    assert!(request("GET", key, "other.example")?.starts_with("HTTP/1.1 404"));
    assert!(request("POST", key, host)?.starts_with("HTTP/1.1 405"));
    drop(share);
    for _ in 0..100 {
        if TcpStream::connect(addr).is_err() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("reviewed server still accepting connections")
}

#[cfg(pwq_web)]
#[test]
fn web_share_is_scoped_read_only_and_stops() -> StorageResult<()> {
    use std::{io::Read, net::TcpStream, time::Duration};
    let fixture = Fixture::new()?;
    let runtime = tokio::runtime::Runtime::new()?;
    let (share, publish) = web::Share::start(runtime.handle(), false)?;
    let (host, key) = share
        .url
        .trim_start_matches("http://")
        .split_once('/')
        .expect("private URL");
    let host = host.to_owned();
    let addr = host.parse::<std::net::SocketAddr>()?;
    assert!(addr.ip().is_loopback());
    assert!((49152..=65535).contains(&addr.port()));
    let request = |method: &str, path: &str, authority: &str, extra: &str| -> io::Result<Vec<u8>> {
        let mut client = TcpStream::connect(addr)?;
        client.set_read_timeout(Some(Duration::from_secs(5)))?;
        write!(
            client,
            "{method} /{path} HTTP/1.1\r\nHost: {authority}\r\n{extra}\r\n"
        )?;
        let mut result = Vec::new();
        client.read_to_end(&mut result)?;
        Ok(result)
    };
    let text = |method: &str, path: &str, authority: &str| -> StorageResult<String> {
        Ok(String::from_utf8(request(method, path, authority, "")?)?)
    };
    let feed = format!("{key}session.jsonl");
    // Static resources must be fully available even when session preparation
    // has not started yet.
    let page = text("GET", key, &host)?;
    assert!(page.contains("data-hosted"));
    assert!(!page.contains("onerror=x"));
    assert!(page.contains("Cache-Control: no-store"));
    assert!(
        text("HEAD", &format!("{key}quill_web_bg.wasm"), &host)?
            .contains("Content-Type: application/wasm")
    );
    let chunk = request(
        "GET",
        &format!("{key}quill_web_bg.wasm"),
        &host,
        "Range: bytes=0-3\r\n",
    )?;
    assert!(chunk.starts_with(b"HTTP/1.1 206"));
    assert!(chunk.ends_with(b"\r\n\r\n\0asm"));
    assert!(page.contains("id=\"splash\""));
    assert!(!page.contains("id=\"vision\""));
    for asset in ["snapshot.js", "editor.js", "find.js"] {
        let script = text("HEAD", &format!("{key}{asset}"), &host)?;
        assert!(script.contains("Content-Type: text/javascript"));
        assert!(!script.contains("Content-Encoding:"));
    }
    assert!(!page.contains("Content-Encoding:"));
    publish.ready(web::SnapshotCache::default().prepare(
        &fixture.library,
        fixture.session,
        false,
        web::SearchContext::default(),
    )?);
    let data = text("GET", &feed, &host)?;
    let (_, body) = data.split_once("\r\n\r\n").expect("complete response");
    assert!(!body.contains("Hidden meeting"));
    assert!(!body.contains("original_text"));
    assert!(!body.contains(fixture.root.path().to_string_lossy().as_ref()));
    let rows = body
        .lines()
        .map(serde_json::from_str::<Value>)
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["text"], fixture.entries[0].text);
    assert_eq!(rows[1]["text"], "Café 船旅");
    assert_eq!(rows[1]["recording_offset_ms"], 625);
    assert_eq!(rows[1]["seq"], 2);
    for name in ["search.json", "flags.json"] {
        let path = format!("{key}{name}");
        let payload = text("GET", &path, &host)?;
        assert!(payload.starts_with("HTTP/1.1 200"));
        assert!(payload.contains("Content-Type: application/json"));
        assert!(!payload.contains("Hidden meeting"));
        assert!(!payload.contains(&fixture.session.to_string()));
        assert!(text("GET", name, &host)?.starts_with("HTTP/1.1 404"));
        assert!(text("POST", &path, &host)?.starts_with("HTTP/1.1 405"));
    }
    let words = text("GET", &format!("{key}confidence.jsonl"), &host)?;
    assert!(words.starts_with("HTTP/1.1 200"));
    assert!(words.contains("Content-Length: 0\r\n"));
    assert!(text("GET", &feed, "unknown.example")?.starts_with("HTTP/1.1 404"));
    assert!(text("POST", &feed, &host)?.starts_with("HTTP/1.1 405"));
    for path in [
        "",
        "session.jsonl",
        "confidence.jsonl",
        &format!("{key}../session.jsonl"),
        &format!("{key}audio/0.wav"),
    ] {
        assert!(text("GET", path, &host)?.starts_with("HTTP/1.1 404"));
    }
    fixture.library.set_line_bin(&fixture.entries[0], true)?;
    for path in [
        "session.json",
        "session.jsonl",
        "flags.json",
        "search.json",
        "confidence.jsonl",
    ] {
        for method in ["GET", "HEAD"] {
            let denied = request(
                method,
                &format!("{key}{path}"),
                &host,
                "Range: bytes=0-2\r\n",
            )?;
            assert!(denied.starts_with(b"HTTP/1.1 409"));
            assert!(denied.ends_with(b"Content-Length: 0\r\n\r\n"));
        }
    }
    drop(share);
    for _ in 0..100 {
        if TcpStream::connect(addr).is_err() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("server still accepting connections")
}

#[cfg(pwq_web)]
#[test]
#[ignore = "synthetic four-hour audio and 3,600 timed transcript entries"]
fn measure_browser_preparation() -> StorageResult<()> {
    let fixture = Fixture::new()?;
    let package = fixture.library.package(fixture.session)?;
    let size = 4u64 * 3600 * 32000;
    for path in recording::track_paths(&package.join("recording.wav")) {
        let mut sparse = fs::File::create(path)?;
        let header = recording::wav_header(size);
        sparse.write_all(&header)?;
        sparse.set_len(size + header.len() as u64)?;
    }
    let mut feed = Feed::open(&fixture.library, fixture.session)?;
    let mut line = fixture.entries[0].clone();
    line.text = "The harbour gates open and a ship is sailing into the bay.".into();
    line.duration_ms = Some(3400);
    line.words = line
        .text
        .split_whitespace()
        .enumerate()
        .map(|(n, text)| quill_core::timing::Word {
            text: text.to_owned(),
            start_ms: n as u64 * 250,
            end_ms: n as u64 * 250 + 210,
            confidence: 0.88,
            alternatives: vec![],
            corrected: false,
        })
        .collect();
    for n in 3..3600 {
        line.id = Uuid::new_v4();
        line.time = 154. + 4. * n as f64;
        line.recording_offset = Some(n as f64 * 4.);
        feed.speech(&line, 0.)?;
    }
    feed.publish_due(1.)?;
    drop(feed);
    let runtime = tokio::runtime::Runtime::new()?;
    let start = std::time::Instant::now();
    let (_share, publish) = web::Share::start(runtime.handle(), false)?;
    eprintln!("4h bound {:?}", start.elapsed());
    let cache = web::SnapshotCache::default();
    let site = cache.prepare(
        &fixture.library,
        fixture.session,
        true,
        web::SearchContext::default(),
    )?;
    publish.ready(site);
    eprintln!("4h synthetic share data ready {:?}", start.elapsed());
    let again = std::time::Instant::now();
    let reopened = cache.prepare(
        &fixture.library,
        fixture.session,
        true,
        web::SearchContext::default(),
    )?;
    eprintln!("4h unchanged session reopened {:?}", again.elapsed());
    drop(reopened);
    // Model an already-browsed desktop session. Exclude index construction
    // and use a fresh cache so this measures the read-only projection.
    drop(quill_core::storage::Index::open_session(
        &fixture.library.folder,
        fixture.session,
    )?);
    let indexed = std::time::Instant::now();
    let prepared = web::SnapshotCache::default().prepare(
        &fixture.library,
        fixture.session,
        true,
        web::SearchContext::default(),
    )?;
    eprintln!("4h indexed projection ready {:?}", indexed.elapsed());
    drop(prepared);
    Ok(())
}

#[test]
fn reviewed_copies_only_export_current_visible_speech_and_selected_labels() -> StorageResult<()> {
    use reviewed::{Audience, CopyFormat, Scope};
    let f = Fixture::new()?;
    let mut scope = Scope {
        campaign: f.campaign.id,
        library: f.library.clone(),
        session: Some(f.session),
        selection: None,
        audience: Audience::Public,
        speaker_label: "Speaker",
    };
    let public = scope.load()?;
    assert_eq!(public.ids.len(), 3);
    let text = public.pages.join("\n");
    assert_eq!(text.matches("Speaker 1: ").count(), 3);
    for hidden in [
        "Ferry Night",
        "Taylor",
        "Sailor",
        "Hidden meeting",
        "Discord",
        &f.session.to_string(),
    ] {
        assert!(!text.contains(hidden));
    }
    assert!(text.contains("Café 船旅"));
    scope.audience = Audience::Players;
    scope.selection = Some([f.entries[1].id, f.entries[2].id].into_iter().collect());
    let players = scope.load()?;
    assert_eq!(players.pages, ["Taylor (Sailor): Café 船旅"]);
    let dest = f.root.path().join("copy.txt");
    scope.save(&players, "Reviewed text", CopyFormat::Text, &dest)?;
    assert_eq!(fs::read_to_string(&dest)?, "Reviewed text");
    assert!(
        scope
            .save(&players, "Replaced", CopyFormat::Text, &dest)
            .is_err()
    );
    assert_eq!(fs::read_to_string(&dest)?, "Reviewed text");
    let edited = "A & B\n=42,\"test\"\n<img src=x>\r![](private)";
    for format in CopyFormat::DOCUMENTS {
        let dest = f.root.path().join(format.filename());
        scope.save(&players, edited, format, &dest)?;
        let bytes = fs::read(dest)?;
        let copy = String::from_utf8_lossy(&bytes);
        for hidden in [
            "Taylor",
            "Sailor",
            "Café",
            "Ferry Night",
            &f.session.to_string(),
        ] {
            assert!(!copy.contains(hidden));
        }
        match format {
            CopyFormat::Srt | CopyFormat::WebVtt => unreachable!("document only"),
            CopyFormat::Text => assert_eq!(copy, edited),
            CopyFormat::Html => {
                assert!(copy.contains("A &amp; B"));
                assert!(copy.contains("&lt;img src=x&gt;"));
                assert!(!copy.contains("<img"));
                assert!(!copy.contains("<script"));
            }
            CopyFormat::Markdown => assert!(
                copy.lines().all(|line| line.starts_with("    ")) && copy.contains("\n    ![]")
            ),
            CopyFormat::Csv => assert!(copy.contains("\"'=42,\"\"test\"\"\"\r\n")),
            CopyFormat::Pdf => {
                assert!(copy.starts_with("%PDF-"));
                assert!(copy.contains("> <0041>"));
                assert!(!copy.contains("> <8239>")); // 船 was removed during review.
            }
        }
    }
    scope.selection = Some(BTreeSet::new());
    assert!(scope.load().is_err());
    scope.selection = None;
    scope.audience = Audience::Public;
    let next = f.root.path().join("other.txt");
    f.library.set_line_bin(&f.entries[2], true)?;
    assert!(scope.save(&public, &text, CopyFormat::Text, &next).is_err());
    assert!(!next.exists());
    Ok(())
}

#[test]
fn muted_copy_keeps_source_timing_and_refuses_stale_or_existing_destinations() -> StorageResult<()>
{
    let f = Fixture::new()?;
    let (path, _) = f
        .library
        .recording(f.session, false)?
        .expect("fixture audio");
    let before = fs::read(&path)?;
    let full = fs::read(f.export(Format::Recording, &[])?)?;
    let prepare = |range| MutedCopy::prepare(f.library.clone(), f.session, path.clone(), range);
    let copy = prepare((0.1253, 0.6247))?;
    assert_eq!(
        copy.bounds().collect::<Vec<_>>(),
        ["00:00:00.125 – 00:00:00.625"]
    );
    let dest = f.root.path().join("muted.wav");
    copy.save(&dest)?;
    let redacted = fs::read(&dest)?;
    assert_eq!(redacted.len(), full.len());
    let range = 80 + 125 * 32..80 + 625 * 32;
    assert_eq!(redacted[..range.start], full[..range.start]);
    assert_eq!(redacted[range.end..], full[range.end..]);
    assert!(redacted[range.clone()].iter().all(|&b| b == 0));
    assert!(full[range].iter().any(|&b| b != 0));
    assert!(copy.save(&path).is_err());
    assert_eq!(fs::read(&path)?, before);
    assert!(prepare((0.2, 0.2)).is_err());
    assert!(prepare((0.5, f64::NAN)).is_err());
    assert!(MutedCopy::prepare(f.library.clone(), f.session, dest, (0., 1.)).is_err());
    let changed = f.root.path().join("changed.wav");
    write(
        &f.library.package(f.session)?.join("recording-start.json"),
        &101.,
    )?;
    assert!(copy.save(&changed).is_err());
    assert!(!changed.exists());
    Ok(())
}

#[test]
fn embedded_player_contains_only_the_exact_muted_mix_and_generic_controls() -> StorageResult<()> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let f = Fixture::new()?;
    let (path, _) = f
        .library
        .recording(f.session, false)?
        .expect("fixture audio");
    let plan = MutedCopy::prepare(f.library.clone(), f.session, path.clone(), (0.125, 0.375))?
        .include(Some((0.625, 0.75)))?;
    let html = f.root.path().join("listen.html");
    let wav = f.root.path().join("redacted.wav");
    plan.save(&wav)?;
    plan.save_html(&html)?;
    assert!(plan.save_html(&html).is_err());
    assert!(plan.save_html(&path).is_err());
    let document = fs::read_to_string(html)?;
    for private in [
        f.campaign.name.as_str(),
        &f.session.to_string(),
        &f.entries[0].id.to_string(),
        &f.entries[0].speaker,
        "Sailor",
        "Hidden meeting",
        "A safe arrival",
        "Café",
        "<img",
        ".callnotes",
        "data-ms",
    ] {
        assert!(!document.contains(private));
    }
    assert!(document.contains("media-src blob:"));
    assert!(document.contains("<audio controls"));
    let mut embedded = Vec::new();
    for part in document.split(r#"data-part="0">"#).skip(1) {
        let data = part.split_once("</script>").expect("embedded chunk").0;
        embedded.extend(STANDARD.decode(data)?);
    }
    assert_eq!(embedded, fs::read(wav)?);
    assert!(
        embedded[80 + 125 * 32..80 + 375 * 32]
            .iter()
            .all(|&b| b == 0)
    );
    assert!(
        embedded[80 + 625 * 32..80 + 750 * 32]
            .iter()
            .all(|&b| b == 0)
    );
    assert!(
        embedded[80 + 375 * 32..80 + 625 * 32]
            .iter()
            .any(|&b| b != 0)
    );
    let stale = f.root.path().join("stale.html");
    write(
        &f.library.package(f.session)?.join("recording-start.json"),
        &101.,
    )?;
    assert!(plan.save_html(&stale).is_err());
    assert!(!stale.exists());
    Ok(())
}

#[test]
fn staging_muted_ranges_merges_intersections_and_preserves_gaps() -> StorageResult<()> {
    let f = Fixture::new()?;
    let (path, _) = f
        .library
        .recording(f.session, false)?
        .expect("fixture audio");
    let full = fs::read(f.export(Format::Recording, &[])?)?;
    let first = MutedCopy::prepare(f.library.clone(), f.session, path, (0.625, 0.75))?;
    let mut plan = first
        .include(Some((0.125, 0.25)))?
        .include(Some((0.25, 0.375)))?
        .include(Some((0.2, 0.3)))?
        .include(Some((0.875, 0.99)))?;
    assert_eq!(plan.ranges(), &[125..375, 625..750, 875..990]);
    plan.remove(2);
    assert_eq!(plan.ranges(), &[125..375, 625..750]);
    let dest = f.root.path().join("reviewed.wav");
    plan.save(&dest)?;
    let mut expected = full;
    expected[80 + 125 * 32..80 + 375 * 32].fill(0);
    expected[80 + 625 * 32..80 + 750 * 32].fill(0);
    assert_eq!(fs::read(dest)?, expected);
    plan.remove(0);
    plan.remove(0);
    assert_eq!(plan.ranges(), first.ranges());
    assert!(plan.include(Some((0., f64::INFINITY))).is_err());
    let late = f.root.path().join("late.wav");
    assert!(plan.include(Some((1.25, 2.)))?.save(&late).is_err());
    assert!(!late.exists());
    write(
        &f.library.package(f.session)?.join("recording-start.json"),
        &101.,
    )?;
    assert!(plan.include(None).is_err());
    Ok(())
}

#[test]
fn muted_copy_also_filters_solo_and_legacy_decoder_output() -> StorageResult<()> {
    let f = Fixture::new()?;
    for legacy in [false, true] {
        if legacy
            && crate::media::command("ffmpeg")
                .arg("-version")
                .output()
                .is_err()
        {
            continue;
        }
        let session = Uuid::new_v4();
        let folder = f.library.package(session)?;
        write(&folder.join("recording-start.json"), &100.)?;
        let path = folder.join("recording.wav");
        if legacy {
            let mut wav = recording::wav_header(32000);
            wav.extend([1; 32000]);
            fs::write(path, wav)?;
        } else {
            let mut recorder = recording::Recorder::start(path, 0., true)?;
            recorder.ingest(&vec![0.25; 16000], true, 0.);
            assert!(recorder.finish()?);
        }
        let (source, _) = f.library.recording(session, false)?.expect("fixture audio");
        let mute = MutedCopy::prepare(f.library.clone(), session, source, (0., 0.5))?;
        let export = f.root.path().join(format!("{session}.wav"));
        mute.save(&export)?;
        let bytes = fs::read(export)?;
        assert_eq!(bytes.len(), 32080);
        assert!(bytes[80..16080].iter().all(|&b| b == 0));
        assert!(bytes[16080..].iter().any(|&b| b != 0));
    }
    Ok(())
}

#[test]
fn completed_lock_leaves_audio_and_text_exports_intact() -> StorageResult<()> {
    let fixture = Fixture::new()?;
    let original = fs::read(fixture.export(Format::Recording, &[])?)?;
    archive::set_session_locked(&fixture.library.folder, fixture.session, true)?;
    assert!(fixture.library.recording(fixture.session, false)?.is_some());
    assert_eq!(fs::read(fixture.export(Format::Recording, &[])?)?, original);
    let text = fs::read_to_string(fixture.export(Format::Text, &[])?)?;
    assert!(text.contains("Café 船旅"));
    assert!(!text.contains("Hidden meeting"));
    Ok(())
}

#[test]
fn public_copy_masks_only_approved_words_in_files_and_browser_body() -> StorageResult<()> {
    let f = Fixture::new()?;
    let mut scope = reviewed::Scope {
        campaign: f.campaign.id,
        library: f.library.clone(),
        session: Some(f.session),
        selection: Some([f.entries[2].id].into_iter().collect()),
        audience: reviewed::Audience::Public,
        speaker_label: "Speaker",
    };
    f.library.correct(
        &f.entries[2],
        json!({"text":"Taylor! The Sailor has left."}),
    )?;
    let public = scope.load()?;
    let page = &public.pages[0];
    let (masked, count) = public
        .masker()
        .expect("names")
        .preview(page, scope.speaker_label);
    assert_eq!(count, 2);
    assert_eq!(masked, "Speaker 1: [•••]! The [•••] has left.");
    let html = scope.approve(&public, &masked)?.html();
    let body = String::from_utf8_lossy(html.bytes());
    assert!(body.contains(&masked));
    for hidden in ["Taylor", "Sailor", "Café", "Ferry Night"] {
        assert!(!body.contains(hidden));
    }
    let target = f.root.path().join("masked.txt");
    scope.save(&public, &masked, reviewed::CopyFormat::Text, &target)?;
    assert_eq!(fs::read_to_string(target)?, masked);
    assert_eq!(scope.load()?.pages, public.pages);
    scope.audience = reviewed::Audience::Players;
    let players = scope.load()?;
    assert!(players.masker().is_none());
    assert!(players.pages[0].contains("Taylor (Sailor): Taylor!"));
    Ok(())
}

#[test]
fn public_mask_context_follows_only_participating_sessions_and_visible_speech() -> StorageResult<()>
{
    let f = Fixture::new()?;
    f.library
        .correct(&f.entries[0], json!({"speaker":"Lou","actor":"River Song"}))?;
    f.library
        .correct(&f.entries[1], json!({"speaker":"Hidden","actor":"Binned"}))?;
    f.library.correct(
        &f.entries[2],
        json!({"text":"LOU met River Song. Hidden, Binned and Distant."}),
    )?;
    let mut other = f.entries[0].clone();
    other.id = Uuid::new_v4();
    other.session = Uuid::new_v4();
    other.speaker = "Distant".into();
    other.text = "Another session".into();
    let mut feed = Feed::open(&f.library, other.session)?;
    feed.speech(&other, 0.)?;
    feed.publish_due(1.)?;
    let mut scope = reviewed::Scope {
        campaign: f.campaign.id,
        library: f.library.clone(),
        session: None,
        selection: Some([f.entries[2].id].into_iter().collect()),
        audience: reviewed::Audience::Public,
        speaker_label: "Speaker",
    };
    for session in [Some(f.session), None] {
        scope.session = session;
        let snapshot = scope.load()?;
        assert_eq!(snapshot.ids, [f.entries[2].id]);
        let mask = snapshot.masker().expect("public labels");
        let (approved, count) = mask.preview(&snapshot.pages[0], scope.speaker_label);
        assert_eq!(count, 2);
        assert_eq!(
            approved,
            "Speaker 1: [•••] met [•••]. Hidden, Binned and Distant."
        );
        let html = scope.approve(&snapshot, &approved)?.html();
        let body = std::str::from_utf8(html.bytes())?;
        assert!(body.contains(&approved));
        for hidden in ["LOU", "River Song", "hello", "Another session"] {
            assert!(!body.contains(hidden));
        }
    }
    scope.selection = Some([f.entries[2].id, other.id].into_iter().collect());
    let both = scope.load()?;
    let mask = both.masker().expect("both session labels");
    assert_eq!(mask.preview("Distant and Lou", "Speaker").1, 2);
    f.library
        .correct(&f.entries[0], json!({"actor":"Visitor"}))?;
    assert!(scope.approve(&both, "Outdated check").is_err());
    Ok(())
}

#[test]
fn ordinary_exports_protect_recordings_feeds_and_campaign_files() -> StorageResult<()> {
    let f = Fixture::new()?;
    let (source, _) = f.library.recording(f.session, false)?.expect("recording");
    let request = Request {
        format: Format::Recording,
        session: Some(f.session),
        clips: BTreeSet::new(),
        multi_track: false,
    };
    let export =
        |path: &Path| request.save(&f.library, path, f.campaign.clone(), &Default::default());
    for private in [
        source.clone(),
        f.library.feed_path(f.session),
        f.root.path().join(".call-notes-campaigns.json"),
        f.library.package(f.session)?.join("recording-start.json"),
    ] {
        let before = fs::read(&private)?;
        assert!(export(&private).is_err());
        assert_eq!(fs::read(&private)?, before);
    }
    let internal = f.library.folder.join("Bin").join("unused.wav");
    fs::create_dir_all(internal.parent().expect("Bin"))?;
    assert!(export(&internal).is_err());
    assert!(!internal.exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let linked_dir = f.root.path().join("linked");
        symlink(f.library.package(f.session)?, &linked_dir)?;
        assert!(export(&linked_dir.join("copy.wav")).is_err());
        let alias = f.root.path().join("alias.wav");
        symlink(&source, &alias)?;
        assert!(export(&alias).is_err());
        assert!(alias.is_symlink());
    }
    let ordinary = f.root.path().join("output.wav");
    fs::write(&ordinary, b"earlier copy")?;
    export(&ordinary)?;
    assert!(fs::read(ordinary)?.starts_with(b"RIFF"));
    Ok(())
}

#[test]
fn reviewed_captions_preserve_waypoints_after_deletion_and_only_use_approved_words()
-> StorageResult<()> {
    use reviewed::{Audience, CopyFormat, Scope};
    let f = Fixture::new()?;
    let mut scope = Scope {
        campaign: f.campaign.id,
        library: f.library.clone(),
        session: Some(f.session),
        selection: None,
        audience: Audience::Public,
        speaker_label: "Speaker",
    };
    let public = scope.load_for(true)?;
    let page = &public.pages[0];
    assert_eq!(page.lines().count(), 3);
    assert!(!page.contains("Taylor"));
    assert!(page.contains("[2 00:00:00.625] Speaker 1: Café 船旅"));
    let approved = "[2 00:00:00.625] Speaker 1: Over <water> & land";
    assert!(public.valid_page(0, approved));
    assert!(!public.valid_page(1, approved));
    assert!(!public.valid_page(0, &approved.replace("625", "626")));
    assert!(!public.valid_page(0, &format!("{approved}\n{approved}")));
    assert!(!public.valid_page(0, "No timing"));
    for format in CopyFormat::SUBTITLES {
        let dest = f.root.path().join(format.filename());
        assert!(scope.save(&public, "No timing", format, &dest).is_err());
        assert!(!dest.exists());
        scope.save(&public, approved, format, &dest)?;
        let text = fs::read_to_string(dest)?;
        let expected =
            "1\n00:00:00,625 --> 00:00:00,725\nSpeaker 1: Over &lt;water&gt; &amp; land\n\n";
        if format == CopyFormat::Srt {
            assert_eq!(text, expected);
        } else {
            assert_eq!(text, format!("WEBVTT\n\n{}", expected.replace(',', ".")));
        }
    }
    scope.audience = Audience::Players;
    scope.selection = Some([f.entries[2].id].into_iter().collect());
    let selected = scope.load_for(true)?;
    assert_eq!(
        selected.pages,
        ["[1 00:00:00.625] Taylor (Sailor): Café 船旅"]
    );
    f.library.set_line_bin(&f.entries[2], true)?;
    assert!(scope.approve(&selected, &selected.pages[0]).is_err());
    Ok(())
}

#[test]
fn reviewed_and_muted_copies_reject_new_names_inside_a_session_or_public_feed() -> StorageResult<()>
{
    let f = Fixture::new()?;
    let (source, _) = f.library.recording(f.session, false)?.expect("recording");
    let muted = MutedCopy::prepare(f.library.clone(), f.session, source, (0.1, 0.2))?;
    let scope = reviewed::Scope {
        campaign: f.campaign.id,
        library: f.library.clone(),
        session: Some(f.session),
        selection: None,
        audience: reviewed::Audience::Public,
        speaker_label: "Speaker",
    };
    let preview = scope.load()?;
    let check = |path: PathBuf| {
        assert!(muted.save(&path).is_err());
        assert!(muted.save_html(&path).is_err());
        assert!(
            scope
                .save(&preview, "Hello", reviewed::CopyFormat::Text, &path)
                .is_err()
        );
        assert!(!path.exists());
    };
    check(f.library.folder.join("copy.txt"));
    check(f.root.path().join("fresh.JSONL"));
    #[cfg(unix)]
    {
        let linked_dir = f.root.path().join("package");
        std::os::unix::fs::symlink(f.library.package(f.session)?, &linked_dir)?;
        check(linked_dir.join("copy.wav"));
    }
    Ok(())
}
