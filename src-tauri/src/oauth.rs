//! OAuth 2.0 for Google and Microsoft (installed-app flow with PKCE and a
//! loopback redirect), plus the XOAUTH2 strings IMAP and SMTP use to sign in.

use std::time::{Duration, Instant, SystemTime};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::watch;

use crate::error::{AppError, AppResult, NetCause, sign_in};
use crate::language::Locale;
use crate::model::MicrosoftKind;

const AUTH_URL: &str = "https://accounts.google.com/o/oauth2/v2/auth";
const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const USERINFO_URL: &str = "https://openidconnect.googleapis.com/v1/userinfo";
const SCOPES: &str = "https://mail.google.com/ openid email profile";
/// The Gmail permission Mindy cannot work without: IMAP and SMTP XOAUTH2 need it.
const GMAIL_SCOPE: &str = "https://mail.google.com/";
const MICROSOFT_AUTH_URL: &str =
    "https://login.microsoftonline.com/consumers/oauth2/v2.0/authorize";
const MICROSOFT_TOKEN_URL: &str = "https://login.microsoftonline.com/consumers/oauth2/v2.0/token";
const MICROSOFT_WORK_AUTH_URL: &str =
    "https://login.microsoftonline.com/organizations/oauth2/v2.0/authorize";
const MICROSOFT_WORK_TOKEN_URL: &str =
    "https://login.microsoftonline.com/organizations/oauth2/v2.0/token";
const PERSONAL_TENANT: &str = "9188040d-6c67-4c5b-b112-36a304b66dad";
const MICROSOFT_SCOPES: &str = "https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send offline_access openid profile email";
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);
/// Connecting to Google, and one whole request.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const HTTP_TIMEOUT: Duration = Duration::from_secs(30);
/// Token and profile answers are a few hundred bytes; anything bigger is refused.
const MAX_RESPONSE_BYTES: usize = 64 * 1024;
/// How long one loopback connection may take to send its request.
const REQUEST_READ_TIMEOUT: Duration = Duration::from_secs(10);

/// Writes `<redacted>` in place of a secret in `Debug` output.
struct Redacted;

impl std::fmt::Debug for Redacted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("<redacted>")
    }
}

/// Google OAuth client credentials. For installed apps Google does not treat
/// the client secret as confidential, but it is still kept out of the source.
#[derive(Clone)]
pub struct GoogleClient {
    pub client_id: String,
    pub client_secret: String,
}

impl std::fmt::Debug for GoogleClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GoogleClient")
            .field("client_id", &self.client_id)
            .field("client_secret", &Redacted)
            .finish()
    }
}

/// The value of one client setting: the one built into this release when there is
/// one, so an official build ignores run-time variables; dev builds read the variable.
fn read_env(name: &str, built: Option<&'static str>) -> Option<String> {
    choose_value(built, || std::env::var(name).ok())
}

fn choose_value(built: Option<&str>, runtime: impl FnOnce() -> Option<String>) -> Option<String> {
    match built.filter(|v| !v.trim().is_empty()) {
        Some(value) => Some(value.to_owned()),
        None => runtime().filter(|v| !v.trim().is_empty()),
    }
}

impl GoogleClient {
    /// The credentials built into this release, or (dev builds only) the
    /// `MINDY_GOOGLE_*` variables read at run time.
    pub fn from_env() -> AppResult<Self> {
        let client_id = read_env(
            "MINDY_GOOGLE_CLIENT_ID",
            option_env!("MINDY_GOOGLE_CLIENT_ID"),
        );
        let client_secret = read_env(
            "MINDY_GOOGLE_CLIENT_SECRET",
            option_env!("MINDY_GOOGLE_CLIENT_SECRET"),
        );
        match (client_id, client_secret) {
            (Some(client_id), Some(client_secret)) => Ok(Self {
                client_id,
                client_secret,
            }),
            _ => Err(AppError::Auth(
                "Google sign-in is not configured in this build".into(),
            )),
        }
    }
}

/// Microsoft OAuth public client configuration for personal accounts
/// (Outlook.com, Hotmail, Live). Desktop public clients use PKCE without a
/// client secret.
#[derive(Debug, Clone)]
pub struct MicrosoftClient {
    pub client_id: String,
}

impl MicrosoftClient {
    /// The client ID built into this release, or (dev builds only) the
    /// `MINDY_MICROSOFT_CLIENT_ID` variable read at run time.
    pub fn from_env() -> AppResult<Self> {
        match read_env(
            "MINDY_MICROSOFT_CLIENT_ID",
            option_env!("MINDY_MICROSOFT_CLIENT_ID"),
        ) {
            Some(client_id) => Ok(Self { client_id }),
            None => Err(AppError::Auth(
                "Microsoft sign-in is not configured in this build".into(),
            )),
        }
    }
}

/// A PKCE verifier and its S256 challenge.
pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
}

impl Pkce {
    pub fn generate() -> Self {
        // Two v4 UUIDs give 244 random bits from the OS generator, written as
        // 64 unreserved characters (RFC 7636 allows 43 to 128).
        let verifier = format!(
            "{}{}",
            uuid::Uuid::new_v4().simple(),
            uuid::Uuid::new_v4().simple()
        );
        let challenge = pkce_challenge(&verifier);
        Self {
            verifier,
            challenge,
        }
    }
}

/// The S256 code challenge for a PKCE verifier (RFC 7636 section 4.2).
pub fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

/// The unencoded SASL XOAUTH2 initial response. IMAP and SMTP clients
/// base64-encode it on the wire.
pub fn xoauth2_response(user: &str, access_token: &str) -> String {
    format!("user={user}\x01auth=Bearer {access_token}\x01\x01")
}

/// The sign-in scope string followed by `extra`, space-separated. With no
/// extras it is `base` unchanged.
fn scope_with(base: &str, extra: &[&str]) -> String {
    std::iter::once(base)
        .chain(extra.iter().copied())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The Google consent URL for the loopback flow, asking for the sign-in scopes.
pub fn authorization_url(
    client_id: &str,
    redirect_uri: &str,
    challenge: &str,
    state: &str,
    login_hint: Option<&str>,
) -> String {
    authorization_url_with_scopes(client_id, redirect_uri, challenge, state, login_hint, &[])
}

/// The Google consent URL with `extra` scopes after the sign-in set. Sign-in
/// passes none, so its URL does not change. With extras, `include_granted_scopes`
/// keeps the access already given.
pub fn authorization_url_with_scopes(
    client_id: &str,
    redirect_uri: &str,
    challenge: &str,
    state: &str,
    login_hint: Option<&str>,
    extra: &[&str],
) -> String {
    let scope = scope_with(SCOPES, extra);
    let mut params = vec![
        ("client_id", client_id),
        ("redirect_uri", redirect_uri),
        ("response_type", "code"),
        ("scope", scope.as_str()),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
        ("state", state),
        ("access_type", "offline"),
        ("prompt", "consent"),
    ];
    if !extra.is_empty() {
        params.push(("include_granted_scopes", "true"));
    }
    if let Some(hint) = login_hint.filter(|h| !h.trim().is_empty()) {
        params.push(("login_hint", hint));
    }
    url::Url::parse_with_params(AUTH_URL, &params)
        .map(String::from)
        .unwrap_or_else(|_| AUTH_URL.to_string())
}

fn microsoft_auth_url(kind: MicrosoftKind) -> &'static str {
    match kind {
        MicrosoftKind::Personal => MICROSOFT_AUTH_URL,
        MicrosoftKind::Work => MICROSOFT_WORK_AUTH_URL,
    }
}

fn microsoft_token_url(kind: MicrosoftKind) -> &'static str {
    match kind {
        MicrosoftKind::Personal => MICROSOFT_TOKEN_URL,
        MicrosoftKind::Work => MICROSOFT_WORK_TOKEN_URL,
    }
}

/// The Microsoft consent URL for personal accounts (`/consumers`) using the
/// loopback PKCE flow, asking for the sign-in scopes.
pub fn microsoft_authorization_url(
    client_id: &str,
    redirect_uri: &str,
    challenge: &str,
    state: &str,
    login_hint: Option<&str>,
) -> String {
    microsoft_authorization_url_for(
        MicrosoftKind::Personal,
        client_id,
        redirect_uri,
        challenge,
        state,
        login_hint,
    )
}

/// The Microsoft consent URL for `kind` (`/consumers` or `/organizations`)
/// using the loopback PKCE flow, asking for the sign-in scopes.
pub fn microsoft_authorization_url_for(
    kind: MicrosoftKind,
    client_id: &str,
    redirect_uri: &str,
    challenge: &str,
    state: &str,
    login_hint: Option<&str>,
) -> String {
    microsoft_authorization_url_with_scopes_for(
        kind,
        client_id,
        redirect_uri,
        challenge,
        state,
        login_hint,
        &[],
    )
}

