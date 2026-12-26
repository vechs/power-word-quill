//! A read-only HTTP origin per share. No filesystem routing, directory
//! listings, remote edits, wildcard binds or access to the MCP listener.
use super::{Site, audio::MutedWave, html, reviewed::Page, stream::Wave};
use crate::i18n::tr;
use std::{
    io,
    net::{Ipv4Addr, SocketAddr, TcpListener, UdpSocket},
    sync::Arc,
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    runtime::Handle,
    sync::watch,
    task::{JoinHandle, JoinSet},
    time::timeout,
};
use uuid::Uuid;

pub(crate) struct Share {
    pub(crate) url: String,
    task: JoinHandle<()>,
    expired: watch::Sender<bool>,
}

impl Drop for Share {
    fn drop(&mut self) {
        // Dropping the listener task also drops its JoinSet, aborting pending streams.
        self.expired.send_replace(true);
        self.task.abort();
    }
}

fn address(lan: bool) -> io::Result<Ipv4Addr> {
    if !lan {
        return Ok(Ipv4Addr::LOCALHOST);
    }
    // Ask the routing table for the preferred source interface, without
    // sending any packets. Refuse public addresses and wildcard fallbacks.
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.connect(("192.0.2.1", 9))?;
    if let SocketAddr::V4(addr) = socket.local_addr()?
        && addr.ip().is_private()
    {
        return Ok(*addr.ip());
    }
    Err(io::Error::other(tr(
        "No private IPv4 address is available for local network sharing.",
    )))
}

const PORT_COUNT: u32 = 1 << 14;
fn ports(start: u32, stride: u32) -> impl Iterator<Item = u16> {
    // An odd stride visits every port in this power-of-two range exactly once.
    (0..PORT_COUNT).map(move |i| 49152 + ((start + i * (stride | 1)) % PORT_COUNT) as u16)
}

fn bind(ip: Ipv4Addr) -> io::Result<TcpListener> {
    bind_available(
        ip,
        ports(fastrand::u32(0..PORT_COUNT), fastrand::u32(0..PORT_COUNT)),
    )
}

fn bind_available(ip: Ipv4Addr, candidates: impl Iterator<Item = u16>) -> io::Result<TcpListener> {
    for port in candidates {
        match TcpListener::bind((ip, port)) {
            Err(e) if e.kind() == io::ErrorKind::AddrInUse => continue,
            // Windows can reserve an excluded range even without a listener.
            #[cfg(windows)]
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => continue,
            result => return result,
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AddrInUse,
        tr("No free port in the range 49152–65535."),
    ))
}

struct Origin {
    host: String,
    prefix: String,
    content: Content,
    expired: watch::Sender<bool>,
}

impl Origin {
    async fn reject(&self, stream: &mut TcpStream, code: &str) -> io::Result<()> {
        if code == "409 Conflict" {
            self.expired.send_replace(true);
        }
        reply(stream, code, "").await
    }
}

// A reviewed listener has no site channel, cached session or path to audio.
enum Content {
    Editor(watch::Receiver<Option<Arc<Site>>>),
    Reviewed(Page),
    Muted { page: String, wave: Arc<Wave> },
}

pub(crate) struct Publish(watch::Sender<Option<Arc<Site>>>);

impl Publish {
    pub(crate) fn ready(self, site: Site) {
        self.0.send_replace(Some(Arc::new(site)));
    }
}

impl Share {
    pub(crate) fn expiry_watch(&self) -> watch::Receiver<bool> {
        self.expired.subscribe()
    }

    pub(crate) fn expired(&self) -> bool {
        *self.expired.borrow()
    }

    pub(crate) fn start(runtime: &Handle, lan: bool) -> io::Result<(Share, Publish)> {
        if super::asset("index.html").is_none() {
            return Err(io::Error::other(tr(
                "This build lacks the WebAssembly editor. Build the web target first, then rebuild the desktop app.",
            )));
        }
        let (publish, site) = watch::channel(None);
        Ok((
            Self::listen(runtime, lan, Content::Editor(site))?,
            Publish(publish),
        ))
    }

