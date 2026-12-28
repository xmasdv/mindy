//! Writing mail: sending, server drafts and the composer's file pickers.
//! Forwarded attachments and drafts are named by a [`MessageRef`]
//! (`imap::get_attachments` / `drafts::read_draft_in` check it with
//! `select_bound`), so a stale UID can never attach or open another message.

use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;

use super::{GMAIL_IMAP_HOST, note_index};
use crate::cache::CacheStore;
use crate::calendar::{self, ImipReplyInput};
use crate::compose::{self, FileAttachment};
use crate::drafts::{self, DraftDetail, DraftSaved};
use crate::error::{AppError, AppResult, invalid};
use crate::identities::IdentityStore;
use crate::imap;
use crate::logging::Stage;
use crate::model::{
    Account, AnsweredOutcome, AttachmentFile, AuthMethod, DraftRef, MessageFlag, OutgoingMessage,
    SendOutcome,
};
use crate::signature_images::{self, LocalImage};
use crate::smtp;
use crate::state::AppState;

/// Every file a message carries: the ones picked on disk plus the forwarded
/// attachments of the original, fetched fresh from the server (nothing is
/// cached on disk). The original is bound to its folder generation.
async fn collect_files(
    state: &AppState,
    message: &OutgoingMessage,
) -> AppResult<Vec<FileAttachment>> {
    let mut files = compose::load_attachments(&message.attachments).await?;
    if let Some(forward) = message
        .forward_attachments
        .as_ref()
        .filter(|f| !f.indexes.is_empty())
    {
        let fetched = state
            .with_session(&forward.message.account_id, |s, _| {
                let (original, indexes) = (forward.message.clone(), forward.indexes.clone());
                Box::pin(async move { imap::get_attachments(s, &original, &indexes).await })
            })
            .await?;
        files.extend(fetched);
    }
    Ok(files)
}

/// Gmail and Sign in with Microsoft (personal and work) accounts file sent mail
/// themselves; other accounts (including existing password accounts on
/// `outlook.office365.com`) still need Mindy to APPEND the copy to Sent.
fn should_append_sent(account: &Account) -> bool {
    !account.imap.host.eq_ignore_ascii_case(GMAIL_IMAP_HOST)
        && !matches!(
            account.auth,
            AuthMethod::MicrosoftOauth | AuthMethod::MicrosoftWorkOauth
        )
}

#[tauri::command]
pub async fn send_message(
    state: State<'_, AppState>,
    identities: State<'_, IdentityStore>,
    cache: State<'_, CacheStore>,
    message: OutgoingMessage,
) -> AppResult<SendOutcome> {
    let account = state.account(&message.account_id).await?;
    // Reject unknown or foreign identity ids before accessing credentials or mail.
    let identity = identities.resolve(&account.id, message.identity_id.as_deref())?;
    let (credential, from_cache) = state.credential_with_origin(&account).await?;
    let files = collect_files(&state, &message).await?;
    // One counted attempt on the SMTP server's own limits (see `AppState::smtp_attempt`).
    // If a cached OAuth bearer token is rejected during AUTH (e.g. after sleep),
    // refresh once and retry before pausing the account.
    let raw = match state
        .smtp_attempt_with_pause(
            &account,
            &credential,
            !from_cache,
            smtp::send(&account, &credential, &message, &files, identity.as_ref()),
        )
        .await
    {
        Ok(raw) => raw,
        Err(err) if from_cache && err.is_auth() => {
            let (fresh, _) = match state.credential_with_origin(&account).await {
                Ok(resolved) => resolved,
                Err(refresh_err) => {
                    if refresh_err.is_auth() {
                        state.mark_auth_paused_with(&account.id, refresh_err.is_auth_retryable());
                    }
                    return Err(refresh_err);
                }
            };
            state
                .smtp_attempt_with_pause(
                    &account,
                    &fresh,
                    true,
                    smtp::send(&account, &fresh, &message, &files, identity.as_ref()),
                )
                .await?
        }
        Err(err) => return Err(err),
    };
    // The draft is only removed once the server accepted the message. A failure
    // here is reported, never turned into a send error that invites a duplicate.
    if let Some(draft) = message.draft.clone() {
        let removed = state
            .with_session_once(&account.id, |s, caps| {
                let (account_id, draft, mapping) = (
                    account.id.clone(),
                    draft.clone(),
                    account.special_folders.clone(),
                );
                Box::pin(async move {
                    let folder = drafts::drafts_folder_for(s, caps, &mapping).await?;
                    drafts::delete_draft_in(s, caps, &folder, &account_id, &draft).await
                })
            })
            .await;
        if let Err(e) = removed {
            crate::logging::log_error(&account.id, Stage::Send, &e);
        }
    }
    // Gmail and Sign in with Microsoft file sent mail themselves; other accounts need the copy appended.
    if should_append_sent(&account) {
        let appended = state
            .with_session_once(&account.id, |s, caps| {
                let (raw, mapping) = (raw.clone(), account.special_folders.clone());
                Box::pin(async move { imap::append_sent(s, caps, &raw, &mapping).await })
            })
            .await;
        if let Err(e) = appended {
            // The message is already sent; failing here would invite a
            // duplicate send, so the missing Sent copy is only reported.
            crate::logging::log_error(&account.id, Stage::Send, &e);
        }
    }
    let answered = mark_answered(&state, &cache, message.source.as_ref()).await;
    Ok(SendOutcome { answered })
}

