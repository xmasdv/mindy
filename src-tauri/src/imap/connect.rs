//! IMAP connection setup, TLS wrapping, keepalive and authentication.

use async_imap::imap_proto::{Response, Status};
use async_imap::{Authenticator, Client};
use tokio::net::TcpStream;
use tokio_rustls::client::TlsStream;

use super::peek::{PeekHandle, PeekStream};
use super::{Capabilities, Credential, ImapSession, read_capabilities};
use crate::error::{
    AppError, AppResult, NetCause, extract_imap_response_code, invalid, is_rate_limit_text, sign_in,
};
use crate::model::{Account, AuthMethod, Security};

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
            let greeting = plain.read_response().await?.ok_or_else(AppError::closed)?;
            if let Err((err, kind, code)) = check_greeting(greeting.parsed()) {
                crate::logging::log_login(&account.id, kind, code);
                return Err(err);
            }
            plain.run_command_and_check_ok("STARTTLS", None).await?;
            tls_wrap(host, plain.into_inner()).await?
        }
    };

    let (peek_stream, peek) = PeekStream::new(stream);
    let mut client = Client::new(peek_stream);
    // The greeting arrives once per connection: right after the TLS handshake
    // for implicit TLS, but before STARTTLS (already read above) otherwise. A
    // server never sends a second one after the upgrade, so waiting for it
    // would hang until the connect limit.
    if greeting_follows_handshake(&account.imap.security) {
        let greeting = client.read_response().await?.ok_or_else(AppError::closed)?;
        if let Err((err, kind, code)) = check_greeting(greeting.parsed()) {
            peek.stop();
            crate::logging::log_login(&account.id, kind, code);
            return Err(err);
        }
    }

    let mut session = match authenticate_with_peek(
        client,
        &account.username,
        credential,
        account.auth,
        Some(&peek),
    )
    .await
    {
        Ok(session) => session,
        Err((err, kind, code)) => {
            crate::logging::log_login(&account.id, kind, code);
            return Err(err);
        }
    };
    let caps = read_capabilities(&mut session).await?;
    Ok((session, caps))
}

/// Signs in on an already-upgraded IMAP client using password `LOGIN` or
/// `AUTHENTICATE XOAUTH2`.
#[cfg(test)]
pub(super) async fn authenticate<S: super::Stream>(
    client: Client<S>,
    username: &str,
    credential: &Credential,
) -> AppResult<async_imap::Session<S>> {
    authenticate_with_peek(
        client,
        username,
        credential,
        AuthMethod::MicrosoftOauth,
        None,
    )
    .await
    .map_err(|(err, _, _)| err)
}

#[cfg(test)]
pub(super) async fn authenticate_with_auth<S: super::Stream>(
    client: Client<S>,
    username: &str,
    credential: &Credential,
    auth: AuthMethod,
) -> AppResult<async_imap::Session<S>> {
    authenticate_with_peek(client, username, credential, auth, None)
        .await
        .map_err(|(err, _, _)| err)
}

async fn authenticate_with_peek<S: super::Stream>(
    client: Client<S>,
    username: &str,
    credential: &Credential,
    auth: AuthMethod,
    peek: Option<&PeekHandle>,
) -> Result<async_imap::Session<S>, (AppError, &'static str, &'static str)> {
    let (res, is_password) = match credential {
        Credential::Password(password) => (client.login(username, password).await, true),
        Credential::Bearer(token) => (
            client
                .authenticate(
                    "XOAUTH2",
                    XOAuth2::new(crate::oauth::xoauth2_response(username, token)),
                )
                .await,
            false,
        ),
    };
    match res {
        Ok(session) => {
            if let Some(handle) = peek {
                handle.stop();
            }
            Ok(session)
        }
        Err((e, _)) => {
            let captured = peek.map(PeekHandle::take_text);
            let (err, kind, code) = classify_login_error(e, is_password, captured.as_deref());
            let err = map_work_imap_auth_disabled(auth, err, captured.as_deref());
            Err((err, kind, code))
        }
    }
}

