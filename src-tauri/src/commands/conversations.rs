//! Conversation threading commands (#211): listing grouped folder threads,
//! resolving thread members (including Sent replies on demand), and applying
//! folder-scoped actions across every member of a conversation.

use std::collections::{HashMap, HashSet};

use tauri::State;

use super::{MAX_PAGE_SIZE, note_index};
use crate::cache::{self, CacheStore, StoredRow};
use crate::conversations::{
    self, ConversationAction, ConversationActionResult, ConversationCursor, ConversationPage,
    ConversationRow,
};
use crate::error::{AppError, AppResult, invalid};
use crate::imap;
use crate::message_ref::{FolderRef, MessageRef, single_folder};
use crate::model::{AuthMethod, MessageFlag, SpecialRole};
use crate::state::AppState;
use crate::undo_move::{self, UndoHistory, UndoKind};

/// The single folder generation shared by `messages`, or a refusal when empty
/// or spanning multiple folders.
fn one_folder(messages: &[MessageRef]) -> AppResult<(FolderRef, Vec<u32>)> {
    single_folder(messages).ok_or_else(|| {
        AppError::rejected(
            invalid::MESSAGES_ONE_FOLDER,
            "Choose messages from one folder",
        )
    })
}

/// Reorders `members` according to a server `SORT` UID list while keeping any
/// member absent from `sorted_uids` in its original relative order at the end.
fn reorder_members(members: Vec<MessageRef>, sorted_uids: &[u32]) -> Vec<MessageRef> {
    let mut by_uid: HashMap<u32, MessageRef> = members.into_iter().map(|m| (m.uid, m)).collect();
    let mut out = Vec::with_capacity(by_uid.len());
    for &uid in sorted_uids {
        if let Some(m) = by_uid.remove(&uid) {
            out.push(m);
        }
    }
    let mut rest: Vec<MessageRef> = by_uid.into_values().collect();
    rest.sort_unstable_by_key(|a| std::cmp::Reverse(a.uid));
    out.extend(rest);
    out
}

/// Resolves the folder's rows after syncing with the server: uses the full
/// synced header index when enabled and matching the server's `UIDVALIDITY`,
/// or falls back to the freshly fetched server slice when the index is off.
fn resolve_folder_rows(
    cache: &CacheStore,
    account_id: &str,
    folder: &str,
    slice: &imap::Slice,
) -> AppResult<(FolderRef, Vec<StoredRow>, bool)> {
    let uv = slice.uid_validity.ok_or_else(|| {
        AppError::Imap("The server did not report UIDVALIDITY for this folder".into())
    })?;
    let folder_ref = FolderRef {
        account_id: account_id.to_owned(),
        folder: folder.to_owned(),
        uid_validity: uv,
    };
    if let Some(cached) = cache.snapshot(account_id, folder)
        && !cached.messages.is_empty()
        && cached.uid_validity == uv
    {
        let capped = cached.messages.len() >= cache::FOLDER_CAP
            || (slice.exists as usize) > cached.messages.len();
        return Ok((folder_ref, cached.messages, capped));
    }
    let rows: Vec<StoredRow> = slice.messages.iter().map(StoredRow::from_summary).collect();
    let capped = (slice.exists as usize) > rows.len();
    Ok((folder_ref, rows, capped))
}

/// Whether `folder_conversations` should sync with the server or reuse a
/// usable cached header-index snapshot when available.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Freshness {
    /// Always sync the newest folder slice from IMAP before grouping.
    Sync,
    /// Reuse a non-empty cached snapshot with a valid `UIDVALIDITY` if present,
    /// falling back to a server sync when the index is off or cold.
    Cached,
}

/// Returns whether `folder_conversations` must hit the server given the
/// requested `freshness` and whether a usable cached page exists.
fn should_sync_folder(freshness: Freshness, has_usable_cache: bool) -> bool {
    match freshness {
        Freshness::Sync => true,
        Freshness::Cached => !has_usable_cache,
    }
}

