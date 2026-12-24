//! Pairing data exchanged through the QR code.
//!
//! The QR code carries a `safimic://pair?...` URI with the desktop address,
//! the SHA-256 fingerprint of its self-signed TLS certificate and a shared
//! secret token. The phone pins the certificate and proves knowledge of the
//! token, so the link is both encrypted and authenticated.

use std::fmt;

use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Protocol version carried in the URI (`v=1`).
pub const PAIRING_VERSION: u8 = 1;
/// Default TCP port of the phone link.
pub const DEFAULT_PORT: u16 = 47820;
/// Length of the pairing token in bytes.
pub const TOKEN_BYTES: usize = 32;

/// Everything the phone needs to reach and authenticate the desktop.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingInfo {
    /// Desktop address on the LAN (or `127.0.0.1` over USB).
    pub host: String,
    /// TCP port of the link.
    pub port: u16,
    /// Lowercase hex SHA-256 of the desktop certificate (DER).
    pub fingerprint: String,
    /// Shared secret, base64url without padding.
    pub token: String,
    /// Human-readable desktop name shown on the phone.
    pub name: String,
}

impl fmt::Debug for PairingInfo {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PairingInfo")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("fingerprint", &self.fingerprint)
            .field("token", &"<redacted>")
            .field("name", &self.name)
            .finish()
    }
}

/// Errors from parsing a pairing URI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairingError {
    /// The URI does not start with `safimic://pair`.
    Scheme,
    /// A required parameter is missing.
    Missing(&'static str),
    /// A parameter has an invalid value.
    Invalid(&'static str),
    /// The protocol version is not supported.
    Version(u8),
}

impl fmt::Display for PairingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PairingError::Scheme => write!(f, "not a SafiMic pairing code"),
            PairingError::Missing(key) => write!(f, "pairing code is missing {key}"),
            PairingError::Invalid(key) => write!(f, "pairing code has an invalid {key}"),
            PairingError::Version(v) => write!(f, "pairing code version {v} is not supported"),
        }
    }
}

impl std::error::Error for PairingError {}

impl PairingInfo {
    /// Creates pairing data with a fresh random token.
    pub fn generate(host: impl Into<String>, port: u16, fingerprint: String, name: String) -> Self {
        let mut token = [0u8; TOKEN_BYTES];
        rand::thread_rng().fill_bytes(&mut token);
        Self {
            host: host.into(),
            port,
            fingerprint: fingerprint.to_ascii_lowercase(),
            token: base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, token),
            name,
        }
    }

    /// The token bytes, or `None` if the stored token is not valid base64url.
    pub fn token_bytes(&self) -> Option<Vec<u8>> {
        base64::Engine::decode(
            &base64::engine::general_purpose::URL_SAFE_NO_PAD,
            &self.token,
        )
        .ok()
    }

    /// Renders the URI that goes into the QR code.
    pub fn to_uri(&self) -> String {
        format!(
            "safimic://pair?v={PAIRING_VERSION}&host={}&port={}&fp={}&token={}&name={}",
            percent_encode(&self.host),
            self.port,
            self.fingerprint,
            percent_encode(&self.token),
            percent_encode(&self.name),
        )
    }

    /// Parses a scanned URI.
    pub fn from_uri(uri: &str) -> Result<Self, PairingError> {
        let rest = uri
            .strip_prefix("safimic://pair?")
            .or_else(|| uri.strip_prefix("safimic://pair/?"))
            .ok_or(PairingError::Scheme)?;
        let mut host = None;
        let mut port = None;
        let mut fingerprint = None;
        let mut token = None;
        let mut name = None;
        let mut version = None;
        for part in rest.split('&') {
            let (key, value) = part.split_once('=').unwrap_or((part, ""));
            let value = percent_decode(value);
            match key {
                "v" => version = Some(value),
                "host" => host = Some(value),
                "port" => port = Some(value),
                "fp" => fingerprint = Some(value),
                "token" => token = Some(value),
                "name" => name = Some(value),
                _ => {}
            }
        }
        match version.as_deref() {
            Some("1") | None => {}
            Some(other) => {
                return Err(PairingError::Version(
                    other
                        .parse()
                        .map_err(|_| PairingError::Invalid("version"))?,
                ))
            }
        }
        let host = host
            .filter(|h| !h.is_empty())
            .ok_or(PairingError::Missing("host"))?;
        let port: u16 = port
            .ok_or(PairingError::Missing("port"))?
            .parse()
            .map_err(|_| PairingError::Invalid("port"))?;
        if port == 0 {
            return Err(PairingError::Invalid("port"));
        }
        let fingerprint = fingerprint
            .filter(|f| is_fingerprint(f))
            .ok_or(PairingError::Invalid("fingerprint"))?
            .to_ascii_lowercase();
        let token = token
            .filter(|t| !t.is_empty())
            .ok_or(PairingError::Missing("token"))?;
        let info = Self {
            host,
            port,
            fingerprint,
            token,
            name: name.unwrap_or_default(),
        };
        if info.token_bytes().is_none() {
            return Err(PairingError::Invalid("token"));
        }
        Ok(info)
    }
}