fn is_imap_auth_disabled(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("user is authenticated but not connected")
        || lower.contains("authenticate failed")
}

fn map_work_imap_auth_disabled(
    auth: AuthMethod,
    err: AppError,
    captured: Option<&str>,
) -> AppError {
    if auth != AuthMethod::MicrosoftWorkOauth {
        return err;
    }
    match err {
        AppError::Auth(msg)
            if is_imap_auth_disabled(&msg) || captured.is_some_and(is_imap_auth_disabled) =>
        {
            AppError::sign_in(sign_in::AUTH_DISABLED, msg)
        }
        other => other,
    }
}

/// Whether the server's greeting is still unread once TLS is up: yes for
/// implicit TLS, no after STARTTLS (the greeting came before the upgrade).
pub(super) fn greeting_follows_handshake(security: &Security) -> bool {
    matches!(security, Security::Tls)
}

pub(super) fn check_greeting(
    response: &Response<'_>,
) -> Result<(), (AppError, &'static str, &'static str)> {
    match response {
        Response::Data {
            status: Status::Bye,
            ..
        } => Err((AppError::closed(), "network", "BYE")),
        Response::Data {
            status: Status::No,
            outcome,
            ..
        } => Err((
            AppError::network(
                NetCause::Reset,
                outcome
                    .information
                    .as_deref()
                    .unwrap_or("server refused connection"),
            ),
            "network",
            "NO",
        )),
        Response::Data {
            status: Status::Bad,
            outcome,
            ..
        } => Err((
            AppError::network(
                NetCause::Reset,
                outcome
                    .information
                    .as_deref()
                    .unwrap_or("server rejected greeting"),
            ),
            "network",
            "BAD",
        )),
        _ => Ok(()),
    }
}

fn captured_response_code(captured: &str) -> Option<&str> {
    for line in captured.lines().rev() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((tag, rest)) = trimmed.split_once(' ') else {
            continue;
        };
        if tag == "*" || tag == "+" {
            continue;
        }
        let Some((status, after_status)) = rest.trim_start().split_once(' ') else {
            continue;
        };
        if status.eq_ignore_ascii_case("NO") || status.eq_ignore_ascii_case("BAD") {
            return extract_imap_response_code(after_status);
        }
    }
    None
}

fn classify_response_message(
    msg: String,
    is_no: bool,
    is_password: bool,
    captured: Option<&str>,
) -> (AppError, &'static str, &'static str) {
    let code = captured
        .and_then(captured_response_code)
        .or_else(|| extract_imap_response_code(&msg));
    if let Some(code) = code {
        if code.eq_ignore_ascii_case("AUTHENTICATIONFAILED") {
            return (AppError::Auth(msg), "auth", "AUTHENTICATIONFAILED");
        }
        if code.eq_ignore_ascii_case("AUTHORIZATIONFAILED") {
            return (AppError::Auth(msg), "auth", "AUTHORIZATIONFAILED");
        }
        if code.eq_ignore_ascii_case("EXPIRED") {
            return (AppError::Auth(msg), "auth", "EXPIRED");
        }
        if code.eq_ignore_ascii_case("PRIVACYREQUIRED") {
            return (AppError::Auth(msg), "auth", "PRIVACYREQUIRED");
        }
        if code.eq_ignore_ascii_case("CONTACTADMIN") {
            return (AppError::Auth(msg), "auth", "CONTACTADMIN");
        }
        if code.eq_ignore_ascii_case("THROTTLED") {
            return (AppError::Busy(msg), "busy", "THROTTLED");
        }
        if code.eq_ignore_ascii_case("OVERQUOTA") {
            return (AppError::Busy(msg), "busy", "OVERQUOTA");
        }
        if code.eq_ignore_ascii_case("UNAVAILABLE") {
            return (AppError::Busy(msg), "busy", "UNAVAILABLE");
        }
        if code.eq_ignore_ascii_case("LIMIT") {
            return (AppError::Busy(msg), "busy", "LIMIT");
        }
        if code.eq_ignore_ascii_case("INUSE") {
            return (AppError::Busy(msg), "busy", "INUSE");
        }
        if code.eq_ignore_ascii_case("SERVERBUG") {
            return (AppError::Busy(msg), "busy", "SERVERBUG");
        }
        if code.eq_ignore_ascii_case("CLOSED") {
            return (AppError::network(NetCause::Reset, msg), "network", "CLOSED");
        }
    }
    if is_rate_limit_text(&msg) || captured.is_some_and(is_rate_limit_text) {
        return (AppError::Busy(msg), "busy", "THROTTLED");
    }
    if is_no {
        let err = if is_password {
            AppError::AuthRetryable(msg)
        } else {
            AppError::Auth(msg)
        };
        (err, "auth", "NO")
    } else {
        (AppError::Imap(msg), "refused", "BAD")
    }
}