/// Loads the folder's conversations at the requested `freshness`.
///
/// `Freshness::Sync` always fetches the newest server slice via
/// `imap::list_slice`, resolves the folder rows, groups them, and enriches the
/// resulting rows with `to` and `has_attachments` from the fetched summaries.
/// `Freshness::Cached` groups directly from a non-empty cached snapshot with a
/// non-zero `UIDVALIDITY` without hitting the server (skipping
/// `enrich_from_summaries`), falling back to the sync path when the index is
/// off or cold.
async fn folder_conversations(
    state: &AppState,
    cache: &CacheStore,
    account_id: &str,
    folder: &str,
    freshness: Freshness,
) -> AppResult<(FolderRef, Vec<StoredRow>, Vec<ConversationRow>)> {
    let account = state.account(account_id).await?;
    let cached = cache
        .snapshot(account_id, folder)
        .filter(|page| !page.messages.is_empty() && page.uid_validity != 0);

    let (folder_ref, rows, capped, summaries) = if !should_sync_folder(freshness, cached.is_some())
        && let Some(cached) = cached
    {
        let folder_ref = FolderRef {
            account_id: account_id.to_owned(),
            folder: folder.to_owned(),
            uid_validity: cached.uid_validity,
        };
        let capped = cached.messages.len() >= cache::FOLDER_CAP;
        (folder_ref, cached.messages, capped, None)
    } else {
        let judge = state.judge(&account);
        let slice = state
            .with_session(account_id, |s, caps| {
                let (folder, judge) = (folder.to_owned(), judge.clone());
                let sync = cache.handle(account_id);
                Box::pin(async move {
                    imap::list_slice(s, caps, &folder, 0, MAX_PAGE_SIZE, sync, &judge).await
                })
            })
            .await?;
        let (folder_ref, rows, capped) = resolve_folder_rows(cache, account_id, folder, &slice)?;
        (folder_ref, rows, capped, Some(slice.messages))
    };

    if account.auth == AuthMethod::GoogleOauth && !rows.is_empty() {
        let missing: Vec<u32> = rows
            .iter()
            .filter(|r| r.gm_thread_id.is_none())
            .map(|r| r.uid)
            .collect();
        let fetched = if missing.is_empty() {
            HashMap::new()
        } else {
            let folder_name = folder.to_owned();
            let pairs = state
                .with_session(account_id, |s, caps| {
                    let (folder_name, missing) = (folder_name.clone(), missing.clone());
                    Box::pin(async move {
                        if !caps.gmail_ext {
                            return Ok(Vec::new());
                        }
                        s.examine(&folder_name).await?;
                        imap::gmail_thread_ids(s, caps, &missing).await
                    })
                })
                .await
                .unwrap_or_default();
            pairs.into_iter().collect()
        };
        if !fetched.is_empty() || rows.iter().any(|r| r.gm_thread_id.is_some()) {
            let mut grouped =
                conversations::group_gmail_threads(&folder_ref, &rows, &fetched, capped);
            if let Some(summaries) = summaries.as_deref() {
                conversations::enrich_from_summaries(&mut grouped, summaries);
            }
            return Ok((folder_ref, rows, grouped));
        }
    }

    let mut grouped = conversations::group_header_fallback(&folder_ref, &rows, capped);
    if let Some(summaries) = summaries.as_deref() {
        conversations::enrich_from_summaries(&mut grouped, summaries);
    }
    Ok((folder_ref, rows, grouped))
}

/// Lists one cursor-paged slice of grouped conversations for `account_id`/`folder`.
///
/// The first page (`cursor` is `None`) syncs the folder with the server and
/// enriches rows with `to` and `has_attachments` from the fetched summaries.
/// Later pages (`cursor` is `Some`) group from the cached header index when
/// available without hitting the server, so rows on later pages carry no `to`
/// or `has_attachments` (already true past the first 200 messages).
#[tauri::command]
pub async fn list_conversations(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    account_id: String,
    folder: String,
    cursor: Option<ConversationCursor>,
    limit: u32,
) -> AppResult<ConversationPage> {
    let limit = (limit as usize).clamp(1, MAX_PAGE_SIZE as usize);
    let freshness = if cursor.is_none() {
        Freshness::Sync
    } else {
        Freshness::Cached
    };
    let (_, _, grouped) =
        folder_conversations(&state, &cache, &account_id, &folder, freshness).await?;
    Ok(conversations::page(grouped, cursor.as_ref(), limit))
}

