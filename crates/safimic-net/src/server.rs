//! The desktop side of the phone link: a TLS server that authenticates the
//! paired phone and feeds its microphone audio into a [`PhoneSource`].
//!
//! Wire format (after the TLS handshake):
//!
//! ```text
//! phone -> desktop  "SAF1" | version u8 | len u32le | JSON hello {token,name,codec,rate,channels}
//! desktop -> phone  len u32le | JSON reply {ok,server,version} | {ok:false,error}
//! phone -> desktop  repeated: len u32le | s16le mono samples (len 0 = heartbeat)
//! ```

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use rustls::{ServerConnection, StreamOwned};
use serde::{Deserialize, Serialize};

use crate::jitter::{JitterBuffer, LinkStatsSnapshot, PhoneSource};
use crate::pairing::token_matches;
use crate::tls::{server_config, Identity};

/// Magic bytes before the hello message.
pub const MAGIC: &[u8; 4] = b"SAF1";
/// Wire format version.
pub const PROTOCOL_VERSION: u8 = 1;
/// Largest accepted hello message.
pub const MAX_HELLO: usize = 4096;
/// Largest accepted audio frame in bytes (64 KiB = ~0.68 s of 48 kHz mono).
pub const MAX_FRAME: usize = 64 * 1024;
/// Sample rate of the link.
pub const LINK_RATE: u32 = 48_000;
/// How long a handshake may take.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the streaming socket may stay silent before it is closed.
const STREAM_TIMEOUT: Duration = Duration::from_secs(15);
/// Maximum simultaneous connections.
const MAX_CONNECTIONS: usize = 8;

/// The hello message sent by the phone.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Hello {
    /// Pairing token (base64url).
    pub token: String,
    /// Phone name shown on the desktop.
    #[serde(default)]
    pub name: String,
    /// Audio encoding; only `pcm_s16le` is defined.
    #[serde(default = "default_codec")]
    pub codec: String,
    /// Sample rate in hertz.
    #[serde(default = "default_rate")]
    pub rate: u32,
    /// Channel count.
    #[serde(default = "default_channels")]
    pub channels: u32,
}

fn default_codec() -> String {
    "pcm_s16le".to_string()
}

fn default_rate() -> u32 {
    LINK_RATE
}

fn default_channels() -> u32 {
    1
}

