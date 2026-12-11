//! TLS client configuration shared by IMAP and the autodiscover probe.
//!
//! Certificates are verified by the operating system (on Windows, the
//! CryptoAPI store), so a root CA installed by a company or an antivirus is
//! trusted. Hostname verification stays on, and there is deliberately no way to
//! skip verification. lettre (SMTP) and reqwest (HTTPS) use the same
//! `rustls-platform-verifier` through their own features.

use std::sync::Arc;

use rustls_platform_verifier::BuilderVerifierExt;

/// The only way to start an HTTPS client: it installs the TLS provider first,
/// so no caller can build a client before one exists.
pub(crate) fn http_client_builder() -> reqwest::ClientBuilder {
    crate::install_tls_provider();
    reqwest::Client::builder()
}

/// A rustls client config that verifies servers with the platform verifier.
pub(crate) fn client_config() -> Result<rustls::ClientConfig, rustls::Error> {
    crate::install_tls_provider();
    Ok(rustls::ClientConfig::builder()
        .with_platform_verifier()?
        .with_no_client_auth())
}

/// A connector over [`client_config`]. If the platform verifier cannot start,
/// the connector fails every handshake: it never falls back to weaker trust.
pub(crate) fn connector() -> tokio_rustls::TlsConnector {
    match client_config() {
        Ok(config) => tokio_rustls::TlsConnector::from(Arc::new(config)),
        Err(_) => tokio_rustls::TlsConnector::from(Arc::new(failing_config())),
    }
}

/// A config with an empty root store: every server is rejected.
fn failing_config() -> rustls::ClientConfig {
    crate::install_tls_provider();
    rustls::ClientConfig::builder()
        .with_root_certificates(rustls::RootCertStore::empty())
        .with_no_client_auth()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_config_builds_with_the_platform_verifier() {
        let config = client_config().expect("platform verifier config");
        assert!(config.alpn_protocols.is_empty());
    }

    #[test]
    fn connector_builds() {
        let _ = connector();
    }

    #[test]
    fn imap_and_autodiscover_use_the_shared_platform_connector() {
        for source in [include_str!("imap.rs"), include_str!("autodiscover.rs")] {
            let production = source.split("#[cfg(test)]").next().unwrap();
            assert!(production.contains("crate::tls::connector()"));
            assert!(!production.contains("webpki_roots"));
            assert!(!production.contains("dangerous_accept"));
        }
    }

    #[test]
    fn smtp_and_http_clients_have_no_custom_trust() {
        let manifest = include_str!("../Cargo.toml");
        assert!(manifest.contains("\"rustls-platform-verifier\", \"hostname\""));
        assert!(!manifest.contains("webpki-roots ="));
        for source in [
            include_str!("smtp.rs"),
            include_str!("signature_images.rs"),
            include_str!("brand_logos.rs"),
        ] {
            let production = source.split("#[cfg(test)]").next().unwrap();
            assert!(!production.contains("danger_accept"));
            assert!(!production.contains("dangerous_accept"));
        }
    }
}