/// The Microsoft consent URL for personal accounts with `extra` scopes after
/// the sign-in set.
pub fn microsoft_authorization_url_with_scopes(
    client_id: &str,
    redirect_uri: &str,
    challenge: &str,
    state: &str,
    login_hint: Option<&str>,
    extra: &[&str],
) -> String {
    microsoft_authorization_url_with_scopes_for(
        MicrosoftKind::Personal,
        client_id,
        redirect_uri,
        challenge,
        state,
        login_hint,
        extra,
    )
}

fn microsoft_authorization_url_with_scopes_for(
    kind: MicrosoftKind,
    client_id: &str,
    redirect_uri: &str,
    challenge: &str,
    state: &str,
    login_hint: Option<&str>,
    extra: &[&str],
) -> String {
    let auth_url = microsoft_auth_url(kind);
    let scope = scope_with(MICROSOFT_SCOPES, extra);
    let mut params = vec![
        ("client_id", client_id),
        ("redirect_uri", redirect_uri),
        ("response_type", "code"),
        ("response_mode", "query"),
        ("scope", scope.as_str()),
        ("code_challenge", challenge),
        ("code_challenge_method", "S256"),
        ("state", state),
        ("prompt", "select_account"),
    ];
    if let Some(hint) = login_hint.filter(|h| !h.trim().is_empty()) {
        params.push(("login_hint", hint));
    }
    url::Url::parse_with_params(auth_url, &params)
        .map(String::from)
        .unwrap_or_else(|_| auth_url.to_string())
}

/// Extracts the authorization code from the loopback request line
/// (`GET /?code=...&state=... HTTP/1.1`) after checking `state`.
pub fn parse_redirect(request_line: &str, expected_state: &str) -> AppResult<String> {
    parse_redirect_for(request_line, expected_state, "Google")
}

fn parse_redirect_for(
    request_line: &str,
    expected_state: &str,
    provider: &str,
) -> AppResult<String> {
    let target = request_line
        .split_whitespace()
        .nth(1)
        .ok_or_else(|| AppError::Auth("malformed sign-in redirect".into()))?;
    let url = url::Url::parse("http://127.0.0.1")
        .and_then(|base| base.join(target))
        .map_err(|_| AppError::Auth("malformed sign-in redirect".into()))?;
    let mut code = None;
    let mut state = None;
    let mut error = None;
    let mut error_description = None;
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "code" => code = Some(value.into_owned()),
            "state" => state = Some(value.into_owned()),
            "error" => error = Some(value.into_owned()),
            "error_description" => error_description = Some(value.into_owned()),
            _ => {}
        }
    }
    if state.as_deref() != Some(expected_state) {
        return Err(AppError::Auth(
            "the sign-in response state did not match".into(),
        ));
    }
    if let Some(error) = error {
        if provider == "Microsoft"
            && let Some(mapped) =
                classify_microsoft_oauth_error(&error, error_description.as_deref())
        {
            return Err(mapped);
        }
        if error == "access_denied" {
            return Err(AppError::sign_in(
                sign_in::ACCESS_DENIED,
                format!("{provider} returned access_denied"),
            ));
        }
        return Err(AppError::Auth(format!("{provider} returned {error}")));
    }
    code.filter(|c| !c.is_empty())
        .ok_or_else(|| AppError::Auth(format!("{provider} did not return an authorization code")))
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: Option<u64>,
    refresh_token: Option<String>,
    id_token: Option<String>,
    /// The permissions Google granted, space-separated.
    scope: Option<String>,
}

impl std::fmt::Debug for TokenResponse {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TokenResponse")
            .field("access_token", &Redacted)
            .field("expires_in", &self.expires_in)
            .field(
                "refresh_token",
                &self.refresh_token.as_ref().map(|_| Redacted),
            )
            .field("id_token", &self.id_token.as_ref().map(|_| Redacted))
            .finish()
    }
}

#[derive(Deserialize)]
struct IdTokenClaims {
    email: Option<String>,
    preferred_username: Option<String>,
    name: Option<String>,
    iss: Option<String>,
    tid: Option<String>,
    aud: Option<String>,
    exp: Option<i64>,
}

/// Decodes the JWT payload of an OIDC ID token and extracts its user info.
fn decode_id_token_claims(id_token: &str) -> AppResult<(IdTokenClaims, UserInfo)> {
    let mut parts = id_token.split('.');
    let (_header, Some(payload), Some(_sig), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(AppError::Auth(
            "Microsoft sent an unreadable identity token".into(),
        ));
    };
    let bytes = URL_SAFE_NO_PAD
        .decode(payload)
        .map_err(|_| AppError::Auth("Microsoft sent an unreadable identity token".into()))?;
    let claims: IdTokenClaims = serde_json::from_slice(&bytes)
        .map_err(|_| AppError::Auth("Microsoft sent an unreadable identity token".into()))?;
    let email = [claims.email.clone(), claims.preferred_username.clone()]
        .into_iter()
        .flatten()
        .map(|e| e.trim().to_string())
        .find(|e| {
            !e.is_empty()
                && e.contains('@')
                && !e.chars().any(|c| c.is_whitespace() || c.is_control())
        })
        .ok_or_else(|| AppError::Auth("Microsoft did not return an email address".into()))?;
    let name = claims
        .name
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .map(str::to_owned);
    Ok((claims, UserInfo { email, name }))
}

/// Extracts the account's email and optional display name from the JWT payload
/// of an OIDC ID token returned directly by Microsoft's HTTPS token endpoint.
#[cfg(test)]
fn parse_id_token_user(id_token: &str) -> AppResult<UserInfo> {
    decode_id_token_claims(id_token).map(|(_, info)| info)
}

/// Validates the OIDC claims (`tid`, `iss`, `aud`, `exp`, and tenant gate for
/// work accounts) of a Microsoft `id_token` before trusting its user info.
fn validate_microsoft_id_token(
    id_token: &str,
    expected_client_id: &str,
    kind: MicrosoftKind,
    now_unix: i64,
) -> AppResult<UserInfo> {
    const CLOCK_SKEW_SECS: i64 = 300;

    let (claims, info) = decode_id_token_claims(id_token)?;
    let tid = claims
        .tid
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .ok_or_else(|| AppError::Auth("Microsoft identity token is missing tenant id".into()))?;
    let tenant = uuid::Uuid::parse_str(tid)
        .map_err(|_| AppError::Auth("Microsoft identity token has an invalid tenant id".into()))?;
    let canonical_tid = tenant.hyphenated().to_string();
    let expected_iss = format!("https://login.microsoftonline.com/{canonical_tid}/v2.0");
    if !claims
        .iss
        .as_deref()
        .is_some_and(|iss| iss.eq_ignore_ascii_case(&expected_iss))
    {
        return Err(AppError::Auth(
            "Microsoft identity token issuer did not match tenant".into(),
        ));
    }
    if claims.aud.as_deref() != Some(expected_client_id) {
        return Err(AppError::Auth(
            "Microsoft identity token audience did not match client".into(),
        ));
    }
    let exp = claims
        .exp
        .ok_or_else(|| AppError::Auth("Microsoft identity token is missing expiration".into()))?;
    if exp.saturating_add(CLOCK_SKEW_SECS) <= now_unix {
        return Err(AppError::Auth(
            "Microsoft identity token has expired".into(),
        ));
    }
    if kind == MicrosoftKind::Work && canonical_tid == PERSONAL_TENANT {
        return Err(AppError::Auth(
            "Personal Microsoft account cannot sign in as a work or school account".into(),
        ));
    }
    Ok(info)
}

#[derive(Debug, Deserialize)]
struct UserInfo {
    email: String,
    name: Option<String>,
}

/// A short-lived access token.
///
/// Expiry tracks both the monotonic clock (`expires_at`, immune to backward
/// wall-clock adjustments) and the wall clock (`expires_at_wall`, which
/// advances across sleep/hibernation when the monotonic clock freezes).
#[derive(Clone)]
pub struct AccessToken {
    pub token: String,
    pub expires_at: Instant,
    pub expires_at_wall: SystemTime,
}

impl std::fmt::Debug for AccessToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccessToken")
            .field("token", &Redacted)
            .field("expires_at", &self.expires_at)
            .field("expires_at_wall", &self.expires_at_wall)
            .finish()
    }
}

impl AccessToken {
    /// Creates an access token valid for `ttl` against both monotonic and wall clocks.
    pub fn with_ttl(token: String, ttl: Duration) -> Self {
        Self {
            token,
            expires_at: Instant::now() + ttl,
            expires_at_wall: SystemTime::now() + ttl,
        }
    }

    fn from_response(resp: &TokenResponse) -> Self {
        let lifetime = resp.expires_in.unwrap_or(3600);
        // Refresh a minute early so a token never expires mid-command.
        let ttl = Duration::from_secs(lifetime.saturating_sub(60));
        Self::with_ttl(resp.access_token.clone(), ttl)
    }

    /// True only when neither the monotonic clock nor the wall clock has passed expiry.
    pub fn is_valid_at(&self, now: Instant, wall: SystemTime) -> bool {
        now < self.expires_at && wall < self.expires_at_wall
    }

