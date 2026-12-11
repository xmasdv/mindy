//! Reading and changing messages. Every command that names a message takes a
//! [`MessageRef`] (or several): the UID is only meaningful together with the
//! folder generation (UIDVALIDITY) it was listed under, and `imap::select_bound`
//! refuses another generation with `AppError::StaleFolder` before anything is
//! fetched, flagged, copied, moved or expunged.

use tauri::{AppHandle, Manager, State};

use super::{MAX_PAGE_SIZE, SEARCH_LIMIT, UNIFIED_ACCOUNT_TIMEOUT, fan_out, note_index};
use crate::cache::{CacheStore, CachedPage};
use crate::cross_move::{self, MoveResult};
use crate::error::{AppError, AppResult, invalid};
use crate::imap;
use crate::message_ref::{FolderRef, MessageRef, group_by_folder, single_folder};
use crate::model::{MessageDetail, MessagePage};
use crate::search::{MAX_RESULTS, SearchFilters, SearchScope, build_criteria, merge_hits};
use crate::state::AppState;
use crate::trusted::{SenderCheck, TrustedSenders};
use crate::unified::{self, AccountPage, Criterion, Cursor, UnifiedFailure, UnifiedPage};

/// The folder generation shared by `messages`, or a refusal when they span several folders.
fn one_folder(messages: &[MessageRef]) -> AppResult<(FolderRef, Vec<u32>)> {
    single_folder(messages).ok_or_else(|| {
        AppError::rejected(
            invalid::MESSAGES_ONE_FOLDER,
            "Choose messages from one folder",
        )
    })
}

/// The locally cached headers of a folder (sender, subject, date, flags,
/// preview) with the UIDVALIDITY they belong to, newest first, without touching
/// the server. `None` when the index is off or the folder was never opened.
/// The interface shows these rows display-only until the server list replaces them.
#[tauri::command]
pub async fn cached_messages(
    cache: State<'_, CacheStore>,
    account_id: String,
    folder: String,
) -> AppResult<Option<CachedPage>> {
    Ok(cache.snapshot(&account_id, &folder))
}

/// Server truth for a page of a folder. With the local index on, only what
/// changed since the last visit is read from the server and the index is updated.
#[tauri::command]
pub async fn list_messages(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    account_id: String,
    folder: String,
    page: u32,
    page_size: u32,
) -> AppResult<MessagePage> {
    let page_size = page_size.clamp(1, MAX_PAGE_SIZE);
    let cache = &*cache;
    state
        .with_session(&account_id, |s| {
            let folder = folder.clone();
            let sync = cache.handle(&account_id);
            Box::pin(
                async move { imap::list_messages_synced(s, &folder, page, page_size, sync).await },
            )
        })
        .await
}

/// The INBOX of every account merged newest first. Accounts that cannot be
/// read are reported in `failures` instead of failing the call.
#[tauri::command]
pub async fn list_unified_inbox(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    page_size: u32,
    cursor: Option<Cursor>,
) -> AppResult<UnifiedPage> {
    let page_size = page_size.clamp(1, MAX_PAGE_SIZE);
    let cursor = cursor.unwrap_or_default();
    let state = &*state;
    let cache = &*cache;
    let accounts = state.accounts().await;
    let results = fan_out(&accounts, |account| {
        let id = account.id.clone();
        let offset = cursor.get(&id).copied().unwrap_or(0);
        async move {
            let fetched = state
                .with_session_for(&id, UNIFIED_ACCOUNT_TIMEOUT, |s| {
                    let sync = cache.handle(&id);
                    Box::pin(async move {
                        imap::list_offset_synced(s, unified::INBOX, offset, page_size, sync).await
                    })
                })
                .await;
            fetched.map(|found| (offset, found))
        }
    })
    .await;

    let mut pages = Vec::new();
    let mut failures = Vec::new();
    let mut total = 0u32;
    for (account_id, fetched) in results {
        match fetched {
            Ok((offset, (exists, uid_validity, messages))) => {
                total = total.saturating_add(exists);
                pages.push(AccountPage {
                    account_id,
                    offset,
                    total: exists,
                    uid_validity,
                    messages,
                });
            }
            Err(e) => failures.push(UnifiedFailure::of(account_id, &e)),
        }
    }
    let merged = unified::merge(pages, page_size as usize);
    let cursor = unified::next_cursor(&cursor, &merged);
    Ok(UnifiedPage {
        messages: merged.messages,
        cursor,
        failures,
        total,
    })
}