/// Sends an RFC 6047 iMIP `METHOD:REPLY` RSVP response through the account's
/// existing SMTP transport. Nothing is written to disk and no extra OAuth
/// scopes are required.
#[tauri::command]
pub async fn send_imip_reply(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    input: ImipReplyInput,
) -> AppResult<SendOutcome> {
    let account = state.account(&input.account_id).await?;
    let (credential, from_cache) = state.credential_with_origin(&account).await?;
    let first_message = calendar::build_imip_reply_message(&account, &input)?;
    let raw = match state
        .smtp_attempt_with_pause(
            &account,
            &credential,
            !from_cache,
            smtp::send_built_message(&account, &credential, first_message),
        )
        .await
    {
        Ok(raw) => raw,
        Err(err) if from_cache && err.is_auth() => {
            let (fresh, _) = match state.credential_with_origin(&account).await {
                Ok(resolved) => resolved,
                Err(refresh_err) => {
                    if refresh_err.is_auth() {
                        state.mark_auth_paused_with(&account.id, refresh_err.is_auth_retryable());
                    }
                    return Err(refresh_err);
                }
            };
            let retry_message = calendar::build_imip_reply_message(&account, &input)?;
            state
                .smtp_attempt_with_pause(
                    &account,
                    &fresh,
                    true,
                    smtp::send_built_message(&account, &fresh, retry_message),
                )
                .await?
        }
        Err(err) => return Err(err),
    };
    if should_append_sent(&account) {
        let appended = state
            .with_session_once(&account.id, |s, caps| {
                let (raw, mapping) = (raw.clone(), account.special_folders.clone());
                Box::pin(async move { imap::append_sent(s, caps, &raw, &mapping).await })
            })
            .await;
        if let Err(e) = appended {
            crate::logging::log_error(&account.id, Stage::Send, &e);
        }
    }
    let answered = mark_answered(&state, &cache, input.source.as_ref()).await;
    Ok(SendOutcome { answered })
}

/// Stores \Answered on the message that was answered, through `select_bound`
/// (the ref's folder generation), after the send succeeded. The send stays a
/// success whatever happens here; the outcome says whether the flag is stored.
async fn mark_answered(
    state: &AppState,
    cache: &CacheStore,
    source: Option<&crate::message_ref::MessageRef>,
) -> AnsweredOutcome {
    let Some(source) = source else {
        return AnsweredOutcome::None;
    };
    let folder = source.folder_ref();
    let uid = source.uid;
    let stored = state
        .with_session(&source.account_id, |s, _| {
            let folder = folder.clone();
            Box::pin(async move {
                imap::set_flag(s, &folder, &[uid], MessageFlag::Answered, true).await
            })
        })
        .await;
    match stored {
        Ok(()) => {
            note_index(
                &source.account_id,
                cache.set_flag(&folder, &[uid], MessageFlag::Answered, true),
            );
            AnsweredOutcome::Stored
        }
        Err(e) => {
            crate::logging::log_error(&source.account_id, Stage::Send, &e);
            AnsweredOutcome::Failed
        }
    }
}

