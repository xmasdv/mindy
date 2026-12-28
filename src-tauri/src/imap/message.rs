//! Raw message fetch, MIME parsing and attachment extraction.

use async_imap::Session;

use super::Stream;
use super::bound::{select_bound, uid_fetch_all};
use crate::compose::FileAttachment;
use crate::error::{AppError, AppResult, invalid, not_found};
use crate::message_ref::MessageRef;
use crate::model::{Address, AttachmentInfo, MessageDetail, RemoteImages};
use crate::sanitize::{sanitize_draft_html_with, sanitize_html_with, text_to_html};
use crate::trusted::SenderState;

/// Reads the raw bytes of one message. The ref is checked through
/// [`select_bound`] first (a writable SELECT when the read is meant to mark
/// the message seen, EXAMINE for a `peek`), and the size is checked before the
/// body is downloaded: a message above [`crate::cross_move::MAX_MESSAGE_BYTES`]
/// is refused with [`AppError::TooLarge`] because it would be held in memory.
pub async fn fetch_raw<S: Stream>(
    session: &mut Session<S>,
    message: &MessageRef,
    peek: bool,
) -> AppResult<Vec<u8>> {
    select_bound(session, &message.folder_ref(), !peek).await?;
    let uid = message.uid.to_string();
    let metas = uid_fetch_all(session, &uid, "(UID RFC822.SIZE)").await?;
    let size = metas
        .iter()
        .find(|f| f.uid == Some(message.uid))
        .ok_or(AppError::NotFound(not_found::MESSAGE))?
        .size
        .ok_or_else(|| {
            AppError::Imap(
                "The server did not report the message size, so it was not opened".into(),
            )
        })?;
    if size > crate::cross_move::MAX_MESSAGE_BYTES {
        return Err(crate::cross_move::too_large(size));
    }
    let item = if peek { "BODY.PEEK[]" } else { "BODY[]" };
    let fetches = uid_fetch_all(session, &uid, item).await?;
    fetches
        .iter()
        .find_map(|f| f.body().map(<[u8]>::to_vec))
        .ok_or(AppError::NotFound(not_found::MESSAGE))
}

pub(crate) fn parsed_addresses(addr: Option<&mail_parser::Address<'_>>) -> Vec<Address> {
    addr.map(|a| {
        a.iter()
            .filter_map(|x| {
                Some(Address {
                    name: x.name().map(str::to_owned),
                    email: x.address()?.to_string(),
                })
            })
            .collect()
    })
    .unwrap_or_default()
}

/// Remote images of a message in the Junk folder never load, whatever the
/// caller asked for and even for trusted senders: `is_junk` overrides both.
pub fn remote_images_allowed(
    is_junk: bool,
    allow_remote_images: bool,
    sender_trusted: bool,
) -> bool {
    !is_junk && (allow_remote_images || sender_trusted)
}

/// Builds the reader view of a raw RFC 5322 message that lives at `at`.
///
/// Remote images load only when `allow_remote_images` is set or the sender's
/// address is in `trusted_senders` (lowercase; the caller passes only the
/// addresses its `SenderCheck` honours) and never when `is_junk`.
pub fn parse_message(
    raw: &[u8],
    at: &MessageRef,
    allow_remote_images: bool,
    trusted_senders: &[String],
    is_junk: bool,
) -> AppResult<MessageDetail> {
    parse_message_inner(
        raw,
        at,
        allow_remote_images,
        trusted_senders,
        is_junk,
        false,
    )
}

/// Builds the composer view of a raw saved draft, keeping valid
/// `data-mindy-signature` markers so reopened drafts preserve raw signatures.
pub fn parse_draft_message(
    raw: &[u8],
    at: &MessageRef,
    allow_remote_images: bool,
) -> AppResult<MessageDetail> {
    parse_message_inner(raw, at, allow_remote_images, &[], false, true)
}

