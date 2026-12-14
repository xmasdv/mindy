//! IMAP connection setup, TLS wrapping, keepalive and authentication.

use async_imap::{Authenticator, Client};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;

use super::{Capabilities, Credential, ImapSession, read_capabilities};
use crate::error::{AppError, AppResult, NetCause, invalid};
use crate::model::{Account, Security};

/// The XOAUTH2 response: the token on the first challenge, then an empty response.
/// Gmail answers a rejected token with a base64 JSON error challenge; answering it
/// with the token again only repeats the failure. An empty response lets the
/// server end the exchange with a clean `NO`, which is an Auth error.
struct XOAuth2 {
    response: String,
    sent: bool,
}

impl XOAuth2 {
    fn new(response: String) -> Self {
        Self {
            response,
            sent: false,
        }
    }
}

impl Authenticator for XOAuth2 {
    type Response = String;
    fn process(&mut self, _challenge: &[u8]) -> String {
        let first = !self.sent;
        self.sent = true;
        if first {
            self.response.clone()
        } else {
            String::new()
        }
    }
}

async fn tls_wrap(host: &str, tcp: TcpStream) -> AppResult<TlsStream<TcpStream>> {
    let name = rustls::pki_types::ServerName::try_from(host.to_owned()).map_err(|_| {
        AppError::rejected(
            invalid::SERVER_NAME_INVALID,
            format!("Invalid server name: {host}"),
        )
    })?;
    crate::tls::connector()
        .connect(name, tcp)
        .await
        .map_err(|e| {
            // A handshake that fails for want of a network keeps that cause; anything else is TLS.
            let cause = match NetCause::of_io(e.kind()) {
                NetCause::Other => NetCause::Tls,
                network => network,
            };
            AppError::network(cause, format!("TLS with {host} failed: {e}"))
        })
}

/// Asks the OS to probe idle connections so a silently dropped link (sleep,
/// NAT timeout) is noticed instead of waiting forever. Best effort.
fn enable_keepalive(tcp: &TcpStream) {
    let keepalive = socket2::TcpKeepalive::new()
        .with_time(std::time::Duration::from_secs(60))
        .with_interval(std::time::Duration::from_secs(30));
    let _ = socket2::SockRef::from(tcp).set_tcp_keepalive(&keepalive);
}

/// Opens an authenticated IMAP session for an account, with the server's
/// capabilities read once here, right after sign-in. Whoever keeps the session
/// keeps these with it; a reconnect runs this again and reads them again.
pub async fn connect(
    account: &Account,
    credential: &Credential,
) -> AppResult<(ImapSession, Capabilities)> {
    let host = account.imap.host.as_str();
    let tcp = tokio::time::timeout(
        std::time::Duration::from_secs(20),
        TcpStream::connect((host, account.imap.port)),
    )
    .await
    .map_err(|_| AppError::network(NetCause::NoAnswer, format!("{host} did not answer")))??;
    enable_keepalive(&tcp);

    let stream = match account.imap.security {
        Security::Tls => tls_wrap(host, tcp).await?,
        Security::StartTls => {
            let mut plain = Client::new(tcp);
            plain.read_response().await?.ok_or_else(AppError::closed)?;
            plain.run_command_and_check_ok("STARTTLS", None).await?;
            tls_wrap(host, plain.into_inner()).await?
        }
    };

    let mut client = Client::new(stream);
    // The greeting arrives once per connection: right after the TLS handshake
    // for implicit TLS, but before STARTTLS (already read above) otherwise. A
    // server never sends a second one after the upgrade, so waiting for it
    // would hang until the connect limit.
    if greeting_follows_handshake(&account.imap.security) {
        client.read_response().await?.ok_or_else(AppError::closed)?;
    }

    let mut session = authenticate(client, &account.username, credential).await?;
    let caps = read_capabilities(&mut session).await?;
    Ok((session, caps))
}

