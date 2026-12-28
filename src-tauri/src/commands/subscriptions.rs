//! Tauri commands for Subscriptions: one-click unsubscribe, grouped
//! subscriptions from the local header index, deduplicated sender blocking,
//! and server-backed sender sweep.

use tauri::State;

use super::note_index;
use crate::cache::CacheStore;
use crate::error::{AppError, AppResult, invalid};
use crate::imap;
use crate::message_ref::{MessageRef, group_by_folder};
use crate::model::{SpecialRole, same_mailbox};
use crate::rules::RuleStore;
use crate::state::AppState;
use crate::subscriptions::{
    AccountSubscriptionsInput, BlockSenderResult, SubscriptionsList, SweepAction, SweepPreview,
    SweepResult, build_subscriptions, execute_one_click, select_sweep_targets,
};
use crate::trusted::SenderCheck;
use crate::unified;

/// Maximum matching UIDs collected per folder for a sweep preview.
const SWEEP_FOLDER_LIMIT: usize = 2_000;

/// Sends an RFC 8058 one-click unsubscribe HTTPS POST (`List-Unsubscribe=One-Click`)
/// after re-fetching and re-verifying the message from the server.
///
/// Refuses automatically when the message is in Junk, when the sender is not
/// `SenderState::Verified`, when the URI is not `https://`, or when the
/// destination resolves to a non-public address.
#[tauri::command]
pub async fn unsubscribe_one_click(
    state: State<'_, AppState>,
    message: MessageRef,
) -> AppResult<String> {
    let account = state.account(&message.account_id).await?;
    let in_junk = !same_mailbox(&message.folder, unified::INBOX)
        && imap::is_junk(&state.folders(&account).await?, &message.folder);
    if in_junk {
        return Err(AppError::Refused(
            "One-click unsubscribe is not allowed for messages in Junk".into(),
        ));
    }
    let raw = state
        .with_session(&message.account_id, |s, _| {
            let message = message.clone();
            Box::pin(async move { imap::fetch_raw(s, &message, true).await })
        })
        .await?;
    let check = SenderCheck::from_headers(&raw, in_junk, account.authserv_id.as_deref());
    execute_one_click(&raw, in_junk, &check).await
}

/// Lists grouped subscriptions built from the local header index, either for a
/// single account or across every configured account, sorted by volume.
#[tauri::command]
pub async fn list_subscriptions(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    rules: State<'_, RuleStore>,
    account_id: Option<String>,
) -> AppResult<SubscriptionsList> {
    if !cache.enabled() {
        return Ok(SubscriptionsList {
            groups: Vec::new(),
            index_enabled: false,
        });
    }
    let accounts = match account_id {
        Some(id) => vec![state.account(&id).await?],
        None => state.accounts().await,
    };

    let mut inputs = Vec::with_capacity(accounts.len());
    for account in &accounts {
        let folders = state.folders(account).await.unwrap_or_default();
        let excluded: Vec<String> = folders
            .iter()
            .filter(|f| {
                matches!(
                    f.role,
                    Some(
                        SpecialRole::Sent
                            | SpecialRole::Drafts
                            | SpecialRole::Trash
                            | SpecialRole::Junk
                    )
                )
            })
            .map(|f| f.path.clone())
            .collect();

        let cached_folders: Vec<_> = cache
            .all_folders(&account.id)
            .into_iter()
            .filter(|(path, _, _)| !excluded.iter().any(|ex| same_mailbox(path, ex)))
            .collect();
        let blocked = rules.blocked_senders(&account.id).unwrap_or_default();
        inputs.push(AccountSubscriptionsInput {
            account_id: account.id.clone(),
            folders: cached_folders,
            blocked_senders: blocked,
        });
    }

    Ok(SubscriptionsList {
        groups: build_subscriptions(&inputs),
        index_enabled: true,
    })
}

/// Creates a single deduplicated mail rule moving future mail from
/// `sender_email` to Junk in `account_id`.
#[tauri::command]
pub async fn block_sender(
    state: State<'_, AppState>,
    rules: State<'_, RuleStore>,
    account_id: String,
    sender_email: String,
) -> AppResult<BlockSenderResult> {
    state.account(&account_id).await?;
    let (rule, created) = rules.block_sender(&account_id, &sender_email)?;
    Ok(BlockSenderResult { rule, created })
}