    pub fn is_valid(&self) -> bool {
        self.is_valid_at(Instant::now(), SystemTime::now())
    }
}

/// The result of a completed Google sign-in.
pub struct GoogleSignIn {
    pub email: String,
    pub name: Option<String>,
    pub refresh_token: String,
    pub access: AccessToken,
}

/// The result of a completed Microsoft sign-in.
pub struct MicrosoftSignIn {
    pub email: String,
    pub name: Option<String>,
    pub refresh_token: String,
    pub access: AccessToken,
}

/// Result of refreshing an OAuth access token, including any rotated refresh token.
pub struct RefreshedToken {
    pub access: AccessToken,
    pub refresh_token: Option<String>,
}

impl std::fmt::Debug for RefreshedToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RefreshedToken")
            .field("access", &self.access)
            .field(
                "refresh_token",
                &self.refresh_token.as_ref().map(|_| Redacted),
            )
            .finish()
    }
}

/// What every client for Google's endpoints shares: bounded connect and total
/// time and **no redirects** (the endpoints are fixed; a redirect would carry the
/// token or the authorization code somewhere else). The URL scheme policy is
/// chosen by whoever builds the client (see [`http`]). Answers are read under
/// [`MAX_RESPONSE_BYTES`] by [`send_capped`].
fn client_builder() -> reqwest::ClientBuilder {
    crate::tls::http_client_builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(HTTP_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
}

/// The production client for Google's endpoints: [`client_builder`] and https only.
fn http() -> AppResult<reqwest::Client> {
    client_builder()
        .https_only(true)
        .build()
        .map_err(|e| AppError::network(NetCause::Other, e.without_url().to_string()))
}

/// Runs the browser sign-in. `open_browser` opens the consent URL in the
/// user's default browser; Mindy never sees the Google password. When `cancel`
/// turns `true` (or its sender is dropped) the wait ends as `cancelled`.
pub async fn sign_in(
    client: &GoogleClient,
    login_hint: Option<&str>,
    locale: Locale,
    cancel: &mut watch::Receiver<bool>,
    open_browser: impl FnOnce(&str) -> AppResult<()>,
) -> AppResult<GoogleSignIn> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let redirect_uri = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
    let pkce = Pkce::generate();
    let state = uuid::Uuid::new_v4().simple().to_string();
    let url = authorization_url(
        &client.client_id,
        &redirect_uri,
        &pkce.challenge,
        &state,
        login_hint,
    );
    open_browser(&url)?;

    let code = tokio::select! {
        received = tokio::time::timeout(
            SIGN_IN_TIMEOUT,
            receive_code_for(&listener, &state, "Google", locale),
        ) => {
            received.map_err(|_| AppError::Auth("Google sign-in timed out".into()))??
        }
        _ = cancelled(cancel) => {
            return Err(AppError::sign_in(sign_in::CANCELLED, "the sign-in was cancelled"));
        }
    };

    let tokens = exchange_google_code_at(
        &http()?,
        TOKEN_URL,
        client,
        &code,
        &pkce.verifier,
        &redirect_uri,
    )
    .await?;
    let info = fetch_user_info(&http()?, USERINFO_URL, &tokens.access_token).await?;
    google_sign_in_from(tokens, info)
}

/// Resolves once the sign-in is cancelled, or once its canceller is gone.
async fn cancelled(cancel: &mut watch::Receiver<bool>) {
    loop {
        if *cancel.borrow_and_update() {
            return;
        }
        if cancel.changed().await.is_err() {
            return;
        }
    }
}

/// Builds the Google sign-in from its token answer and profile. Gmail access
/// (the `scope`) and a refresh token are both required.
fn google_sign_in_from(tokens: TokenResponse, info: UserInfo) -> AppResult<GoogleSignIn> {
    let granted = tokens.scope.as_deref().unwrap_or_default();
    if !granted.split_whitespace().any(|scope| scope == GMAIL_SCOPE) {
        return Err(AppError::sign_in(
            sign_in::MISSING_SCOPE,
            "Google did not grant Gmail access",
        ));
    }
    let refresh_token = tokens
        .refresh_token
        .clone()
        .ok_or_else(|| AppError::Auth("Google did not return a refresh token".into()))?;
    Ok(GoogleSignIn {
        email: info.email,
        name: info.name,
        refresh_token,
        access: AccessToken::from_response(&tokens),
    })
}

/// Exchanges a stored refresh token for a new access token.
pub async fn refresh(client: &GoogleClient, refresh_token: &str) -> AppResult<AccessToken> {
    refresh_google_at(&http()?, TOKEN_URL, client, refresh_token).await
}

/// Exchanges the authorization code at Google's token endpoint (`url`).
async fn exchange_google_code_at(
    http: &reqwest::Client,
    url: &str,
    client: &GoogleClient,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
) -> AppResult<TokenResponse> {
    post_token_at(
        http,
        url,
        &[
            ("client_id", client.client_id.as_str()),
            ("client_secret", client.client_secret.as_str()),
            ("code", code),
            ("code_verifier", verifier),
            ("grant_type", "authorization_code"),
            ("redirect_uri", redirect_uri),
        ],
    )
    .await
}

/// Exchanges a stored Google refresh token at `url` for a new access token.
async fn refresh_google_at(
    http: &reqwest::Client,
    url: &str,
    client: &GoogleClient,
    refresh_token: &str,
) -> AppResult<AccessToken> {
    let tokens = post_token_at(
        http,
        url,
        &[
            ("client_id", client.client_id.as_str()),
            ("client_secret", client.client_secret.as_str()),
            ("refresh_token", refresh_token),
            ("grant_type", "refresh_token"),
        ],
    )
    .await?;
    Ok(AccessToken::from_response(&tokens))
}

/// Runs the browser sign-in for a Microsoft account (personal Outlook.com /
/// Hotmail / Live or work/school Microsoft 365). Mindy never sees the password.
pub async fn sign_in_microsoft(
    client: &MicrosoftClient,
    login_hint: Option<&str>,
    kind: MicrosoftKind,
    locale: Locale,
    cancel: &mut watch::Receiver<bool>,
    open_browser: impl FnOnce(&str) -> AppResult<()>,
) -> AppResult<MicrosoftSignIn> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let redirect_uri = format!("http://localhost:{}", listener.local_addr()?.port());
    let pkce = Pkce::generate();
    let state = uuid::Uuid::new_v4().simple().to_string();
    let url = microsoft_authorization_url_for(
        kind,
        &client.client_id,
        &redirect_uri,
        &pkce.challenge,
        &state,
        login_hint,
    );
    open_browser(&url)?;

    let code = tokio::select! {
        received = tokio::time::timeout(
            SIGN_IN_TIMEOUT,
            receive_code_for(&listener, &state, "Microsoft", locale),
        ) => {
            received.map_err(|_| AppError::Auth("Microsoft sign-in timed out".into()))??
        }
        _ = cancelled(cancel) => {
            return Err(AppError::sign_in(sign_in::CANCELLED, "the sign-in was cancelled"));
        }
    };

    exchange_microsoft_code(
        &http()?,
        microsoft_token_url(kind),
        client,
        kind,
        &code,
        &pkce.verifier,
        &redirect_uri,
    )
    .await
}

async fn exchange_microsoft_code(
    http: &reqwest::Client,
    token_url: &str,
    client: &MicrosoftClient,
    kind: MicrosoftKind,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
) -> AppResult<MicrosoftSignIn> {
    let tokens = post_token_at_for(
        http,
        token_url,
        "Microsoft",
        &[
            ("client_id", client.client_id.as_str()),
            ("code", code),
            ("code_verifier", verifier),
            ("grant_type", "authorization_code"),
            ("redirect_uri", redirect_uri),
            ("scope", MICROSOFT_SCOPES),
        ],
    )
    .await?;
    let refresh_token = tokens
        .refresh_token
        .clone()
        .ok_or_else(|| AppError::Auth("Microsoft did not return a refresh token".into()))?;
    let id_token = tokens
        .id_token
        .as_deref()
        .ok_or_else(|| AppError::Auth("Microsoft did not return an identity token".into()))?;
    let info = validate_microsoft_id_token(
        id_token,
        &client.client_id,
        kind,
        chrono::Utc::now().timestamp(),
    )?;

    Ok(MicrosoftSignIn {
        email: info.email,
        name: info.name,
        refresh_token,
        access: AccessToken::from_response(&tokens),
    })
}

/// Exchanges a stored Microsoft refresh token for a new access token (and any
/// rotated refresh token returned by Microsoft).
pub async fn refresh_microsoft(
    client: &MicrosoftClient,
    refresh_token: &str,
    kind: MicrosoftKind,
) -> AppResult<RefreshedToken> {
    refresh_microsoft_at(&http()?, microsoft_token_url(kind), client, refresh_token).await
}

