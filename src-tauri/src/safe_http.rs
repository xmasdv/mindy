//! The one outbound HTTP fetcher. Signature images, brand logos and the
//! autoconfig lookup all go through [`get`]; nothing else in the backend
//! follows a URL that came from mail or from a mail domain.
//!
//! What every request gets, hop by hop (the first request and each redirect):
//! - the scheme must be `https` ([`Policy::https_only`]) or `http`/`https`
//!   (plain http only where [`DestinationPolicy::plain_http`] says so);
//! - no user name or password in the address;
//! - the host must be inside [`Policy::scope`] (checked before DNS);
//! - the host is resolved by Mindy and **every** answer must be admitted by
//!   [`Policy::destinations`]. The default, [`PublicInternet`], admits only
//!   public internet addresses (loopback, private, link-local, CGNAT,
//!   multicast, documentation, ULA, IPv4-mapped forms and the other special-use
//!   blocks are refused);
//! - the connection is pinned to the vetted address, so DNS cannot change its
//!   mind between the check and the connection;
//! - redirects are followed by hand (at most [`Policy::max_redirects`], never
//!   from https to http) and each target goes through all of the above again;
//! - no system proxy, no cookies, no credentials, a hard overall timeout and a
//!   size cap enforced while streaming.
//!
//! [`AnyNetwork`] exists for one caller: autodiscovery, where a company's mail
//! domain may legitimately resolve to an intranet address. It still pins and
//! still applies the scheme/scope/redirect/size rules. Tests inject their own
//! [`DestinationPolicy`] (a loopback one) instead of the code branching on the
//! build. See `docs/SECURITY.md`.
//!
//! Also here: the shared image magic-byte sniffer ([`ImageKind`]), the public
//! suffix helpers ([`registrable_domain`]) and [`read_capped`] for callers that
//! build their own request (the OAuth client).
//!
//! Errors are typed [`AppError`]s: policy refusals are `Refused`, a body over
//! the cap is `TooLarge`, a connection failure is `Network`, running out of time
//! is `Timeout`; callers choose by kind, never by text.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

use image::ImageFormat;

use crate::error::{AppError, AppResult, NetCause};

/// Which hosts a fetch may contact, checked before any DNS resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// Any host (still public addresses only).
    Any,
    /// Exactly this host (a BIMI logo URL published by the domain owner).
    ExactHost(String),
    /// This registrable domain or its subdomains (site icons).
    Within(String),
}

impl Scope {
    pub fn allows(&self, url: &url::Url) -> bool {
        let Some(host) = url.host_str() else {
            return false;
        };
        let host = host.trim_end_matches('.');
        match self {
            Scope::Any => true,
            Scope::ExactHost(only) => host == only,
            // Same registrable domain, not just a textual suffix: a private
            // suffix nested under the sender (tenant.s3.amazonaws.com under
            // amazonaws.com) belongs to someone else.
            Scope::Within(domain) => {
                within_domain(host, domain)
                    && registrable_domain(host).is_some_and(|d| d.eq_ignore_ascii_case(domain))
            }
        }
    }
}

/// Where a connection may go: judged for every address a host resolves to, on
/// every hop. The production choices are [`PublicInternet`] and [`AnyNetwork`].
pub trait DestinationPolicy: std::fmt::Debug + Send + Sync {
    /// Whether a connection to this address and port is allowed.
    fn admits(&self, ip: IpAddr, port: u16) -> bool;

    /// Whether a plain `http` address is acceptable even when the fetch is
    /// https only. Only a test destination ever says yes.
    fn plain_http(&self, _url: &url::Url) -> bool {
        false
    }
}

/// Only addresses on the public internet (see [`is_public_ip`]).
#[derive(Debug, Clone, Copy)]
pub struct PublicInternet;

impl DestinationPolicy for PublicInternet {
    fn admits(&self, ip: IpAddr, _port: u16) -> bool {
        is_public_ip(ip)
    }
}

/// Any address, private networks included (autodiscovery only).
#[derive(Debug, Clone, Copy)]
pub struct AnyNetwork;

impl DestinationPolicy for AnyNetwork {
    fn admits(&self, _ip: IpAddr, _port: u16) -> bool {
        true
    }
}

/// Limits of one fetch.
#[derive(Debug, Clone)]
pub struct Policy {
    /// Only `https` addresses (and redirects).
    pub https_only: bool,
    pub scope: Scope,
    /// Largest body accepted, enforced while streaming.
    pub max_bytes: usize,
    /// Overall time for the whole fetch, redirects included.
    pub timeout: Duration,
    /// Redirects followed; 0 means a redirect is an error.
    pub max_redirects: usize,
    /// Value of the `Accept` header.
    pub accept: &'static str,
    /// Which addresses a connection may go to.
    pub destinations: Arc<dyn DestinationPolicy>,
}