/// Unread or flagged messages across every account's INBOX, newest first.
/// Searched on the server each time and never stored. Accounts that cannot
/// be read are reported in `failures`.
#[tauri::command]
pub async fn search_unified(
    state: State<'_, AppState>,
    criterion: Criterion,
    limit: Option<u32>,
) -> AppResult<UnifiedPage> {
    let limit = limit.unwrap_or(SEARCH_LIMIT as u32).clamp(1, MAX_PAGE_SIZE) as usize;
    let state = &*state;
    let accounts = state.accounts().await;
    let results = fan_out(&accounts, |account| {
        let id = account.id.clone();
        async move {
            state
                .with_session_for(&id, UNIFIED_ACCOUNT_TIMEOUT, |s| {
                    Box::pin(async move {
                        imap::search_flag(s, unified::INBOX, criterion.keyword(), limit).await
                    })
                })
                .await
        }
    })
    .await;

    let mut pages = Vec::new();
    let mut failures = Vec::new();
    let mut total = 0u32;
    for (account_id, fetched) in results {
        match fetched {
            Ok((found, uid_validity, messages)) => {
                total = total.saturating_add(found);
                pages.push(AccountPage {
                    account_id,
                    offset: 0,
                    total: found,
                    uid_validity,
                    messages,
                });
            }
            Err(e) => failures.push(UnifiedFailure::of(account_id, &e)),
        }
    }
    let merged = unified::merge(pages, limit);
    Ok(UnifiedPage {
        messages: merged.messages,
        cursor: None,
        failures,
        total,
    })
}

/// Searches every account at once (INBOX only, or every folder), newest first,
/// at most `search::MAX_RESULTS` in total. Accounts that fail are reported in
/// `failures`; results are searched on the server and never stored.
#[tauri::command]
pub async fn search_all(
    state: State<'_, AppState>,
    query: String,
    filters: SearchFilters,
    scope: SearchScope,
) -> AppResult<UnifiedPage> {
    let criteria = build_criteria(&query, &filters)?;
    let state = &*state;
    let accounts = state.accounts().await;
    let results = fan_out(&accounts, |account| {
        let id = account.id.clone();
        let criteria = criteria.clone();
        let mapping = account.special_folders.clone();
        async move {
            state
                .with_session(&id, |s| {
                    let (id, criteria, mapping) = (id.clone(), criteria.clone(), mapping.clone());
                    Box::pin(async move {
                        imap::search_account(s, &id, scope, &criteria, MAX_RESULTS, &mapping).await
                    })
                })
                .await
        }
    })
    .await;

    let mut all_hits = Vec::new();
    let mut failures = Vec::new();
    let mut total = 0u32;
    for (account_id, searched) in results {
        match searched {
            Ok((hits, errors)) => {
                total = hits.iter().fold(total, |t, h| t.saturating_add(h.found));
                all_hits.extend(hits);
                if !errors.is_empty() {
                    failures.push(UnifiedFailure::of(
                        account_id,
                        &AppError::Refused(errors.join("; ")),
                    ));
                }
            }
            Err(e) => failures.push(UnifiedFailure::of(account_id, &e)),
        }
    }
    let messages = merge_hits(all_hits, MAX_RESULTS);
    Ok(UnifiedPage {
        messages,
        cursor: None,
        failures,
        total,
    })
}

