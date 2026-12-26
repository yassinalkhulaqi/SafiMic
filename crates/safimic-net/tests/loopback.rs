//! End-to-end loopback: a rustls client plays the phone against a real
//! `PhoneServer` over TCP, and the audio arrives in the `PhoneSource`.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustls::pki_types::ServerName;
use rustls::{ClientConnection, StreamOwned};
use safimic_net::pairing::DEFAULT_PORT;
use safimic_net::server::{Hello, Reply, LINK_RATE, MAGIC, PROTOCOL_VERSION};
use safimic_net::tls::pinned_client_config;
use safimic_net::{Identity, PhoneServer};

const TOKEN: &str = "dGVzdC10b2tlbi0zMi1ieXRlcy1sb25nISEh";

fn connect(
    port: u16,
    fingerprint: &str,
) -> std::io::Result<StreamOwned<ClientConnection, TcpStream>> {
    let config = pinned_client_config(fingerprint).expect("client config");
    let name = ServerName::try_from("localhost").unwrap();
    let conn = ClientConnection::new(config, name).expect("client connection");
    let sock = TcpStream::connect(("127.0.0.1", port))?;
    sock.set_read_timeout(Some(Duration::from_secs(10))).ok();
    sock.set_nodelay(true).ok();
    Ok(StreamOwned::new(conn, sock))
}

fn send_hello(
    stream: &mut StreamOwned<ClientConnection, TcpStream>,
    token: &str,
    name: &str,
) -> Reply {
    let hello = Hello {
        token: token.to_string(),
        name: name.to_string(),
        codec: "pcm_s16le".into(),
        rate: LINK_RATE,
        channels: 1,
    };
    let body = serde_json::to_vec(&hello).unwrap();
    let mut message = Vec::new();
    message.extend_from_slice(MAGIC);
    message.push(PROTOCOL_VERSION);
    message.extend_from_slice(&(body.len() as u32).to_le_bytes());
    message.extend_from_slice(&body);
    stream.write_all(&message).unwrap();
    stream.flush().unwrap();

    let mut len = [0u8; 4];
    stream.read_exact(&mut len).unwrap();
    let mut reply = vec![0u8; u32::from_le_bytes(len) as usize];
    stream.read_exact(&mut reply).unwrap();
    serde_json::from_slice(&reply).unwrap()
}

fn send_frame(stream: &mut StreamOwned<ClientConnection, TcpStream>, samples: &[i16]) {
    let mut payload = Vec::with_capacity(samples.len() * 2);
    for sample in samples {
        payload.extend_from_slice(&sample.to_le_bytes());
    }
    stream
        .write_all(&(payload.len() as u32).to_le_bytes())
        .unwrap();
    stream.write_all(&payload).unwrap();
    stream.flush().unwrap();
}

/// Drains the source into `out` until it holds `expected` samples.
fn drain(source: &safimic_net::PhoneSource, expected: usize, out: &mut Vec<f32>) {
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut buffer = vec![0.0f32; 960];
    while out.len() < expected && Instant::now() < deadline {
        let read =
            safimic_audio::CaptureSource::read(source, &mut buffer, Duration::from_millis(50));
        out.extend_from_slice(&buffer[..read]);
    }
}

fn frame_signal(index: usize) -> [i16; 960] {
    let mut frame = [0i16; 960];
    for (i, slot) in frame.iter_mut().enumerate() {
        *slot = (((index * 960 + i) % 3000) as i16) - 1500;
    }
    frame
}

#[test]
fn streams_audio_into_the_source() {
    let identity = Identity::generate(&["localhost".into()]).unwrap();
    let mut server = PhoneServer::start(&identity, TOKEN.into(), 0).unwrap();
    let source = server.source();

    let mut stream = connect(server.port(), &identity.fingerprint()).unwrap();
    let reply = send_hello(&mut stream, TOKEN, "Pixel 7");
    assert!(reply.ok, "{:?}", reply.error);

    let frames = 500; // 10 s of audio
    let mut received = Vec::with_capacity(frames * 960);
    let reader_source = source.clone();
    let reader = std::thread::spawn(move || {
        let mut out = Vec::with_capacity(frames * 960);
        drain(&reader_source, frames * 960, &mut out);
        out
    });
    for index in 0..frames {
        send_frame(&mut stream, &frame_signal(index));
        // Pace at real time so the jitter buffer sees a realistic stream.
        std::thread::sleep(Duration::from_millis(2));
    }
    received.extend(reader.join().unwrap());

    // The phone pushed faster than real time (2 ms per 20 ms frame), so the
    // buffer caps latency by dropping; what is kept must be in order.
    assert!(!received.is_empty());
    let mut expected: Vec<f32> = Vec::new();
    for index in 0..frames {
        expected.extend(frame_signal(index).iter().map(|s| *s as f32 / 32768.0));
    }
    let first = received[0];
    let position = expected
        .iter()
        .position(|s| *s == first)
        .expect("first received sample exists in the stream");
    for (i, sample) in received.iter().enumerate() {
        assert_eq!(*sample, expected[position + i], "sample {i} out of order");
    }

    let status = server.status();
    assert!(status.connected);
    assert_eq!(status.client.as_deref(), Some("Pixel 7"));
    assert!(status.stats.frames > 0);
    assert_eq!(status.stats.auth_failures, 0);
    drop(stream);
    server.stop();
}