/// Server reply to [`Hello`].
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Reply {
    /// Whether the link is accepted.
    pub ok: bool,
    /// Server name.
    #[serde(default)]
    pub server: String,
    /// Server version.
    #[serde(default)]
    pub version: String,
    /// Why the link was refused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Connection state shown by the UI.
#[derive(Clone, Debug, Default, Serialize)]
pub struct LinkStatus {
    /// A phone is connected and streaming.
    pub connected: bool,
    /// Phone name.
    pub client: Option<String>,
    /// Peer address.
    pub address: Option<String>,
    /// TCP port of the listener.
    pub port: u16,
    /// Buffered audio in milliseconds.
    pub buffered_ms: f32,
    /// Counters.
    pub stats: LinkStatsSnapshot,
}

struct Shared {
    source: Arc<PhoneSource>,
    token: String,
    /// Newest connection wins; older ones stop when superseded.
    generation: AtomicU64,
    active: AtomicU64,
    connections: AtomicUsize,
    stop: AtomicBool,
    /// Clones of the live TCP streams, shut down on stop so blocked reads return.
    streams: Mutex<Vec<(std::net::SocketAddr, TcpStream)>>,
}

/// A running phone link server.
pub struct PhoneServer {
    shared: Arc<Shared>,
    port: u16,
    accept: Option<JoinHandle<()>>,
    workers: Mutex<Vec<JoinHandle<()>>>,
}

impl PhoneServer {
    /// Starts listening on `port` (`0` picks a free port).
    ///
    /// `token` is the pairing token shared through the QR code.
    pub fn start(identity: &Identity, token: String, port: u16) -> Result<Self, String> {
        let config = server_config(identity)?;
        let listener =
            TcpListener::bind(("0.0.0.0", port)).map_err(|e| format!("cannot listen: {e}"))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("listener setup: {e}"))?;

        let shared = Arc::new(Shared {
            source: Arc::new(PhoneSource::new(JitterBuffer::default())),
            token,
            generation: AtomicU64::new(0),
            active: AtomicU64::new(0),
            connections: AtomicUsize::new(0),
            stop: AtomicBool::new(false),
            streams: Mutex::new(Vec::new()),
        });

        let accept_shared = shared.clone();
        let accept = std::thread::Builder::new()
            .name("safimic-link-accept".into())
            .spawn(move || accept_loop(listener, config, accept_shared))
            .map_err(|e| format!("cannot spawn the accept thread: {e}"))?;

        Ok(Self {
            shared,
            port,
            accept: Some(accept),
            workers: Mutex::new(Vec::new()),
        })
    }

    /// The listening port (resolved when `start` was given 0).
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The capture source for the audio engine.
    pub fn source(&self) -> Arc<PhoneSource> {
        self.shared.source.clone()
    }

    /// Counters.
    pub fn stats(&self) -> LinkStatsSnapshot {
        self.shared.source.stats().snapshot()
    }

    /// Connection state for the UI.
    pub fn status(&self) -> LinkStatus {
        let client = self.shared.source.client();
        LinkStatus {
            connected: client.is_some(),
            client: client.as_ref().map(|c| c.0.clone()),
            address: client.map(|c| c.1),
            port: self.port,
            buffered_ms: self.shared.source.buffer().buffered() as f32 / LINK_RATE as f32 * 1000.0,
            stats: self.stats(),
        }
    }

    /// Stops accepting and closes all connections.
    pub fn stop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        // Wake the accept loop out of its poll.
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(accept) = self.accept.take() {
            let _ = accept.join();
        }
        // Unblock the connection threads stuck in a read.
        {
            let streams = self
                .shared
                .streams
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            for (_, stream) in streams.iter() {
                let _ = stream.shutdown(std::net::Shutdown::Both);
            }
        }
        let workers = std::mem::take(&mut *self.workers.lock().unwrap_or_else(|e| e.into_inner()));
        for worker in workers {
            let _ = worker.join();
        }
        self.shared.source.buffer().set_client(None);
    }
}

impl Drop for PhoneServer {
    fn drop(&mut self) {
        self.stop();
    }
}

fn accept_loop(listener: TcpListener, config: Arc<rustls::ServerConfig>, shared: Arc<Shared>) {
    while !shared.stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, peer)) => {
                // The listener is non-blocking for polling; accepted sockets
                // inherit that mode on Windows (unlike Linux), which would
                // make every handshake/stream read fail with WouldBlock.
                let _ = stream.set_nonblocking(false);
                if shared.connections.load(Ordering::SeqCst) >= MAX_CONNECTIONS {
                    drop(stream);
                    continue;
                }
                shared.connections.fetch_add(1, Ordering::SeqCst);
                let config = config.clone();
                let shared = shared.clone();
                let _ = std::thread::Builder::new()
                    .name("safimic-link-conn".into())
                    .spawn(move || {
                        let result = handle_connection(stream, peer, config, &shared);
                        shared.connections.fetch_sub(1, Ordering::SeqCst);
                        if let Err(e) = result {
                            eprintln!("phone link: {e}");
                        }
                    });
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(30));
            }
            Err(e) => {
                eprintln!("phone link: accept failed: {e}");
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }
}