    pub(crate) fn reviewed(runtime: &Handle, lan: bool, page: Page) -> io::Result<Self> {
        Self::listen(runtime, lan, Content::Reviewed(page))
    }

    pub(crate) fn muted(runtime: &Handle, lan: bool, copy: MutedWave) -> io::Result<Self> {
        Self::listen(
            runtime,
            lan,
            Content::Muted {
                page: html::hosted_muted_player(),
                wave: Wave::muted(copy)?,
            },
        )
    }

    fn listen(runtime: &Handle, lan: bool, content: Content) -> io::Result<Self> {
        let listener = bind(address(lan)?)?;
        listener.set_nonblocking(true)?;
        let host = listener.local_addr()?.to_string();
        let prefix = format!("/{}/", Uuid::new_v4().simple());
        let url = format!("http://{host}{prefix}");
        let (expired, _) = watch::channel(false);
        let origin = Arc::new(Origin {
            expired: expired.clone(),
            host,
            prefix,
            content,
        });
        let _guard = runtime.enter();
        let listener = tokio::net::TcpListener::from_std(listener)?;
        let task = runtime.spawn(async move {
            let mut clients = JoinSet::new();
            loop {
                tokio::select! {
                    Some(_) = clients.join_next(), if !clients.is_empty() => (),
                    result = listener.accept(), if clients.len() < 32 => {
                        let Ok((stream, peer)) = result else {break};
                        if let SocketAddr::V4(peer) = peer && (peer.ip().is_loopback() || (lan && peer.ip().is_private())) {
                            let origin = Arc::clone(&origin);
                            clients.spawn(async move {
                                let _ = respond(stream, &origin).await;
                            });
                        }
                    }
                }
            }
        });
        Ok(Share { url, task, expired })
    }
}

const POLICY: &str = "Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nCross-Origin-Resource-Policy: same-origin\r\nX-Frame-Options: DENY\r\nConnection: close\r\n";

fn mime(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or_default() {
        "wasm" => "application/wasm",
        "js" => "text/javascript",
        "html" => "text/html; charset=utf-8",
        "css" => "text/css",
        "json" => "application/json",
        "jsonl" => "application/x-ndjson",
        "svg" => "image/svg+xml",
        "zip" => "application/zip",
        "wav" => "audio/wav",
        _ => "application/octet-stream",
    }
}

// One byte range is sufficient for browser media playback, including suffix probes.
fn range(value: &str, len: u64) -> Option<std::ops::Range<u64>> {
    let (start, end) = value.strip_prefix("bytes=")?.split_once('-')?;
    let start = if start.is_empty() {
        len.saturating_sub(end.parse().ok()?)
    } else {
        start.parse().ok()?
    };
    let end = if end.is_empty() || value.starts_with("bytes=-") {
        len
    } else {
        end.parse::<u64>().ok()?.saturating_add(1).min(len)
    };
    (start < end).then_some(start..end)
}

async fn reply(stream: &mut TcpStream, code: &str, extra: &str) -> io::Result<()> {
    stream
        .write_all(
            format!("HTTP/1.1 {code}\r\n{POLICY}{extra}Content-Length: 0\r\n\r\n").as_bytes(),
        )
        .await
}