#[test]
fn rejects_a_wrong_token() {
    let identity = Identity::generate(&["localhost".into()]).unwrap();
    let mut server = PhoneServer::start(&identity, TOKEN.into(), 0).unwrap();
    let mut stream = connect(server.port(), &identity.fingerprint()).unwrap();
    let start = Instant::now();
    let reply = send_hello(&mut stream, "d3JvbmctdG9rZW4", "impostor");
    assert!(!reply.ok);
    assert_eq!(reply.error.as_deref(), Some("unauthorized"));
    assert!(start.elapsed() >= Duration::from_millis(400));
    assert_eq!(server.stats().auth_failures, 1);
    assert!(!server.status().connected);
    server.stop();
}

#[test]
fn rejects_a_wrong_fingerprint() {
    let identity = Identity::generate(&["localhost".into()]).unwrap();
    let mut server = PhoneServer::start(&identity, TOKEN.into(), 0).unwrap();
    let mut stream = connect(server.port(), &"00".repeat(32)).unwrap();
    // The handshake itself fails: the server closes the connection.
    let hello = Hello {
        token: TOKEN.into(),
        name: "x".into(),
        codec: "pcm_s16le".into(),
        rate: LINK_RATE,
        channels: 1,
    };
    let body = serde_json::to_vec(&hello).unwrap();
    let mut message = Vec::new();
    message.extend_from_slice(MAGIC);
    message.push(PROTOCOL_VERSION);
    message.extend_from_slice(&(body.len() as u32).to_le_bytes());
    message.extend_from_slice(&body);
    let write = stream.write_all(&message).and_then(|_| stream.flush());
    if write.is_ok() {
        let mut reply = [0u8; 4];
        assert!(stream.read_exact(&mut reply).is_err());
    }
    assert!(!server.status().connected);
    server.stop();
}

#[test]
fn newest_connection_supersedes_the_old_one() {
    let identity = Identity::generate(&["localhost".into()]).unwrap();
    let mut server = PhoneServer::start(&identity, TOKEN.into(), 0).unwrap();
    let source = server.source();

    let mut first = connect(server.port(), &identity.fingerprint()).unwrap();
    assert!(send_hello(&mut first, TOKEN, "old phone").ok);
    send_frame(&mut first, &frame_signal(0));
    assert_eq!(server.status().client.as_deref(), Some("old phone"));

    let mut second = connect(server.port(), &identity.fingerprint()).unwrap();
    assert!(send_hello(&mut second, TOKEN, "new phone").ok);
    assert_eq!(server.status().client.as_deref(), Some("new phone"));

    // The old connection is superseded: whatever it sends is ignored, and the
    // new connection's audio is what reaches the source.
    send_frame(&mut first, &frame_signal(1));
    send_frame(&mut second, &frame_signal(2));
    let expected_first: f32 = frame_signal(2)[0] as f32 / 32768.0;
    let mut out = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !out.contains(&expected_first) && Instant::now() < deadline {
        out.clear();
        drain(&source, 960, &mut out);
    }
    assert!(
        out.contains(&expected_first),
        "the new phone's audio should arrive"
    );
    server.stop();
}

#[test]
fn reconnects_after_drop() {
    let identity = Identity::generate(&["localhost".into()]).unwrap();
    let mut server = PhoneServer::start(&identity, TOKEN.into(), 0).unwrap();
    let source = server.source();

    // First connection.
    let mut stream = connect(server.port(), &identity.fingerprint()).unwrap();
    assert!(send_hello(&mut stream, TOKEN, "phone-a").ok);
    send_frame(&mut stream, &frame_signal(1));
    drop(stream);

    // Give the server a moment to observe the drop, then reconnect.
    std::thread::sleep(Duration::from_millis(200));
    let mut stream2 = connect(server.port(), &identity.fingerprint()).unwrap();
    let reply = send_hello(&mut stream2, TOKEN, "phone-b");
    assert!(reply.ok, "{:?}", reply.error);
    send_frame(&mut stream2, &frame_signal(2));

    let expected: f32 = frame_signal(2)[0] as f32 / 32768.0;
    let mut out = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !out.contains(&expected) && Instant::now() < deadline {
        out.clear();
        drain(&source, 960, &mut out);
    }
    assert!(out.contains(&expected), "audio should flow after reconnect");
    assert_eq!(server.status().client.as_deref(), Some("phone-b"));
    server.stop();
}

#[test]
fn default_port_is_stable() {
    assert_eq!(DEFAULT_PORT, 47820);
    assert_eq!(LINK_RATE, 48_000);
    let _ = Arc::new(());
}