#[tauri::command]
pub async fn search_messages(
    state: State<'_, AppState>,
    account_id: String,
    folder: String,
    query: String,
) -> AppResult<MessagePage> {
    let query = query.trim().to_string();
    state
        .with_session(&account_id, |s| {
            let folder = folder.clone();
            let query = query.clone();
            Box::pin(async move {
                if query.is_empty() {
                    imap::list_messages(s, &folder, 0, SEARCH_LIMIT as u32).await
                } else {
                    imap::search(s, &folder, &query, SEARCH_LIMIT).await
                }
            })
        })
        .await
}

/// Opens a message (and so marks it seen). The ref must be the generation the
/// message was listed under; a message above the size cap is refused.
#[tauri::command]
pub async fn get_message(
    state: State<'_, AppState>,
    trusted: State<'_, TrustedSenders>,
    cache: State<'_, CacheStore>,
    message: MessageRef,
    allow_remote_images: Option<bool>,
) -> AppResult<MessageDetail> {
    let allow = allow_remote_images.unwrap_or(false);
    let raw = state
        .with_session(&message.account_id, |s| {
            let message = message.clone();
            Box::pin(async move { imap::fetch_raw(s, &message, false).await })
        })
        .await?;
    // A trusted address only counts for a message its receiving server
    // authenticated (dmarc=pass for the From domain); the list is never handed
    // to the renderer as is. A settings file that cannot be read fails closed:
    // images stay blocked.
    let check = SenderCheck::from_headers(&raw, false, None);
    let honored = trusted.honored(&check).unwrap_or_else(|e| {
        crate::logging::log(
            &message.account_id,
            "trusted-senders",
            &format!("unavailable: {e}"),
        );
        Vec::new()
    });
    let mut detail = imap::parse_message(&raw, &message, allow, &honored)?;
    // Remote images never load in Junk, trusted sender or not. The folder role
    // is only looked up when images would otherwise be shown.
    if detail.remote_images == crate::model::RemoteImages::Shown {
        let mapping = state.account(&message.account_id).await?.special_folders;
        let in_junk = state
            .with_session(&message.account_id, |s| {
                let (folder, mapping) = (message.folder.clone(), mapping.clone());
                Box::pin(async move { imap::is_junk_folder(s, &folder, &mapping).await })
            })
            .await?;
        if in_junk {
            detail = imap::parse_message_in(&raw, &message, allow, &honored, true)?;
        }
    }
    // Reading marks the message seen on the server; the index mirrors that.
    note_index(&message.account_id, cache.opened(&message));
    Ok(detail)
}

/// Fetch a separate print view with remote content blocked even for trusted senders.
#[tauri::command]
pub async fn get_print_message(
    state: State<'_, AppState>,
    message: MessageRef,
) -> AppResult<MessageDetail> {
    state
        .with_session(&message.account_id, |s| {
            let message = message.clone();
            Box::pin(async move {
                let raw = imap::fetch_raw(s, &message, true).await?;
                imap::parse_message(&raw, &message, false, &[])
            })
        })
        .await
}

/// Sets or clears a flag on messages. Messages of several folders are handled
/// one folder generation at a time, each bound by its own `select_bound`.
#[tauri::command]
pub async fn set_flag(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    messages: Vec<MessageRef>,
    flag: String,
    enabled: bool,
) -> AppResult<()> {
    for (folder, uids) in group_by_folder(&messages) {
        state
            .with_session(&folder.account_id, |s| {
                let (folder, uids, flag) = (folder.clone(), uids.clone(), flag.clone());
                Box::pin(async move { imap::set_flag(s, &folder, &uids, &flag, enabled).await })
            })
            .await?;
        note_index(
            &folder.account_id,
            cache.set_flag(&folder, &uids, &flag, enabled),
        );
    }
    Ok(())
}