/// True when `text` is a 64-character hex SHA-256 fingerprint.
pub fn is_fingerprint(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Lowercase hex SHA-256 of `data`.
pub fn fingerprint(data: &[u8]) -> String {
    let digest = Sha256::digest(data);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// True when two tokens match, in constant time.
pub fn token_matches(expected: &str, presented: &str) -> bool {
    use subtle::ConstantTimeEq;
    let a = expected.as_bytes();
    let b = presented.as_bytes();
    if a.len() != b.len() {
        return false;
    }
    a.ct_eq(b).into()
}

fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b':' | b'@' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        if bytes[i] == b'+' {
            out.push(b' ');
        } else {
            out.push(bytes[i]);
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> PairingInfo {
        PairingInfo {
            host: "192.168.1.24".into(),
            port: DEFAULT_PORT,
            fingerprint: "ab".repeat(32),
            token: "dG9rZW4tdGVzdA".into(),
            name: "Yassin PC".into(),
        }
    }

    #[test]
    fn round_trip() {
        let info = sample();
        let uri = info.to_uri();
        assert_eq!(PairingInfo::from_uri(&uri).unwrap(), info);
    }

    #[test]
    fn round_trip_with_special_characters() {
        let info = PairingInfo {
            name: "مكتب ياسين & co".into(),
            host: "fe80::1".into(),
            ..sample()
        };
        assert_eq!(PairingInfo::from_uri(&info.to_uri()).unwrap(), info);
    }

    #[test]
    fn generated_token_is_32_random_bytes() {
        let a = PairingInfo::generate("h", 1, "ab".repeat(32), "n".into());
        let b = PairingInfo::generate("h", 1, "ab".repeat(32), "n".into());
        assert_eq!(a.token_bytes().unwrap().len(), TOKEN_BYTES);
        assert_ne!(a.token, b.token);
    }

    #[test]
    fn rejects_bad_uris() {
        assert_eq!(
            PairingInfo::from_uri("https://x"),
            Err(PairingError::Scheme)
        );
        let base = sample().to_uri();
        assert!(matches!(
            PairingInfo::from_uri(&base.replace("port=47820", "port=0")),
            Err(PairingError::Invalid("port"))
        ));
        assert!(matches!(
            PairingInfo::from_uri(&base.replace("port=47820", "port=x")),
            Err(PairingError::Invalid("port"))
        ));
        let bad_fp = base.replace(&"ab".repeat(32), "nothex");
        assert!(matches!(
            PairingInfo::from_uri(&bad_fp),
            Err(PairingError::Invalid("fingerprint"))
        ));
        let no_token = base.split("&token=").next().unwrap().to_string();
        assert!(matches!(
            PairingInfo::from_uri(&no_token),
            Err(PairingError::Missing("token"))
        ));
    }

    #[test]
    fn debug_hides_the_token() {
        let text = format!("{:?}", sample());
        assert!(text.contains("redacted"));
        assert!(!text.contains("dG9rZW4tdGVzdA"));
    }

    #[test]
    fn token_compare_is_exact() {
        assert!(token_matches("abc", "abc"));
        assert!(!token_matches("abc", "abd"));
        assert!(!token_matches("abc", "ab"));
        assert!(!token_matches("", "x"));
    }

    #[test]
    fn fingerprint_is_sha256_hex() {
        assert_eq!(
            fingerprint(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(is_fingerprint(&fingerprint(b"abc")));
        assert!(!is_fingerprint("xyz"));
    }

    #[test]
    fn parser_survives_random_input() {
        // A deterministic fuzz loop standing in for cargo-fuzz (which needs
        // nightly): no byte string may panic the parser, with or without the
        // scheme prefix.
        let alphabet: &[u8] = b"safimic:/?&=%vhostpornameftk0123456789abcdefABCDEF%+ \x00\xff";
        let mut state = 0x9E37_79B9_7F4A_7C15u64;
        let mut text = String::new();
        for round in 0..50_000 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            text.clear();
            if round % 2 == 0 {
                text.push_str("safimic://pair?");
            }
            let len = (state % 160) as usize;
            let mut x = state;
            for _ in 0..len {
                x = x.wrapping_mul(6364136223846793005).wrapping_add(1);
                let token = alphabet[(x >> 33) as usize % alphabet.len()];
                if token < 0x80 {
                    text.push(token as char);
                } else {
                    // Non-ASCII input too (percent-decoded names).
                    text.push('\u{1f600}');
                }
            }
            let _ = PairingInfo::from_uri(&text);
        }
    }

    #[test]
    fn percent_codec() {
        assert_eq!(percent_decode(&percent_encode("a b&c=d %")), "a b&c=d %");
        assert_eq!(percent_encode("192.168.1.2:47820"), "192.168.1.2:47820");
    }
}
