//! A short-lived enrollment over pinned TLS followed by a *new* connection
//! with a verified client certificate. No archive routes during enrollment.
use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ring::rand::{SecureRandom, SystemRandom};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    path::Path,
    time::Duration,
};
use tungstenite::{Message, WebSocket, protocol::WebSocketConfig};

pub(crate) const SERVER_NAME: &str = "companion.pwq.invalid";
pub(crate) const URL: &str = "wss://companion.pwq.invalid/v1";
pub(crate) const TICK: Duration = Duration::from_millis(200);
pub(crate) const WAIT: Duration = Duration::from_secs(180);

#[derive(Serialize, Deserialize)]
pub(crate) struct Identity {
    pub cert: Vec<u8>,
    key: Vec<u8>,
}
impl Identity {
    pub fn new() -> io::Result<Self> {
        let pair = rcgen::generate_simple_self_signed(vec![SERVER_NAME.into()])
            .map_err(io::Error::other)?;
        Ok(Self {
            cert: pair.cert.der().to_vec(),
            key: pair.signing_key.serialize_der(),
        })
    }
    pub fn key(&self) -> PrivateKeyDer<'static> {
        PrivatePkcs8KeyDer::from(self.key.clone()).into()
    }
    pub fn chain(&self) -> Vec<CertificateDer<'static>> {
        vec![self.cert.clone().into()]
    }
}
pub(crate) fn random<const N: usize>() -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| io::Error::other("No secure randomness"))?;
    Ok(bytes)
}
pub(crate) fn private(addr: SocketAddr) -> bool {
    addr.port() >= 49152
        && matches!(addr.ip(),std::net::IpAddr::V4(ip) if ip.is_private() || ip.is_loopback())
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Endpoint {
    pub addr: SocketAddr,
    pub cert: Vec<u8>,
}
impl Endpoint {
    #[cfg(feature = "host")]
    pub fn invitation(&self, token: &str) -> String {
        format!("pwq1:{}:{token}:{}", self.addr, B64.encode(&self.cert))
    }
    pub fn parse(value: &str) -> io::Result<(Self, String)> {
        if value.len() > 2048 {
            return Err(invalid());
        }
        let mut fields = value
            .trim()
            .strip_prefix("pwq1:")
            .ok_or_else(invalid)?
            .rsplitn(3, ':');
        let cert = B64
            .decode(fields.next().ok_or_else(invalid)?)
            .map_err(|_| invalid())?;
        let token = fields.next().ok_or_else(invalid)?;
        let addr = fields
            .next()
            .ok_or_else(invalid)?
            .parse()
            .map_err(|_| invalid())?;
        if token.len() != 43 || !private(addr) {
            return Err(invalid());
        }
        Ok((Self { addr, cert }, token.into()))
    }
}
#[cfg(feature = "host")]
pub(crate) fn secret() -> io::Result<String> {
    Ok(B64.encode(random::<32>()?))
}

#[derive(Serialize, Deserialize)]
pub(crate) enum Request {
    Pair {
        token: String,
        name: String,
        cert: Vec<u8>,
    },
    Watch {
        session: Option<String>,
        revision: Option<String>,
    },
}

#[derive(Serialize, Deserialize)]
pub(crate) enum Event {
    Pending,
    Approved,
    Rejected,
    Catalog(Catalog),
    // Replace rows between unchanged prefix and suffix. Commit only when
    // the complete splice is available, never cache a dropped partial update.
    Begin {
        session: String,
        base: Option<String>,
        prefix: usize,
        suffix: usize,
    },
    Rows(Vec<Line>),
    Commit(String),
}
pub(crate) fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid sync message")
}
pub(crate) fn atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(path.parent().ok_or_else(invalid)?)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}
pub(crate) fn settings(limit: usize) -> WebSocketConfig {
    WebSocketConfig::default()
        .max_frame_size(Some(limit))
        .max_message_size(Some(limit))
}
pub(crate) fn configure(s: &TcpStream) -> io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    s.set_write_timeout(Some(Duration::from_secs(6)))?;
    s.set_nodelay(true)
}
pub(crate) fn send(
    ws: &mut WebSocket<impl Read + Write>,
    value: &impl Serialize,
) -> io::Result<()> {
    ws.send(Message::Binary(serde_json::to_vec(value)?.into()))
        .map_err(|_| invalid())
}
pub(crate) enum Received<T> {
    Data(T),
    Idle,
    Heartbeat,
}
pub(crate) fn read<T: serde::de::DeserializeOwned>(
    ws: &mut WebSocket<impl Read + Write>,
) -> io::Result<Received<T>> {
    read_json(ws, false)
}

pub(crate) fn read_json<T: serde::de::DeserializeOwned>(
    ws: &mut WebSocket<impl Read + Write>,
    accept_text: bool,
) -> io::Result<Received<T>> {
    match ws.read() {
        Ok(Message::Text(text)) if accept_text => Ok(Received::Data(serde_json::from_str(&text)?)),
        Ok(Message::Binary(bytes)) => Ok(Received::Data(serde_json::from_slice(&bytes)?)),
        Ok(Message::Ping(_)) => {
            ws.flush().map_err(|_| invalid())?;
            Ok(Received::Heartbeat)
        }
        Ok(Message::Pong(_)) => Ok(Received::Heartbeat),
        Err(tungstenite::Error::Io(e))
            if matches!(
                e.kind(),
                io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
            ) =>
        {
            Ok(Received::Idle)
        }
        _ => Err(invalid()),
    }
}

// The Android NDK bridge uses ring for TLS 1.3 without a CMake dependency.
#[cfg_attr(
    target_os = "android",
    expect(deprecated, reason = "ring currently provides classical TLS only")
)]
pub(crate) fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    #[cfg(not(target_os = "android"))]
    use rustls::crypto::aws_lc_rs as ring;
    #[cfg(target_os = "android")]
    use rustls::crypto::ring;
    Arc::new(ring::default_provider())
}