async fn refresh_microsoft_at(
    http: &reqwest::Client,
    token_url: &str,
    client: &MicrosoftClient,
    refresh_token: &str,
) -> AppResult<RefreshedToken> {
    let tokens = post_token_at_for(
        http,
        token_url,
        "Microsoft",
        &[
            ("client_id", client.client_id.as_str()),
            ("refresh_token", refresh_token),
            ("grant_type", "refresh_token"),
            ("scope", MICROSOFT_SCOPES),
        ],
    )
    .await?;
    Ok(RefreshedToken {
        access: AccessToken::from_response(&tokens),
        refresh_token: tokens.refresh_token,
    })
}

/// Sends a request and reads the whole answer under the size cap. A redirect is
/// never followed (the client has none), so a 3xx is just a failed status.
async fn send_capped(
    request: reqwest::RequestBuilder,
) -> AppResult<(reqwest::StatusCode, Vec<u8>)> {
    let mut response = request.send().await.map_err(|e| {
        if e.is_timeout() {
            AppError::Timeout
        } else {
            AppError::network(NetCause::Other, e.without_url().to_string())
        }
    })?;
    let status = response.status();
    let body = crate::safe_http::read_capped(&mut response, MAX_RESPONSE_BYTES).await?;
    Ok((status, body))
}

async fn post_token_at(
    client: &reqwest::Client,
    url: &str,
    form: &[(&str, &str)],
) -> AppResult<TokenResponse> {
    post_token_at_for(client, url, "Google", form).await
}

async fn post_token_at_for(
    client: &reqwest::Client,
    url: &str,
    provider: &str,
    form: &[(&str, &str)],
) -> AppResult<TokenResponse> {
    let (status, body) = send_capped(client.post(url).form(form)).await?;
    if !status.is_success() {
        return Err(token_failure(provider, status, &body));
    }
    serde_json::from_slice(&body)
        .map_err(|_| AppError::Auth(format!("{provider} sent an unreadable answer")))
}

#[derive(Deserialize)]
struct OAuthErrorBody {
    error: Option<String>,
    error_description: Option<String>,
}

/// Maps Entra ID / Microsoft OAuth error codes and descriptions from either
/// a loopback redirect or a token endpoint JSON error to typed `sign_in` codes.
fn classify_microsoft_oauth_error(error: &str, description: Option<&str>) -> Option<AppError> {
    let desc = description.unwrap_or_default();
    let matches_any = |codes: &[&str]| {
        codes
            .iter()
            .any(|code| error.contains(code) || desc.contains(code))
    };
    if matches_any(&[
        "AADSTS65001",
        "AADSTS90094",
        "consent_required",
        "admin_consent_required",
    ]) {
        return Some(AppError::sign_in(
            sign_in::ADMIN_CONSENT,
            "Microsoft 365 administrator consent is required",
        ));
    }
    if matches_any(&[
        "AADSTS53003",
        "AADSTS53000",
        "AADSTS53001",
        "AADSTS53002",
        "AADSTS50076",
        "AADSTS50158",
    ]) {
        return Some(AppError::sign_in(
            sign_in::CONDITIONAL_ACCESS,
            "Microsoft 365 Conditional Access blocked sign-in",
        ));
    }
    None
}

/// What a refused token request means. A revoked or expired grant needs a new
/// sign-in; a busy or throttling token endpoint is a network failure, which must
/// not pause the account. Any other refusal (such as `invalid_client`) is Auth.
fn token_failure(provider: &str, status: reqwest::StatusCode, body: &[u8]) -> AppError {
    let lossy = String::from_utf8_lossy(body);
    let parsed = serde_json::from_slice::<OAuthErrorBody>(body).ok();
    if provider == "Microsoft" {
        let (err_code, desc) = match &parsed {
            Some(b) => (
                b.error.as_deref().unwrap_or(""),
                b.error_description.as_deref(),
            ),
            None => (lossy.as_ref(), Some(lossy.as_ref())),
        };
        if let Some(mapped) = classify_microsoft_oauth_error(err_code, desc) {
            return mapped;
        }
    }
    if parsed
        .as_ref()
        .and_then(|b| b.error.as_deref())
        .is_some_and(|e| e == "invalid_grant")
        || lossy.contains("invalid_grant")
    {
        let message = if provider == "Google" {
            "Google sign-in expired".to_string()
        } else {
            format!("{provider} sign-in expired; sign in again")
        };
        return AppError::sign_in(sign_in::EXPIRED, message);
    }
    if status.is_server_error() || status == reqwest::StatusCode::TOO_MANY_REQUESTS {
        return AppError::network(
            NetCause::Other,
            format!("{provider} token endpoint answered {status}"),
        );
    }
    AppError::Auth(format!("token request failed ({status})"))
}

async fn fetch_user_info(
    client: &reqwest::Client,
    url: &str,
    access_token: &str,
) -> AppResult<UserInfo> {
    let (status, body) = send_capped(client.get(url).bearer_auth(access_token)).await?;
    if !status.is_success() {
        return Err(AppError::Auth(format!(
            "could not read the Google profile ({status})"
        )));
    }
    serde_json::from_slice(&body)
        .map_err(|_| AppError::Auth("Google sent an unreadable answer".into()))
}

/// The `state` query parameter of a loopback request line, if any.
fn request_state(request_line: &str) -> Option<String> {
    let target = request_line.split_whitespace().nth(1)?;
    let url = url::Url::parse("http://127.0.0.1")
        .ok()?
        .join(target)
        .ok()?;
    url.query_pairs()
        .find(|(key, _)| key == "state")
        .map(|(_, value)| value.into_owned())
}

/// Waits for the browser redirect carrying this sign-in's `state`. Stray
/// requests (favicons, other states, idle or broken connections) are
/// answered or dropped and the wait goes on.
#[cfg(test)]
async fn receive_code(listener: &TcpListener, state: &str) -> AppResult<String> {
    receive_code_within_for(listener, state, REQUEST_READ_TIMEOUT, "Google", Locale::En).await
}

async fn receive_code_for(
    listener: &TcpListener,
    state: &str,
    provider: &str,
    locale: Locale,
) -> AppResult<String> {
    receive_code_within_for(listener, state, REQUEST_READ_TIMEOUT, provider, locale).await
}

#[cfg(test)]
async fn receive_code_within(
    listener: &TcpListener,
    state: &str,
    read_timeout: Duration,
) -> AppResult<String> {
    receive_code_within_for(listener, state, read_timeout, "Google", Locale::En).await
}

fn callback_html(ok: bool, locale: Locale) -> String {
    let (lang, heading, message) = match (locale, ok) {
        (Locale::En, true) => (
            "en",
            "Mindy is signed in.",
            "You can close this window and return to Mindy.",
        ),
        (Locale::En, false) => ("en", "Sign-in failed.", "Return to Mindy and try again."),
        (Locale::Es419, true) => (
            "es",
            "Sesión iniciada en Mindy.",
            "Ya puedes cerrar esta ventana y volver a Mindy.",
        ),
        (Locale::Es419, false) => (
            "es",
            "No se pudo iniciar sesión.",
            "Vuelve a Mindy e inténtalo de nuevo.",
        ),
    };
    format!(
        "<!doctype html><html lang=\"{lang}\"><meta charset=utf-8><title>Mindy</title><body style=\"font-family:system-ui;padding:40px\"><h2>{heading}</h2><p>{message}</p></body></html>"
    )
}