async fn respond(mut stream: TcpStream, origin: &Origin) -> io::Result<()> {
    let mut header = [0; 16384];
    let mut used = 0;
    timeout(Duration::from_secs(5), async {
        while !header[..used].windows(4).any(|s| s == b"\r\n\r\n") {
            let count = stream.read(&mut header[used..]).await?;
            if count == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            used += count;
        }
        Ok::<_, io::Error>(())
    })
    .await??;
    let mut fields = [httparse::EMPTY_HEADER; 64];
    let mut req = httparse::Request::new(&mut fields);
    if !matches!(
        req.parse(&header[..used]),
        Ok(httparse::Status::Complete(_))
    ) {
        return reply(&mut stream, "400 Bad Request", "").await;
    }
    let field = |name: &str| {
        req.headers
            .iter()
            .find(|h| h.name.eq_ignore_ascii_case(name))
            .map(|h| h.value)
    };
    let Some(path) = req
        .path
        .and_then(|p| p.strip_prefix(&origin.prefix))
        .filter(|_| field("host") == Some(origin.host.as_bytes()))
        .filter(|_| {
            field("sec-fetch-site").is_none_or(|v| {
                v == b"none" || v == b"same-origin" || field("sec-fetch-mode") == Some(b"navigate")
            })
        })
    else {
        return reply(&mut stream, "404 Not Found", "").await;
    };
    if !matches!(req.method, Some("GET" | "HEAD")) {
        return reply(
            &mut stream,
            "405 Method Not Allowed",
            "Allow: GET, HEAD\r\n",
        )
        .await;
    }
    let name = if path.is_empty() { "index.html" } else { path };
    let head = req.method == Some("HEAD");
    let requested = field("range");
    let editor = match &origin.content {
        Content::Editor(rx) => rx,
        Content::Muted { page, wave } => {
            let body = match name {
                "index.html" => Body::Bytes(page.as_bytes()),
                "muted.wav" => Body::Audio(wave),
                _ => return reply(&mut stream, "404 Not Found", "").await,
            };
            return deliver(stream, name, head, requested, body).await;
        }
        Content::Reviewed(page) => {
            if name != "index.html" {
                return reply(&mut stream, "404 Not Found", "").await;
            }
            return deliver(stream, name, head, None, Body::Bytes(page.bytes())).await;
        }
    };
    // Once a mismatch has been detected, never revive this private URL, even
    // when a file is restored. A fresh review must create a new share.
    if *origin.expired.borrow() {
        return reply(&mut stream, "409 Conflict", "").await;
    }
    // Asset requests never wait for the session. Wait only for its data
    // files and valid media paths, without polling or holding a lock across IO.
    let track = name
        .strip_prefix("audio/")
        .and_then(|s| s.strip_suffix(".wav"))
        .and_then(|s| s.parse::<usize>().ok());
    let site = if matches!(
        name,
        "session.json" | "session.jsonl" | "confidence.jsonl" | "search.json" | "flags.json"
    ) || track.is_some()
    {
        let mut rx = editor.clone();
        let ready = rx
            .wait_for(Option::is_some)
            .await
            .ok()
            .and_then(|v| v.clone());
        if ready.is_none() {
            return reply(&mut stream, "503 Service Unavailable", "").await;
        }
        ready
    } else {
        None
    };
    let bytes = match (site.as_deref(), name) {
        (Some(site), "session.json") => Some(site.metadata.as_slice()),
        (Some(site), "session.jsonl") => Some(site.snapshot.feed.as_slice()),
        (Some(site), "confidence.jsonl") => match site.confidence().await {
            Ok(bytes) => Some(bytes),
            Err(code) => return origin.reject(&mut stream, code).await,
        },
        (Some(site), "search.json" | "flags.json") => {
            match site.search_data(name == "flags.json").await {
                Ok(bytes) => Some(bytes),
                Err(code) => return origin.reject(&mut stream, code).await,
            }
        }
        _ => super::asset(name),
    };
    let body = if let Some(data) = bytes {
        Body::Bytes(data)
    } else if let Some(source) = track.and_then(|n| site.as_ref()?.audio.get(n)) {
        let Ok(stream) = source.stream().await else {
            let code = if source.changed_since_open().await {
                "409 Conflict"
            } else {
                "500 Internal Server Error"
            };
            return origin.reject(&mut stream, code).await;
        };
        Body::Audio(stream)
    } else {
        return reply(&mut stream, "404 Not Found", "").await;
    };
    // Recheck even warmed metadata, HEAD requests and byte ranges. Never
    // silently refresh a link with content the owner has not shared.
    if let Some(site) = &site {
        let snapshot = Arc::clone(&site.snapshot);
        let wave = match &body {
            Body::Audio(wave) => Some(Arc::clone(wave)),
            Body::Bytes(_) => None,
        };
        if !tokio::task::spawn_blocking(move || {
            snapshot.current() && wave.is_none_or(|w| w.current())
        })
        .await
        .unwrap_or(false)
        {
            return origin.reject(&mut stream, "409 Conflict").await;
        }
    }
    // Interrupt outstanding responses on the first mismatch, without
    // polling the disk between writes or invalidating on a client hangup.
    let mut expired = origin.expired.subscribe();
    if *expired.borrow_and_update() {
        return reply(&mut stream, "409 Conflict", "").await;
    }
    let wave = match body {
        Body::Audio(wave) => Some(Arc::clone(wave)),
        Body::Bytes(_) => None,
    };
    tokio::select! {
        biased;
        _ = expired.changed() => Ok(()),
        result = deliver(stream, name, head, requested, body) => {
            if result.is_err() && let Some(wave) = wave
                && !tokio::task::spawn_blocking(move || wave.current()).await.unwrap_or(false)
            {
                origin.expired.send_replace(true);
            }
            result
        }
    }
}

