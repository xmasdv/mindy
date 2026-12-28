//! Sending mail over SMTP.

use std::time::Duration;

use lettre::message::header::ContentType;
use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use crate::compose::{
    FileAttachment, InlineImage, enforce_size_limit, extract_inline_images, html_to_text,
};
use crate::error::{AppError, AppResult, NetCause, invalid, not_found};
use crate::identities::{self, Identity};
use crate::imap::Credential;
use crate::model::{Account, OutgoingMessage, Security};
use crate::sanitize::{sanitize_draft_body_html, sanitize_signature_html};

fn parse_recipients(raw: &[String]) -> AppResult<Vec<Mailbox>> {
    raw.iter()
        .map(|r| r.trim())
        .filter(|r| !r.is_empty())
        .map(|r| {
            r.parse::<Mailbox>().map_err(|_| {
                AppError::rejected(
                    invalid::RECIPIENT_INVALID,
                    format!("Invalid recipient: {r}"),
                )
            })
        })
        .collect()
}

/// Writes a message id as `<id>` whether or not it already has brackets.
fn bracketed(id: &str) -> String {
    format!("<{}>", id.trim().trim_matches(|c| c == '<' || c == '>'))
}

/// Builds the RFC 5322 message for an outgoing mail. The identity must already
/// have been resolved from the sending account's settings.
pub fn build_message_with_identity(
    account: &Account,
    outgoing: &OutgoingMessage,
    files: &[FileAttachment],
    identity: Option<&Identity>,
) -> AppResult<Message> {
    build_inner(account, outgoing, files, identity, false)
}

/// Formats an unsent draft for the server's Drafts folder. Unlike a message to
/// send it may have no recipients and keeps Bcc; the identity is recorded in an
/// `X-Mindy-Identity` header so resuming the draft can select it again.
pub fn build_draft(
    account: &Account,
    outgoing: &OutgoingMessage,
    files: &[FileAttachment],
    identity: Option<&Identity>,
) -> AppResult<Vec<u8>> {
    let mut raw = Vec::new();
    if let Some(identity) = identity {
        raw.extend_from_slice(format!("{IDENTITY_HEADER}: {}\r\n", identity.id).as_bytes());
    }
    raw.extend(build_inner(account, outgoing, files, identity, true)?.formatted());
    Ok(raw)
}

pub const IDENTITY_HEADER: &str = "X-Mindy-Identity";

fn build_inner(
    account: &Account,
    outgoing: &OutgoingMessage,
    files: &[FileAttachment],
    identity: Option<&Identity>,
    draft: bool,
) -> AppResult<Message> {
    if outgoing.account_id != account.id
        || outgoing.identity_id.as_deref() != identity.map(|i| i.id.as_str())
    {
        return Err(AppError::NotFound(not_found::IDENTITY));
    }
    if let Some(identity) = identity {
        identities::validate(identity)?;
    }
    let body = prepare_body(outgoing, draft);
    enforce_size_limit(files.iter().map(|f| f.bytes.len()).sum::<usize>() + body.inline_bytes())?;
    let from_address: lettre::Address = account.email.trim().parse().map_err(|_| {
        AppError::rejected(
            invalid::SENDER_INVALID,
            format!("Invalid sender address: {}", account.email),
        )
    })?;
    let (name, sender) = match identity {
        Some(identity) => (
            identity.display_name.trim(),
            identity.email.parse::<lettre::Address>().map_err(|_| {
                AppError::rejected(invalid::IDENTITY_ADDRESS, "Invalid identity sender address")
            })?,
        ),
        None => (account.display_name.trim(), from_address.clone()),
    };
    let from = Mailbox::new((!name.is_empty()).then(|| name.to_string()), sender);

    let to = parse_recipients(&outgoing.to)?;
    let cc = parse_recipients(&outgoing.cc)?;
    let bcc = parse_recipients(&outgoing.bcc)?;
    if !draft && to.is_empty() && cc.is_empty() && bcc.is_empty() {
        return Err(AppError::rejected(
            invalid::RECIPIENT_REQUIRED,
            "Add at least one recipient",
        ));
    }

    let mut builder = Message::builder()
        .from(from)
        .subject(outgoing.subject.clone())
        // Use the sender's domain instead of the computer's host name.
        .message_id(Some(format!(
            "<{}@{}>",
            uuid::Uuid::new_v4().simple(),
            from_address.domain()
        )));
    if draft {
        // Never sent: the envelope only satisfies the builder when there are no recipients.
        let envelope =
            lettre::address::Envelope::new(Some(from_address.clone()), vec![from_address.clone()])
                .map_err(|e| AppError::Invalid(e.to_string()))?;
        builder = builder.envelope(envelope).keep_bcc();
    } else if identity.is_some() {
        // The account remains the SMTP envelope sender, even when From is an alias.
        let recipients = to
            .iter()
            .chain(&cc)
            .chain(&bcc)
            .map(|mailbox| mailbox.email.clone())
            .collect();
        let envelope = lettre::address::Envelope::new(Some(from_address.clone()), recipients)
            .map_err(|e| AppError::Invalid(e.to_string()))?;
        builder = builder.envelope(envelope);
    }
    if let Some(reply) = identity.and_then(|i| i.reply_to.as_deref()) {
        let address = reply.parse::<lettre::Address>().map_err(|_| {
            AppError::rejected(
                invalid::IDENTITY_REPLY_TO,
                "Invalid identity reply-to address",
            )
        })?;
        builder = builder.reply_to(Mailbox::new(None, address));
    }
    for mailbox in to {
        builder = builder.to(mailbox);
    }
    for mailbox in cc {
        builder = builder.cc(mailbox);
    }
    for mailbox in bcc {
        builder = builder.bcc(mailbox);
    }
    if let Some(id) = outgoing
        .in_reply_to
        .as_deref()
        .filter(|id| !id.trim().is_empty())
    {
        builder = builder.in_reply_to(bracketed(id));
    }
    let references: Vec<String> = outgoing
        .references
        .iter()
        .filter(|id| !id.trim().is_empty())
        .map(|id| bracketed(id))
        .collect();
    if !references.is_empty() {
        builder = builder.references(references.join(" "));
    }
    match build_body(body, files) {
        Body::Single(part) => builder.singlepart(part),
        Body::Multi(parts) => builder.multipart(parts),
    }
    .map_err(|e| AppError::Invalid(e.to_string()))
}