/// A toast button that changes mail: \Flagged, or a move to Trash. The target
/// is a [`MessageRef`], so both are bound to the UIDVALIDITY the toast was
/// shown under (`select_bound`). Delete only ever moves to the Trash folder
/// with the server's native MOVE (never an EXPUNGE, so it refuses when the
/// server lacks MOVE, there is no Trash, or the message is already in it).
pub async fn run_toast_action(
    app: &AppHandle,
    kind: crate::notifications::ToastActionKind,
    target: &crate::notifications::ToastTarget,
) -> AppResult<()> {
    use crate::notifications::ToastActionKind;
    let state = app.state::<AppState>();
    let cache = app.state::<CacheStore>();
    let folder = target.folder_ref();
    let uid = target.uid;
    match kind {
        ToastActionKind::Reply => Err(AppError::Invalid(
            "Reply is handled by the interface".into(),
        )),
        ToastActionKind::Flag => {
            state
                .with_session(&target.account_id, |s| {
                    let folder = folder.clone();
                    Box::pin(
                        async move { imap::set_flag(s, &folder, &[uid], "flagged", true).await },
                    )
                })
                .await?;
            note_index(
                &target.account_id,
                cache.set_flag(&folder, &[uid], "flagged", true),
            );
            Ok(())
        }
        ToastActionKind::Delete => {
            let mapping = state.account(&target.account_id).await?.special_folders;
            imap::ensure_source_not_contested(&mapping, &target.folder)?;
            state
                .with_session_once(&target.account_id, |s| {
                    let (folder, mapping) = (folder.clone(), mapping.clone());
                    Box::pin(async move {
                        let folders = imap::list_folders_mapped(s, &mapping).await?;
                        let trash = folders
                            .iter()
                            .find(|f| f.role.as_deref() == Some("trash") && f.selectable)
                            .map(|f| f.path.clone())
                            .ok_or_else(|| AppError::SpecialFolderMissing("trash".into()))?;
                        if trash == folder.folder {
                            return Err(AppError::Refused(
                                "The message is already in the Trash".into(),
                            ));
                        }
                        imap::move_messages(
                            s,
                            &folder,
                            &[uid],
                            &trash,
                            imap::MovePolicy::NativeOnly,
                        )
                        .await
                        .map_err(AppError::from)
                    })
                })
                .await?;
            note_index(&target.account_id, cache.forget_messages(&folder, &[uid]));
            Ok(())
        }
    }
}

/// Moves messages of one folder to another folder of the same account.
#[tauri::command]
pub async fn move_messages(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    messages: Vec<MessageRef>,
    target: String,
) -> AppResult<()> {
    let (folder, uids) = one_folder(&messages)?;
    if target == folder.folder {
        return Ok(());
    }
    // Archive, junk and every other move share this guard: no source folder in a conflicting mapping.
    imap::ensure_source_not_contested(
        &state.account(&folder.account_id).await?.special_folders,
        &folder.folder,
    )?;
    state
        .with_session_once(&folder.account_id, |s| {
            let (folder, uids, target) = (folder.clone(), uids.clone(), target.clone());
            Box::pin(async move {
                imap::move_messages(s, &folder, &uids, &target, imap::MovePolicy::Any)
                    .await
                    .map_err(AppError::from)
            })
        })
        .await?;
    note_index(&folder.account_id, cache.forget_messages(&folder, &uids));
    Ok(())
}