/// Queries the IMAP server (`UID SEARCH FROM`) for every message from
/// `sender_email` (either in one folder or across all non-Sent/Drafts/Trash
/// folders of the account) and returns the exact server count and bound
/// `MessageRef`s for user confirmation.
#[tauri::command]
pub async fn sweep_sender_preview(
    state: State<'_, AppState>,
    account_id: String,
    sender_email: String,
    folder_path: Option<String>,
) -> AppResult<SweepPreview> {
    let email = sender_email.trim().to_ascii_lowercase();
    if email.is_empty()
        || !email.contains('@')
        || email
            .chars()
            .any(|c| c.is_control() || c.is_ascii_whitespace())
    {
        return Err(AppError::rejected(
            invalid::RULE_CONDITION_VALUE,
            "Enter a valid sender email address",
        ));
    }
    let account = state.account(&account_id).await?;
    let target_folders: Vec<String> = match folder_path {
        Some(f) if !f.trim().is_empty() => vec![f],
        _ => {
            let folders = state.folders(&account).await?;
            let list: Vec<String> = folders
                .iter()
                .filter(|f| {
                    f.selectable
                        && !matches!(
                            f.role,
                            Some(SpecialRole::Sent | SpecialRole::Drafts | SpecialRole::Trash)
                        )
                })
                .map(|f| f.path.clone())
                .collect();
            if list.is_empty() {
                vec![unified::INBOX.to_string()]
            } else {
                list
            }
        }
    };

    let (mut hits, complete) = state
        .with_session(&account_id, |s, _| {
            let (target_folders, email) = (target_folders.clone(), email.clone());
            Box::pin(async move {
                let mut all_hits = Vec::new();
                let mut all_complete = true;
                for path in &target_folders {
                    match imap::search_sender_in_folder(s, path, &email, SWEEP_FOLDER_LIMIT).await {
                        Ok((found, complete)) => {
                            all_hits.extend(found);
                            all_complete &= complete;
                        }
                        Err(e)
                            if same_mailbox(path, unified::INBOX)
                                || matches!(e, AppError::Network(_)) =>
                        {
                            return Err(e);
                        }
                        Err(_) => {
                            all_complete = false;
                        }
                    }
                }
                Ok((all_hits, all_complete))
            })
        })
        .await?;

    // Order newest first so `keep_latest` keeps the single most recent message.
    hits.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| b.uid.cmp(&a.uid)));
    let messages: Vec<MessageRef> = hits
        .into_iter()
        .map(|h| MessageRef {
            account_id: account_id.clone(),
            folder: h.folder,
            uid_validity: h.uid_validity,
            uid: h.uid,
        })
        .collect();
    let total_count = u32::try_from(messages.len()).unwrap_or(u32::MAX);
    Ok(SweepPreview {
        account_id,
        sender_email: email,
        total_count,
        messages,
        complete,
    })
}

/// Executes a confirmed sender sweep (delete or move to a folder), optionally
/// keeping the single newest message.
#[tauri::command]
pub async fn sweep_sender_execute(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    account_id: String,
    messages: Vec<MessageRef>,
    action: SweepAction,
    keep_latest: bool,
) -> AppResult<SweepResult> {
    if messages.iter().any(|m| m.account_id != account_id) {
        return Err(AppError::Invalid(
            "Sweep messages must belong to the same account".into(),
        ));
    }
    let mapping = state.account(&account_id).await?.special_folders;
    let kept_latest = keep_latest && !messages.is_empty();
    let targets = select_sweep_targets(&messages, keep_latest);
    if targets.is_empty() {
        return Ok(SweepResult {
            affected: 0,
            kept_latest,
        });
    }

    let mut affected: u32 = 0;
    for (folder, uids) in group_by_folder(&targets) {
        imap::ensure_source_not_contested(&mapping, &folder.folder)?;
        match &action {
            SweepAction::Delete => {
                state
                    .with_session_once(&account_id, |s, caps| {
                        let (folder, uids, mapping) =
                            (folder.clone(), uids.clone(), mapping.clone());
                        Box::pin(async move {
                            imap::delete_messages(s, caps, &folder, &uids, &mapping, true).await?;
                            Ok(())
                        })
                    })
                    .await?;
            }
            SweepAction::Move { target_folder } => {
                if same_mailbox(&folder.folder, target_folder) {
                    continue;
                }
                state
                    .with_session_once(&account_id, |s, caps| {
                        let (folder, uids, target) =
                            (folder.clone(), uids.clone(), target_folder.clone());
                        Box::pin(async move {
                            imap::move_messages(
                                s,
                                caps,
                                &folder,
                                &uids,
                                &target,
                                imap::MovePolicy::Any,
                            )
                            .await
                            .map(|_| ())
                            .map_err(AppError::from)
                        })
                    })
                    .await?;
            }
        }
        note_index(&account_id, cache.forget_messages(&folder, &uids));
        affected = affected.saturating_add(u32::try_from(uids.len()).unwrap_or(u32::MAX));
    }

    Ok(SweepResult {
        affected,
        kept_latest,
    })
}