enum Body {
    Single(SinglePart),
    Multi(MultiPart),
}

fn content_type(raw: &str) -> ContentType {
    ContentType::parse(raw)
        .unwrap_or_else(|_| ContentType::parse("application/octet-stream").expect("valid type"))
}

fn image_extension(content_type: &str) -> &str {
    match content_type {
        "image/jpeg" => "jpg",
        other => other
            .strip_prefix("image/")
            .filter(|e| !e.is_empty())
            .unwrap_or("bin"),
    }
}

enum PreparedBody {
    Plain(String),
    Html {
        text: String,
        html: String,
        images: Vec<InlineImage>,
    },
}

impl PreparedBody {
    fn inline_bytes(&self) -> usize {
        match self {
            Self::Plain(_) => 0,
            Self::Html { images, .. } => images.iter().map(|i| i.bytes.len()).sum(),
        }
    }
}

fn prepare_body(outgoing: &OutgoingMessage, draft: bool) -> PreparedBody {
    let html = outgoing
        .html
        .as_deref()
        .map(str::trim)
        .filter(|h| !h.is_empty());
    match html {
        None => PreparedBody::Plain(outgoing.body.clone()),
        Some(html) => {
            let clean = if draft {
                sanitize_draft_body_html(html)
            } else {
                sanitize_signature_html(html)
            };
            let text = html_to_text(&clean);
            let (clean, images) = extract_inline_images(&clean);
            PreparedBody::Html {
                text,
                html: clean,
                images,
            }
        }
    }
}

/// Builds the MIME tree. With HTML it is
/// `mixed(alternative(text, related(html, images)), files...)`, where each
/// wrapper exists only when it has something to wrap. Gmail, Outlook, Apple
/// Mail and Thunderbird all render this shape (it is what Apple Mail writes
/// itself); every inline image has `Content-ID: <cid>`, `Content-Disposition:
/// inline; filename="imageN.ext"` and base64 encoding.
fn build_body(body: PreparedBody, files: &[FileAttachment]) -> Body {
    let main = match body {
        PreparedBody::Plain(text) => Body::Single(SinglePart::plain(text)),
        PreparedBody::Html { text, html, images } => {
            let html_part = SinglePart::html(html);
            let alternative = MultiPart::alternative().singlepart(SinglePart::plain(text));
            Body::Multi(if images.is_empty() {
                alternative.singlepart(html_part)
            } else {
                let related = images.into_iter().enumerate().fold(
                    MultiPart::related().singlepart(html_part),
                    |related, (index, image)| {
                        // A file name helps clients that list or save inline images.
                        let name = format!(
                            "image{}.{}",
                            index + 1,
                            image_extension(&image.content_type)
                        );
                        related.singlepart(
                            Attachment::new_inline_with_name(image.cid, name)
                                .body(image.bytes, content_type(&image.content_type)),
                        )
                    },
                );
                alternative.multipart(related)
            })
        }
    };
    if files.is_empty() {
        return main;
    }
    let mixed = match main {
        Body::Single(part) => MultiPart::mixed().singlepart(part),
        Body::Multi(parts) => MultiPart::mixed().multipart(parts),
    };
    Body::Multi(files.iter().fold(mixed, |mixed, file| {
        mixed.singlepart(
            Attachment::new(file.name.clone())
                .body(file.bytes.clone(), content_type(&file.content_type)),
        )
    }))
}

/// The SMTP transport of an account. TLS is always required: either from the
/// first byte or by upgrading with STARTTLS (a failed upgrade is an error).
fn transport(
    account: &Account,
    credential: &Credential,
) -> AppResult<AsyncSmtpTransport<Tokio1Executor>> {
    let host = account.smtp.host.trim();
    let builder = match account.smtp.security {
        Security::Tls => AsyncSmtpTransport::<Tokio1Executor>::relay(host),
        Security::StartTls => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host),
    }
    .map_err(smtp_error)?;
    let (secret, mechanisms) = match credential {
        Credential::Password(password) => {
            (password.clone(), vec![Mechanism::Plain, Mechanism::Login])
        }
        Credential::Bearer(token) => (token.clone(), vec![Mechanism::Xoauth2]),
    };
    let login = Credentials::new(account.username.clone(), secret);
    Ok(builder
        .port(account.smtp.port)
        .credentials(login)
        .authentication(mechanisms)
        .timeout(Some(Duration::from_secs(30)))
        .build())
}

/// Connects to the account's SMTP server and signs in, without sending
/// anything. Used to check edited server settings before they are saved.
pub async fn test_connection(account: &Account, credential: &Credential) -> AppResult<()> {
    match transport(account, credential)?.test_connection().await {
        Ok(true) => Ok(()),
        Ok(false) => Err(AppError::Smtp(
            "The SMTP server did not accept the connection".into(),
        )),
        Err(e) => Err(smtp_error(e)),
    }
}

/// Returns true when an SMTP rejection indicates that SMTP AUTH is disabled
/// for the tenant or mailbox (Exchange Online `535 5.7.139`).
fn is_smtp_auth_disabled(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("5.7.139") || lower.contains("smtpclientauthentication is disabled")
}

