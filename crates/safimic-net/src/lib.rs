//! SafiMic phone link: the encrypted, authenticated audio channel between the
//! Android app and the desktop.
//!
//! The desktop is the TLS server with a self-signed certificate; the phone
//! pins its SHA-256 fingerprint (delivered in the QR pairing code) and proves
//! knowledge of a shared token. Audio is 48 kHz mono PCM. The server feeds a
//! jitter buffer that the real-time engine reads as a normal capture source.
//!
//! ```text
//! Android mic -> AudioRecord -> TLS (pinned cert + token) -> PhoneServer
//!   -> JitterBuffer -> PhoneSource -> AudioEngine -> DSP -> virtual mic
//! ```

pub mod jitter;
pub mod pairing;
pub mod qr;
pub mod server;
pub mod tls;
pub mod usb;

pub use jitter::{JitterBuffer, LinkStats, LinkStatsSnapshot, PhoneSource};
pub use pairing::{PairingInfo, DEFAULT_PORT};
pub use qr::qr_svg;
pub use server::{Hello, LinkStatus, PhoneServer, Reply};
pub use tls::Identity;

/// Local IPv4 addresses, best candidate first (Wi-Fi/Ethernet before loopback).
pub fn local_addresses() -> Vec<String> {
    let mut found = Vec::new();
    // `hostname -I` is a Unix-ism; on Windows its usage text would pollute
    // the list, so only use it there and fall back to a routing lookup.
    #[cfg(unix)]
    if let Ok(output) = std::process::Command::new("hostname").arg("-I").output() {
        for addr in String::from_utf8_lossy(&output.stdout).split_whitespace() {
            if addr.contains('.') && !addr.starts_with("127.") && !addr.starts_with("169.254.") {
                found.push(addr.to_string());
            }
        }
    }
    if found.is_empty() {
        // No traffic is sent; connect() on a UDP socket only picks the
        // outbound interface the OS would use for this destination.
        if let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") {
            let _ = sock.connect("8.8.8.8:80");
            if let Ok(addr) = sock.local_addr() {
                let ip = addr.ip().to_string();
                if !ip.starts_with("127.") && !ip.starts_with("169.254.") && ip.contains('.') {
                    found.push(ip);
                }
            }
        }
    }
    found.dedup();
    found
}

/// The best address to put in a pairing code, if one can be found.
pub fn primary_address() -> Option<String> {
    local_addresses().into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_usable() {
        for addr in local_addresses() {
            assert!(addr.parse::<std::net::Ipv4Addr>().is_ok(), "{addr}");
            assert!(!addr.starts_with("127."));
        }
    }
}