/// Moves messages to a folder of another account, one at a time: copy to the
/// target, then remove the original by UID. Each step runs once (an APPEND
/// is never replayed); the result lists the outcome of every message. The
/// messages' refs bind the source folder to the generation the UIDs came from:
/// a different one is refused before anything is fetched.
#[tauri::command]
pub async fn move_across_accounts(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    messages: Vec<MessageRef>,
    target_account_id: String,
    target_folder: String,
) -> AppResult<Vec<MoveResult>> {
    use cross_move::MoveStatus;
    const LOST: &str = "not attempted because the connection was lost";
    let (source, uids) = one_folder(&messages)?;
    imap::ensure_source_not_contested(
        &state.account(&source.account_id).await?.special_folders,
        &source.folder,
    )?;
    if source.account_id == target_account_id && source.folder == target_folder {
        return Err(AppError::rejected(
            invalid::FOLDER_SAME,
            "Choose a different folder",
        ));
    }
    let mut results: Vec<MoveResult> = Vec::with_capacity(uids.len());
    // Why the rest of the batch was not attempted, once something stops it.
    let mut stopped: Option<&str> = None;
    for &uid in &uids {
        let read = state
            .with_session(&source.account_id, |s| {
                let folder = source.clone();
                Box::pin(async move { cross_move::read_source(s, &folder, uid).await })
            })
            .await;
        let message = match read {
            Ok(message) => message,
            Err(e) => {
                results.push(cross_move::failed_read(uid, &e));
                match e {
                    AppError::Network(_) => stopped = Some(LOST),
                    AppError::StaleFolder => stopped = Some(cross_move::STALE_FOLDER),
                    _ => {}
                }
                if stopped.is_some() {
                    break;
                }
                continue;
            }
        };
        let stored = state
            .with_session_once(&target_account_id, |s| {
                let (folder, message) = (target_folder.clone(), message.clone());
                Box::pin(async move { cross_move::store_copy(s, &folder, &message).await })
            })
            .await;
        if let Err(e) = stored {
            results.push(cross_move::failed(uid, &e));
            if matches!(e, AppError::Network(_)) {
                stopped = Some(LOST);
                break;
            }
            continue;
        }
        let removal = state
            .with_session_once(&source.account_id, |s| {
                let folder = source.clone();
                Box::pin(async move { cross_move::remove_source(s, &folder, uid).await })
            })
            .await;
        let broken = matches!(removal, Err(AppError::Network(_)));
        let result = cross_move::after_removal(uid, removal);
        if result.status == MoveStatus::Moved {
            note_index(&source.account_id, cache.forget_messages(&source, &[uid]));
        }
        results.push(result);
        if broken {
            stopped = Some(LOST);
            break;
        }
    }
    if let Some(why) = stopped {
        for &uid in &uids[results.len()..] {
            results.push(MoveResult {
                uid,
                status: MoveStatus::Failed,
                reason: Some(why.into()),
            });
        }
    }
    Ok(results)
}

/// Moves messages to Trash, or deletes them for good when they already are in
/// it (only with `allow_permanent`, which is true after the user confirmed).
#[tauri::command]
pub async fn delete_messages(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    messages: Vec<MessageRef>,
    allow_permanent: bool,
) -> AppResult<imap::DeleteOutcome> {
    let (folder, uids) = one_folder(&messages)?;
    let mapping = state.account(&folder.account_id).await?.special_folders;
    let outcome = state
        .with_session_once(&folder.account_id, |s| {
            let (folder, uids, mapping) = (folder.clone(), uids.clone(), mapping.clone());
            Box::pin(async move {
                imap::delete_messages(s, &folder, &uids, &mapping, allow_permanent).await
            })
        })
        .await?;
    note_index(&folder.account_id, cache.forget_messages(&folder, &uids));
    Ok(outcome)
}