/// Maps a lettre error to the typed errors the rest of Mindy speaks, from its
/// structure (reply code, the `io::ErrorKind` underneath) and never from its
/// text: a timeout is `Timeout`, a rejected login `Auth`, a connection that
/// failed or broke `Network` with its cause (so the host guard backs off), and
/// any other server answer `Smtp` (a refusal).
fn classify_smtp_error(
    is_timeout: bool,
    status: Option<u16>,
    is_tls: bool,
    is_transport_shutdown: bool,
    io_kind: Option<std::io::ErrorKind>,
    is_response_or_client: bool,
    message: String,
) -> AppError {
    if is_timeout {
        return AppError::Timeout;
    }
    if let Some(code) = status {
        // 530 auth required, 534 mechanism too weak, 535 bad credentials, 538 encryption required.
        // 454 is a temporary auth failure and stays a transient Smtp error so it never pauses the account.
        return if matches!(code, 530 | 534 | 535 | 538) {
            if code == 535 && is_smtp_auth_disabled(&message) {
                AppError::sign_in(crate::error::sign_in::AUTH_DISABLED, message)
            } else {
                AppError::Auth(message)
            }
        } else {
            AppError::Smtp(message)
        };
    }
    if is_tls {
        return AppError::network(NetCause::Tls, message);
    }
    if is_transport_shutdown {
        return AppError::network(NetCause::Reset, message);
    }
    match io_kind {
        Some(kind) => AppError::network(NetCause::of_io(kind), message),
        None if is_response_or_client => AppError::Smtp(message),
        None => AppError::network(NetCause::Other, message),
    }
}

fn smtp_error(error: lettre::transport::smtp::Error) -> AppError {
    use std::error::Error as _;
    let is_rustls = std::iter::successors(error.source(), |source| (*source).source()).any(|s| {
        s.downcast_ref::<rustls::Error>().is_some()
            || s.downcast_ref::<std::io::Error>()
                .and_then(std::io::Error::get_ref)
                .is_some_and(|inner| inner.downcast_ref::<rustls::Error>().is_some())
    });
    let io_kind = std::iter::successors(error.source(), |source| (*source).source())
        .find_map(|source| source.downcast_ref::<std::io::Error>())
        .map(std::io::Error::kind);
    classify_smtp_error(
        error.is_timeout(),
        error.status().map(u16::from),
        error.is_tls() || is_rustls,
        error.is_transport_shutdown(),
        io_kind,
        error.is_response() || error.is_client(),
        error.to_string(),
    )
}

/// Sends a pre-built RFC 5322 message over the account's SMTP transport and
/// returns its formatted bytes so the caller can store a copy in Sent.
pub async fn send_built_message(
    account: &Account,
    credential: &Credential,
    message: Message,
) -> AppResult<Vec<u8>> {
    let formatted = message.formatted();
    let transport = transport(account, credential)?;
    transport.send(message).await.map_err(smtp_error)?;
    Ok(formatted)
}

