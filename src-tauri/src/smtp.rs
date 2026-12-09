//! Sending mail over SMTP.

use std::time::Duration;

use lettre::message::header::ContentType;
use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use crate::compose::{FileAttachment, enforce_size_limit, extract_inline_images, html_to_text};
use crate::error::{AppError, AppResult};
use crate::imap::Credential;
use crate::model::{Account, OutgoingMessage, Security};
use crate::sanitize::sanitize_signature_html;

fn parse_recipients(raw: &[String]) -> AppResult<Vec<Mailbox>> {
    raw.iter()
        .map(|r| r.trim())
        .filter(|r| !r.is_empty())
        .map(|r| {
            r.parse::<Mailbox>()
                .map_err(|_| AppError::Invalid(format!("Invalid recipient: {r}")))
        })
        .collect()
}

/// Writes a message id as `<id>` whether or not it already has brackets.
fn bracketed(id: &str) -> String {
    format!("<{}>", id.trim().trim_matches(|c| c == '<' || c == '>'))
}

/// Builds the RFC 5322 message for an outgoing mail.
pub fn build_message(
    account: &Account,
    outgoing: &OutgoingMessage,
    files: &[FileAttachment],
) -> AppResult<Message> {
    enforce_size_limit(files.iter().map(|f| f.bytes.len()).sum())?;
    let from_address: lettre::Address = account
        .email
        .trim()
        .parse()
        .map_err(|_| AppError::Invalid(format!("Invalid sender address: {}", account.email)))?;
    let name = account.display_name.trim();
    let from = Mailbox::new((!name.is_empty()).then(|| name.to_string()), from_address.clone());

    let to = parse_recipients(&outgoing.to)?;
    let cc = parse_recipients(&outgoing.cc)?;
    let bcc = parse_recipients(&outgoing.bcc)?;
    if to.is_empty() && cc.is_empty() && bcc.is_empty() {
        return Err(AppError::Invalid("Add at least one recipient".into()));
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
    for mailbox in to {
        builder = builder.to(mailbox);
    }
    for mailbox in cc {
        builder = builder.cc(mailbox);
    }
    for mailbox in bcc {
        builder = builder.bcc(mailbox);
    }
    if let Some(id) = outgoing.in_reply_to.as_deref().filter(|id| !id.trim().is_empty()) {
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
    match build_body(outgoing, files) {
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

/// Builds the MIME tree. With HTML it is
/// `mixed(alternative(text, related(html, images)), files...)`, where each
/// wrapper exists only when it has something to wrap.
fn build_body(outgoing: &OutgoingMessage, files: &[FileAttachment]) -> Body {
    let html = outgoing.html.as_deref().map(str::trim).filter(|h| !h.is_empty());
    let main = match html {
        None => Body::Single(SinglePart::plain(outgoing.body.clone())),
        Some(html) => {
            let clean = sanitize_signature_html(html);
            let text = html_to_text(&clean);
            let (clean, images) = extract_inline_images(&clean);
            let html_part = SinglePart::html(clean);
            let alternative = MultiPart::alternative().singlepart(SinglePart::plain(text));
            Body::Multi(if images.is_empty() {
                alternative.singlepart(html_part)
            } else {
                let related = images.into_iter().fold(
                    MultiPart::related().singlepart(html_part),
                    |related, image| {
                        related.singlepart(
                            Attachment::new_inline(image.cid)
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

/// Sends a message and returns its formatted bytes, so the caller can store
/// a copy in the Sent folder.
pub async fn send(
    account: &Account,
    credential: &Credential,
    outgoing: &OutgoingMessage,
    files: &[FileAttachment],
) -> AppResult<Vec<u8>> {
    let message = build_message(account, outgoing, files)?;
    let formatted = message.formatted();

    let host = account.smtp.host.trim();
    let builder = match account.smtp.security {
        Security::Tls => AsyncSmtpTransport::<Tokio1Executor>::relay(host),
        Security::StartTls => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host),
    }
    .map_err(|e| AppError::Smtp(e.to_string()))?;
    let (secret, mechanisms) = match credential {
        Credential::Password(password) => (password.clone(), vec![Mechanism::Plain, Mechanism::Login]),
        Credential::Bearer(token) => (token.clone(), vec![Mechanism::Xoauth2]),
    };
    let transport = builder
        .port(account.smtp.port)
        .credentials(Credentials::new(account.username.clone(), secret))
        .authentication(mechanisms)
        .timeout(Some(Duration::from_secs(30)))
        .build();
    transport
        .send(message)
        .await
        .map_err(|e| AppError::Smtp(e.to_string()))?;
    Ok(formatted)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mail_parser::MimeHeaders;
    use crate::model::{AuthMethod, Security, ServerConfig};

    fn account() -> Account {
        Account {
            id: "a1".into(),
            display_name: "Ana Pérez".into(),
            email: "ana@example.com".into(),
            username: "ana@example.com".into(),
            imap: ServerConfig { host: "imap.example.com".into(), port: 993, security: Security::Tls },
            smtp: ServerConfig { host: "smtp.example.com".into(), port: 465, security: Security::Tls },
            auth: AuthMethod::Password,
        }
    }

    fn outgoing() -> OutgoingMessage {
        OutgoingMessage {
            account_id: "a1".into(),
            to: vec!["bob@example.com".into(), "\"Carol, C.\" <carol@example.com>".into()],
            cc: vec!["Dan <dan@example.com>".into()],
            bcc: vec!["eve@example.com".into()],
            subject: "Hola".into(),
            body: "Line one\nLínea dos".into(),
            html: None,
            in_reply_to: None,
            references: vec![],
            attachments: vec![],
            forward_attachments: None,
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
        assert!(!raw.contains("eve@example.com"), "Bcc must not appear in headers");
        assert!(raw.contains("Subject: Hola"));
        assert!(raw.contains("Content-Type: text/plain; charset=utf-8"));
        assert!(raw.contains("Message-ID: <"));
        assert!(raw.contains("@example.com>"));
        assert!(!raw.contains("In-Reply-To"));

        let envelope: Vec<String> = message.envelope().to().iter().map(|a| a.to_string()).collect();
        assert_eq!(
            envelope,
            ["bob@example.com", "carol@example.com", "dan@example.com", "eve@example.com"]
        );
        assert_eq!(message.envelope().from().unwrap().to_string(), "ana@example.com");
    }

    #[test]
    fn reply_headers_use_angle_brackets() {
        let mut reply = outgoing();
        reply.in_reply_to = Some("m1@example.com".into());
        reply.references = vec!["m0@example.com".into(), "<m1@example.com>".into()];
        let raw = formatted(&build_message(&account(), &reply, &[]).unwrap());
        assert!(raw.contains("In-Reply-To: <m1@example.com>"), "{raw}");
        assert!(raw.contains("References: <m0@example.com> <m1@example.com>"), "{raw}");
    }

    #[test]
    fn invalid_recipient_is_rejected() {
        let mut bad = outgoing();
        bad.to = vec!["not an address".into()];
        let err = build_message(&account(), &bad, &[]).unwrap_err();
        assert_eq!(err.to_string(), "Invalid recipient: not an address");
    }

    #[test]
    fn message_without_recipients_is_rejected() {
        let mut none = outgoing();
        none.to = vec![" ".into()];
        none.cc.clear();
        none.bcc.clear();
        let err = build_message(&account(), &none, &[]).unwrap_err();
        assert_eq!(err.to_string(), "Add at least one recipient");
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
        assert!(at(&raw, "multipart/alternative") < at(&raw, "text/plain"), "{raw}");
        assert!(at(&raw, "text/plain") < at(&raw, "text/html"), "plain comes before html: {raw}");
        assert!(!raw.contains("multipart/mixed") && !raw.contains("multipart/related"), "{raw}");

        let parsed = mail_parser::MessageParser::default().parse(raw.as_bytes()).unwrap();
        assert_eq!(parsed.body_text(0).unwrap().trim().replace("\r\n", "\n"), "Hola Ana\n\nChau");
        let html = parsed.body_html(0).unwrap();
        assert!(html.contains("<b>Ana</b>"), "{html}");
        assert_eq!(parsed.attachments().count(), 0);
    }

    #[test]
    fn data_images_are_sent_as_inline_related_parts() {
        let html = r#"<p>Hi</p><img src="data:image/png;base64,AAEC" alt="logo">"#;
        let raw = formatted(&build_message(&account(), &html_outgoing(html), &[]).unwrap());
        assert!(at(&raw, "multipart/alternative") < at(&raw, "multipart/related"), "{raw}");
        assert!(at(&raw, "multipart/related") < at(&raw, "text/html"), "{raw}");
        assert!(at(&raw, "text/html") < at(&raw, "image/png"), "{raw}");
        assert!(!raw.contains("multipart/mixed"), "{raw}");
        assert!(raw.contains("Content-Disposition: inline"), "{raw}");

        let parsed = mail_parser::MessageParser::default().parse(raw.as_bytes()).unwrap();
        let body = parsed.body_html(0).unwrap().into_owned();
        assert!(!body.contains("data:"), "{body}");
        let cid = body.split("cid:").nth(1).unwrap().split('"').next().unwrap().to_string();
        let image = parsed.attachments().next().expect("inline image part");
        assert_eq!(image.contents(), &[0u8, 1, 2]);
        assert_eq!(image.content_id().unwrap().trim_matches(|c| c == '<' || c == '>'), cid);
    }

    #[test]
    fn attachments_are_wrapped_in_mixed_with_name_and_type() {
        let raw = formatted(
            &build_message(&account(), &html_outgoing("<p>See file</p>"), &[pdf()]).unwrap(),
        );
        assert!(at(&raw, "multipart/mixed") < at(&raw, "multipart/alternative"), "{raw}");
        assert!(at(&raw, "multipart/alternative") < at(&raw, "application/pdf"), "{raw}");
        assert!(raw.contains("Content-Disposition: attachment"), "{raw}");

        let parsed = mail_parser::MessageParser::default().parse(raw.as_bytes()).unwrap();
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
        assert!(related < at(&raw, "image/png") && at(&raw, "image/png") < at(&raw, "application/pdf"), "{raw}");
        let parsed = mail_parser::MessageParser::default().parse(raw.as_bytes()).unwrap();
        assert_eq!(parsed.attachments().count(), 2);
    }

    #[test]
    fn plain_text_with_attachment_is_mixed() {
        let raw = formatted(&build_message(&account(), &outgoing(), &[pdf()]).unwrap());
        assert!(at(&raw, "multipart/mixed") < at(&raw, "text/plain"), "{raw}");
        assert!(!raw.contains("multipart/alternative") && !raw.contains("text/html"), "{raw}");
        assert!(at(&raw, "text/plain") < at(&raw, "application/pdf"), "{raw}");
    }

    #[test]
    fn blank_html_falls_back_to_the_plain_body() {
        let mut message = outgoing();
        message.html = Some("  ".into());
        let raw = formatted(&build_message(&account(), &message, &[]).unwrap());
        assert!(raw.contains("Content-Type: text/plain; charset=utf-8"), "{raw}");
        assert!(!raw.contains("multipart"), "{raw}");
    }

    #[test]
    fn outgoing_html_is_sanitized() {
        let html = r#"<p onclick="x()">Hi</p><script>alert(1)</script>"#;
        let raw = formatted(&build_message(&account(), &html_outgoing(html), &[]).unwrap());
        let parsed = mail_parser::MessageParser::default().parse(raw.as_bytes()).unwrap();
        let body = parsed.body_html(0).unwrap();
        assert!(body.contains("Hi"));
        assert!(!body.contains("script") && !body.contains("onclick"), "{body}");
    }

    #[test]
    fn oversized_attachments_are_refused() {
        let big = FileAttachment {
            name: "big.bin".into(),
            content_type: "application/octet-stream".into(),
            bytes: vec![0; 26 * 1024 * 1024],
        };
        let err = build_message(&account(), &outgoing(), &[big]).unwrap_err();
        assert_eq!(err.to_string(), "Attachments total 26.0 MB; the limit is 25 MB");
    }
}