fn classify_login_error(
    err: async_imap::error::Error,
    is_password: bool,
    captured: Option<&str>,
) -> (AppError, &'static str, &'static str) {
    use async_imap::error::Error;
    match err {
        Error::No(msg) => classify_response_message(msg, true, is_password, captured),
        Error::Bad(msg) => classify_response_message(msg, false, is_password, captured),
        Error::Io(e) => (AppError::from(e), "network", "IO"),
        Error::ConnectionLost => (
            AppError::from(Error::ConnectionLost),
            "network",
            "CONNECTION_LOST",
        ),
        Error::Parse(e) => (AppError::from(Error::Parse(e)), "network", "PARSE"),
        other => (AppError::from(other), "refused", "OTHER"),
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

    #[tokio::test]
    async fn greeting_bye_and_no_are_not_auth() {
        for greeting in [
            b"* BYE [UNAVAILABLE] Maximum number of connections exceeded\r\n".as_slice(),
            b"* NO Temporary server issue\r\n".as_slice(),
        ] {
            let (client_io, server_io) = tokio::io::duplex(4096);
            let server = tokio::spawn(async move {
                let (_read, mut write) = tokio::io::split(server_io);
                write.write_all(greeting).await.unwrap();
            });
            let mut client = Client::new(client_io);
            let resp = client.read_response().await.unwrap().unwrap();
            let (err, kind, _) = check_greeting(resp.parsed()).unwrap_err();
            server.await.unwrap();
            assert!(!err.is_auth(), "{err}");
            assert_eq!(kind, "network");
        }
    }

    async fn run_login_reply(
        reply_suffix: &str,
        cred: &Credential,
    ) -> (AppError, &'static str, &'static str) {
        let suffix = reply_suffix.to_owned();
        let is_oauth = matches!(cred, Credential::Bearer(_));
        let (client_io, server_io) = tokio::io::duplex(4096);
        let server = tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(server_io);
            let mut reader = BufReader::new(read);
            let mut line = String::new();
            reader.read_line(&mut line).await.unwrap();
            let tag = line.trim_end().split_once(' ').unwrap().0.to_string();
            if is_oauth {
                write.write_all(b"+ \r\n").await.unwrap();
                let mut auth_line = String::new();
                reader.read_line(&mut auth_line).await.unwrap();
            }
            write
                .write_all(format!("{tag} {suffix}\r\n").as_bytes())
                .await
                .unwrap();
        });
        let auth = if is_oauth {
            AuthMethod::GoogleOauth
        } else {
            AuthMethod::Password
        };
        let (peek_stream, peek) = PeekStream::new(client_io);
        let outcome = authenticate_with_peek(
            Client::new(peek_stream),
            "ana@example.com",
            cred,
            auth,
            Some(&peek),
        )
        .await
        .unwrap_err();
        server.await.unwrap();
        outcome
    }

    #[tokio::test]
    async fn login_classifies_codes_bare_no_and_network_errors() {
        let pw = Credential::Password("super-secret-pw".into());

        // 1. NO [UNAVAILABLE] -> transient Busy (not Auth)
        let (err, kind, code) = run_login_reply(
            "NO [UNAVAILABLE] Maximum number of connections from user+IP exceeded",
            &pw,
        )
        .await;
        assert!(!err.is_auth(), "{err}");
        assert!(matches!(err, AppError::Busy(_)));
        assert_eq!(err.detail().as_deref(), Some("server_busy"));
        assert_eq!((kind, code), ("busy", "UNAVAILABLE"));

        // 2. NO [AUTHENTICATIONFAILED] -> non-retryable Auth
        let (err, kind, code) =
            run_login_reply("NO [AUTHENTICATIONFAILED] Invalid credentials", &pw).await;
        assert!(err.is_auth());
        assert!(!err.is_auth_retryable());
        assert_eq!((kind, code), ("auth", "AUTHENTICATIONFAILED"));

        // 3. NO [CONTACTADMIN] -> non-retryable Auth (admin action needed)
        let (err, kind, code) =
            run_login_reply("NO [CONTACTADMIN] Account locked by administrator", &pw).await;
        assert!(err.is_auth());
        assert!(!err.is_auth_retryable());
        assert_eq!((kind, code), ("auth", "CONTACTADMIN"));

        // 4. Bare NO on password -> retryable Auth
        let (err, kind, code) = run_login_reply("NO Authentication failed", &pw).await;
        assert!(err.is_auth());
        assert!(err.is_auth_retryable());
        assert_eq!((kind, code), ("auth", "NO"));

        // 5. Bare NO on OAuth -> non-retryable Auth (Sign in again)
        let bearer = Credential::Bearer("gm-token".into());
        let (err, kind, code) = run_login_reply("NO Authentication failed", &bearer).await;
        assert!(err.is_auth());
        assert!(!err.is_auth_retryable());
        assert_eq!((kind, code), ("auth", "NO"));

        // 6. Dropped stream during LOGIN -> Network (not Auth)
        let (client_io, server_io) = tokio::io::duplex(4096);
        drop(server_io);
        let (peek_stream, peek) = PeekStream::new(client_io);
        let (err, kind, _) = authenticate_with_peek(
            Client::new(peek_stream),
            "ana@example.com",
            &pw,
            AuthMethod::Password,
            Some(&peek),
        )
        .await
        .unwrap_err();
        assert!(!err.is_auth(), "{err}");
        assert!(matches!(err, AppError::Network(_)), "{err:?}");
        assert_eq!(kind, "network");

        // 7. Direct ConnectionLost and Parse errors during LOGIN -> Network (owner's case)
        let (err, kind, code) =
            classify_login_error(async_imap::error::Error::ConnectionLost, true, None);
        assert!(!err.is_auth(), "{err}");
        assert!(matches!(err, AppError::Network(_)), "{err:?}");
        assert_eq!((kind, code), ("network", "CONNECTION_LOST"));

        let parse_err = async_imap::error::ParseError::Unexpected("* garbage".into());
        let (err, kind, code) =
            classify_login_error(async_imap::error::Error::Parse(parse_err), true, None);
        assert!(!err.is_auth(), "{err}");
        assert!(matches!(err, AppError::Network(_)), "{err:?}");
        assert_eq!((kind, code), ("network", "PARSE"));
    }

    #[tokio::test]
    async fn login_classifies_provider_throttling_signals_as_busy() {
        let pw = Credential::Password("secret".into());
        let bearer = Credential::Bearer("gm-token".into());

        for (reply, cred, expected_code) in [
            (
                "NO [THROTTLED] Connection throttled (Failure)",
                &bearer,
                "THROTTLED",
            ),
            (
                "NO [OVERQUOTA] Bandwidth limits were exceeded (Failure)",
                &bearer,
                "OVERQUOTA",
            ),
            (
                "NO [ALERT] Too many simultaneous connections. (Failure)",
                &bearer,
                "THROTTLED",
            ),
            ("NO [LIMIT] Too many connections", &pw, "LIMIT"),
            (
                "NO Server Busy. Request is throttled.",
                &bearer,
                "THROTTLED",
            ),
            (
                "NO [UNAVAILABLE] Temporarily unavailable",
                &pw,
                "UNAVAILABLE",
            ),
        ] {
            let (err, kind, code) = run_login_reply(reply, cred).await;
            assert!(!err.is_auth(), "reply {reply:?} should not be auth: {err}");
            assert!(
                matches!(err, AppError::Busy(_)),
                "reply {reply:?} expected Busy, got {err:?}"
            );
            assert_eq!(kind, "busy", "reply {reply:?}");
            assert_eq!(code, expected_code, "reply {reply:?}");
        }
    }

    #[tokio::test]
    async fn peek_stream_clears_buffer_after_login_and_never_records_writes() {
        let (client_io, server_io) = tokio::io::duplex(4096);
        let server = tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(server_io);
            let mut reader = BufReader::new(read);
            let mut line = String::new();
            reader.read_line(&mut line).await.unwrap();
            let tag = line.trim_end().split_once(' ').unwrap().0.to_string();
            write
                .write_all(format!("{tag} OK LOGIN completed\r\n").as_bytes())
                .await
                .unwrap();
        });
        let (peek_stream, peek) = PeekStream::new(client_io);
        let _session = authenticate_with_peek(
            Client::new(peek_stream),
            "ana@example.com",
            &Credential::Password("never-recorded-password".into()),
            AuthMethod::Password,
            Some(&peek),
        )
        .await
        .unwrap();
        server.await.unwrap();
        assert_eq!(peek.take_text(), "");
    }

    #[tokio::test]
    async fn work_imap_disabled_xoauth2_maps_to_auth_disabled_only_for_work_oauth() {
        async fn run_xoauth2(reply: &str, auth: AuthMethod) -> AppError {
            let (client_io, server_io) = tokio::io::duplex(4096);
            let reply = reply.to_string();
            let server = tokio::spawn(async move {
                let (read, mut write) = tokio::io::split(server_io);
                let mut reader = BufReader::new(read);
                let mut line = String::new();
                reader.read_line(&mut line).await.unwrap();
                let tag = line.trim_end().split_once(' ').unwrap().0.to_string();
                write.write_all(b"+ \r\n").await.unwrap();
                let mut response = String::new();
                reader.read_line(&mut response).await.unwrap();
                write
                    .write_all(format!("{tag} {reply}\r\n").as_bytes())
                    .await
                    .unwrap();
            });
            let err = authenticate_with_auth(
                Client::new(client_io),
                "ana@contoso.com",
                &Credential::Bearer("work-token".into()),
                auth,
            )
            .await
            .unwrap_err();
            server.await.unwrap();
            err
        }

        for reply in [
            "NO User is authenticated but not connected.",
            "NO AUTHENTICATE failed.",
        ] {
            let work_err = run_xoauth2(reply, AuthMethod::MicrosoftWorkOauth).await;
            assert_eq!(work_err.kind(), crate::error::ErrorKind::Auth);
            assert_eq!(
                work_err.detail().as_deref(),
                Some(sign_in::AUTH_DISABLED),
                "expected auth_disabled for work reply {reply:?}"
            );

            let personal_err = run_xoauth2(reply, AuthMethod::MicrosoftOauth).await;
            assert_eq!(personal_err.kind(), crate::error::ErrorKind::Auth);
            assert_eq!(
                personal_err.detail(),
                None,
                "personal OAuth should stay generic Auth for {reply:?}"
            );
        }
    }
}