/// Sends a message and returns its formatted bytes, so the caller can store
/// a copy in the Sent folder.
pub async fn send(
    account: &Account,
    credential: &Credential,
    outgoing: &OutgoingMessage,
    files: &[FileAttachment],
    identity: Option<&Identity>,
) -> AppResult<Vec<u8>> {
    let message = build_message_with_identity(account, outgoing, files, identity)?;
    send_built_message(account, credential, message).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use mail_parser::MimeHeaders;

    fn build_message(
        account: &Account,
        outgoing: &OutgoingMessage,
        files: &[FileAttachment],
    ) -> AppResult<Message> {
        build_message_with_identity(account, outgoing, files, None)
    }

    fn account() -> Account {
        let mut a = crate::test_support::fixtures::account("a1", "ana@example.com");
        a.display_name = "Ana Pérez".into();
        a
    }

    fn outgoing() -> OutgoingMessage {
        OutgoingMessage {
            account_id: "a1".into(),
            identity_id: None,
            to: vec![
                "bob@example.com".into(),
                "\"Carol, C.\" <carol@example.com>".into(),
            ],
            cc: vec!["Dan <dan@example.com>".into()],
            bcc: vec!["eve@example.com".into()],
            subject: "Hola".into(),
            body: "Line one\nLínea dos".into(),
            html: None,
            in_reply_to: None,
            references: vec![],
            attachments: vec![],
            forward_attachments: None,
            draft: None,
            source: None,
        }
    }

    fn formatted(message: &Message) -> String {
        String::from_utf8(message.formatted()).unwrap()
    }

    #[test]
    fn builds_headers_and_plain_text_body() {
        let message = build_message(&account(), &outgoing(), &[]).unwrap();
        let raw = formatted(&message);
        assert!(raw.contains("From: =?utf-8?b?"), "{raw}");
        assert!(raw.contains("<ana@example.com>"));
        // The quoted display name "Carol, C." is written as an encoded word.
        assert!(
            raw.contains("To: bob@example.com, =?utf-8?b?Q2Fyb2wsIEMu?= <carol@example.com>"),
            "{raw}"
        );
        assert!(raw.contains("Cc: Dan <dan@example.com>"));
        assert!(
            !raw.contains("eve@example.com"),
            "Bcc must not appear in headers"
        );
        assert!(raw.contains("Subject: Hola"));
        assert!(raw.contains("Content-Type: text/plain; charset=utf-8"));
        assert!(raw.contains("Message-ID: <"));
        assert!(raw.contains("@example.com>"));
        assert!(!raw.contains("In-Reply-To"));
        assert!(!raw.contains("Reply-To:"));

        let envelope: Vec<String> = message
            .envelope()
            .to()
            .iter()
            .map(|a| a.to_string())
            .collect();
        assert_eq!(
            envelope,
            [
                "bob@example.com",
                "carol@example.com",
                "dan@example.com",
                "eve@example.com"
            ]
        );
        assert_eq!(
            message.envelope().from().unwrap().to_string(),
            "ana@example.com"
        );
    }

    #[test]
    fn alias_changes_headers_but_not_account_envelope_or_message_domain() {
        let account = account();
        let mut outgoing = outgoing();
        outgoing.identity_id = Some("alias".into());
        let identity = Identity {
            id: "alias".into(),
            display_name: "Work".into(),
            email: "alias@other.test".into(),
            reply_to: Some("reply@other.test".into()),
        };
        let message =
            build_message_with_identity(&account, &outgoing, &[], Some(&identity)).unwrap();
        let raw = formatted(&message);
        assert!(raw.contains("From: Work <alias@other.test>"), "{raw}");
        assert!(raw.contains("Reply-To: reply@other.test"), "{raw}");
        assert!(raw.contains("@example.com>"), "{raw}");
        assert!(!raw.contains("eve@example.com"));
        assert_eq!(
            message.envelope().from().unwrap().to_string(),
            account.email
        );
        let recipients: Vec<_> = message
            .envelope()
            .to()
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(
            recipients,
            [
                "bob@example.com",
                "carol@example.com",
                "dan@example.com",
                "eve@example.com"
            ]
        );
        assert_eq!(account.smtp.host, "smtp.example.com");
        assert_eq!(account.username, "ana@example.com");
        let mut without_reply = identity.clone();
        without_reply.reply_to = None;
        let raw = formatted(
            &build_message_with_identity(&account, &outgoing, &[], Some(&without_reply)).unwrap(),
        );
        assert!(!raw.contains("Reply-To:"), "{raw}");

        let mut invalid = identity.clone();
        invalid.reply_to = Some("reply@other.test\r\nX-Evil: yes".into());
        assert!(build_message_with_identity(&account, &outgoing, &[], Some(&invalid)).is_err());
        assert!(build_message_with_identity(&account, &outgoing, &[], None).is_err());
        outgoing.account_id = "other".into();
        assert!(build_message_with_identity(&account, &outgoing, &[], Some(&identity)).is_err());
    }

    #[test]
    fn reply_headers_use_angle_brackets() {
        let mut reply = outgoing();
        reply.in_reply_to = Some("m1@example.com".into());
        reply.references = vec!["m0@example.com".into(), "<m1@example.com>".into()];
        let raw = formatted(&build_message(&account(), &reply, &[]).unwrap());
        assert!(raw.contains("In-Reply-To: <m1@example.com>"), "{raw}");
        assert!(
            raw.contains("References: <m0@example.com> <m1@example.com>"),
            "{raw}"
        );
    }

    #[test]
    fn invalid_recipient_is_rejected() {
        let mut bad = outgoing();
        bad.to = vec!["not an address".into()];
        let err = build_message(&account(), &bad, &[]).unwrap_err();
        assert!(
            matches!(
                err,
                AppError::Rejected {
                    code: invalid::RECIPIENT_INVALID,
                    ..
                }
            ),
            "{err}"
        );
    }

    #[test]
    fn message_without_recipients_is_rejected() {
        let mut none = outgoing();
        none.to = vec![" ".into()];
        none.cc.clear();
        none.bcc.clear();
        let err = build_message(&account(), &none, &[]).unwrap_err();
        assert!(
            matches!(
                err,
                AppError::Rejected {
                    code: invalid::RECIPIENT_REQUIRED,
                    ..
                }
            ),
            "{err}"
        );
    }

    fn html_outgoing(html: &str) -> OutgoingMessage {
        let mut message = outgoing();
        message.body = String::new();
        message.html = Some(html.into());
        message
    }

    fn pdf() -> FileAttachment {
        FileAttachment {
            name: "report.pdf".into(),
            content_type: "application/pdf".into(),
            bytes: b"%PDF-1.4 fake".to_vec(),
        }
    }

    /// Position of the first occurrence of each content type, to compare nesting order.
    fn at(raw: &str, content_type: &str) -> usize {
        raw.find(&format!("Content-Type: {content_type}"))
            .unwrap_or_else(|| panic!("missing {content_type} in {raw}"))
    }

    #[test]
    fn html_body_is_sent_as_alternative_with_derived_text() {
        let message = build_message(
            &account(),
            &html_outgoing("<p>Hola <b>Ana</b></p><p>Chau</p>"),
            &[],
        )
        .unwrap();
        let raw = formatted(&message);
        assert!(
            at(&raw, "multipart/alternative") < at(&raw, "text/plain"),
            "{raw}"
        );
        assert!(
            at(&raw, "text/plain") < at(&raw, "text/html"),
            "plain comes before html: {raw}"
        );
        assert!(
            !raw.contains("multipart/mixed") && !raw.contains("multipart/related"),
            "{raw}"
        );

        let parsed = mail_parser::MessageParser::default()
            .parse(raw.as_bytes())
            .unwrap();
        assert_eq!(
            parsed.body_text(0).unwrap().trim().replace("\r\n", "\n"),
            "Hola Ana\n\nChau"
        );
        let html = parsed.body_html(0).unwrap();
        assert!(html.contains("<b>Ana</b>"), "{html}");
        assert_eq!(parsed.attachments().count(), 0);
    }

    #[test]
    fn data_images_are_sent_as_inline_related_parts() {
        let html = r#"<p>Hi</p><img src="data:image/png;base64,AAEC" alt="logo">"#;
        let raw = formatted(&build_message(&account(), &html_outgoing(html), &[]).unwrap());
        assert!(
            at(&raw, "multipart/alternative") < at(&raw, "multipart/related"),
            "{raw}"
        );
        assert!(
            at(&raw, "multipart/related") < at(&raw, "text/html"),
            "{raw}"
        );
        assert!(at(&raw, "text/html") < at(&raw, "image/png"), "{raw}");
        assert!(!raw.contains("multipart/mixed"), "{raw}");
        assert!(raw.contains("Content-Disposition: inline"), "{raw}");

        let parsed = mail_parser::MessageParser::default()
            .parse(raw.as_bytes())
            .unwrap();
        let body = parsed.body_html(0).unwrap().into_owned();
        assert!(!body.contains("data:"), "{body}");
        let cid = body
            .split("cid:")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .to_string();
        let image = parsed.attachments().next().expect("inline image part");
        assert_eq!(image.contents(), &[0u8, 1, 2]);
        assert_eq!(
            image
                .content_id()
                .unwrap()
                .trim_matches(|c| c == '<' || c == '>'),
            cid
        );
    }

    #[test]
    fn attachments_are_wrapped_in_mixed_with_name_and_type() {
        let raw = formatted(
            &build_message(&account(), &html_outgoing("<p>See file</p>"), &[pdf()]).unwrap(),
        );
        assert!(
            at(&raw, "multipart/mixed") < at(&raw, "multipart/alternative"),
            "{raw}"
        );
        assert!(
            at(&raw, "multipart/alternative") < at(&raw, "application/pdf"),
            "{raw}"
        );
        assert!(raw.contains("Content-Disposition: attachment"), "{raw}");

        let parsed = mail_parser::MessageParser::default()
            .parse(raw.as_bytes())
            .unwrap();
        let part = parsed.attachments().next().unwrap();
        assert_eq!(part.attachment_name(), Some("report.pdf"));
        assert_eq!(part.contents(), b"%PDF-1.4 fake");
        assert_eq!(parsed.attachments().count(), 1);
    }

    #[test]
    fn html_inline_image_and_attachment_nest_mixed_alternative_related() {
        let html = r#"<p>Hi</p><img src="data:image/png;base64,AAEC">"#;
        let raw = formatted(&build_message(&account(), &html_outgoing(html), &[pdf()]).unwrap());
        let (mixed, alt, related) = (
            at(&raw, "multipart/mixed"),
            at(&raw, "multipart/alternative"),
            at(&raw, "multipart/related"),
        );
        assert!(mixed < alt && alt < related, "{raw}");
        assert!(
            related < at(&raw, "image/png") && at(&raw, "image/png") < at(&raw, "application/pdf"),
            "{raw}"
        );
        let parsed = mail_parser::MessageParser::default()
            .parse(raw.as_bytes())
            .unwrap();
        assert_eq!(parsed.attachments().count(), 2);
    }

    #[test]
    fn plain_text_with_attachment_is_mixed() {
        let raw = formatted(&build_message(&account(), &outgoing(), &[pdf()]).unwrap());
        assert!(
            at(&raw, "multipart/mixed") < at(&raw, "text/plain"),
            "{raw}"
        );
        assert!(
            !raw.contains("multipart/alternative") && !raw.contains("text/html"),
            "{raw}"
        );
        assert!(
            at(&raw, "text/plain") < at(&raw, "application/pdf"),
            "{raw}"
        );
    }

    #[test]
    fn blank_html_falls_back_to_the_plain_body() {
        let mut message = outgoing();
        message.html = Some("  ".into());
        let raw = formatted(&build_message(&account(), &message, &[]).unwrap());
        assert!(
            raw.contains("Content-Type: text/plain; charset=utf-8"),
            "{raw}"
        );
        assert!(!raw.contains("multipart"), "{raw}");
    }

    #[test]
    fn outgoing_html_is_sanitized() {
        let html = r#"<p onclick="x()">Hi</p><script>alert(1)</script>"#;
        let raw = formatted(&build_message(&account(), &html_outgoing(html), &[]).unwrap());
        let parsed = mail_parser::MessageParser::default()
            .parse(raw.as_bytes())
            .unwrap();
        let body = parsed.body_html(0).unwrap();
        assert!(body.contains("Hi"));
        assert!(
            !body.contains("script") && !body.contains("onclick"),
            "{body}"
        );
    }

    #[test]
    fn oversized_attachments_are_refused() {
        let big = FileAttachment {
            name: "big.bin".into(),
            content_type: "application/octet-stream".into(),
            bytes: vec![0; 26 * 1024 * 1024],
        };
        let err = build_message(&account(), &outgoing(), &[big]).unwrap_err();
        assert_eq!(
            err.to_string(),
            "Attachments total 26.0 MB; the limit is 25 MB"
        );
    }

    /// Splits a raw message into (headers, body) of each leaf part, depth first.
    fn leaf_parts(raw: &str) -> Vec<(String, String)> {
        let parsed = mail_parser::MessageParser::default()
            .parse(raw.as_bytes())
            .unwrap();
        parsed
            .parts
            .iter()
            .filter(|p| !matches!(p.body, mail_parser::PartType::Multipart(_)))
            .map(|p| {
                let headers = raw[p.offset_header as usize..p.offset_body as usize].to_string();
                (
                    headers,
                    raw[p.offset_body as usize..p.offset_end as usize].to_string(),
                )
            })
            .collect()
    }

    fn signature_html() -> String {
        // One logo used twice and a second image; both are stored as data URIs.
        r#"<p>Hola</p><p>--<br>Ana</p><a href="https://acme.example/"><img src="data:image/png;base64,AAEC" alt="Acme" width="6" height="4"></a><img src="data:image/jpeg;base64,/9j/AAEC" alt="Seal"><img src="data:image/png;base64,AAEC" alt="Acme again">"#.to_string()
    }

    fn assert_signature_mime(raw: &str, with_files: bool) {
        let parsed = mail_parser::MessageParser::default()
            .parse(raw.as_bytes())
            .unwrap();
        // Tree: [mixed >] alternative > (text/plain, related > (text/html, images...)).
        let (mixed, alt, related) = (
            raw.find("multipart/mixed"),
            at(raw, "multipart/alternative"),
            at(raw, "multipart/related"),
        );
        assert_eq!(mixed.is_some(), with_files, "{raw}");
        if let Some(mixed) = mixed {
            assert!(mixed < alt, "{raw}");
        }
        assert!(
            alt < at(raw, "text/plain")
                && at(raw, "text/plain") < related
                && related < at(raw, "text/html"),
            "{raw}"
        );

        let html = parsed.body_html(0).unwrap().into_owned();
        assert!(!html.contains("data:"), "{html}");
        assert!(
            html.contains(r#"href="https://acme.example/""#) && html.contains(r#"alt="Acme""#),
            "{html}"
        );
        let referenced: Vec<String> = html
            .split("cid:")
            .skip(1)
            .map(|r| r.split('"').next().unwrap().to_string())
            .collect();
        assert_eq!(referenced.len(), 3, "{html}");
        assert_eq!(
            referenced[0], referenced[2],
            "the same image shares one part"
        );

        let images: Vec<_> = leaf_parts(raw)
            .into_iter()
            .filter(|(h, _)| h.contains("Content-Disposition: inline"))
            .collect();
        assert_eq!(images.len(), 2, "one part per distinct image: {raw}");
        let mut ids = Vec::new();
        for (i, (headers, _)) in images.iter().enumerate() {
            let id = headers
                .lines()
                .find_map(|l| l.strip_prefix("Content-ID: "))
                .unwrap()
                .trim()
                .to_string();
            assert!(id.starts_with('<') && id.ends_with('>'), "{headers}");
            ids.push(id[1..id.len() - 1].to_string());
            let ext = if i == 0 { "png" } else { "jpg" };
            assert!(
                headers.contains(&format!("filename=\"image{}.{ext}\"", i + 1)),
                "{headers}"
            );
            assert!(
                headers.contains(&format!(
                    "Content-Type: image/{}",
                    if i == 0 { "png" } else { "jpeg" }
                )),
                "{headers}"
            );
            assert!(
                headers.contains("Content-Transfer-Encoding: base64"),
                "{headers}"
            );
        }
        assert_eq!(ids[0], referenced[0]);
        assert_eq!(ids[1], referenced[1]);
        assert_eq!(with_files, raw.contains("filename=\"report.pdf\""), "{raw}");
        assert_eq!(parsed.attachments().count(), 2 + usize::from(with_files));
    }

    #[test]
    fn signature_images_form_the_expected_mime_tree_without_attachments() {
        let raw =
            formatted(&build_message(&account(), &html_outgoing(&signature_html()), &[]).unwrap());
        assert_signature_mime(&raw, false);
    }

    #[test]
    fn signature_images_form_the_expected_mime_tree_with_attachments() {
        let raw = formatted(
            &build_message(&account(), &html_outgoing(&signature_html()), &[pdf()]).unwrap(),
        );
        assert_signature_mime(&raw, true);
        assert!(
            at(&raw, "multipart/related") < at(&raw, "application/pdf"),
            "{raw}"
        );
        assert!(
            raw.contains("Content-Disposition: attachment; filename=\"report.pdf\""),
            "{raw}"
        );
    }

    #[test]
    fn signatures_without_images_keep_the_simple_tree() {
        let raw = formatted(
            &build_message(
                &account(),
                &html_outgoing("<p>Hola</p><p>--<br>Ana</p>"),
                &[],
            )
            .unwrap(),
        );
        assert!(
            !raw.contains("multipart/related") && !raw.contains("Content-ID"),
            "{raw}"
        );
        assert!(
            at(&raw, "multipart/alternative") < at(&raw, "text/plain"),
            "{raw}"
        );
    }

    #[tokio::test]
    async fn smtp_error_maps_auth_refusals_timeout_eof_refused_and_tls() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        use tokio::net::TcpListener;

        async fn run_against(greeting: &'static str, auth_reply: Option<&'static str>) -> AppError {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            tokio::spawn(async move {
                let Ok((socket, _)) = listener.accept().await else {
                    return;
                };
                let (r, mut w) = socket.into_split();
                let mut r = BufReader::new(r);
                let _ = w.write_all(greeting.as_bytes()).await;
                if let Some(reply) = auth_reply {
                    let mut line = String::new();
                    while r.read_line(&mut line).await.unwrap_or(0) > 0 {
                        let cmd = line.trim().to_ascii_uppercase();
                        if cmd.starts_with("EHLO") || cmd.starts_with("HELO") {
                            let _ = w.write_all(b"250-localhost\r\n250 AUTH PLAIN\r\n").await;
                        } else if cmd.starts_with("AUTH") {
                            let _ = w.write_all(reply.as_bytes()).await;
                            break;
                        }
                        line.clear();
                    }
                }
            });
            let transport = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous("127.0.0.1")
                .port(port)
                .credentials(Credentials::new("ana".into(), "pw".into()))
                .authentication(vec![Mechanism::Plain])
                .timeout(Some(Duration::from_secs(2)))
                .build::<Tokio1Executor>();
            smtp_error(transport.test_connection().await.unwrap_err())
        }

        // Auth-related SMTP status codes map to AppError::Auth.
        for reply in [
            "530 5.7.0 Authentication required\r\n",
            "534 5.7.9 Mechanism too weak\r\n",
            "535 5.7.8 Bad credentials\r\n",
            "538 5.7.11 Encryption required\r\n",
        ] {
            let err = run_against("220 localhost ESMTP\r\n", Some(reply)).await;
            assert!(
                matches!(err, AppError::Auth(_)),
                "expected Auth for {reply:?}, got {err:?}"
            );
        }

        // Exchange Online 535 5.7.139 / SmtpClientAuthentication disabled maps to sign_in::AUTH_DISABLED.
        for reply in [
            "535 5.7.139 Authentication unsuccessful, SmtpClientAuthentication is disabled for the Tenant.\r\n",
            "535 5.7.3 Authentication unsuccessful [SmtpClientAuthentication is disabled for the Mailbox]\r\n",
        ] {
            let err = run_against("220 localhost ESMTP\r\n", Some(reply)).await;
            assert_eq!(err.kind(), crate::error::ErrorKind::Auth);
            assert_eq!(
                err.detail().as_deref(),
                Some(crate::error::sign_in::AUTH_DISABLED)
            );
        }

        // Transient SMTP 454 maps to AppError::Smtp (not Auth).
        let err_454 = run_against(
            "220 localhost ESMTP\r\n",
            Some("454 4.7.0 Temporary auth failure\r\n"),
        )
        .await;
        assert!(
            matches!(err_454, AppError::Smtp(_)),
            "expected Smtp for 454, got {err_454:?}"
        );

        // Non-auth SMTP status codes map to AppError::Smtp.
        for greeting in [
            "421 4.7.0 Service unavailable\r\n",
            "550 5.1.1 Access denied\r\n",
        ] {
            let err = run_against(greeting, None).await;
            assert!(
                matches!(err, AppError::Smtp(_)),
                "expected Smtp for {greeting:?}, got {err:?}"
            );
        }

        // Timeout and transport-shutdown flags map deterministically to Timeout and Network(Reset)
        // (lettre's async transport only applies `.timeout()` to TCP connect, which completes
        // synchronously on loopback, so these two branches are verified directly on the classifier).
        assert!(matches!(
            classify_smtp_error(true, None, false, false, None, false, "timed out".into()),
            AppError::Timeout
        ));
        assert!(matches!(
            classify_smtp_error(false, None, false, true, None, false, "shutdown".into()),
            AppError::Network(ref n) if n.cause == NetCause::Reset
        ));

        // Clean EOF before any greeting -> lettre incomplete response -> AppError::Smtp.
        let eof_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let eof_port = eof_listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let _ = eof_listener.accept().await;
        });
        let eof_err = smtp_error(
            AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous("127.0.0.1")
                .port(eof_port)
                .timeout(Some(Duration::from_secs(2)))
                .build::<Tokio1Executor>()
                .test_connection()
                .await
                .unwrap_err(),
        );
        assert!(
            matches!(eof_err, AppError::Smtp(_)),
            "expected Smtp on incomplete response EOF, got {eof_err:?}"
        );

        // TCP RST (SO_LINGER = 0) -> io::Error ConnectionReset/Aborted -> AppError::Network.
        let rst_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let rst_port = rst_listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            if let Ok((stream, _)) = rst_listener.accept().await {
                let _ = socket2::SockRef::from(&stream).set_linger(Some(Duration::ZERO));
                drop(stream);
            }
        });
        let rst_err = smtp_error(
            AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous("127.0.0.1")
                .port(rst_port)
                .timeout(Some(Duration::from_secs(2)))
                .build::<Tokio1Executor>()
                .test_connection()
                .await
                .unwrap_err(),
        );
        assert!(
            matches!(
                rst_err,
                AppError::Network(ref n) if matches!(n.cause, NetCause::Reset | NetCause::Refused)
            ),
            "expected Network(Reset|Refused) on TCP RST, got {rst_err:?}"
        );

        // Closed port -> AppError::Network(Refused). Windows retries loopback SYN for ~2s before WSAECONNREFUSED.
        let closed_port = {
            let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
            l.local_addr().unwrap().port()
        };
        let refused_err = smtp_error(
            AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous("127.0.0.1")
                .port(closed_port)
                .timeout(Some(Duration::from_secs(10)))
                .build::<Tokio1Executor>()
                .test_connection()
                .await
                .unwrap_err(),
        );
        assert!(
            matches!(refused_err, AppError::Network(ref n) if n.cause == NetCause::Refused),
            "expected Network(Refused), got {refused_err:?}"
        );

        // Plaintext bytes sent to a TLS relay -> AppError::Network(Tls).
        // Read the ClientHello first so Windows does not send TCP RST on drop with unread bytes.
        let bad_tls = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let bad_tls_port = bad_tls.local_addr().unwrap().port();
        tokio::spawn(async move {
            if let Ok((mut s, _)) = bad_tls.accept().await {
                let mut buf = [0u8; 512];
                let _ = tokio::io::AsyncReadExt::read(&mut s, &mut buf).await;
                let _ = s.write_all(b"220 not-tls-plaintext\r\n").await;
                let _ = s.shutdown().await;
            }
        });
        let tls_err = smtp_error(
            AsyncSmtpTransport::<Tokio1Executor>::relay("127.0.0.1")
                .unwrap()
                .port(bad_tls_port)
                .timeout(Some(Duration::from_secs(2)))
                .build::<Tokio1Executor>()
                .test_connection()
                .await
                .unwrap_err(),
        );
        assert!(
            matches!(tls_err, AppError::Network(ref n) if n.cause == NetCause::Tls),
            "expected Network(Tls), got {tls_err:?}"
        );
    }

    #[tokio::test]
    async fn microsoft_smtp_xoauth2_sends_sasl_bearer_and_supports_starttls_587() {
        use base64::Engine;
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
        use tokio::net::TcpListener;

        crate::install_tls_provider();

        // 1. Production transport builder accepts Outlook.com STARTTLS on port 587 with Bearer.
        let mut ms_account = crate::test_support::fixtures::account("ms1", "ana@outlook.com");
        ms_account.auth = crate::model::AuthMethod::MicrosoftOauth;
        ms_account.smtp = crate::model::ServerConfig {
            host: "smtp-mail.outlook.com".into(),
            port: 587,
            security: Security::StartTls,
        };
        assert!(transport(&ms_account, &Credential::Bearer("ms-token-123".into())).is_ok());

        // 2. Wire-level XOAUTH2 transcript against a loopback SMTP server.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (socket, _) = listener.accept().await.unwrap();
            let (read, mut write) = socket.into_split();
            let mut reader = BufReader::new(read);
            write
                .write_all(b"220 smtp-mail.outlook.com ESMTP\r\n")
                .await
                .unwrap();

            let mut ehlo = String::new();
            reader.read_line(&mut ehlo).await.unwrap();
            assert!(ehlo.starts_with("EHLO "), "{ehlo}");
            write
                .write_all(b"250-smtp-mail.outlook.com\r\n250 AUTH XOAUTH2\r\n")
                .await
                .unwrap();

            let mut auth_line = String::new();
            reader.read_line(&mut auth_line).await.unwrap();
            let encoded = auth_line
                .trim_end()
                .strip_prefix("AUTH XOAUTH2 ")
                .expect("expected AUTH XOAUTH2 initial response");
            let decoded = base64::engine::general_purpose::STANDARD
                .decode(encoded)
                .unwrap();
            assert_eq!(
                String::from_utf8(decoded).unwrap(),
                "user=ana@outlook.com\x01auth=Bearer ms-token-123\x01\x01"
            );
            write
                .write_all(b"235 2.7.0 Authentication successful\r\n")
                .await
                .unwrap();

            let mut line = String::new();
            while reader.read_line(&mut line).await.unwrap_or(0) > 0 {
                if line.starts_with("NOOP") {
                    write.write_all(b"250 OK\r\n").await.unwrap();
                } else if line.starts_with("QUIT") {
                    write.write_all(b"221 Bye\r\n").await.unwrap();
                    break;
                }
                line.clear();
            }
        });

        let ok = AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous("127.0.0.1")
            .port(port)
            .credentials(Credentials::new(
                "ana@outlook.com".into(),
                "ms-token-123".into(),
            ))
            .authentication(vec![Mechanism::Xoauth2])
            .timeout(Some(Duration::from_secs(5)))
            .build::<Tokio1Executor>()
            .test_connection()
            .await
            .unwrap();
        assert!(ok);
        server.await.unwrap();
    }

    #[test]
    fn enforce_size_limit_counts_inline_images() {
        use base64::Engine;

        let account = crate::test_support::fixtures::account("a1", "ana@example.com");
        let inline_bytes = vec![0u8; 2 * 1024 * 1024];
        let b64 = base64::engine::general_purpose::STANDARD.encode(&inline_bytes);
        let outgoing = OutgoingMessage {
            account_id: account.id.clone(),
            identity_id: None,
            to: vec!["bob@example.com".into()],
            cc: vec![],
            bcc: vec![],
            subject: "Huge inline".into(),
            body: "Hi".into(),
            html: Some(format!(
                r#"<p>Hi</p><img src="data:image/png;base64,{b64}">"#
            )),
            in_reply_to: None,
            references: vec![],
            attachments: vec![],
            forward_attachments: None,
            draft: None,
            source: None,
        };
        let files = vec![FileAttachment {
            name: "big.bin".into(),
            content_type: "application/octet-stream".into(),
            bytes: vec![0u8; 24 * 1024 * 1024],
        }];
        let err = build_message_with_identity(&account, &outgoing, &files, None).unwrap_err();
        assert!(
            matches!(
                err,
                AppError::Rejected {
                    code: invalid::ATTACHMENTS_TOO_BIG,
                    ..
                }
            ),
            "expected ATTACHMENTS_TOO_BIG, got {err:?}"
        );
    }

    #[test]
    fn enforce_size_limit_counts_uppercase_and_whitespace_inline_images() {
        use base64::Engine;

        let account = crate::test_support::fixtures::account("a1", "ana@example.com");
        let inline_bytes = vec![0u8; 2 * 1024 * 1024];
        let b64 = base64::engine::general_purpose::STANDARD.encode(&inline_bytes);
        let split_at = b64.len() / 2;
        let spaced = format!("{}\n{}", &b64[..split_at], &b64[split_at..]);
        let outgoing = OutgoingMessage {
            account_id: account.id.clone(),
            identity_id: None,
            to: vec!["bob@example.com".into()],
            cc: vec![],
            bcc: vec![],
            subject: "Huge inline".into(),
            body: "Hi".into(),
            html: Some(format!(
                r#"<p>Hi</p><img src="  DATA:IMAGE/PNG;BASE64,{spaced}  ">"#
            )),
            in_reply_to: None,
            references: vec![],
            attachments: vec![],
            forward_attachments: None,
            draft: None,
            source: None,
        };
        let files = vec![FileAttachment {
            name: "big.bin".into(),
            content_type: "application/octet-stream".into(),
            bytes: vec![0u8; 24 * 1024 * 1024],
        }];
        let err = build_message_with_identity(&account, &outgoing, &files, None).unwrap_err();
        assert!(
            matches!(
                err,
                AppError::Rejected {
                    code: invalid::ATTACHMENTS_TOO_BIG,
                    ..
                }
            ),
            "expected ATTACHMENTS_TOO_BIG, got {err:?}"
        );
    }

    #[test]
    fn draft_body_keeps_signature_marker_while_sent_body_strips_it() {
        let mut out = outgoing();
        out.html = Some(r#"<p>Hello</p><div data-mindy-signature="sig-1"><p>Ana</p></div>"#.into());
        let PreparedBody::Html {
            html: draft_html, ..
        } = prepare_body(&out, true)
        else {
            panic!("expected html body");
        };
        assert!(
            draft_html.contains(r#"data-mindy-signature="sig-1""#),
            "{draft_html}"
        );

        let PreparedBody::Html {
            html: sent_html, ..
        } = prepare_body(&out, false)
        else {
            panic!("expected html body");
        };
        assert!(!sent_html.contains("data-mindy-signature"), "{sent_html}");
    }
}