impl Policy {
    /// https only, any public host, 3 redirects.
    pub fn new(max_bytes: usize, timeout: Duration) -> Self {
        Self {
            https_only: true,
            scope: Scope::Any,
            max_bytes,
            timeout,
            max_redirects: 3,
            accept: "*/*",
            destinations: Arc::new(PublicInternet),
        }
    }

    /// The same policy with another destination rule.
    pub fn with_destinations(mut self, destinations: Arc<dyn DestinationPolicy>) -> Self {
        self.destinations = destinations;
        self
    }
}

/// A completed fetch (a 2xx answer).
#[derive(Debug)]
pub struct Response {
    pub bytes: Vec<u8>,
    /// Lowercase media type without parameters; empty when absent.
    pub content_type: String,
    /// The address that finally answered (after redirects).
    pub url: url::Url,
}

fn refused(message: impl Into<String>) -> AppError {
    AppError::Refused(message.into())
}

/// The one place this module builds a connection failure.
fn network(message: impl Into<String>) -> AppError {
    AppError::network(NetCause::Other, message)
}

// ---------------------------------------------------------------------------
// Domains
// ---------------------------------------------------------------------------

/// The registrable ("organizational") domain of a host by the public suffix
/// list, private suffixes included (`tenant.github.io` stays `tenant.github.io`,
/// `mail.example.com.ar` is `example.com.ar`). `None` for anything that is not a
/// plain ASCII host name, an IP address or a bare public suffix.
pub fn registrable_domain(host: &str) -> Option<String> {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() || host.len() > 253 {
        return None;
    }
    if !host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '.')
    {
        return None;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if labels.len() < 2
        || labels
            .iter()
            .any(|l| l.is_empty() || l.len() > 63 || l.starts_with('-') || l.ends_with('-'))
    {
        return None;
    }
    let tld = labels[labels.len() - 1];
    if tld.chars().all(|c| c.is_ascii_digit()) {
        return None; // an IPv4 literal
    }
    psl::domain_str(&host).map(str::to_string)
}

/// Whether `host` is `domain` itself or one of its subdomains.
fn within_domain(host: &str, domain: &str) -> bool {
    host == domain
        || host
            .strip_suffix(domain)
            .is_some_and(|rest| rest.ends_with('.'))
}

// ---------------------------------------------------------------------------
// Destinations
// ---------------------------------------------------------------------------

fn is_public_v4(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    !(ip.is_unspecified()
        || ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_broadcast()
        || ip.is_multicast()
        || ip.is_documentation()
        || o[0] == 0 // "this network"
        || (o[0] == 100 && (o[1] & 0xc0) == 64) // CGNAT 100.64.0.0/10
        || (o[0] == 192 && o[1] == 0 && o[2] == 0) // IETF protocol assignments
        || (o[0] == 198 && (o[1] & 0xfe) == 18) // benchmarking
        || o[0] >= 240) // reserved
}

/// Whether the address is on the public internet. IPv4-mapped IPv6
/// addresses are judged by their IPv4 address; any other
/// IPv6 address must be global unicast (2000::/3) outside the special-use blocks.
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public_v4(v4);
            }
            let s = v6.segments();
            (s[0] & 0xe000) == 0x2000 // default-deny: only 2000::/3 (so all of ::/96 is denied)
                && s[0] != 0x3ffe // retired 6bone 3ffe::/16
                && !(s[0] == 0x2001 && s[1] < 0x0200) // 2001::/23 IETF protocol assignments (Teredo, ORCHID)
                && !(s[0] == 0x2001 && s[1] == 0x0db8) // 2001:db8::/32 documentation (outside the /23)
                && s[0] != 0x2002 // 6to4
                && !(s[0] == 0x3fff && (s[1] & 0xf000) == 0) // 3fff::/20 documentation
        }
    }
}

fn check_destination(ip: IpAddr, port: u16, policy: &Policy) -> AppResult<()> {
    if policy.destinations.admits(ip, port) {
        Ok(())
    } else {
        Err(refused("the address is not a public internet address"))
    }
}

fn check_scheme(url: &url::Url, policy: &Policy) -> AppResult<()> {
    match url.scheme() {
        "https" => Ok(()),
        "http" if !policy.https_only || policy.destinations.plain_http(url) => Ok(()),
        _ if policy.https_only => Err(refused("only https addresses are supported")),
        _ => Err(refused("only http and https addresses are supported")),
    }
}

