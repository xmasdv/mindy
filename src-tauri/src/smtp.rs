//! Sending mail over SMTP.

use std::time::Duration;

use lettre::message::Mailbox;
use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::{Credentials, Mechanism};
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};

use crate::error::{AppError, AppResult};
use crate::imap::Credential;
use crate::model::{Account, OutgoingMessage, Security};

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
pub fn build_message(account: &Account, outgoing: &OutgoingMessage) -> AppResult<Message> {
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
    builder
        .header(ContentType::TEXT_PLAIN)
        .body(outgoing.body.clone())
        .map_err(|e| AppError::Invalid(e.to_string()))
}

/// Sends a message and returns its formatted bytes, so the caller can store
/// a copy in the Sent folder.
pub async fn send(
    account: &Account,
    credential: &Credential,
    outgoing: &OutgoingMessage,
) -> AppResult<Vec<u8>> {
    let message = build_message(account, outgoing)?;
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
            in_reply_to: None,
            references: vec![],
        }
    }

    fn formatted(message: &Message) -> String {
        String::from_utf8(message.formatted()).unwrap()
    }

    #[test]
    fn builds_headers_and_plain_text_body() {
        let message = build_message(&account(), &outgoing()).unwrap();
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
        let raw = formatted(&build_message(&account(), &reply).unwrap());
        assert!(raw.contains("In-Reply-To: <m1@example.com>"), "{raw}");
        assert!(raw.contains("References: <m0@example.com> <m1@example.com>"), "{raw}");
    }

    #[test]
    fn invalid_recipient_is_rejected() {
        let mut bad = outgoing();
        bad.to = vec!["not an address".into()];
        let err = build_message(&account(), &bad).unwrap_err();
        assert_eq!(err.to_string(), "Invalid recipient: not an address");
    }

    #[test]
    fn message_without_recipients_is_rejected() {
        let mut none = outgoing();
        none.to = vec![" ".into()];
        none.cc.clear();
        none.bcc.clear();
        let err = build_message(&account(), &none).unwrap_err();
        assert_eq!(err.to_string(), "Add at least one recipient");
    }
}
