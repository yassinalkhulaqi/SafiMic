//! TLS for the phone link: a self-signed desktop certificate pinned by the
//! phone, so no certificate authority is involved.

use std::sync::Arc;

use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
use rustls::server::WebPkiClientVerifier;
use rustls::{ClientConfig, ServerConfig};

use crate::pairing::fingerprint;

/// ALPN protocol name of the link.
pub const ALPN: &[u8] = b"safimic/1";

/// A generated certificate kept in memory.
pub struct Identity {
    /// DER certificate.
    pub cert: CertificateDer<'static>,
    /// DER private key.
    pub key: PrivateKeyDer<'static>,
}

impl Clone for Identity {
    fn clone(&self) -> Self {
        Self {
            cert: self.cert.clone(),
            key: self.key.clone_key(),
        }
    }
}

impl Identity {
    /// Generates a fresh self-signed certificate for `san` names.
    pub fn generate(san: &[String]) -> Result<Self, String> {
        let names: Vec<String> = san.to_vec();
        let params = rcgen::CertificateParams::new(names)
            .map_err(|e| format!("certificate parameters: {e}"))?;
        let key = rcgen::KeyPair::generate().map_err(|e| format!("key generation: {e}"))?;
        let cert = params
            .self_signed(&key)
            .map_err(|e| format!("certificate: {e}"))?;
        Ok(Self {
            cert: cert.der().clone(),
            key: PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key.serialize_der())),
        })
    }

    /// Loads an identity from PEM text (stored after the first run).
    pub fn from_pem(cert_pem: &str, key_pem: &str) -> Result<Self, String> {
        let certs = rustls_pemfile_certs(cert_pem)?;
        let cert = certs
            .into_iter()
            .next()
            .ok_or_else(|| "no certificate in PEM".to_string())?;
        let key = rustls_pemfile_key(key_pem)?;
        Ok(Self { cert, key })
    }

    /// Serializes the identity for storage.
    pub fn to_pem(&self) -> (String, String) {
        let cert = pem_encode("CERTIFICATE", self.cert.as_ref());
        let key = pem_encode("PRIVATE KEY", self.key.secret_der());
        (cert, key)
    }

    /// SHA-256 hex fingerprint of the certificate, as shown in the QR code.
    pub fn fingerprint(&self) -> String {
        fingerprint(self.cert.as_ref())
    }
}

fn pem_encode(label: &str, der: &[u8]) -> String {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(der);
    let mut out = format!("-----BEGIN {label}-----\n");
    for chunk in b64.as_bytes().chunks(64) {
        out.push_str(std::str::from_utf8(chunk).unwrap_or(""));
        out.push('\n');
    }
    out.push_str(&format!("-----END {label}-----\n"));
    out
}

fn rustls_pemfile_certs(pem: &str) -> Result<Vec<CertificateDer<'static>>, String> {
    let mut reader = std::io::BufReader::new(pem.as_bytes());
    rustls_pemfile::certs(&mut reader)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("certificate PEM: {e}"))
}

fn rustls_pemfile_key(pem: &str) -> Result<PrivateKeyDer<'static>, String> {
    let mut reader = std::io::BufReader::new(pem.as_bytes());
    rustls_pemfile::private_key(&mut reader)
        .map_err(|e| format!("key PEM: {e}"))?
        .ok_or_else(|| "no private key in PEM".to_string())
}

/// The ring crypto provider.
///
/// ring is chosen so the build needs no cmake/nasm (unlike aws-lc-rs); the
/// post-quantum key exchange it lacks is irrelevant on a LAN link pinned to a
/// known certificate.
#[allow(deprecated)]
fn provider() -> std::sync::Arc<rustls::crypto::CryptoProvider> {
    std::sync::Arc::new(rustls::crypto::ring::default_provider())
}

/// Server configuration for the phone link.
///
/// The phone is the only client and authenticates with the pairing token after
/// the handshake, so no client certificate is requested.
pub fn server_config(identity: &Identity) -> Result<Arc<ServerConfig>, String> {
    let mut config = ServerConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("TLS versions: {e}"))?
        .with_client_cert_verifier(WebPkiClientVerifier::no_client_auth())
        .with_single_cert(vec![identity.cert.clone()], identity.key.clone_key())
        .map_err(|e| format!("TLS server config: {e}"))?;
    config.alpn_protocols = vec![ALPN.to_vec()];
    Ok(Arc::new(config))
}

/// Client configuration that pins the server certificate fingerprint.
///
/// This mirrors what the Android app does with its `TrustManager`; it is used
/// by the tests and by any Rust client.
pub fn pinned_client_config(expected: &str) -> Result<Arc<ClientConfig>, String> {
    let verifier = PinVerifier {
        expected: expected.to_ascii_lowercase(),
    };
    let mut config = ClientConfig::builder_with_provider(provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("TLS versions: {e}"))?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    config.alpn_protocols = vec![ALPN.to_vec()];
    Ok(Arc::new(config))
}

/// A certificate verifier that accepts exactly the pinned fingerprint.
#[derive(Debug)]
struct PinVerifier {
    expected: String,
}

impl rustls::client::danger::ServerCertVerifier for PinVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        if fingerprint(end_entity.as_ref()) == self.expected {
            Ok(rustls::client::danger::ServerCertVerified::assertion())
        } else {
            Err(rustls::Error::General(
                "certificate fingerprint does not match the pairing code".into(),
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &provider().signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &provider().signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_round_trips_through_pem() {
        let identity = Identity::generate(&["localhost".into(), "127.0.0.1".into()]).unwrap();
        let (cert, key) = identity.to_pem();
        assert!(cert.contains("BEGIN CERTIFICATE"));
        assert!(key.contains("BEGIN PRIVATE KEY"));
        let loaded = Identity::from_pem(&cert, &key).unwrap();
        assert_eq!(loaded.fingerprint(), identity.fingerprint());
    }

    #[test]
    fn every_identity_is_unique() {
        let a = Identity::generate(&["localhost".into()]).unwrap();
        let b = Identity::generate(&["localhost".into()]).unwrap();
        assert_ne!(a.fingerprint(), b.fingerprint());
    }

    #[test]
    fn server_and_pinned_client_configs_build() {
        let identity = Identity::generate(&["localhost".into()]).unwrap();
        assert!(server_config(&identity).is_ok());
        assert!(pinned_client_config(&identity.fingerprint()).is_ok());
    }

    #[test]
    fn bad_pem_is_rejected() {
        assert!(Identity::from_pem("garbage", "garbage").is_err());
        let identity = Identity::generate(&["localhost".into()]).unwrap();
        let (cert, _) = identity.to_pem();
        assert!(Identity::from_pem(&cert, "garbage").is_err());
    }
}
