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

/// True for addresses a phone on the same LAN can never use: loopback,
/// link-local and CGNAT (100.64.0.0/10, e.g. Tailscale/VPN tunnels).
fn unusable(ip: &str) -> bool {
    if ip.starts_with("127.") || ip.starts_with("169.254.") {
        return true;
    }
    let mut parts = ip.split('.');
    parts.next();
    match parts.next().and_then(|s| s.parse::<u32>().ok()) {
        Some(second) => ip.starts_with("100.") && (64..=127).contains(&second),
        None => true,
    }
}

/// Interface ranking for pairing addresses: Wi-Fi and Ethernet first,
/// unknown interfaces next, bridges last. `None` skips virtual/container/
/// tunnel interfaces entirely — their addresses are unreachable from a
/// phone even though the OS lists them first (the classic "the QR code
/// points at my Docker IP" failure).
fn iface_score(name: &str) -> Option<usize> {
    let lower = name.to_lowercase();
    const VIRTUAL: [&str; 11] = [
        "docker",
        "veth",
        "virbr",
        "vmnet",
        "vboxnet",
        "tun",
        "tap",
        "wsl",
        "tailscale",
        "hyper",
        "virtual",
    ];
    if VIRTUAL.iter().any(|v| lower.contains(v)) || lower.starts_with("br-") {
        return None;
    }
    if lower.starts_with("wl") || lower.contains("wlan") || lower.contains("wifi") {
        Some(0)
    } else if lower.starts_with("eth")
        || lower.starts_with("en")
        || lower.starts_with("eno")
        || lower.starts_with("enp")
        || lower.starts_with("ens")
    {
        Some(1)
    } else if lower.starts_with("br") || lower.starts_with("bond") {
        Some(3)
    } else {
        Some(2)
    }
}

/// Parses `ip -o -4 addr show` output into `(interface, ipv4)` pairs.
fn parse_ip_addr(output: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for line in output.lines() {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        let Some(inet_at) = tokens.iter().position(|t| *t == "inet") else {
            continue;
        };
        let Some(iface) = tokens.get(1) else { continue };
        let Some(cidr) = tokens.get(inet_at + 1) else {
            continue;
        };
        let ip = cidr.split('/').next().unwrap_or("");
        let iface = iface.split('@').next().unwrap_or(iface);
        if ip.contains('.') && !unusable(ip) {
            found.push((iface.to_string(), ip.to_string()));
        }
    }
    found
}

/// Local IPv4 addresses, best pairing candidate first (physical Wi-Fi /
/// Ethernet before anything virtual; loopback/link-local/CGNAT excluded).
pub fn local_addresses() -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    // Preferred on Unix: `ip -o -4 addr show` names its interfaces, so
    // Docker/VM/VPN addresses can be ranked out instead of winning by
    // enumeration order (what `hostname -I` did).
    #[cfg(unix)]
    if let Ok(output) = std::process::Command::new("ip")
        .args(["-o", "-4", "addr", "show"])
        .output()
    {
        if output.status.success() {
            let mut ranked: Vec<(usize, String)> =
                parse_ip_addr(&String::from_utf8_lossy(&output.stdout))
                    .into_iter()
                    .filter_map(|(iface, ip)| iface_score(&iface).map(|score| (score, ip)))
                    .collect();
            ranked.sort_by_key(|(score, _)| *score);
            for (_, ip) in ranked {
                if !found.contains(&ip) {
                    found.push(ip);
                }
            }
        }
    }
    #[cfg(unix)]
    if found.is_empty() {
        if let Ok(output) = std::process::Command::new("hostname").arg("-I").output() {
            for addr in String::from_utf8_lossy(&output.stdout).split_whitespace() {
                if addr.contains('.') && !unusable(addr) && !found.iter().any(|f| f == addr) {
                    found.push(addr.to_string());
                }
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
                if !unusable(&ip) && ip.contains('.') {
                    found.push(ip);
                }
            }
        }
    }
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

    #[test]
    fn ip_output_ranks_physical_interfaces_first() {
        let sample = "\
2: eth0    inet 192.168.1.10/24 brd 192.168.1.255 scope global eth0
3: wlan0   inet 192.168.1.11/24 brd 192.168.1.255 scope global wlan0
4: docker0 inet 172.17.0.1/16 brd 172.17.255.255 scope global docker0
5: tailscale0 inet 100.101.2.3/32 scope global tailscale0
6: veth123@if4 inet 169.254.9.9/16 scope link veth123
";
        let parsed = parse_ip_addr(sample);
        // Docker is ranked out and CGNAT/link-local are unusable, so only
        // the two physical addresses remain, Wi-Fi before Ethernet.
        let ranked: Vec<String> = {
            let mut v: Vec<(usize, String)> = parsed
                .into_iter()
                .filter_map(|(iface, ip)| iface_score(&iface).map(|s| (s, ip)))
                .collect();
            v.sort_by_key(|(s, _)| *s);
            v.into_iter().map(|(_, ip)| ip).collect()
        };
        assert_eq!(ranked, vec!["192.168.1.11", "192.168.1.10"]);
    }
}