struct AccountDraftSession<'a> {
    state: &'a AppState,
    account_id: &'a str,
}

impl drafts::DraftSession for AccountDraftSession<'_> {
    type Stream = crate::imap::ImapStream;

    async fn run_once<T, F>(&self, op: F) -> AppResult<T>
    where
        F: for<'s> FnMut(
                &'s mut async_imap::Session<Self::Stream>,
                &'s crate::imap::Capabilities,
            ) -> drafts::SessionFuture<'s, T>
            + Send,
    {
        self.state.with_session_once(self.account_id, op).await
    }

    async fn run_retry<T, F>(&self, op: F) -> AppResult<T>
    where
        F: for<'s> FnMut(
                &'s mut async_imap::Session<Self::Stream>,
                &'s crate::imap::Capabilities,
            ) -> drafts::SessionFuture<'s, T>
            + Send,
    {
        self.state.with_session(self.account_id, op).await
    }
}

/// Replaces the account's server draft. The previous draft (if any) is removed
/// only after the new one was appended.
#[tauri::command]
pub async fn save_draft(
    state: State<'_, AppState>,
    identities: State<'_, IdentityStore>,
    message: OutgoingMessage,
    previous: Option<DraftRef>,
) -> AppResult<DraftSaved> {
    let account = state.account(&message.account_id).await?;
    let identity = identities.resolve(&account.id, message.identity_id.as_deref())?;
    let files = collect_files(&state, &message).await?;
    let raw = smtp::build_draft(&account, &message, &files, identity.as_ref())?;
    let message_id = mail_parser::MessageParser::default()
        .parse(&raw)
        .and_then(|m| m.message_id().map(str::to_owned))
        .ok_or_else(|| AppError::Invalid("Could not build the draft".into()))?;
    let runner = AccountDraftSession {
        state: &state,
        account_id: &account.id,
    };
    drafts::replace_draft(
        &runner,
        drafts::ReplaceDraft {
            account_id: &account.id,
            mapping: &account.special_folders,
            raw: &raw,
            message_id: &message_id,
            previous: previous.as_ref(),
        },
    )
    .await
}

/// Opens a draft for editing. `draft` is the ref of the message in the
/// account's Drafts folder, with the UIDVALIDITY it was listed under.
#[tauri::command]
pub async fn get_draft(
    state: State<'_, AppState>,
    draft: DraftRef,
    allow_remote_images: Option<bool>,
) -> AppResult<DraftDetail> {
    // A draft is the user's own message: no receiving server vouched for it, so
    // no trusted sender applies and images load only when approved.
    let allow = allow_remote_images.unwrap_or(false);
    let mapping = state.account(&draft.account_id).await?.special_folders;
    state
        .with_session(&draft.account_id, |s, caps| {
            let (draft, mapping) = (draft.clone(), mapping.clone());
            Box::pin(async move {
                let folder = drafts::drafts_folder_for(s, caps, &mapping).await?;
                drafts::read_draft_in(s, &folder, &draft, allow).await
            })
        })
        .await
}

/// Deletes a draft; false when it was kept (no UIDPLUS, or another folder). A
/// draft of another folder generation is refused (`stale_folder`).
#[tauri::command]
pub async fn delete_draft(state: State<'_, AppState>, draft: DraftRef) -> AppResult<bool> {
    let mapping = state.account(&draft.account_id).await?.special_folders;
    state
        .with_session_once(&draft.account_id, |s, caps| {
            let (draft, mapping) = (draft.clone(), mapping.clone());
            Box::pin(async move {
                let folder = drafts::drafts_folder_for(s, caps, &mapping).await?;
                drafts::delete_draft_in(s, caps, &folder, &draft.account_id, &draft).await
            })
        })
        .await
}