fn parse_message_inner(
    raw: &[u8],
    at: &MessageRef,
    allow_remote_images: bool,
    trusted_senders: &[String],
    is_junk: bool,
    keep_signature_marker: bool,
) -> AppResult<MessageDetail> {
    use base64::Engine;
    use mail_parser::{MessageParser, MimeHeaders};

    let message = MessageParser::default()
        .parse(raw)
        .ok_or_else(|| AppError::Imap("Could not read the message".into()))?;

    let text = message
        .body_text(0)
        .map(|t| t.into_owned())
        .unwrap_or_default();
    // Use the HTML body only when the message has a real text/html part;
    // mail-parser otherwise synthesizes HTML from the text body.
    let has_html_part = message.html_body.iter().any(|&id| {
        message
            .parts
            .get(id as usize)
            .is_some_and(|p| matches!(p.body, mail_parser::PartType::Html(_)))
    });
    let mut html = match message.body_html(0) {
        Some(h) if has_html_part => h.into_owned(),
        _ => text_to_html(&text),
    };

    let mut attachments = Vec::new();
    for (index, part) in message.attachments().enumerate() {
        let content_type = part
            .content_type()
            .map(|c| match c.subtype() {
                Some(sub) => format!("{}/{}", c.ctype(), sub),
                None => c.ctype().to_string(),
            })
            .unwrap_or_else(|| "application/octet-stream".into());
        // Inline images referenced by Content-ID become data URIs so they
        // render without any network access.
        if let Some(cid) = part.content_id() {
            let reference = format!("cid:{}", cid.trim_matches(|c| c == '<' || c == '>'));
            if content_type.starts_with("image/") && html.contains(&reference) {
                let data = base64::engine::general_purpose::STANDARD.encode(part.contents());
                html = html.replace(&reference, &format!("data:{content_type};base64,{data}"));
                continue;
            }
        }
        attachments.push(AttachmentInfo {
            index,
            filename: part
                .attachment_name()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("attachment-{}", index + 1)),
            content_type,
            size: part.contents().len(),
        });
    }

    let from = parsed_addresses(message.from());
    let trusted = from.first().is_some_and(|a| {
        let email = a.email.trim().to_lowercase();
        trusted_senders.contains(&email)
    });
    let allow = remote_images_allowed(is_junk, allow_remote_images, trusted);
    let sanitized = if keep_signature_marker {
        sanitize_draft_html_with(&html, allow)
    } else {
        sanitize_html_with(&html, allow)
    };
    let remote_images = match (sanitized.remote_images, allow) {
        (false, _) => RemoteImages::None,
        (true, false) => RemoteImages::Blocked,
        (true, true) => RemoteImages::Shown,
    };

    let calendar_invitation = crate::calendar::extract_from_message(&message);

    Ok(MessageDetail {
        message: at.clone(),
        subject: message.subject().unwrap_or_default().to_string(),
        from,
        to: parsed_addresses(message.to()),
        cc: parsed_addresses(message.cc()),
        reply_to: parsed_addresses(message.reply_to()),
        date: message.date().map(|d| d.to_rfc3339()),
        message_id: message.message_id().map(str::to_owned),
        references: message
            .references()
            .as_text_list()
            .map(|l| l.iter().map(|s| s.to_string()).collect())
            .unwrap_or_default(),
        html: sanitized.html,
        text,
        attachments,
        remote_images,
        trackers_blocked: sanitized.trackers,
        seen: false,
        flagged: false,
        sender_state: SenderState::Unknown,
        calendar_invitation,
        unsubscribe: None,
    })
}

/// Returns one attachment's bytes, fetched fresh from the server.
pub async fn get_attachment<S: Stream>(
    session: &mut Session<S>,
    message: &MessageRef,
    index: usize,
) -> AppResult<(String, Vec<u8>)> {
    use mail_parser::{MessageParser, MimeHeaders};
    let raw = fetch_raw(session, message, true).await?;
    let parsed = MessageParser::default()
        .parse(&raw)
        .ok_or_else(|| AppError::Imap("Could not read the message".into()))?;
    let part = parsed
        .attachments()
        .nth(index)
        .ok_or_else(attachment_not_found)?;
    let name = part
        .attachment_name()
        .map(str::to_owned)
        .unwrap_or_else(|| format!("attachment-{}", index + 1));
    Ok((name, part.contents().to_vec()))
}

/// Returns several attachments of one message for forwarding, fetched fresh
/// from the server in a single round trip. Indexes are the ones
/// `get_message` reports.
pub async fn get_attachments<S: Stream>(
    session: &mut Session<S>,
    message: &MessageRef,
    indexes: &[usize],
) -> AppResult<Vec<FileAttachment>> {
    use mail_parser::{MessageParser, MimeHeaders};
    let raw = fetch_raw(session, message, true).await?;
    let parsed = MessageParser::default()
        .parse(&raw)
        .ok_or_else(|| AppError::Imap("Could not read the message".into()))?;
    let mut files = Vec::new();
    for &index in indexes {
        let part = parsed
            .attachments()
            .nth(index)
            .ok_or_else(attachment_not_found)?;
        let name = part
            .attachment_name()
            .map(str::to_owned)
            .unwrap_or_else(|| format!("attachment-{}", index + 1));
        let content_type = part
            .content_type()
            .map(|c| match c.subtype() {
                Some(sub) => format!("{}/{}", c.ctype(), sub),
                None => c.ctype().to_string(),
            })
            .unwrap_or_else(|| crate::compose::content_type_for(&name));
        files.push(FileAttachment {
            name,
            content_type,
            bytes: part.contents().to_vec(),
        });
    }
    Ok(files)
}

fn attachment_not_found() -> AppError {
    AppError::rejected(invalid::ATTACHMENT_NOT_FOUND, "Attachment not found")
}