fn handle_connection(
    stream: TcpStream,
    peer: std::net::SocketAddr,
    config: Arc<rustls::ServerConfig>,
    shared: &Arc<Shared>,
) -> Result<(), String> {
    stream
        .set_read_timeout(Some(HANDSHAKE_TIMEOUT))
        .map_err(|e| e.to_string())?;
    stream.set_nodelay(true).ok();
    if let Ok(clone) = stream.try_clone() {
        shared
            .streams
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push((peer, clone));
    }
    let connection = ServerConnection::new(config).map_err(|e| e.to_string())?;
    let mut tls = StreamOwned::new(connection, stream);

    complete_handshake(&mut tls)?;

    let hello = read_hello(&mut tls)?;
    if hello.codec != "pcm_s16le" || hello.rate != LINK_RATE || hello.channels != 1 {
        let _ = write_reply(&mut tls, &Reply::refuse("unsupported audio format"));
        return Err(format!(
            "unsupported format {:?} {} Hz {} ch",
            hello.codec, hello.rate, hello.channels
        ));
    }
    if !token_matches(&shared.token, &hello.token) {
        let failures = shared
            .source
            .stats()
            .auth_failures
            .fetch_add(1, Ordering::SeqCst)
            + 1;
        let recent = failures.min(6);
        std::thread::sleep(Duration::from_millis(500 * recent));
        let _ = write_reply(&mut tls, &Reply::refuse("unauthorized"));
        return Err(format!("rejected {peer}: wrong pairing token"));
    }

    let generation = shared.generation.fetch_add(1, Ordering::SeqCst) + 1;
    shared.active.store(generation, Ordering::SeqCst);
    let name = if hello.name.trim().is_empty() {
        "phone".to_string()
    } else {
        truncate(&hello.name, 64)
    };
    let source = &shared.source;
    source.buffer().set_client(Some((name, peer.to_string())));
    source.stats().connections.fetch_add(1, Ordering::Relaxed);
    write_reply(&mut tls, &Reply::accept())?;
    tls.sock
        .set_read_timeout(Some(STREAM_TIMEOUT))
        .map_err(|e| e.to_string())?;

    let result = stream_audio(&mut tls, shared, generation);
    if shared.active.load(Ordering::SeqCst) == generation {
        source.buffer().set_client(None);
        shared.active.store(0, Ordering::SeqCst);
    }
    shared
        .streams
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(addr, _)| *addr != peer);
    result
}

fn complete_handshake(tls: &mut StreamOwned<ServerConnection, TcpStream>) -> Result<(), String> {
    while tls.conn.is_handshaking() {
        tls.conn
            .read_tls(&mut tls.sock)
            .map_err(|e| format!("TLS handshake read: {e}"))?;
        tls.conn
            .process_new_packets()
            .map_err(|e| format!("TLS handshake: {e}"))?;
        tls.conn
            .write_tls(&mut tls.sock)
            .map_err(|e| format!("TLS handshake write: {e}"))?;
    }
    Ok(())
}

fn read_hello(tls: &mut StreamOwned<ServerConnection, TcpStream>) -> Result<Hello, String> {
    let mut magic = [0u8; 5];
    tls.read_exact(&mut magic)
        .map_err(|e| format!("hello read: {e}"))?;
    if &magic[..4] != MAGIC {
        return Err("bad magic".into());
    }
    if magic[4] != PROTOCOL_VERSION {
        return Err(format!("unsupported protocol version {}", magic[4]));
    }
    let mut len = [0u8; 4];
    tls.read_exact(&mut len)
        .map_err(|e| format!("hello length: {e}"))?;
    let len = u32::from_le_bytes(len) as usize;
    if len == 0 || len > MAX_HELLO {
        return Err(format!("hello length {len} out of range"));
    }
    let mut body = vec![0u8; len];
    tls.read_exact(&mut body)
        .map_err(|e| format!("hello body: {e}"))?;
    serde_json::from_slice(&body).map_err(|e| format!("hello JSON: {e}"))
}

impl Reply {
    fn accept() -> Self {
        Self {
            ok: true,
            server: "SafiMic".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            error: None,
        }
    }