/// Checks one hop: scheme, user info, scope and destination. For a host name,
/// resolves it, requires every answer to be public and returns the address the
/// request must be pinned to.
pub(crate) async fn vet(
    url: &url::Url,
    policy: &Policy,
) -> AppResult<Option<(String, SocketAddr)>> {
    if !url.username().is_empty() || url.password().is_some() {
        return Err(refused(
            "addresses with a user name or password are not allowed",
        ));
    }
    check_scheme(url, policy)?;
    if !policy.scope.allows(url) {
        return Err(refused("the address is outside the allowed domain"));
    }
    let port = url
        .port_or_known_default()
        .ok_or_else(|| refused("invalid address"))?;
    match url.host().ok_or_else(|| refused("invalid address"))? {
        url::Host::Ipv4(ip) => check_destination(IpAddr::V4(ip), port, policy).map(|_| None),
        url::Host::Ipv6(ip) => check_destination(IpAddr::V6(ip), port, policy).map(|_| None),
        url::Host::Domain(domain) => {
            let addrs: Vec<SocketAddr> = tokio::net::lookup_host((domain, port))
                .await
                .map_err(|_| network("could not resolve the host"))?
                .collect();
            let first = *addrs
                .first()
                .ok_or_else(|| network("could not resolve the host"))?;
            for addr in &addrs {
                check_destination(addr.ip(), port, policy)?;
            }
            Ok(Some((domain.to_string(), first)))
        }
    }
}

/// The destination of a redirect, if it may be followed: inside the redirect
/// budget, never https to http, and (when https only) https.
pub(crate) fn next_hop(
    current: &url::Url,
    location: &str,
    redirects: usize,
    policy: &Policy,
) -> AppResult<url::Url> {
    let next = current
        .join(location)
        .map_err(|_| refused("a redirect to an invalid address"))?;
    if redirects >= policy.max_redirects {
        return Err(refused(if policy.max_redirects == 0 {
            "a redirect was not expected"
        } else {
            "too many redirects"
        }));
    }
    if current.scheme() == "https" && next.scheme() != "https" {
        return Err(refused("a redirect from https to http is not allowed"));
    }
    if policy.https_only && next.scheme() != "https" && !policy.destinations.plain_http(&next) {
        return Err(refused("a redirect to http is not allowed"));
    }
    if !policy.scope.allows(&next) {
        return Err(refused("a redirect to another site is not allowed"));
    }
    Ok(next)
}

fn human_size(bytes: usize) -> String {
    const MB: usize = 1024 * 1024;
    if bytes >= MB && bytes.is_multiple_of(MB) {
        format!("{} MB", bytes / MB)
    } else if bytes >= 1024 && bytes.is_multiple_of(1024) {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{bytes} bytes")
    }
}

fn too_large(max: usize) -> AppError {
    AppError::TooLarge(format!("larger than {}", human_size(max)))
}

fn request_error(e: reqwest::Error) -> AppError {
    if e.is_timeout() {
        AppError::Timeout
    } else if e.is_connect() {
        AppError::network(
            NetCause::Refused,
            format!("could not connect: {}", e.without_url()),
        )
    } else {
        network(format!("could not download: {}", e.without_url()))
    }
}

/// Reads a response body, refusing it as soon as it passes `max` bytes (the
/// declared length is checked first, the streamed bytes after).
pub async fn read_capped(response: &mut reqwest::Response, max: usize) -> AppResult<Vec<u8>> {
    if response.content_length().is_some_and(|n| n > max as u64) {
        return Err(too_large(max));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(request_error)? {
        if bytes.len() + chunk.len() > max {
            return Err(too_large(max));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

/// Downloads `url` under `policy`. See the module documentation for the rules.
pub async fn get(url: &str, policy: &Policy) -> AppResult<Response> {
    tokio::time::timeout(policy.timeout, fetch(url, policy))
        .await
        .unwrap_or(Err(AppError::Timeout))
}

async fn fetch(url: &str, policy: &Policy) -> AppResult<Response> {
    let mut current = url::Url::parse(url.trim_matches(|c: char| c.is_ascii_whitespace()))
        .map_err(|_| refused("invalid address"))?;
    let mut redirects = 0;
    let mut response = loop {
        let pinned = vet(&current, policy).await?;
        let mut builder = crate::tls::http_client_builder()
            .timeout(policy.timeout)
            .redirect(reqwest::redirect::Policy::none())
            // A proxy would make the connection somewhere Mindy has not vetted.
            .no_proxy()
            .user_agent("Mindy");
        if let Some((host, addr)) = pinned {
            builder = builder.resolve(&host, addr);
        }
        let client = builder
            .build()
            .map_err(|e| network(e.without_url().to_string()))?;
        let response = client
            .get(current.clone())
            .header("Accept", policy.accept)
            .send()
            .await
            .map_err(request_error)?;
        if !response.status().is_redirection() {
            break response;
        }
        let location = response
            .headers()
            .get(reqwest::header::LOCATION)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string)
            .ok_or_else(|| refused("a redirect without a destination"))?;
        let next = next_hop(&current, &location, redirects, policy)?;
        redirects += 1;
        current = next;
    };
    if !response.status().is_success() {
        return Err(refused(format!(
            "the server answered HTTP {}",
            response.status().as_u16()
        )));
    }
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(|v| {
            v.split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
        })
        .unwrap_or_default();
    let bytes = read_capped(&mut response, policy.max_bytes).await?;
    Ok(Response {
        bytes,
        content_type,
        url: current,
    })
}

// ---------------------------------------------------------------------------
// Image sniffing
// ---------------------------------------------------------------------------

/// Image formats recognized by their magic bytes. Callers accept the subset
/// they support (signatures: no icons; logos: no GIF).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    Png,
    Jpeg,
    Gif,
    Webp,
    Ico,
}

impl ImageKind {
    /// Recognizes the format by its magic bytes (never by name or declared type).
    pub fn sniff(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Self::Jpeg)
        } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            Some(Self::Gif)
        } else if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
            Some(Self::Webp)
        } else if bytes.starts_with(&[0, 0, 1, 0]) {
            Some(Self::Ico)
        } else {
            None
        }
    }

    /// From a `Content-Type` value; icons are not matched (their type varies).
    pub fn from_mime(mime: &str) -> Option<Self> {
        match mime {
            "image/png" => Some(Self::Png),
            "image/jpeg" => Some(Self::Jpeg),
            "image/gif" => Some(Self::Gif),
            "image/webp" => Some(Self::Webp),
            _ => None,
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
            Self::Ico => "image/x-icon",
        }
    }

    pub fn format(self) -> ImageFormat {
        match self {
            Self::Png => ImageFormat::Png,
            Self::Jpeg => ImageFormat::Jpeg,
            Self::Gif => ImageFormat::Gif,
            Self::Webp => ImageFormat::WebP,
            Self::Ico => ImageFormat::Ico,
        }
    }
}