/// "Es spam" / "No es spam": marks (spam only) read, sets or clears the
/// $Junk / $NotJunk keywords when the mailbox allows them, then moves the
/// messages to the resolved Junk folder (spam) or INBOX. Bound to the
/// UIDVALIDITY of the refs; a contested source is refused.
#[tauri::command]
pub async fn report_spam(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    messages: Vec<MessageRef>,
    spam: bool,
) -> AppResult<()> {
    let (folder, uids) = one_folder(&messages)?;
    let mapping = state.account(&folder.account_id).await?.special_folders;
    imap::ensure_source_not_contested(&mapping, &folder.folder)?;
    state
        .with_session_once(&folder.account_id, |s| {
            let (folder, uids, mapping) = (folder.clone(), uids.clone(), mapping.clone());
            Box::pin(async move {
                let folders = imap::list_folders_mapped(s, &mapping).await?;
                let target = imap::spam_target(&folders, spam)?;
                if target == folder.folder {
                    return Err(AppError::rejected(
                        invalid::FOLDER_SAME,
                        "The messages are already in that folder",
                    ));
                }
                imap::report_spam(s, &folder, &uids, &target, spam).await
            })
        })
        .await?;
    note_index(&folder.account_id, cache.forget_messages(&folder, &uids));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(folder: &str, validity: u32, uid: u32) -> MessageRef {
        MessageRef {
            account_id: "a".into(),
            folder: folder.into(),
            uid_validity: validity,
            uid,
        }
    }

    #[test]
    fn commands_that_need_one_folder_refuse_a_mix_or_nothing() {
        assert!(one_folder(&[]).is_err());
        assert!(one_folder(&[r("INBOX", 1, 1), r("Sent", 1, 2)]).is_err());
        assert!(
            one_folder(&[r("INBOX", 1, 1), r("INBOX", 2, 2)]).is_err(),
            "another generation is another folder"
        );
        let (folder, uids) = one_folder(&[r("INBOX", 1, 1), r("INBOX", 1, 2)]).unwrap();
        assert_eq!(
            (folder.folder.as_str(), folder.uid_validity, uids),
            ("INBOX", 1, vec![1, 2])
        );
    }

    #[test]
    fn a_message_ref_without_uid_validity_does_not_even_deserialize() {
        let bare = serde_json::json!({ "accountId": "a", "folder": "INBOX", "uid": 1 });
        assert!(serde_json::from_value::<MessageRef>(bare).is_err());
        let args = serde_json::json!([{ "accountId": "a", "folder": "INBOX", "uid": 1 }]);
        assert!(serde_json::from_value::<Vec<MessageRef>>(args).is_err());
    }

    /// A trusted address only lends its trust to a message the receiving server
    /// authenticated (`dmarc=pass` for the From domain); the same message without
    /// that verdict, or in Junk, keeps its images blocked.
    #[test]
    fn a_trusted_sender_is_honored_only_for_a_verified_message() {
        use crate::model::RemoteImages;
        use crate::test_support::TempDir;
        let dir = TempDir::new();
        let store = TrustedSenders::new(&dir.0);
        store.add("ana@example.com").unwrap();
        let body = "From: Ana <ana@example.com>\r\nSubject: hi\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<img src=\"https://img.example/x.png\"><p>hello</p>";
        let verified = format!(
            "Authentication-Results: mx.example.com; dmarc=pass header.from=example.com\r\n{body}"
        );
        let at = r("INBOX", 1, 7);
        let shown_for = |raw: &str, in_junk: bool| {
            let check = SenderCheck::from_headers(raw.as_bytes(), in_junk, None);
            let honored = store.honored(&check).unwrap();
            imap::parse_message_in(raw.as_bytes(), &at, false, &honored, in_junk)
                .unwrap()
                .remote_images
        };
        assert_eq!(shown_for(&verified, false), RemoteImages::Shown);
        assert_eq!(shown_for(body, false), RemoteImages::Blocked);
        assert_eq!(shown_for(&verified, true), RemoteImages::Blocked);
    }

    #[test]
    fn print_view_blocks_remote_images() {
        let raw = b"From: test@example.test\r\nSubject: fixture\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<img src=\"https://example.test/tracker\"><p>hello</p>";
        let detail = imap::parse_message(raw, &r("INBOX", 1, 7), false, &[]).unwrap();
        assert!(!detail.html.contains("https://example.test/tracker"));
        assert!(detail.html.contains("hello"));
        // The detail carries the identity it was read under.
        assert_eq!(detail.message, r("INBOX", 1, 7));
        let json = serde_json::to_value(&detail).unwrap();
        assert_eq!(json["accountId"], "a");
        assert_eq!(json["uidValidity"], 1);
        assert_eq!(json["uid"], 7);
        assert_eq!(json["folder"], "INBOX");
    }
}