/// Resolves every message in the conversation anchored by `message`. When
/// `include_sent` is true, also searches the account's Sent folder by validated
/// threading headers so user replies appear in the open thread.
#[tauri::command]
pub async fn conversation_members(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    message: MessageRef,
    include_sent: bool,
) -> AppResult<Vec<MessageRef>> {
    let (folder_ref, rows, grouped) = folder_conversations(
        &state,
        &cache,
        &message.account_id,
        &message.folder,
        Freshness::Cached,
    )
    .await?;
    if folder_ref.uid_validity != message.uid_validity {
        return Err(AppError::StaleFolder);
    }
    let Some(conv) = grouped
        .into_iter()
        .find(|row| row.members.iter().any(|m| m.uid == message.uid))
    else {
        return Ok(vec![message]);
    };

    let mut members = conv.members;
    if members.len() > 1 {
        let uids: Vec<u32> = members.iter().map(|m| m.uid).collect();
        let folder_name = message.folder.clone();
        if let Ok(Some(sorted)) = state
            .with_session(&message.account_id, |s, caps| {
                let (folder_name, uids) = (folder_name.clone(), uids.clone());
                Box::pin(async move {
                    if !caps.sort {
                        return Ok(None);
                    }
                    s.examine(&folder_name).await?;
                    imap::sort_members(s, caps, &uids).await
                })
            })
            .await
        {
            members = reorder_members(members, &sorted);
        }
    }

    if include_sent {
        let member_uids: HashSet<u32> = members.iter().map(|m| m.uid).collect();
        let member_rows: Vec<&StoredRow> = rows
            .iter()
            .filter(|r| member_uids.contains(&r.uid))
            .collect();
        let header_ids = conversations::thread_header_ids(&member_rows);
        if !header_ids.is_empty() {
            let mapping = state.account(&message.account_id).await?.special_folders;
            let current_folder = message.folder.clone();
            if let Ok(Some(hits)) = state
                .with_session(&message.account_id, |s, caps| {
                    let (mapping, current_folder, header_ids) =
                        (mapping.clone(), current_folder.clone(), header_ids.clone());
                    Box::pin(async move {
                        let folders = imap::list_folders_mapped(s, caps, &mapping).await?;
                        if imap::role_at(&folders, &current_folder) == Some(SpecialRole::Sent) {
                            return Ok(None);
                        }
                        imap::sent_members(s, &folders, &header_ids).await
                    })
                })
                .await
                && let Some(sent_uv) = hits.uid_validity
            {
                let mut seen: HashSet<(String, u32, u32)> = members
                    .iter()
                    .map(|m| (m.folder.clone(), m.uid_validity, m.uid))
                    .collect();
                for uid in hits.uids {
                    if seen.insert((hits.folder.clone(), sent_uv, uid)) {
                        members.push(MessageRef {
                            account_id: message.account_id.clone(),
                            folder: hits.folder.clone(),
                            uid_validity: sent_uv,
                            uid,
                        });
                    }
                }
            }
        }
    }

    Ok(members)
}