/// The destination rule of tests that talk to local servers: loopback
/// addresses on the ports a test registered (and plain http to them). It is
/// handed to a [`Policy`] like any other rule; production code never branches
/// on the build.
#[cfg(test)]
pub(crate) mod test_destinations {
    use super::{DestinationPolicy, IpAddr};
    use std::cell::RefCell;
    use std::sync::Arc;

    thread_local! {
        static PORTS: RefCell<Vec<u16>> = const { RefCell::new(Vec::new()) };
    }

    #[derive(Debug)]
    pub(crate) struct Loopback;

    impl Loopback {
        /// Lets the current test connect to `127.0.0.1:port`.
        pub(crate) fn allow(port: u16) {
            PORTS.with(|p| p.borrow_mut().push(port));
        }

        /// The rule, ready for [`Policy::with_destinations`](super::Policy::with_destinations).
        pub(crate) fn rule() -> Arc<dyn DestinationPolicy> {
            Arc::new(Loopback)
        }
    }

    impl DestinationPolicy for Loopback {
        fn admits(&self, ip: IpAddr, port: u16) -> bool {
            ip.is_loopback() && PORTS.with(|p| p.borrow().contains(&port))
        }

        fn plain_http(&self, url: &url::Url) -> bool {
            matches!(
                (url.host(), url.port_or_known_default()),
                (Some(url::Host::Ipv4(ip)), Some(port)) if self.admits(IpAddr::V4(ip), port)
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_destinations::Loopback;
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[derive(Clone)]
    struct Reply {
        status: &'static str,
        headers: Vec<(&'static str, String)>,
        body: Vec<u8>,
        /// Close-delimited body: no Content-Length, so the cap must be enforced while streaming.
        stream: bool,
    }

    fn ok(body: &[u8]) -> Reply {
        Reply {
            status: "200 OK",
            headers: vec![("Content-Type", "text/plain; charset=utf-8".into())],
            body: body.to_vec(),
            stream: false,
        }
    }

    fn redirect(location: impl Into<String>) -> Reply {
        Reply {
            status: "302 Found",
            headers: vec![("Location", location.into())],
            body: vec![],
            stream: false,
        }
    }

    /// A local HTTP server (allowed for this test only); returns its base address and the hit counter.
    async fn serve(routes: Vec<(&'static str, Reply)>) -> (String, Arc<AtomicUsize>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        Loopback::allow(listener.local_addr().unwrap().port());
        let base = format!("http://{}", listener.local_addr().unwrap());
        let hits = Arc::new(AtomicUsize::new(0));
        let counter = hits.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    return;
                };
                let routes = routes.clone();
                let counter = counter.clone();
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 4096];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    let request = String::from_utf8_lossy(&buf[..n]).to_string();
                    let path = request.split_whitespace().nth(1).unwrap_or("/").to_string();
                    counter.fetch_add(1, Ordering::SeqCst);
                    let found = routes
                        .iter()
                        .find(|(p, _)| *p == path)
                        .map(|(_, r)| r.clone());
                    let r = found.unwrap_or(Reply {
                        status: "404 Not Found",
                        headers: vec![],
                        body: vec![],
                        stream: false,
                    });
                    let mut head = format!("HTTP/1.1 {}\r\nConnection: close\r\n", r.status);
                    for (k, v) in &r.headers {
                        head.push_str(&format!("{k}: {v}\r\n"));
                    }
                    if !r.stream {
                        head.push_str(&format!("Content-Length: {}\r\n", r.body.len()));
                    }
                    head.push_str("\r\n");
                    let _ = socket.write_all(head.as_bytes()).await;
                    let _ = socket.write_all(&r.body).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        (base, hits)
    }

    /// A listener that only counts connections (never answers); its port is NOT allowed.
    async fn counting_listener() -> (u16, Arc<AtomicUsize>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let hits = Arc::new(AtomicUsize::new(0));
        let counter = hits.clone();
        tokio::spawn(async move {
            while listener.accept().await.is_ok() {
                counter.fetch_add(1, Ordering::SeqCst);
            }
        });
        (port, hits)
    }

    /// The production policy with tests' loopback servers (and only those) reachable.
    fn policy(max: usize) -> Policy {
        Policy::new(max, Duration::from_secs(5)).with_destinations(Loopback::rule())
    }

    fn url(s: &str) -> url::Url {
        url::Url::parse(s).unwrap()
    }

    /// The diagnostic text of a refusal, without the variant prefix.
    fn reason(error: &AppError) -> String {
        match error {
            AppError::Network(net) => net.message.clone(),
            AppError::TooLarge(m) | AppError::Refused(m) => m.clone(),
            AppError::Timeout => "timed out".to_string(),
            other => other.to_string(),
        }
    }

    #[tokio::test]
    async fn a_plain_answer_is_returned_with_its_type_and_final_address() {
        let (base, hits) = serve(vec![("/a", ok(b"hello"))]).await;
        let response = get(&format!("{base}/a"), &policy(1024)).await.unwrap();
        assert_eq!(response.bytes, b"hello");
        assert_eq!(response.content_type, "text/plain");
        assert_eq!(response.url.as_str(), format!("{base}/a"));
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn https_only_refuses_http_before_resolving_or_connecting() {
        // Not an allowed test port: nothing may connect, and the host is never resolved.
        let (port, hits) = counting_listener().await;
        for address in [
            format!("http://127.0.0.1:{port}/x"),
            "http://example.invalid/x".to_string(),
        ] {
            let err = get(&address, &policy(1024)).await.unwrap_err();
            assert_eq!(err.kind(), crate::error::ErrorKind::Refused, "{address}");
            assert_eq!(
                reason(&err),
                "only https addresses are supported",
                "{address}"
            );
        }
        for address in [
            "ftp://example.com/x",
            "file:///c:/a",
            "javascript:1",
            "not a url",
        ] {
            assert!(get(address, &policy(1024)).await.is_err(), "{address}");
        }
        assert_eq!(hits.load(Ordering::SeqCst), 0);
        // Without https_only the scheme is allowed, the destination rule still applies.
        let mut relaxed = policy(1024);
        relaxed.https_only = false;
        let err = get(&format!("http://127.0.0.1:{port}/x"), &relaxed)
            .await
            .unwrap_err();
        assert_eq!(reason(&err), "the address is not a public internet address");
        let err = get("ftp://example.com/x", &relaxed).await.unwrap_err();
        assert_eq!(reason(&err), "only http and https addresses are supported");
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn loopback_and_private_destinations_are_refused_without_connecting() {
        let (port, hits) = counting_listener().await;
        for host in [
            "127.0.0.1",
            "localhost",
            "[::1]",
            "10.0.0.1",
            "169.254.169.254",
            "[fd00::1]",
        ] {
            let err = get(&format!("https://{host}:{port}/logo.png"), &policy(1024))
                .await
                .unwrap_err();
            assert_eq!(err.kind(), crate::error::ErrorKind::Refused, "{host}");
            assert!(
                reason(&err).contains("not a public internet address"),
                "{host}: {}",
                reason(&err)
            );
        }
        assert_eq!(hits.load(Ordering::SeqCst), 0, "no connection was made");
    }

    #[tokio::test]
    async fn private_destinations_are_allowed_only_when_the_policy_says_so() {
        let (base, hits) = serve(vec![("/a", ok(b"intranet"))]).await;
        let (port, other) = counting_listener().await;
        let mut private = policy(1024);
        private.https_only = false;
        private.destinations = Arc::new(AnyNetwork);
        // A listener that is NOT test-allowed: the connection is attempted (it never answers),
        // proving the address check was skipped by the policy flag alone.
        private.timeout = Duration::from_millis(300);
        let err = get(&format!("http://127.0.0.1:{port}/x"), &private)
            .await
            .unwrap_err();
        assert!(
            !reason(&err).contains("public internet"),
            "{}",
            reason(&err)
        );
        assert!(other.load(Ordering::SeqCst) >= 1);
        assert_eq!(
            get(&format!("{base}/a"), &private).await.unwrap().bytes,
            b"intranet"
        );
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn the_default_policy_refuses_loopback_even_where_a_test_server_listens() {
        let (base, hits) = serve(vec![("/a", ok(b"x"))]).await;
        let production = Policy::new(1024, Duration::from_secs(5));
        let port = base.rsplit(':').next().unwrap();
        for address in [format!("https://127.0.0.1:{port}/a"), format!("{base}/a")] {
            let err = get(&address, &production).await.unwrap_err();
            assert_eq!(err.kind(), crate::error::ErrorKind::Refused, "{address}");
        }
        assert_eq!(hits.load(Ordering::SeqCst), 0, "no connection was made");
        assert!(PublicInternet.admits("8.8.8.8".parse().unwrap(), 443));
        assert!(!PublicInternet.admits("127.0.0.1".parse().unwrap(), 443));
        assert!(AnyNetwork.admits("10.0.0.1".parse().unwrap(), 443));
    }

    #[tokio::test]
    async fn urls_with_user_info_are_refused() {
        let (base, hits) = serve(vec![("/a", ok(b"x"))]).await;
        let authority = base.trim_start_matches("http://");
        let err = get(&format!("http://ana:s3cret@{authority}/a"), &policy(1024))
            .await
            .unwrap_err();
        assert_eq!(
            reason(&err),
            "addresses with a user name or password are not allowed"
        );
        assert!(!err.to_string().contains("s3cret"));
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn scope_limits_which_hosts_may_be_contacted() {
        let site = Scope::Within("example.com.ar".into());
        assert!(site.allows(&url("https://example.com.ar/favicon.ico")));
        assert!(site.allows(&url("https://www.example.com.ar/a.png")));
        assert!(!site.allows(&url("https://evilexample.com.ar/a.png")));
        assert!(!site.allows(&url("https://example.com.ar.evil.test/a.png")));
        assert!(!site.allows(&url("https://com.ar/a.png")));
        assert!(!site.allows(&url("https://cdn.other.com/a.png")));
        assert!(!site.allows(&url("https://203.0.113.9/a.png")));
        assert!(
            !Scope::Within("tenant.github.io".into()).allows(&url("https://other.github.io/a.png"))
        );
        assert!(
            Scope::Within("tenant.github.io".into()).allows(&url("https://tenant.github.io/a.png"))
        );
        let exact = Scope::ExactHost("assets.cdn-host.test".into());
        assert!(exact.allows(&url("https://assets.cdn-host.test/logo.svg")));
        assert!(!exact.allows(&url("https://sub.assets.cdn-host.test/logo.svg")));
        assert!(!exact.allows(&url("https://cdn-host.test/logo.svg")));
        assert!(Scope::Any.allows(&url("https://anything.example/")));
    }

    #[tokio::test]
    async fn an_out_of_scope_address_is_refused_before_any_dns_or_connection() {
        let (port, hits) = counting_listener().await;
        let mut scoped = policy(1024);
        scoped.scope = Scope::Within("example.com".into());
        let err = get(&format!("https://127.0.0.1:{port}/"), &scoped)
            .await
            .unwrap_err();
        assert_eq!(reason(&err), "the address is outside the allowed domain");
        let err = get("https://cdn.other.test/a.png", &scoped)
            .await
            .unwrap_err();
        assert_eq!(reason(&err), "the address is outside the allowed domain");
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn redirects_stay_inside_the_policy() {
        let mut p = policy(1024);
        p.scope = Scope::Within("example.com.ar".into());
        let here = url("https://example.com.ar/");
        assert_eq!(
            next_hop(&here, "https://www.example.com.ar/home", 0, &p)
                .unwrap()
                .as_str(),
            "https://www.example.com.ar/home"
        );
        assert_eq!(
            next_hop(&here, "/x", 0, &p).unwrap().as_str(),
            "https://example.com.ar/x"
        );
        assert!(next_hop(&here, "https://evil.test/", 0, &p).is_err());
        assert!(next_hop(&here, "https://example.com.ar.evil.test/", 0, &p).is_err());
        assert!(next_hop(&here, "http://example.com.ar/", 0, &p).is_err());
        assert!(next_hop(&here, "/x", p.max_redirects, &p).is_err());
        // A nested private suffix is another registrant.
        let amazon = Policy {
            scope: Scope::Within("amazonaws.com".into()),
            ..policy(1024)
        };
        let home = url("https://amazonaws.com/");
        assert!(
            next_hop(
                &home,
                "https://tenant.s3.amazonaws.com/icon.png",
                0,
                &amazon
            )
            .is_err()
        );
        assert!(next_hop(&home, "https://www.amazonaws.com/favicon.ico", 0, &amazon).is_ok());
        // An exact-host scope follows its own host only.
        let logo = url("https://assets.cdn-host.test/bimi/logo.svg");
        let exact = Policy {
            scope: Scope::ExactHost("assets.cdn-host.test".into()),
            ..policy(1024)
        };
        assert!(next_hop(&logo, "/other.svg", 0, &exact).is_ok());
        assert!(next_hop(&logo, "https://elsewhere.test/logo.svg", 0, &exact).is_err());
        assert!(
            next_hop(
                &logo,
                "https://sub.assets.cdn-host.test/logo.svg",
                0,
                &exact
            )
            .is_err()
        );
        // No redirects at all.
        let none = Policy {
            max_redirects: 0,
            ..policy(1024)
        };
        assert!(next_hop(&here, "/x", 0, &none).is_err());
        // https is never downgraded, even when plain http is allowed.
        let relaxed = Policy {
            https_only: false,
            ..policy(1024)
        };
        assert!(next_hop(&here, "http://example.com.ar/", 0, &relaxed).is_err());
        assert!(
            next_hop(
                &url("http://example.com.ar/"),
                "http://example.com.ar/x",
                0,
                &relaxed
            )
            .is_ok()
        );
    }

    #[tokio::test]
    async fn every_redirect_hop_is_vetted_before_connecting() {
        let (target_port, target_hits) = counting_listener().await; // not allowed
        let (base, hits) = serve(vec![
            (
                "/a",
                redirect(format!("https://127.0.0.1:{target_port}/secret")),
            ),
            ("/b", redirect("https://169.254.169.254/latest")),
            ("/c", redirect("https://[::1]/")),
        ])
        .await;
        for path in ["/a", "/b", "/c"] {
            let err = get(&format!("{base}{path}"), &policy(1024))
                .await
                .unwrap_err();
            assert!(
                reason(&err).contains("not a public internet address"),
                "{path}: {}",
                reason(&err)
            );
        }
        assert_eq!(hits.load(Ordering::SeqCst), 3);
        assert_eq!(target_hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn redirects_are_followed_within_the_budget_and_loops_end() {
        let (base, hits) = serve(vec![
            ("/start", redirect("/middle")),
            ("/middle", redirect("/end")),
            ("/end", ok(b"done")),
            ("/loop", redirect("/loop")),
        ])
        .await;
        let response = get(&format!("{base}/start"), &policy(1024)).await.unwrap();
        assert_eq!(
            (response.bytes.as_slice(), response.url.path()),
            (b"done".as_slice(), "/end")
        );
        let err = get(&format!("{base}/loop"), &policy(1024))
            .await
            .unwrap_err();
        assert_eq!(reason(&err), "too many redirects");
        assert_eq!(
            hits.load(Ordering::SeqCst),
            3 + 4,
            "the loop stops after 3 redirects"
        );
        let mut strict = policy(1024);
        strict.max_redirects = 0;
        let err = get(&format!("{base}/start"), &strict).await.unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::Refused);
    }

    #[tokio::test]
    async fn the_size_cap_applies_to_declared_and_streamed_bodies() {
        let big = vec![7u8; 5000];
        let mut streamed = ok(&big);
        streamed.stream = true;
        let (base, _) = serve(vec![
            ("/declared", ok(&big)),
            ("/streamed", streamed),
            ("/exact", ok(&[1u8; 100])),
        ])
        .await;
        for path in ["/declared", "/streamed"] {
            let err = get(&format!("{base}{path}"), &policy(4096))
                .await
                .unwrap_err();
            assert_eq!(err.kind(), crate::error::ErrorKind::TooLarge, "{path}");
            assert_eq!(reason(&err), "larger than 4 KB", "{path}");
        }
        assert_eq!(
            get(&format!("{base}/exact"), &policy(100))
                .await
                .unwrap()
                .bytes
                .len(),
            100
        );
        assert_eq!(
            reason(
                &get(&format!("{base}/declared"), &policy(1000))
                    .await
                    .unwrap_err()
            ),
            "larger than 1000 bytes"
        );
    }

    #[tokio::test]
    async fn non_success_answers_are_refused_with_the_status() {
        let (base, _) = serve(vec![]).await;
        let err = get(&format!("{base}/missing"), &policy(1024))
            .await
            .unwrap_err();
        assert_eq!(reason(&err), "the server answered HTTP 404");
    }

    #[tokio::test]
    async fn a_silent_server_times_out() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        Loopback::allow(port);
        tokio::spawn(async move {
            let mut held = Vec::new();
            while let Ok((socket, _)) = listener.accept().await {
                held.push(socket);
            }
        });
        let mut short = policy(1024);
        short.timeout = Duration::from_millis(200);
        let err = get(&format!("http://127.0.0.1:{port}/"), &short)
            .await
            .unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::Timeout);
    }

    #[test]
    fn only_public_addresses_are_accepted() {
        let public = [
            "8.8.8.8",
            "1.1.1.1",
            "93.184.216.34",
            "100.63.255.255",
            "100.128.0.1",
            "2606:4700:4700::1111",
            "2a00:1450:4001::200e",
        ];
        for ip in public {
            assert!(is_public_ip(ip.parse().unwrap()), "{ip} should be public");
        }
        let private = [
            "127.0.0.1",
            "127.255.255.254",
            "10.0.0.1",
            "172.16.0.1",
            "172.31.255.255",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "100.127.255.255",
            "0.0.0.0",
            "0.1.2.3",
            "224.0.0.1",
            "239.255.255.250",
            "255.255.255.255",
            "192.0.2.1",
            "198.51.100.7",
            "203.0.113.9",
            "198.18.0.1",
            "240.0.0.1",
            "192.0.0.1",
            "::",
            "::1",
            "fc00::1",
            "fd12:3456::1",
            "fe80::1",
            "febf::1",
            "ff02::1",
            "2001:db8::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "::ffff:169.254.169.254",
            "::ffff:100.64.0.1",
            "::127.0.0.1",
            "::8.8.8.8",
            "::808:808",
            "3ffe::1",
            "3ffe:831f::1",
            "64:ff9b::7f00:1",
            "2002:7f00:1::1",
            "fec0::1",
        ];
        for ip in private {
            assert!(
                !is_public_ip(ip.parse().unwrap()),
                "{ip} must not be public"
            );
        }
        assert!(is_public_ip("::ffff:8.8.8.8".parse().unwrap()));
    }

    #[test]
    fn discard_only_ipv6_is_not_public() {
        let denied = [
            "100::",
            "100::1",
            "100:0:0:1::1", // 100::/64 discard-only
            "2001::1",
            "2001:1::1",
            "2001:db8::1",
            "2001:1ff::1", // 2001::/23 incl. documentation
            "2002::1",
            "2002:808:808::1", // 6to4
            "3fff::1",
            "3fff:fff::1", // documentation
            "64:ff9b::808:808",
            "64:ff9b:1::1",
            "4000::1",
            "1000::1",
            "8000::1",
            "e000::1",
        ];
        for ip in denied {
            let ip: IpAddr = ip.parse().unwrap();
            assert!(!is_public_ip(ip), "{ip} must not be public");
        }
        for ip in [
            "2000::1",
            "2001:200::1",
            "2400:cb00::1",
            "3fff:1000::1",
            "2a03:2880::1",
            "3fff:ffff::1",
        ] {
            assert!(is_public_ip(ip.parse().unwrap()), "{ip} should be public");
        }
    }

    #[test]
    fn domains_reduce_to_the_registrable_domain() {
        assert_eq!(
            registrable_domain("mail.github.com").as_deref(),
            Some("github.com")
        );
        assert_eq!(
            registrable_domain("GitHub.com.").as_deref(),
            Some("github.com")
        );
        assert_eq!(
            registrable_domain("a.b.c.example.org").as_deref(),
            Some("example.org")
        );
        assert_eq!(
            registrable_domain("bancos.galicia.com.ar").as_deref(),
            Some("galicia.com.ar")
        );
        assert_eq!(
            registrable_domain("news.bbc.co.uk").as_deref(),
            Some("bbc.co.uk")
        );
        assert_eq!(
            registrable_domain("example.co.uk").as_deref(),
            Some("example.co.uk")
        );
        // Private suffixes: tenants are separate registrants.
        assert_eq!(
            registrable_domain("tenant.github.io").as_deref(),
            Some("tenant.github.io")
        );
        assert_eq!(
            registrable_domain("www.tenant.github.io").as_deref(),
            Some("tenant.github.io")
        );
        assert_eq!(
            registrable_domain("tenant.s3.amazonaws.com").as_deref(),
            Some("tenant.s3.amazonaws.com")
        );
        for bad in [
            "github.io",
            "com.ar",
            "co.uk",
            "localhost",
            "192.168.0.1",
            "exa mple.com",
            "bücher.de",
            "",
            "a..com",
        ] {
            assert_eq!(registrable_domain(bad), None, "{bad}");
        }
    }

    #[test]
    fn one_sniffer_knows_every_image_format_by_magic_bytes() {
        assert_eq!(
            ImageKind::sniff(b"\x89PNG\r\n\x1a\n\0\0"),
            Some(ImageKind::Png)
        );
        assert_eq!(
            ImageKind::sniff(&[0xFF, 0xD8, 0xFF, 0xE0]),
            Some(ImageKind::Jpeg)
        );
        assert_eq!(ImageKind::sniff(b"GIF89a\x01\0"), Some(ImageKind::Gif));
        assert_eq!(ImageKind::sniff(b"GIF87a\x01\0"), Some(ImageKind::Gif));
        assert_eq!(
            ImageKind::sniff(b"RIFF\0\0\0\0WEBPVP8 "),
            Some(ImageKind::Webp)
        );
        assert_eq!(ImageKind::sniff(&[0, 0, 1, 0, 1, 0]), Some(ImageKind::Ico));
        // The signature is the file's, not its claim; near misses are not images.
        for bad in [
            &b"hello, not an image"[..],
            b"\x89PNG",
            b"RIFF\0\0\0\0WAVEfmt ",
            b"<svg xmlns='x'/>",
            b"",
        ] {
            assert_eq!(ImageKind::sniff(bad), None, "{bad:?}");
        }
        assert_eq!(ImageKind::from_mime("image/png"), Some(ImageKind::Png));
        assert_eq!(ImageKind::from_mime("image/svg+xml"), None);
        assert_eq!(ImageKind::from_mime("text/html"), None);
        assert_eq!(ImageKind::Webp.mime(), "image/webp");
    }
}