enum Body<'a> {
    Bytes(&'a [u8]),
    Audio(&'a Arc<Wave>),
}

async fn deliver(
    mut stream: TcpStream,
    name: &str,
    head: bool,
    requested: Option<&[u8]>,
    body: Body<'_>,
) -> io::Result<()> {
    let len = match &body {
        Body::Bytes(data) => data.len() as u64,
        Body::Audio(wave) => wave.len(),
    };
    let (code, extra, span) = if let Some(value) = requested {
        let Some(span) = std::str::from_utf8(value).ok().and_then(|s| range(s, len)) else {
            return reply(
                &mut stream,
                "416 Range Not Satisfiable",
                &format!("Content-Range: bytes */{len}\r\n"),
            )
            .await;
        };
        (
            "206 Partial Content",
            format!(
                "Content-Range: bytes {}-{}/{len}\r\n",
                span.start,
                span.end - 1
            ),
            span,
        )
    } else {
        ("200 OK", String::new(), 0..len)
    };
    let count = span.end - span.start;
    let headers = format!(
        "HTTP/1.1 {code}\r\n{POLICY}{extra}Content-Type: {}\r\nAccept-Ranges: bytes\r\nContent-Length: {count}\r\n\r\n",
        mime(name)
    );
    stream.write_all(headers.as_bytes()).await?;
    if head {
        return Ok(());
    }
    match body {
        Body::Bytes(data) => {
            stream
                .write_all(&data[span.start as usize..span.end as usize])
                .await
        }
        Body::Audio(wave) => wave.send(&mut stream, span).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_walk_visits_the_whole_dynamic_range_once() {
        for start in [0, 1, PORT_COUNT - 1] {
            let mut available = ports(start, PORT_COUNT - 2).collect::<Vec<_>>();
            available.sort_unstable();
            assert!(available.into_iter().eq(49152..=65535));
        }
    }

    #[test]
    fn skips_an_occupied_port_without_leaving_dynamic_range() -> io::Result<()> {
        let ip = Ipv4Addr::LOCALHOST;
        let occupied = bind(ip)?;
        let first = occupied.local_addr()?.port();
        let other = bind_available(ip, ports(u32::from(first) - 49152, 1))?;
        assert_ne!(other.local_addr()?.port(), first);
        assert!((49152..=65535).contains(&other.local_addr()?.port()));
        Ok(())
    }

    #[test]
    fn single_ranges_are_bounded() {
        assert_eq!(range("bytes=2-3", 6), Some(2..4));
        assert_eq!(range("bytes=3-", 6), Some(3..6));
        assert_eq!(range("bytes=-3", 6), Some(3..6));
        assert_eq!(range("bytes=3-999", 6), Some(3..6));
        for invalid in [
            "bytes=6-",
            "bytes=-0",
            "bytes=5-2",
            "bytes=1-2,5-6",
            "words=3-",
        ] {
            assert_eq!(range(invalid, 6), None);
        }
    }
}