    fn refuse(reason: &str) -> Self {
        Self {
            ok: false,
            server: "SafiMic".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            error: Some(reason.into()),
        }
    }
}

fn write_reply(
    tls: &mut StreamOwned<ServerConnection, TcpStream>,
    reply: &Reply,
) -> Result<(), String> {
    let body = serde_json::to_vec(reply).map_err(|e| e.to_string())?;
    let mut message = Vec::with_capacity(4 + body.len());
    message.extend_from_slice(&(body.len() as u32).to_le_bytes());
    message.extend_from_slice(&body);
    tls.write_all(&message).map_err(|e| e.to_string())?;
    tls.flush().map_err(|e| e.to_string())
}

fn stream_audio(
    tls: &mut StreamOwned<ServerConnection, TcpStream>,
    shared: &Shared,
    generation: u64,
) -> Result<(), String> {
    let buffer = shared.source.buffer();
    let mut length = [0u8; 4];
    let mut payload = Vec::new();
    loop {
        if shared.stop.load(Ordering::SeqCst) || shared.active.load(Ordering::SeqCst) != generation
        {
            return Ok(());
        }
        match tls.read_exact(&mut length) {
            Ok(()) => {}
            Err(e) if e.kind() == ErrorKind::UnexpectedEof => return Ok(()),
            Err(e) => return Err(format!("link read: {e}")),
        }
        let len = u32::from_le_bytes(length) as usize;
        if len > MAX_FRAME {
            return Err(format!("frame length {len} out of range"));
        }
        if len == 0 {
            continue;
        }
        payload.resize(len, 0);
        tls.read_exact(&mut payload)
            .map_err(|e| format!("frame read: {e}"))?;
        if !len.is_multiple_of(2) {
            return Err("odd frame length".into());
        }
        let mut samples = Vec::with_capacity(len / 2);
        for pair in payload.chunks_exact(2) {
            let value = i16::from_le_bytes([pair[0], pair[1]]);
            samples.push(value as f32 / 32768.0);
        }
        buffer.push(&samples);
    }
}

fn truncate(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reply_round_trips_as_json() {
        let text = serde_json::to_string(&Reply::accept()).unwrap();
        let back: Reply = serde_json::from_str(&text).unwrap();
        assert!(back.ok);
        assert_eq!(back.server, "SafiMic");
        let refused = serde_json::to_string(&Reply::refuse("unauthorized")).unwrap();
        assert!(refused.contains("unauthorized"));
        assert!(!refused.contains("null"));
    }

    #[test]
    fn hello_defaults() {
        let hello: Hello = serde_json::from_str(r#"{"token":"t"}"#).unwrap();
        assert_eq!(hello.codec, "pcm_s16le");
        assert_eq!(hello.rate, LINK_RATE);
        assert_eq!(hello.channels, 1);
        assert!(hello.name.is_empty());
    }

    #[test]
    fn truncate_keeps_characters() {
        assert_eq!(truncate("مرحبا بالعالم", 5), "مرحبا");
        assert_eq!(truncate("abc", 10), "abc");
    }

    #[test]
    fn start_and_stop_on_an_ephemeral_port() {
        let identity = Identity::generate(&["localhost".into()]).unwrap();
        let mut server = PhoneServer::start(&identity, "tok".into(), 0).unwrap();
        assert!(server.port() > 0);
        let status = server.status();
        assert!(!status.connected);
        assert_eq!(status.port, server.port());
        server.stop();
        // A second stop is a no-op.
        server.stop();
    }

    #[test]
    fn port_conflict_is_a_clear_error() {
        let identity = Identity::generate(&["localhost".into()]).unwrap();
        let server = PhoneServer::start(&identity, "tok".into(), 0).unwrap();
        let err = match PhoneServer::start(&identity, "tok".into(), server.port()) {
            Ok(_) => panic!("the port is already taken"),
            Err(err) => err,
        };
        assert!(err.contains("cannot listen"), "{err}");
    }
}