#[tauri::command]
pub async fn pick_attachments(app: AppHandle) -> AppResult<Vec<AttachmentFile>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().pick_files(move |picked| {
        let _ = tx.send(picked);
    });
    let Some(picked) = rx.await.ok().flatten() else {
        return Ok(Vec::new());
    };
    picked
        .into_iter()
        .map(|p| {
            let path = p.into_path().map_err(|_| {
                AppError::rejected(invalid::ATTACHMENT_UNREADABLE, "Cannot attach that file")
            })?;
            compose::attachment_file(&path)
        })
        .collect()
}

/// Name and size of files dropped on the composer.
#[tauri::command]
pub fn describe_attachments(paths: Vec<String>) -> AppResult<Vec<AttachmentFile>> {
    paths
        .iter()
        .map(|p| compose::attachment_file(std::path::Path::new(p)))
        .collect()
}

/// Lets the user pick a local image for a message body; `None` when cancelled.
#[tauri::command]
pub async fn pick_inline_image(app: AppHandle) -> AppResult<Option<LocalImage>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .add_filter("Images", &["png", "jpg", "jpeg", "gif", "webp"])
        .pick_file(move |picked| {
            let _ = tx.send(picked);
        });
    let Some(picked) = rx.await.ok().flatten() else {
        return Ok(None);
    };
    let path = picked
        .into_path()
        .map_err(|e| AppError::rejected(invalid::IMAGE_UNREADABLE, e.to_string()))?;
    tokio::task::spawn_blocking(move || {
        signature_images::local_image_with_max_width(&path, signature_images::BODY_IMAGE_MAX_WIDTH)
    })
    .await
    .map_err(|e| AppError::Storage(e.to_string()))?
    .map(Some)
}

/// Validates and optimizes pasted image bytes for an inline message or signature image.
#[tauri::command]
pub async fn prepare_inline_image(
    bytes: Vec<u8>,
    name: String,
    max_width: Option<u32>,
) -> AppResult<LocalImage> {
    let max_width = max_width.unwrap_or(signature_images::BODY_IMAGE_MAX_WIDTH);
    tokio::task::spawn_blocking(move || {
        signature_images::prepare_inline_image(&bytes, &name, max_width)
    })
    .await
    .map_err(|e| AppError::Storage(e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::MICROSOFT_IMAP_HOST;
    use crate::test_support::fixtures;

    #[test]
    fn sent_append_is_skipped_for_microsoft_oauth_but_kept_for_password_accounts_on_same_host() {
        let mut password_office = fixtures::account("a1", "user@company.example");
        password_office.imap.host = MICROSOFT_IMAP_HOST.into();
        password_office.auth = AuthMethod::Password;
        assert!(
            should_append_sent(&password_office),
            "existing password accounts on outlook.office365.com must still APPEND to Sent"
        );

        let mut microsoft_oauth = fixtures::account("a2", "user@outlook.com");
        microsoft_oauth.imap.host = MICROSOFT_IMAP_HOST.into();
        microsoft_oauth.auth = AuthMethod::MicrosoftOauth;
        assert!(
            !should_append_sent(&microsoft_oauth),
            "Microsoft OAuth accounts must skip Sent APPEND"
        );

        let mut microsoft_work_oauth = fixtures::account("a2w", "user@contoso.com");
        microsoft_work_oauth.imap.host = MICROSOFT_IMAP_HOST.into();
        microsoft_work_oauth.auth = AuthMethod::MicrosoftWorkOauth;
        assert!(
            !should_append_sent(&microsoft_work_oauth),
            "Microsoft 365 work OAuth accounts must skip Sent APPEND"
        );

        let mut gmail = fixtures::account("a3", "user@gmail.com");
        gmail.imap.host = GMAIL_IMAP_HOST.into();
        gmail.auth = AuthMethod::GoogleOauth;
        assert!(!should_append_sent(&gmail));
    }
}