/// Signs in on an already-upgraded IMAP client using password `LOGIN` or
/// `AUTHENTICATE XOAUTH2`.
pub(super) async fn authenticate<S: super::Stream>(
    client: Client<S>,
    username: &str,
    credential: &Credential,
) -> AppResult<async_imap::Session<S>> {
    match credential {
        Credential::Password(password) => client
            .login(username, password)
            .await
            .map_err(|(e, _)| AppError::Auth(error_text(e))),
        Credential::Bearer(token) => client
            .authenticate(
                "XOAUTH2",
                XOAuth2::new(crate::oauth::xoauth2_response(username, token)),
            )
            .await
            .map_err(|(e, _)| AppError::Auth(error_text(e))),
    }
}

/// Whether the server's greeting is still unread once TLS is up: yes for
/// implicit TLS, no after STARTTLS (the greeting came before the upgrade).
pub(super) fn greeting_follows_handshake(security: &Security) -> bool {
    matches!(security, Security::Tls)
}

fn error_text(err: async_imap::error::Error) -> String {
    match err {
        async_imap::error::Error::No(m) | async_imap::error::Error::Bad(m) => m,
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    #[tokio::test]
    async fn microsoft_xoauth2_authenticates_with_sasl_bearer_response() {
        let (client_io, server_io) = tokio::io::duplex(4096);
        let server = tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(server_io);
            let mut reader = BufReader::new(read);
            let mut line = String::new();
            reader.read_line(&mut line).await.unwrap();
            let (tag, cmd) = line.trim_end().split_once(' ').unwrap();
            assert_eq!(cmd, "AUTHENTICATE XOAUTH2");

            write.write_all(b"+ \r\n").await.unwrap();

            let mut response = String::new();
            reader.read_line(&mut response).await.unwrap();
            let decoded = base64::engine::general_purpose::STANDARD
                .decode(response.trim_end())
                .unwrap();
            assert_eq!(
                String::from_utf8(decoded).unwrap(),
                "user=ana@outlook.com\x01auth=Bearer ms-token-123\x01\x01"
            );

            write
                .write_all(format!("{tag} OK AUTHENTICATE completed\r\n").as_bytes())
                .await
                .unwrap();
        });

        let _session = authenticate(
            Client::new(client_io),
            "ana@outlook.com",
            &Credential::Bearer("ms-token-123".into()),
        )
        .await
        .unwrap();
        server.await.unwrap();
    }

    #[tokio::test]
    async fn a_rejected_xoauth2_token_ends_with_no_after_an_empty_response() {
        let (client_io, server_io) = tokio::io::duplex(4096);
        let server = tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(server_io);
            let mut reader = BufReader::new(read);
            let mut line = String::new();
            reader.read_line(&mut line).await.unwrap();
            let tag = line.trim_end().split_once(' ').unwrap().0.to_string();
            write.write_all(b"+ \r\n").await.unwrap();

            // The first challenge gets the token, once.
            let mut response = String::new();
            reader.read_line(&mut response).await.unwrap();
            assert_ne!(response.trim_end(), "", "the token is sent first");

            // Gmail's error challenge: a base64 JSON status.
            let error = base64::engine::general_purpose::STANDARD
                .encode(r#"{"status":"401","schemes":"Bearer"}"#);
            write
                .write_all(format!("+ {error}\r\n").as_bytes())
                .await
                .unwrap();

            // The answer to the error challenge is empty, not the token again.
            let mut answer = String::new();
            reader.read_line(&mut answer).await.unwrap();
            assert_eq!(answer, "\r\n", "the error challenge gets an empty response");
            write
                .write_all(
                    format!("{tag} NO [AUTHENTICATIONFAILED] Invalid credentials\r\n").as_bytes(),
                )
                .await
                .unwrap();
        });

        let result = authenticate(
            Client::new(client_io),
            "ana@gmail.com",
            &Credential::Bearer("gm-token".into()),
        )
        .await;
        server.await.unwrap();
        let err = match result {
            Ok(_) => panic!("a rejected token must not sign in"),
            Err(err) => err,
        };
        assert!(err.is_auth(), "{err}");
    }
}
