//! Measures the added latency of the phone link at steady state: a client
//! sends 20 ms frames paced in real time (like the phone) and a reader drains
//! the `PhoneSource` like the audio engine does. The delay between sending a
//! frame and receiving its samples is the jitter-buffer cushion plus the
//! thread wake-up, i.e. what the link adds on top of the network and the DSP.
//!
//! This runs on localhost, so it measures the link's buffering, not Wi-Fi.
//! The Wi-Fi round trip is a manual test (docs/MANUAL_TESTS.md, MT-17).

use std::io::Write;
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rustls::pki_types::ServerName;
use rustls::{ClientConnection, StreamOwned};
use safimic_net::server::{Hello, LINK_RATE, MAGIC, PROTOCOL_VERSION};
use safimic_net::tls::pinned_client_config;
use safimic_net::{Identity, PhoneServer};

const TOKEN: &str = "bGF0ZW5jeS10ZXN0LTMyLWJ5dGVzLWxvbmchISEhIQ";

fn connect(port: u16, fingerprint: &str) -> StreamOwned<ClientConnection, TcpStream> {
    let config = pinned_client_config(fingerprint).expect("client config");
    let name = ServerName::try_from("localhost").unwrap();
    let conn = ClientConnection::new(config, name).expect("client connection");
    let sock = TcpStream::connect(("127.0.0.1", port)).expect("connect");
    // Bound every client read so a broken server handshake fails this test
    // quickly instead of hanging the whole test job (see loopback.rs).
    sock.set_read_timeout(Some(Duration::from_secs(10))).ok();
    sock.set_nodelay(true).ok();
    StreamOwned::new(conn, sock)
}

fn send_hello(stream: &mut StreamOwned<ClientConnection, TcpStream>) {
    let hello = Hello {
        token: TOKEN.into(),
        name: "latency test".into(),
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
    std::io::Read::read_exact(stream, &mut len).unwrap();
    let mut reply = vec![0u8; u32::from_le_bytes(len) as usize];
    std::io::Read::read_exact(stream, &mut reply).unwrap();
}

/// One frame of a slow ramp so a frame's first sample identifies it.
fn frame(index: usize) -> [i16; 960] {
    let first = (index % 1000) as i16 * 10;
    let mut frame = [0i16; 960];
    frame[0] = first;
    frame
}

#[test]
fn steady_state_link_latency_is_within_the_budget() {
    let identity = Identity::generate(&["localhost".into()]).unwrap();
    let mut server = PhoneServer::start(&identity, TOKEN.into(), 0).unwrap();
    let source = server.source();

    let mut stream = connect(server.port(), &identity.fingerprint());
    send_hello(&mut stream);

    // The reader drains like the capture thread (20 ms reads) and records
    // when each frame's first sample arrives.
    let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let reader_source = source.clone();
    let reader_done = done.clone();
    let reader = std::thread::spawn(move || {
        let mut arrivals = Vec::new();
        let mut buffer = vec![0.0f32; 960];
        while !reader_done.load(std::sync::atomic::Ordering::SeqCst) {
            let read: usize = {
                use safimic_audio::CaptureSource;
                reader_source.read(&mut buffer, Duration::from_millis(20))
            };
            if read > 0 && buffer[0] != 0.0 {
                let index = (buffer[0] * 32768.0 / 10.0).round() as usize;
                arrivals.push((index, Instant::now()));
            }
        }
        arrivals
    });

    // Send 250 frames (5 s) paced at real time, after a 1 s warm-up so the
    // jitter cushion has settled.
    let warmup = 50;
    let frames = 250;
    let started = Instant::now();
    // The reader may start slightly after the sender; arrivals are absolute
    // `Instant`s so the two origins do not matter.
    for index in 0..warmup + frames {
        let payload: Vec<u8> = frame(index).iter().flat_map(|s| s.to_le_bytes()).collect();
        stream
            .write_all(&(payload.len() as u32).to_le_bytes())
            .unwrap();
        stream.write_all(&payload).unwrap();
        stream.flush().unwrap();
        let deadline = started + Duration::from_millis(20 * (index as u64 + 1));
        if let Some(wait) = deadline.checked_duration_since(Instant::now()) {
            std::thread::sleep(wait);
        }
    }
    done.store(true, std::sync::atomic::Ordering::SeqCst);
    let arrivals = reader.join().unwrap();

    // Signed microseconds: a frame can be read a hair before its nominal
    // 20 ms send deadline because the pacing sleep overshoots.
    let mut measured: Vec<i128> = arrivals
        .iter()
        .filter(|(index, _)| *index >= warmup)
        .map(|(index, at)| {
            // Frame `index` is written at the start of its 20 ms slot.
            let sent = started + Duration::from_millis(20 * *index as u64);
            at.checked_duration_since(sent)
                .map(|d| d.as_micros() as i128)
                .unwrap_or_else(|| -(sent.duration_since(*at).as_micros() as i128))
        })
        .collect();
    assert_eq!(
        measured.len(),
        frames,
        "every frame after the warm-up should arrive"
    );
    measured.sort();
    let median = measured[measured.len() / 2];
    let p95 = measured[measured.len() * 95 / 100];
    println!(
        "phone link steady-state buffering: median {median} us, p95 {p95} us over {} frames",
        measured.len()
    );
    // The link must not add a fixed cushion at steady state: the Wi-Fi budget
    // (120 ms) is for the network and the DSP, not for this buffer.
    assert!(p95 < 100_000, "p95 link latency {p95} us exceeds 100 ms");
    server.stop();
}