async fn receive_code_within_for(
    listener: &TcpListener,
    state: &str,
    read_timeout: Duration,
    provider: &str,
    locale: Locale,
) -> AppResult<String> {
    loop {
        let (mut stream, _) = listener.accept().await?;
        let mut buf = vec![0u8; 8192];
        let n = match tokio::time::timeout(read_timeout, stream.read(&mut buf)).await {
            Ok(Ok(n)) => n,
            // Idle or broken connection: never let it stall the sign-in.
            Ok(Err(_)) | Err(_) => continue,
        };
        let request = String::from_utf8_lossy(&buf[..n]);
        let line = request.lines().next().unwrap_or_default().to_string();
        if !line.contains("code=") && !line.contains("error=") {
            let _ = stream
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await;
            continue;
        }
        if request_state(&line).as_deref() != Some(state) {
            let _ = stream
                .write_all(
                    b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                )
                .await;
            continue;
        }
        let result = parse_redirect_for(&line, state, provider);
        let body = callback_html(result.is_ok(), locale);
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = stream.write_all(response.as_bytes()).await;
        return result;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The client the tests use against their plain-http loopback servers: the
    /// production settings, with the scheme policy explicitly left open.
    fn loopback() -> reqwest::Client {
        client_builder().build().unwrap()
    }

    #[test]
    fn pkce_challenge_matches_rfc7636_example() {
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn generated_pkce_verifier_is_valid_and_unique() {
        let a = Pkce::generate();
        let b = Pkce::generate();
        assert_eq!(a.verifier.len(), 64);
        assert!(a.verifier.chars().all(|c| c.is_ascii_alphanumeric()));
        assert_ne!(a.verifier, b.verifier);
        assert_eq!(a.challenge, pkce_challenge(&a.verifier));
    }

    #[test]
    fn xoauth2_response_uses_sasl_format() {
        assert_eq!(
            xoauth2_response(
                "someuser@example.com",
                "ya29.vF9dft4qmTc2Nvb3RlckBhdHRhdmlzdGEuY29tCg"
            ),
            "user=someuser@example.com\x01auth=Bearer ya29.vF9dft4qmTc2Nvb3RlckBhdHRhdmlzdGEuY29tCg\x01\x01"
        );
    }

    #[test]
    fn authorization_url_carries_pkce_and_offline_access() {
        let url = authorization_url(
            "cid",
            "http://127.0.0.1:5000",
            "chal",
            "st",
            Some("a@gmail.com"),
        );
        let parsed = url::Url::parse(&url).unwrap();
        let q: std::collections::HashMap<_, _> = parsed.query_pairs().into_owned().collect();
        assert!(url.starts_with(AUTH_URL));
        assert_eq!(q["client_id"], "cid");
        assert_eq!(q["redirect_uri"], "http://127.0.0.1:5000");
        assert_eq!(q["response_type"], "code");
        assert_eq!(q["code_challenge"], "chal");
        assert_eq!(q["code_challenge_method"], "S256");
        assert_eq!(q["state"], "st");
        assert_eq!(q["access_type"], "offline");
        assert_eq!(q["prompt"], "consent");
        assert_eq!(q["scope"], SCOPES);
        assert_eq!(q["login_hint"], "a@gmail.com");
    }

    /// The decoded query parameters of an authorize URL.
    fn query_of(url: &str) -> std::collections::HashMap<String, String> {
        url::Url::parse(url)
            .unwrap()
            .query_pairs()
            .into_owned()
            .collect()
    }

    #[test]
    fn default_google_scope_is_unchanged_and_explicit_no_extras_is_the_same_url() {
        let url = authorization_url("cid", "http://127.0.0.1:5000", "chal", "st", None);
        let q = query_of(&url);
        assert_eq!(q["scope"], "https://mail.google.com/ openid email profile");
        assert!(!q.contains_key("include_granted_scopes"));
        let explicit =
            authorization_url_with_scopes("cid", "http://127.0.0.1:5000", "chal", "st", None, &[]);
        assert_eq!(explicit, url);
    }

    #[test]
    fn extra_google_scopes_follow_the_sign_in_set_and_keep_prior_grants() {
        let extra = ["https://example.test/fixture.readonly"];
        let url = authorization_url_with_scopes(
            "cid",
            "http://127.0.0.1:5000",
            "chal",
            "st",
            Some("a@gmail.com"),
            &extra,
        );
        let q = query_of(&url);
        assert_eq!(
            q["scope"],
            "https://mail.google.com/ openid email profile https://example.test/fixture.readonly"
        );
        assert_eq!(q["include_granted_scopes"], "true");
        assert_eq!(q["prompt"], "consent");
        assert_eq!(q["login_hint"], "a@gmail.com");
    }

    #[test]
    fn default_microsoft_scope_is_unchanged() {
        let url = microsoft_authorization_url(
            "ms-client-id",
            "http://localhost:5001",
            "chal-ms",
            "st-ms",
            None,
        );
        let q = query_of(&url);
        assert_eq!(
            q["scope"],
            "https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send offline_access openid profile email"
        );
        assert!(!q.contains_key("include_granted_scopes"));
    }

    #[test]
    fn extra_microsoft_scopes_follow_the_sign_in_set() {
        let extra = ["https://example.test/fixture.readonly"];
        let url = microsoft_authorization_url_with_scopes(
            "ms-client-id",
            "http://localhost:5001",
            "chal-ms",
            "st-ms",
            None,
            &extra,
        );
        let q = query_of(&url);
        assert_eq!(
            q["scope"],
            format!("{MICROSOFT_SCOPES} https://example.test/fixture.readonly")
        );
        assert!(!q.contains_key("include_granted_scopes"));
    }

    #[test]
    fn redirect_with_matching_state_returns_code() {
        let code = parse_redirect("GET /?state=abc&code=4%2F0Ab&scope=x HTTP/1.1", "abc").unwrap();
        assert_eq!(code, "4/0Ab");
    }

    #[test]
    fn redirect_with_wrong_state_is_rejected() {
        let err = parse_redirect("GET /?state=evil&code=x HTTP/1.1", "abc").unwrap_err();
        assert!(err.to_string().contains("state"));
    }

    #[test]
    fn debug_output_hides_client_secret_and_tokens() {
        let client = GoogleClient {
            client_id: "cid".into(),
            client_secret: "csecret-x".into(),
        };
        let access = AccessToken::with_ttl("ya29.access-x".into(), Duration::ZERO);
        let resp = TokenResponse {
            access_token: "ya29.access-x".into(),
            expires_in: Some(3600),
            refresh_token: Some("1//refresh-x".into()),
            id_token: Some("hdr.id-token-x.sig".into()),
            scope: None,
        };
        for out in [
            format!("{client:?}"),
            format!("{access:?}"),
            format!("{resp:?}"),
        ] {
            assert!(!out.contains("csecret-x"), "{out}");
            assert!(!out.contains("access-x"), "{out}");
            assert!(!out.contains("refresh-x"), "{out}");
            assert!(!out.contains("id-token-x"), "{out}");
            assert!(out.contains("<redacted>"), "{out}");
        }
        assert!(format!("{client:?}").contains("cid"));
    }

    #[test]
    fn access_token_expires_across_hibernation_and_backward_wall_clock_jumps() {
        let now = Instant::now();
        let wall = SystemTime::now();
        let token = AccessToken {
            token: "tok".into(),
            expires_at: now + Duration::from_secs(3000),
            expires_at_wall: wall + Duration::from_secs(3000),
        };
        assert!(token.is_valid_at(now, wall));
        // Hibernation: monotonic clock stayed frozen while wall clock jumped +2 h.
        assert!(
            !token.is_valid_at(now, wall + Duration::from_secs(7200)),
            "wall-clock jump past expiry must invalidate cached token"
        );
        // Backward wall-clock adjustment: monotonic clock still enforces expiry.
        assert!(
            !token.is_valid_at(
                now + Duration::from_secs(3600),
                wall - Duration::from_secs(600),
            ),
            "monotonic expiry must hold even if wall clock moves backwards"
        );
    }

    async fn send(port: u16, request: &str) -> String {
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).await.unwrap();
        response
    }

    #[tokio::test]
    async fn loopback_ignores_mismatched_state_and_finishes_on_the_real_redirect() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move { receive_code(&listener, "abc").await });

        let forged = send(port, "GET /?state=evil&code=x HTTP/1.1\r\n\r\n").await;
        assert!(forged.starts_with("HTTP/1.1 400"), "{forged}");
        let real = send(port, "GET /?state=abc&code=good HTTP/1.1\r\n\r\n").await;
        assert!(real.starts_with("HTTP/1.1 200"), "{real}");
        assert_eq!(server.await.unwrap().unwrap(), "good");
    }

    #[tokio::test]
    async fn idle_loopback_connection_does_not_stall_sign_in() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            receive_code_within(&listener, "abc", Duration::from_millis(200)).await
        });

        let _idle = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        let real = send(port, "GET /?state=abc&code=good HTTP/1.1\r\n\r\n");
        let real = tokio::time::timeout(Duration::from_secs(5), real)
            .await
            .expect("sign-in stalled");
        assert!(real.starts_with("HTTP/1.1 200"), "{real}");
        assert_eq!(server.await.unwrap().unwrap(), "good");
    }

    #[tokio::test]
    async fn loopback_finishes_on_a_matching_error_redirect() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move { receive_code(&listener, "abc").await });

        let _ = send(
            port,
            "GET /?state=evil&error=access_denied HTTP/1.1\r\n\r\n",
        )
        .await;
        let _ = send(port, "GET /?state=abc&error=access_denied HTTP/1.1\r\n\r\n").await;
        let err = server.await.unwrap().unwrap_err();
        assert!(err.to_string().contains("access_denied"), "{err}");
    }

    #[test]
    fn redirect_with_error_is_rejected() {
        let err =
            parse_redirect("GET /?error=access_denied&state=abc HTTP/1.1", "abc").unwrap_err();
        assert!(err.to_string().contains("access_denied"));
    }

    /// A one-route HTTP server answering every request with `raw`; counts the requests.
    async fn answer_with(raw: String) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = hits.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let raw = raw.clone();
                let counter = counter.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let _ = socket.read(&mut buf).await;
                    counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let _ = socket.write_all(raw.as_bytes()).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        (base, hits)
    }

    fn http_reply(status: &str, headers: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\nConnection: close\r\n{headers}Content-Length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn token_answers_are_parsed_and_failures_are_mapped() {
        let ok = http_reply(
            "200 OK",
            "Content-Type: application/json\r\n",
            r#"{"access_token":"at","expires_in":3600,"refresh_token":"rt"}"#,
        );
        let (base, _) = answer_with(ok).await;
        let tokens = post_token_at(
            &loopback(),
            &format!("{base}/token"),
            &[("grant_type", "refresh_token")],
        )
        .await
        .unwrap();
        assert_eq!(
            (
                tokens.access_token.as_str(),
                tokens.refresh_token.as_deref()
            ),
            ("at", Some("rt"))
        );

        let expired = http_reply("400 Bad Request", "", r#"{"error":"invalid_grant"}"#);
        let (base, _) = answer_with(expired).await;
        let err = post_token_at(&loopback(), &base, &[]).await.unwrap_err();
        assert_eq!(err.to_string(), "Sign-in failed: Google sign-in expired");
        assert_eq!(err.detail().as_deref(), Some("expired"));

        let (base, _) = answer_with(http_reply("200 OK", "", "not json")).await;
        let err = post_token_at(&loopback(), &base, &[]).await.unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::Auth);
        assert!(!err.to_string().contains("not json"));

        let (base, _) = answer_with(http_reply("401 Unauthorized", "", "{}")).await;
        let err = fetch_user_info(&loopback(), &base, "token")
            .await
            .unwrap_err();
        assert_eq!(
            err.to_string(),
            "Sign-in failed: could not read the Google profile (401 Unauthorized)"
        );
        let (base, _) = answer_with(http_reply(
            "200 OK",
            "",
            r#"{"email":"ana@gmail.com","name":"Ana"}"#,
        ))
        .await;
        let info = fetch_user_info(&loopback(), &base, "token").await.unwrap();
        assert_eq!(
            (info.email.as_str(), info.name.as_deref()),
            ("ana@gmail.com", Some("Ana"))
        );
    }

    #[tokio::test]
    async fn redirects_are_never_followed_so_codes_and_tokens_stay_put() {
        let (elsewhere, elsewhere_hits) =
            answer_with(http_reply("200 OK", "", r#"{"access_token":"stolen"}"#)).await;
        let redirect = http_reply("302 Found", &format!("Location: {elsewhere}/steal\r\n"), "");
        let (base, hits) = answer_with(redirect).await;
        let err = post_token_at(
            &loopback(),
            &format!("{base}/token"),
            &[("code", "secret-code")],
        )
        .await
        .unwrap_err();
        assert_eq!(
            err.to_string(),
            "Sign-in failed: token request failed (302 Found)"
        );
        let err = fetch_user_info(&loopback(), &format!("{base}/me"), "secret-token")
            .await
            .unwrap_err();
        assert!(err.to_string().contains("302"), "{err}");
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 2);
        assert_eq!(
            elsewhere_hits.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "the redirect target was never contacted"
        );
    }

    #[tokio::test]
    async fn oversized_answers_are_refused() {
        let big = "x".repeat(MAX_RESPONSE_BYTES + 1);
        let (base, _) = answer_with(http_reply("200 OK", "", &big)).await;
        let err = post_token_at(&loopback(), &base, &[]).await.unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::TooLarge);
        let err = fetch_user_info(&loopback(), &base, "t").await.unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::TooLarge);
        // Without a Content-Length the cap still applies while streaming.
        let streamed = format!("HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{big}");
        let (base, _) = answer_with(streamed).await;
        assert_eq!(
            post_token_at(&loopback(), &base, &[])
                .await
                .unwrap_err()
                .kind(),
            crate::error::ErrorKind::TooLarge
        );
    }

    #[tokio::test]
    async fn the_production_client_refuses_plain_http_even_on_loopback() {
        let ok = http_reply("200 OK", "", r#"{"access_token":"at","expires_in":3600}"#);
        let (base, hits) = answer_with(ok).await;
        let client = http().unwrap();
        let err = post_token_at(&client, &base, &[]).await.unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::Network);
        let err = fetch_user_info(&client, &base, "token").await.unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::Network);
        assert_eq!(
            hits.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "nothing was sent over plain http"
        );
    }

    fn fake_id_token(payload_json: &str) -> String {
        let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"RS256","typ":"JWT"}"#);
        let payload = URL_SAFE_NO_PAD.encode(payload_json);
        format!("{header}.{payload}.sig")
    }

    #[test]
    fn microsoft_authorization_url_targets_consumers_with_pkce_and_scopes() {
        let url = microsoft_authorization_url(
            "ms-client-id",
            "http://localhost:5001",
            "chal-ms",
            "st-ms",
            Some("ana@outlook.com"),
        );
        let parsed = url::Url::parse(&url).unwrap();
        let q: std::collections::HashMap<_, _> = parsed.query_pairs().into_owned().collect();
        assert!(url.starts_with(MICROSOFT_AUTH_URL));
        assert!(parsed.path().contains("/consumers/"));
        assert_eq!(q["client_id"], "ms-client-id");
        assert_eq!(q["redirect_uri"], "http://localhost:5001");
        assert_eq!(q["response_type"], "code");
        assert_eq!(q["response_mode"], "query");
        assert_eq!(q["code_challenge"], "chal-ms");
        assert_eq!(q["code_challenge_method"], "S256");
        assert_eq!(q["state"], "st-ms");
        assert_eq!(q["scope"], MICROSOFT_SCOPES);
        assert_eq!(q["login_hint"], "ana@outlook.com");
    }

    #[test]
    fn microsoft_authorization_url_omits_blank_login_hint() {
        let url = microsoft_authorization_url(
            "ms-client-id",
            "http://localhost:5001",
            "chal-ms",
            "st-ms",
            Some("   "),
        );
        let parsed = url::Url::parse(&url).unwrap();
        let q: std::collections::HashMap<_, _> = parsed.query_pairs().into_owned().collect();
        assert!(!q.contains_key("login_hint"));
    }

    #[test]
    fn parse_id_token_user_reads_email_preferred_username_and_rejects_malformed() {
        let jwt = fake_id_token(r#"{"email":"ana@outlook.com","name":"Ana Perez"}"#);
        let info = parse_id_token_user(&jwt).unwrap();
        assert_eq!(info.email, "ana@outlook.com");
        assert_eq!(info.name.as_deref(), Some("Ana Perez"));

        let fallback = fake_id_token(r#"{"preferred_username":"ana@hotmail.com","name":"  "}"#);
        let info = parse_id_token_user(&fallback).unwrap();
        assert_eq!(info.email, "ana@hotmail.com");
        assert_eq!(info.name, None);

        assert!(parse_id_token_user("not-a-jwt").is_err());
        assert!(parse_id_token_user(&fake_id_token(r#"{"name":"No Email"}"#)).is_err());
    }

    #[tokio::test]
    async fn microsoft_token_exchange_and_refresh_work_against_fake_http() {
        use crate::test_support::fake_http::{Reply, serve};

        let tid = PERSONAL_TENANT;
        let exp = chrono::Utc::now().timestamp() + 3600;
        let id_token = fake_id_token(
            &serde_json::json!({
                "preferred_username": "ana@live.com",
                "name": "Ana",
                "tid": tid,
                "iss": format!("https://login.microsoftonline.com/{tid}/v2.0"),
                "aud": "ms-cid",
                "exp": exp,
            })
            .to_string(),
        );
        let exchange_body = serde_json::json!({
            "access_token": "ms-at-1",
            "expires_in": 3600,
            "refresh_token": "ms-rt-1",
            "id_token": id_token,
        })
        .to_string();
        let refresh_body = serde_json::json!({
            "access_token": "ms-at-2",
            "expires_in": 3600,
            "refresh_token": "ms-rt-2",
        })
        .to_string();

        let (base, hits) = serve(vec![
            (
                "/exchange",
                Reply::ok("application/json", exchange_body.into_bytes()),
            ),
            (
                "/refresh",
                Reply::ok("application/json", refresh_body.into_bytes()),
            ),
            (
                "/expired",
                Reply {
                    status: "400 Bad Request",
                    headers: vec![("Content-Type", "application/json".into())],
                    body: br#"{"error":"invalid_grant"}"#.to_vec(),
                    stream: false,
                },
            ),
        ])
        .await;

        let client = MicrosoftClient {
            client_id: "ms-cid".into(),
        };
        let signed = exchange_microsoft_code(
            &loopback(),
            &format!("{base}/exchange"),
            &client,
            MicrosoftKind::Personal,
            "auth-code",
            "pkce-verifier",
            "http://localhost:5001",
        )
        .await
        .unwrap();
        assert_eq!(signed.email, "ana@live.com");
        assert_eq!(signed.name.as_deref(), Some("Ana"));
        assert_eq!(signed.refresh_token, "ms-rt-1");
        assert_eq!(signed.access.token, "ms-at-1");

        let refreshed =
            refresh_microsoft_at(&loopback(), &format!("{base}/refresh"), &client, "ms-rt-1")
                .await
                .unwrap();
        assert_eq!(refreshed.access.token, "ms-at-2");
        assert_eq!(refreshed.refresh_token.as_deref(), Some("ms-rt-2"));

        let err = refresh_microsoft_at(&loopback(), &format!("{base}/expired"), &client, "ms-rt-1")
            .await
            .unwrap_err();
        assert_eq!(err.detail().as_deref(), Some(sign_in::EXPIRED));
        assert_eq!(
            err.to_string(),
            "Sign-in failed: Microsoft sign-in expired; sign in again"
        );
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 3);
    }

    #[test]
    fn microsoft_work_authorization_url_targets_organizations() {
        let url = microsoft_authorization_url_for(
            MicrosoftKind::Work,
            "ms-client-id",
            "http://localhost:5001",
            "chal-work",
            "st-work",
            Some("ana@contoso.com"),
        );
        let parsed = url::Url::parse(&url).unwrap();
        let q: std::collections::HashMap<_, _> = parsed.query_pairs().into_owned().collect();
        assert!(url.starts_with(MICROSOFT_WORK_AUTH_URL));
        assert!(parsed.path().contains("/organizations/"));
        assert_eq!(q["client_id"], "ms-client-id");
        assert_eq!(q["scope"], MICROSOFT_SCOPES);
        assert_eq!(q["login_hint"], "ana@contoso.com");
    }

    #[test]
    fn validate_microsoft_id_token_enforces_tid_iss_aud_exp_and_work_tenant_gate() {
        let work_tid = "11111111-2222-3333-4444-555555555555";
        let now = 1_700_000_000i64;
        let make_token =
            |tid: Option<&str>, iss: Option<&str>, aud: Option<&str>, exp: Option<i64>| {
                let mut obj = serde_json::Map::new();
                obj.insert("email".into(), serde_json::json!("ana@contoso.com"));
                obj.insert("name".into(), serde_json::json!("Ana"));
                if let Some(t) = tid {
                    obj.insert("tid".into(), serde_json::json!(t));
                }
                if let Some(i) = iss {
                    obj.insert("iss".into(), serde_json::json!(i));
                }
                if let Some(a) = aud {
                    obj.insert("aud".into(), serde_json::json!(a));
                }
                if let Some(e) = exp {
                    obj.insert("exp".into(), serde_json::json!(e));
                }
                fake_id_token(&serde_json::Value::Object(obj).to_string())
            };

        let valid_work = make_token(
            Some(work_tid),
            Some(&format!(
                "https://login.microsoftonline.com/{work_tid}/v2.0"
            )),
            Some("ms-cid"),
            Some(now + 60),
        );
        let info =
            validate_microsoft_id_token(&valid_work, "ms-cid", MicrosoftKind::Work, now).unwrap();
        assert_eq!(info.email, "ana@contoso.com");

        // Clock skew within 5 minutes (exp = now - 299 -> exp + 300 > now) is accepted.
        let skew_ok = make_token(
            Some(work_tid),
            Some(&format!(
                "https://login.microsoftonline.com/{work_tid}/v2.0"
            )),
            Some("ms-cid"),
            Some(now - 299),
        );
        assert!(validate_microsoft_id_token(&skew_ok, "ms-cid", MicrosoftKind::Work, now).is_ok());

        // Expired beyond 5-minute clock skew is rejected.
        let expired = make_token(
            Some(work_tid),
            Some(&format!(
                "https://login.microsoftonline.com/{work_tid}/v2.0"
            )),
            Some("ms-cid"),
            Some(now - 300),
        );
        assert!(validate_microsoft_id_token(&expired, "ms-cid", MicrosoftKind::Work, now).is_err());

        // Invalid tid (not UUID).
        let bad_tid = make_token(
            Some("not-a-uuid"),
            Some("https://login.microsoftonline.com/not-a-uuid/v2.0"),
            Some("ms-cid"),
            Some(now + 60),
        );
        assert!(validate_microsoft_id_token(&bad_tid, "ms-cid", MicrosoftKind::Work, now).is_err());

        // Issuer mismatch.
        let wrong_iss = make_token(
            Some(work_tid),
            Some("https://login.microsoftonline.com/99999999-2222-3333-4444-555555555555/v2.0"),
            Some("ms-cid"),
            Some(now + 60),
        );
        assert!(
            validate_microsoft_id_token(&wrong_iss, "ms-cid", MicrosoftKind::Work, now).is_err()
        );

        // Audience mismatch.
        let wrong_aud = make_token(
            Some(work_tid),
            Some(&format!(
                "https://login.microsoftonline.com/{work_tid}/v2.0"
            )),
            Some("other-cid"),
            Some(now + 60),
        );
        assert!(
            validate_microsoft_id_token(&wrong_aud, "ms-cid", MicrosoftKind::Work, now).is_err()
        );

        // Missing or extreme negative exp must fail closed.
        let missing_exp = make_token(
            Some(work_tid),
            Some(&format!(
                "https://login.microsoftonline.com/{work_tid}/v2.0"
            )),
            Some("ms-cid"),
            None,
        );
        assert!(
            validate_microsoft_id_token(&missing_exp, "ms-cid", MicrosoftKind::Work, now).is_err()
        );
        let negative_exp = make_token(
            Some(work_tid),
            Some(&format!(
                "https://login.microsoftonline.com/{work_tid}/v2.0"
            )),
            Some("ms-cid"),
            Some(i64::MIN),
        );
        assert!(
            validate_microsoft_id_token(&negative_exp, "ms-cid", MicrosoftKind::Work, now).is_err()
        );

        // Personal tenant accepted for Personal, rejected for Work (even unhyphenated).
        let personal_token = make_token(
            Some(PERSONAL_TENANT),
            Some(&format!(
                "https://login.microsoftonline.com/{PERSONAL_TENANT}/v2.0"
            )),
            Some("ms-cid"),
            Some(now + 60),
        );
        assert!(
            validate_microsoft_id_token(&personal_token, "ms-cid", MicrosoftKind::Personal, now)
                .is_ok()
        );
        assert!(
            validate_microsoft_id_token(&personal_token, "ms-cid", MicrosoftKind::Work, now)
                .is_err()
        );
        let personal_compact = make_token(
            Some("9188040d6c674c5bb11236a304b66dad"),
            Some(&format!(
                "https://login.microsoftonline.com/{PERSONAL_TENANT}/v2.0"
            )),
            Some("ms-cid"),
            Some(now + 60),
        );
        assert!(
            validate_microsoft_id_token(&personal_compact, "ms-cid", MicrosoftKind::Work, now)
                .is_err()
        );
    }

    #[test]
    fn microsoft_redirect_and_token_errors_map_to_typed_sign_in_codes() {
        let denied = parse_redirect_for(
            "GET /?error=access_denied&state=abc HTTP/1.1",
            "abc",
            "Microsoft",
        )
        .unwrap_err();
        assert_eq!(denied.detail().as_deref(), Some(sign_in::ACCESS_DENIED));

        let consent_redirect = parse_redirect_for(
            "GET /?error=access_denied&error_description=AADSTS90094%3A+admin+consent+required&state=abc HTTP/1.1",
            "abc",
            "Microsoft",
        )
        .unwrap_err();
        assert_eq!(
            consent_redirect.detail().as_deref(),
            Some(sign_in::ADMIN_CONSENT)
        );

        let ca_access_denied = parse_redirect_for(
            "GET /?error=access_denied&error_description=AADSTS53003%3A+Blocked+by+Conditional+Access&state=abc HTTP/1.1",
            "abc",
            "Microsoft",
        )
        .unwrap_err();
        assert_eq!(
            ca_access_denied.detail().as_deref(),
            Some(sign_in::CONDITIONAL_ACCESS)
        );

        let consent_code = parse_redirect_for(
            "GET /?error=consent_required&state=abc HTTP/1.1",
            "abc",
            "Microsoft",
        )
        .unwrap_err();
        assert_eq!(
            consent_code.detail().as_deref(),
            Some(sign_in::ADMIN_CONSENT)
        );

        let ca_redirect = parse_redirect_for(
            "GET /?error=interaction_required&error_description=AADSTS53003%3A+blocked&state=abc HTTP/1.1",
            "abc",
            "Microsoft",
        )
        .unwrap_err();
        assert_eq!(
            ca_redirect.detail().as_deref(),
            Some(sign_in::CONDITIONAL_ACCESS)
        );

        let token_consent = token_failure(
            "Microsoft",
            reqwest::StatusCode::BAD_REQUEST,
            br#"{"error":"invalid_grant","error_description":"AADSTS65001: user has not consented"}"#,
        );
        assert_eq!(
            token_consent.detail().as_deref(),
            Some(sign_in::ADMIN_CONSENT)
        );

        let token_ca = token_failure(
            "Microsoft",
            reqwest::StatusCode::BAD_REQUEST,
            br#"{"error":"invalid_grant","error_description":"AADSTS50076: MFA required"}"#,
        );
        assert_eq!(
            token_ca.detail().as_deref(),
            Some(sign_in::CONDITIONAL_ACCESS)
        );
    }

    #[test]
    fn google_access_denied_is_its_own_sign_in_error() {
        let err =
            parse_redirect("GET /?error=access_denied&state=abc HTTP/1.1", "abc").unwrap_err();
        assert_eq!(err.detail().as_deref(), Some("access_denied"));
        assert!(err.is_auth());
    }

    #[tokio::test]
    async fn a_cancelled_google_sign_in_ends_as_cancelled() {
        let client = GoogleClient {
            client_id: "cid".into(),
            client_secret: "csec".into(),
        };
        let (cancel, mut receiver) = watch::channel(false);
        cancel.send(true).unwrap();
        let err = match sign_in(&client, None, Locale::En, &mut receiver, |_| Ok(())).await {
            Ok(_) => panic!("a cancelled sign-in must not succeed"),
            Err(err) => err,
        };
        assert_eq!(err.detail().as_deref(), Some("cancelled"));
    }

    #[test]
    fn callback_html_localizes_success_and_error_pages() {
        let es_ok = callback_html(true, Locale::Es419);
        assert!(es_ok.contains("lang=\"es\""));
        assert!(es_ok.contains("Sesión iniciada en Mindy."));
        let es_err = callback_html(false, Locale::Es419);
        assert!(es_err.contains("No se pudo iniciar sesión."));
        let en_ok = callback_html(true, Locale::En);
        assert!(en_ok.contains("lang=\"en\""));
        assert!(en_ok.contains("Mindy is signed in."));
        let en_err = callback_html(false, Locale::En);
        assert!(en_err.contains("Sign-in failed."));
    }

    #[test]
    fn a_google_sign_in_needs_gmail_access_and_keeps_its_refresh_token() {
        let info = || UserInfo {
            email: "ana@gmail.com".into(),
            name: Some("Ana".into()),
        };
        let without: TokenResponse = serde_json::from_str(
            r#"{"access_token":"at","refresh_token":"rt","scope":"openid email profile"}"#,
        )
        .unwrap();
        let err = match google_sign_in_from(without, info()) {
            Ok(_) => panic!("a sign-in without Gmail access must be refused"),
            Err(err) => err,
        };
        assert_eq!(err.detail().as_deref(), Some("missing_scope"));

        let with: TokenResponse = serde_json::from_str(
            r#"{"access_token":"at","expires_in":3600,"refresh_token":"rt","scope":"https://mail.google.com/ openid"}"#,
        )
        .unwrap();
        let signed = google_sign_in_from(with, info()).expect("accepted");
        assert_eq!(
            (signed.email.as_str(), signed.refresh_token.as_str()),
            ("ana@gmail.com", "rt")
        );
    }

    #[tokio::test]
    async fn token_endpoint_failures_are_classified_by_what_they_mean() {
        let form = [("grant_type", "refresh_token")];
        // A busy or throttling endpoint is not a dead account.
        for status in ["503 Service Unavailable", "429 Too Many Requests"] {
            let (base, _) = answer_with(http_reply(status, "", "{}")).await;
            let err = post_token_at(&loopback(), &base, &form).await.unwrap_err();
            assert_eq!(err.kind(), crate::error::ErrorKind::Network, "{status}");
        }
        // A revoked grant needs a new sign-in: a typed expiry.
        let (base, _) = answer_with(http_reply(
            "400 Bad Request",
            "",
            r#"{"error":"invalid_grant"}"#,
        ))
        .await;
        let err = post_token_at(&loopback(), &base, &form).await.unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::Auth);
        assert_eq!(err.detail().as_deref(), Some("expired"));
        // A rejected client is a configuration problem: Auth, without a code.
        let (base, _) = answer_with(http_reply(
            "401 Unauthorized",
            "",
            r#"{"error":"invalid_client"}"#,
        ))
        .await;
        let err = post_token_at(&loopback(), &base, &form).await.unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::Auth);
        assert_eq!(err.detail(), None);
    }

    #[tokio::test]
    async fn a_cancelled_wait_stops_when_the_sender_is_dropped_too() {
        let (cancel, mut receiver) = watch::channel(false);
        drop(cancel);
        tokio::time::timeout(Duration::from_secs(5), cancelled(&mut receiver))
            .await
            .expect("a dropped canceller must end the wait");
    }

    #[test]
    fn a_built_in_client_ignores_the_run_time_override() {
        let built = choose_value(Some("built-in"), || {
            panic!("the run-time variable was read")
        });
        assert_eq!(built.as_deref(), Some("built-in"));
        let dev = choose_value(None, || Some("from-env".to_string()));
        assert_eq!(dev.as_deref(), Some("from-env"));
        assert_eq!(choose_value(Some("  "), || None), None);
    }

    /// The decoded form fields of a captured request body.
    fn form_fields(raw: &str) -> std::collections::HashMap<String, String> {
        let body = raw.split("\r\n\r\n").nth(1).unwrap_or_default();
        url::form_urlencoded::parse(body.as_bytes())
            .into_owned()
            .collect()
    }

    #[tokio::test]
    async fn google_code_exchange_sends_exactly_the_documented_form_fields() {
        use crate::test_support::fake_http::{Reply, serve_recording};

        let body = r#"{"access_token":"at","expires_in":3600,"refresh_token":"rt","scope":"https://mail.google.com/ openid"}"#;
        let (base, _, requests) = serve_recording(vec![(
            "/token",
            Reply::ok("application/json", body.as_bytes().to_vec()),
        )])
        .await;
        let client = GoogleClient {
            client_id: "cid".into(),
            client_secret: "csec".into(),
        };
        let tokens = exchange_google_code_at(
            &loopback(),
            &format!("{base}/token"),
            &client,
            "the-code",
            "the-verifier",
            "http://127.0.0.1:5000",
        )
        .await
        .unwrap();
        assert_eq!(tokens.refresh_token.as_deref(), Some("rt"));

        let raw = requests.lock().unwrap()[0].clone();
        assert!(raw.starts_with("POST /token "), "{raw}");
        let fields = form_fields(&raw);
        assert_eq!(fields.len(), 6, "{fields:?}");
        assert_eq!(fields["client_id"], "cid");
        assert_eq!(fields["client_secret"], "csec");
        assert_eq!(fields["code"], "the-code");
        assert_eq!(fields["code_verifier"], "the-verifier");
        // The redirect is exactly the one the consent URL carried: no trailing slash.
        assert_eq!(fields["redirect_uri"], "http://127.0.0.1:5000");
        assert_eq!(fields["grant_type"], "authorization_code");
    }

    #[tokio::test]
    async fn google_refresh_sends_exactly_the_documented_form_fields() {
        use crate::test_support::fake_http::{Reply, serve_recording};

        let body = r#"{"access_token":"at2","expires_in":3600}"#;
        let (base, _, requests) = serve_recording(vec![(
            "/token",
            Reply::ok("application/json", body.as_bytes().to_vec()),
        )])
        .await;
        let client = GoogleClient {
            client_id: "cid".into(),
            client_secret: "csec".into(),
        };
        let access = refresh_google_at(
            &loopback(),
            &format!("{base}/token"),
            &client,
            "the-refresh",
        )
        .await
        .unwrap();
        assert_eq!(access.token, "at2");

        let fields = form_fields(&requests.lock().unwrap()[0]);
        assert_eq!(fields.len(), 4, "{fields:?}");
        assert_eq!(fields["client_id"], "cid");
        assert_eq!(fields["client_secret"], "csec");
        assert_eq!(fields["refresh_token"], "the-refresh");
        assert_eq!(fields["grant_type"], "refresh_token");
    }

    #[tokio::test]
    async fn a_google_answer_without_a_refresh_token_is_a_typed_error() {
        use crate::test_support::fake_http::{Reply, serve};

        // Google omits refresh_token when consent was not re-granted. No sign-in
        // is returned, so the caller has nothing to store.
        let body = r#"{"access_token":"at","expires_in":3600,"scope":"https://mail.google.com/"}"#;
        let (base, _) = serve(vec![(
            "/token",
            Reply::ok("application/json", body.as_bytes().to_vec()),
        )])
        .await;
        let client = GoogleClient {
            client_id: "cid".into(),
            client_secret: "csec".into(),
        };
        let tokens = exchange_google_code_at(
            &loopback(),
            &format!("{base}/token"),
            &client,
            "c",
            "v",
            "http://127.0.0.1:1",
        )
        .await
        .unwrap();
        let info = UserInfo {
            email: "ana@gmail.com".into(),
            name: None,
        };
        let err = match google_sign_in_from(tokens, info) {
            Ok(_) => panic!("a sign-in without a refresh token must be refused"),
            Err(err) => err,
        };
        assert_eq!(err.kind(), crate::error::ErrorKind::Auth);
        assert_eq!(
            err.to_string(),
            "Sign-in failed: Google did not return a refresh token"
        );
    }
}
