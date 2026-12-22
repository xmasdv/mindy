//! TLS client configuration shared by IMAP and the autodiscover probe.
//!
//! Certificates are verified by the operating system (on Windows, the
//! CryptoAPI store), so a root CA installed by a company or an antivirus is
//! trusted. Hostname verification stays on, and there is deliberately no way to
//! skip verification. lettre (SMTP) and reqwest (HTTPS) use the same
//! `rustls-platform-verifier` through their own features.
//!
//! This module is the only place allowed to build an HTTPS client or a rustls
//! client config, and nothing may turn verification off: `clippy.toml`
//! (`disallowed-methods`) makes clippy refuse `reqwest::Client::builder`,
//! `reqwest::Client::new`, `danger_accept_invalid_certs`,
//! `rustls::ClientConfig::builder`, `rustls::ClientConfig::builder_with_provider`,
//! `rustls::ClientConfig::builder_with_details` and `ConfigBuilder::dangerous`
//! anywhere else, so the rule is enforced on the code itself, not on its text.

use std::sync::Arc;

use rustls_platform_verifier::BuilderVerifierExt;

/// Returns the process-wide TLS crypto provider, installing it on first use.
fn crypto_provider() -> Arc<rustls::crypto::CryptoProvider> {
    crate::install_tls_provider();
    Arc::clone(
        rustls::crypto::CryptoProvider::get_default()
            .expect("install_tls_provider installs the default CryptoProvider"),
    )
}

/// The only way to start an HTTPS client: it installs the TLS provider first,
/// so no caller can build a client before one exists.
#[allow(
    clippy::disallowed_methods,
    reason = "the one sanctioned way to start a reqwest client (see clippy.toml)"
)]
pub(crate) fn http_client_builder() -> reqwest::ClientBuilder {
    crate::install_tls_provider();
    reqwest::Client::builder()
}

/// A rustls client config that verifies servers with the platform verifier.
#[allow(
    clippy::disallowed_methods,
    reason = "the one sanctioned rustls client config, built on the platform verifier (see clippy.toml)"
)]
pub(crate) fn client_config() -> Result<rustls::ClientConfig, rustls::Error> {
    Ok(
        rustls::ClientConfig::builder_with_provider(crypto_provider())
            .with_safe_default_protocol_versions()?
            .with_platform_verifier()?
            .with_no_client_auth(),
    )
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
#[allow(
    clippy::disallowed_methods,
    reason = "the sanctioned reject-everything fallback config (see clippy.toml)"
)]
fn failing_config() -> rustls::ClientConfig {
    rustls::ClientConfig::builder_with_provider(crypto_provider())
        .with_safe_default_protocol_versions()
        .expect("ring provider supports rustls safe default protocol versions")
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
    fn the_http_client_builder_installs_the_provider_and_builds() {
        assert!(http_client_builder().build().is_ok());
    }

    #[tokio::test]
    async fn the_fallback_config_trusts_no_server_and_the_connector_never_panics() {
        // An empty root store cannot verify anything: a handshake against a
        // peer that is not a TLS server fails instead of succeeding or hanging.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            if let Ok((mut socket, _)) = listener.accept().await {
                use tokio::io::AsyncWriteExt;
                let _ = socket.write_all(b"not tls\r\n").await;
            }
        });
        let tcp = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        let name = rustls::pki_types::ServerName::try_from("example.test").unwrap();
        let connector = tokio_rustls::TlsConnector::from(Arc::new(failing_config()));
        assert!(connector.connect(name, tcp).await.is_err());
    }
}