/// Applies `action` to every member in `messages` (strictly scoped to one
/// folder generation; refuses cross-folder sets).
#[tauri::command]
pub async fn conversation_action(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    undo_history: State<'_, UndoHistory>,
    messages: Vec<MessageRef>,
    action: ConversationAction,
    target: Option<String>,
    allow_permanent: Option<bool>,
) -> AppResult<ConversationActionResult> {
    let (folder, uids) = one_folder(&messages)?;
    let applied = u32::try_from(uids.len()).unwrap_or(u32::MAX);
    let mut undo = None;

    match action {
        ConversationAction::MarkRead
        | ConversationAction::MarkUnread
        | ConversationAction::Flag
        | ConversationAction::Unflag => {
            let (flag, enabled) = match action {
                ConversationAction::MarkRead => (MessageFlag::Seen, true),
                ConversationAction::MarkUnread => (MessageFlag::Seen, false),
                ConversationAction::Flag => (MessageFlag::Flagged, true),
                ConversationAction::Unflag => (MessageFlag::Flagged, false),
                _ => unreachable!(),
            };
            state
                .with_session(&folder.account_id, |s, _| {
                    let (folder, uids) = (folder.clone(), uids.clone());
                    Box::pin(async move { imap::set_flag(s, &folder, &uids, flag, enabled).await })
                })
                .await?;
            note_index(
                &folder.account_id,
                cache.set_flag(&folder, &uids, flag, enabled),
            );
        }
        ConversationAction::Move => {
            let dest = target
                .as_deref()
                .map(str::trim)
                .filter(|t| !t.is_empty())
                .ok_or_else(|| AppError::Invalid("Choose a destination folder".into()))?
                .to_owned();
            if dest == folder.folder {
                return Ok(ConversationActionResult {
                    applied: 0,
                    folder,
                    undo: None,
                });
            }
            imap::ensure_source_not_contested(
                &state.account(&folder.account_id).await?.special_folders,
                &folder.folder,
            )?;
            let copy_uid = state
                .with_session_once(&folder.account_id, |s, caps| {
                    let (folder, uids, dest) = (folder.clone(), uids.clone(), dest.clone());
                    Box::pin(async move {
                        imap::move_messages(s, caps, &folder, &uids, &dest, imap::MovePolicy::Any)
                            .await
                            .map_err(AppError::from)
                    })
                })
                .await?;
            note_index(&folder.account_id, cache.forget_messages(&folder, &uids));
            undo = undo_move::same_account_moves(&folder, &dest, &uids, copy_uid)
                .and_then(|moves| undo_history.push(UndoKind::Move, moves));
        }
        ConversationAction::Archive => {
            let mapping = state.account(&folder.account_id).await?.special_folders;
            imap::ensure_source_not_contested(&mapping, &folder.folder)?;
            let moved = state
                .with_session_once(&folder.account_id, |s, caps| {
                    let (folder, uids, mapping) = (folder.clone(), uids.clone(), mapping.clone());
                    Box::pin(async move {
                        let folders = imap::list_folders_mapped(s, caps, &mapping).await?;
                        let archive = imap::require_role(&folders, SpecialRole::Archive)?;
                        if archive.path == folder.folder {
                            return Ok(None);
                        }
                        let copy_uid = imap::move_messages(
                            s,
                            caps,
                            &folder,
                            &uids,
                            &archive.path,
                            imap::MovePolicy::Any,
                        )
                        .await
                        .map_err(AppError::from)?;
                        Ok(Some((archive.path.clone(), copy_uid)))
                    })
                })
                .await?;
            let Some((archive_path, copy_uid)) = moved else {
                return Ok(ConversationActionResult {
                    applied: 0,
                    folder,
                    undo: None,
                });
            };
            note_index(&folder.account_id, cache.forget_messages(&folder, &uids));
            undo = undo_move::same_account_moves(&folder, &archive_path, &uids, copy_uid)
                .and_then(|moves| undo_history.push(UndoKind::Archive, moves));
        }
        ConversationAction::Delete => {
            let mapping = state.account(&folder.account_id).await?.special_folders;
            let permanent = allow_permanent.unwrap_or(false);
            let effect = state
                .with_session_once(&folder.account_id, |s, caps| {
                    let (folder, uids, mapping) = (folder.clone(), uids.clone(), mapping.clone());
                    Box::pin(async move {
                        imap::delete_messages(s, caps, &folder, &uids, &mapping, permanent).await
                    })
                })
                .await?;
            note_index(&folder.account_id, cache.forget_messages(&folder, &uids));
            if effect.outcome == imap::DeleteOutcome::Trashed {
                undo = effect
                    .target
                    .as_deref()
                    .and_then(|dest| {
                        undo_move::same_account_moves(&folder, dest, &uids, effect.copy_uid)
                    })
                    .and_then(|moves| undo_history.push(UndoKind::Trash, moves));
            }
        }
        ConversationAction::Junk => {
            let mapping = state.account(&folder.account_id).await?.special_folders;
            imap::ensure_source_not_contested(&mapping, &folder.folder)?;
            let (junk, copy_uid) = state
                .with_session_once(&folder.account_id, |s, caps| {
                    let (folder, uids, mapping) = (folder.clone(), uids.clone(), mapping.clone());
                    Box::pin(async move {
                        let folders = imap::list_folders_mapped(s, caps, &mapping).await?;
                        let junk = imap::spam_target(&folders, true)?;
                        if junk == folder.folder {
                            return Err(AppError::rejected(
                                invalid::FOLDER_SAME,
                                "The messages are already in that folder",
                            ));
                        }
                        let copy_uid =
                            imap::report_spam(s, caps, &folder, &uids, &junk, true).await?;
                        Ok((junk, copy_uid))
                    })
                })
                .await?;
            note_index(&folder.account_id, cache.forget_messages(&folder, &uids));
            undo = undo_move::same_account_moves(&folder, &junk, &uids, copy_uid)
                .and_then(|moves| undo_history.push(UndoKind::Junk, moves));
        }
    }

    Ok(ConversationActionResult {
        applied,
        folder,
        undo,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(folder: &str, uid: u32) -> MessageRef {
        MessageRef {
            account_id: "acc-1".into(),
            folder: folder.into(),
            uid_validity: 1,
            uid,
        }
    }

    #[test]
    fn conversation_action_refuses_members_across_folders() {
        assert!(one_folder(&[]).is_err());
        assert!(one_folder(&[msg("INBOX", 1), msg("Sent", 2)]).is_err());
        let (folder, uids) = one_folder(&[msg("INBOX", 10), msg("INBOX", 11)]).unwrap();
        assert_eq!(folder.folder, "INBOX");
        assert_eq!(uids, vec![10, 11]);
    }

    #[test]
    fn reorder_members_follows_sort_and_keeps_unlisted_tail() {
        let members = vec![msg("INBOX", 1), msg("INBOX", 2), msg("INBOX", 3)];
        let ordered = reorder_members(members, &[3, 1]);
        assert_eq!(
            ordered.iter().map(|m| m.uid).collect::<Vec<_>>(),
            vec![3, 1, 2]
        );
    }

    /// A fixed index key, so the test needs no credential store.
    struct TestKey;

    impl crate::cache::KeyProvider for TestKey {
        fn key(&self) -> AppResult<[u8; crate::sealed_store::KEY_LEN]> {
            Ok([7; crate::sealed_store::KEY_LEN])
        }
    }

    #[test]
    fn resolve_folder_rows_uses_fresh_slice_when_cache_is_cold_or_stale() {
        let dir = std::env::temp_dir().join(format!("mindy-conv-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cache = CacheStore::new(&dir, std::sync::Arc::new(TestKey));
        let slice = imap::Slice {
            exists: 1,
            uid_validity: Some(42),
            messages: vec![crate::model::MessageSummary {
                uid: 99,
                subject: "Fresh".into(),
                ..Default::default()
            }],
        };

        let (folder_ref, rows, capped) =
            resolve_folder_rows(&cache, "acc-1", "INBOX", &slice).unwrap();
        assert_eq!(folder_ref.uid_validity, 42);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].uid, 99);
        assert!(!capped);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn should_sync_folder_matrix() {
        assert!(should_sync_folder(Freshness::Sync, false));
        assert!(should_sync_folder(Freshness::Sync, true));
        assert!(should_sync_folder(Freshness::Cached, false));
        assert!(!should_sync_folder(Freshness::Cached, true));
    }
}
