//! Reading and changing messages. Every command that names a message takes a
//! [`MessageRef`] (or several): the UID is only meaningful together with the
//! folder generation (UIDVALIDITY) it was listed under, and `imap::select_bound`
//! refuses another generation with `AppError::StaleFolder` before anything is
//! fetched, flagged, copied, moved or expunged.

use tauri::{AppHandle, Manager, State};

use super::{MAX_PAGE_SIZE, SEARCH_LIMIT, fan_out, note_index};
use crate::cache::{CacheStore, CachedPage};
use crate::cross_move::{self, MoveResult};
use crate::error::{AppError, AppResult, Capability, Cause, invalid};
use crate::imap;
use crate::message_ref::{FolderRef, MessageRef, group_by_folder, single_folder};
use crate::model::{MessageDetail, MessageFlag, MessagePage, MessageSummary, same_mailbox};
use crate::search::{MAX_RESULTS, SearchFilters, SearchScope, build_criteria, merge_hits};
use crate::state::AppState;
use crate::trusted::{SenderCheck, TrustedSenders};
use crate::undo_move::{
    self, DestCheck, MovedMessage, UndoHistory, UndoKind, UndoOutcome, UndoRefusal,
};
use crate::unified::{self, AccountPage, Criterion, Cursor, UnifiedFailure, UnifiedPage};

/// One account's answer to a unified listing or search.
struct Fetched {
    offset: u32,
    total: u32,
    uid_validity: Option<u32>,
    messages: Vec<MessageSummary>,
    complete: bool,
}

/// What a fan-out over accounts produced: the pages that answered, the
/// accounts that did not and the combined size.
struct Collected {
    pages: Vec<AccountPage>,
    failures: Vec<UnifiedFailure>,
    total: u32,
    complete: bool,
}

/// The one way every unified view turns per-account outcomes into pages and failures.
fn collect_pages(results: Vec<(String, AppResult<Fetched>)>) -> Collected {
    let mut out = Collected {
        pages: Vec::new(),
        failures: Vec::new(),
        total: 0,
        complete: true,
    };
    for (account_id, fetched) in results {
        match fetched {
            Ok(f) => {
                out.total = out.total.saturating_add(f.total);
                out.complete &= f.complete;
                out.pages.push(AccountPage {
                    account_id,
                    offset: f.offset,
                    total: f.total,
                    uid_validity: f.uid_validity,
                    messages: f.messages,
                });
            }
            Err(e) => out.failures.push(UnifiedFailure::of(account_id, &e)),
        }
    }
    out
}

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
    let account = state.account(&account_id).await?;
    let judge = state.judge(&account);
    let slice = state
        .with_session(&account_id, |s, caps| {
            let (folder, judge) = (folder.clone(), judge.clone());
            let sync = cache.handle(&account_id);
            Box::pin(async move {
                let skip = page.saturating_mul(page_size);
                imap::list_slice(s, caps, &folder, skip, page_size, sync, &judge).await
            })
        })
        .await?;
    Ok(slice.into_page(&folder, page, page_size))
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
    let results = fan_out(&accounts, |account, limit| {
        let id = account.id.clone();
        let judge = state.judge(account);
        let offset = cursor.get(&id).copied().unwrap_or(0);
        async move {
            let slice = state
                .with_session_for(&id, limit, |s, caps| {
                    let (sync, judge) = (cache.handle(&id), judge.clone());
                    Box::pin(async move {
                        imap::list_slice(s, caps, unified::INBOX, offset, page_size, sync, &judge)
                            .await
                    })
                })
                .await?;
            Ok(Fetched {
                offset,
                total: slice.exists,
                uid_validity: slice.uid_validity,
                messages: slice.messages,
                complete: true,
            })
        }
    })
    .await;

    let collected = collect_pages(results);
    let merged = unified::merge(collected.pages, page_size as usize);
    let cursor = unified::next_cursor(&cursor, &merged);
    Ok(UnifiedPage {
        messages: merged.messages,
        cursor,
        failures: collected.failures,
        total: collected.total,
        matches: None,
        complete: None,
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
    let results = fan_out(&accounts, |account, per_account| {
        let id = account.id.clone();
        let judge = state.judge(account);
        async move {
            let hits = state
                .with_session_for(&id, per_account, |s, caps| {
                    let judge = judge.clone();
                    Box::pin(async move {
                        imap::search_flag(
                            s,
                            caps,
                            unified::INBOX,
                            criterion.keyword(),
                            limit,
                            &judge,
                        )
                        .await
                    })
                })
                .await?;
            Ok(Fetched {
                offset: 0,
                total: hits.found,
                uid_validity: hits.uid_validity,
                messages: hits.messages,
                complete: hits.complete,
            })
        }
    })
    .await;

    let collected = collect_pages(results);
    let merged = unified::merge(collected.pages, limit);
    Ok(UnifiedPage {
        messages: merged.messages,
        cursor: None,
        failures: collected.failures,
        total: collected.total,
        matches: Some(collected.total),
        complete: Some(collected.complete),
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
    let results = fan_out(&accounts, |account, limit| {
        let id = account.id.clone();
        let criteria = criteria.clone();
        let judge = state.judge(account);
        async move {
            state
                .with_session_for(&id, limit, |s, caps| {
                    let (id, criteria, judge) = (id.clone(), criteria.clone(), judge.clone());
                    Box::pin(async move {
                        imap::search_account(s, caps, &id, scope, &criteria, MAX_RESULTS, &judge)
                            .await
                    })
                })
                .await
        }
    })
    .await;

    let mut all_hits = Vec::new();
    let mut failures = Vec::new();
    let mut total = 0u32;
    let mut all_folders_complete = true;
    for (account_id, searched) in results {
        match searched {
            Ok((hits, errors)) => {
                for h in &hits {
                    total = total.saturating_add(h.found);
                    all_folders_complete &= h.complete;
                }
                all_hits.extend(hits);
                // One failure per account: the first folder's typed error.
                if let Some(first) = errors.first() {
                    failures.push(UnifiedFailure::of(account_id, first));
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
        matches: Some(total),
        complete: Some(all_folders_complete),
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
    let judge = state.judge(&state.account(&account_id).await?);
    state
        .with_session(&account_id, |s, caps| {
            let (folder, query, judge) = (folder.clone(), query.clone(), judge.clone());
            Box::pin(async move {
                if query.is_empty() {
                    let limit = SEARCH_LIMIT as u32;
                    let slice = imap::list_slice(s, caps, &folder, 0, limit, None, &judge).await?;
                    Ok(slice.into_page(&folder, 0, limit))
                } else {
                    imap::search(s, caps, &folder, &query, SEARCH_LIMIT, &judge).await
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
    let account = state.account(&message.account_id).await?;
    let (raw, seen, flagged) = state
        .with_session(&message.account_id, |s, _| {
            let message = message.clone();
            Box::pin(async move {
                use async_imap::types::Flag;
                use futures::TryStreamExt;
                imap::select_bound(s, &message.folder_ref(), true).await?;
                let uid = message.uid.to_string();
                let mut stream = s.uid_fetch(&uid, "(UID FLAGS)").await?;
                let mut seen = false;
                let mut flagged = false;
                while let Some(f) = stream.try_next().await? {
                    if f.uid == Some(message.uid) {
                        seen = f.flags().any(|fl| fl == Flag::Seen);
                        flagged = f.flags().any(|fl| fl == Flag::Flagged);
                    }
                }
                drop(stream);
                let raw = imap::fetch_raw(s, &message, false).await?;
                Ok((raw, seen, flagged))
            })
        })
        .await?;
    // The folder's role comes from the folders the account already holds, not
    // from a LIST per open (the INBOX never is Junk, so it needs none).
    let in_junk = !same_mailbox(&message.folder, unified::INBOX)
        && imap::is_junk(&state.folders(&account).await?, &message.folder);
    // A trusted address only counts for a message its receiving server
    // authenticated (dmarc=pass for the From domain, stated by the account's
    // authserv-id), by the very verdict the listing used; the list is never
    // handed to the renderer as is. A settings file that cannot be read fails
    // closed: images stay blocked. Remote images never load in Junk.
    let check = SenderCheck::from_headers(&raw, in_junk, account.authserv_id.as_deref());
    let honored = trusted.honored(&check).unwrap_or_else(|e| {
        crate::logging::log_error(
            &message.account_id,
            crate::logging::Stage::TrustedSenders,
            &e,
        );
        Vec::new()
    });
    let mut detail = imap::parse_message(&raw, &message, allow, &honored, in_junk)?;
    let displayed = detail.from.first().map(|a| a.email.as_str());
    detail.seen = seen;
    detail.flagged = flagged;
    detail.sender_state = check.for_displayed(displayed).state();
    detail.unsubscribe =
        crate::subscriptions::parse_message_unsubscribe(&raw, in_junk, &detail.sender_state);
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
        .with_session(&message.account_id, |s, _| {
            let message = message.clone();
            Box::pin(async move {
                let raw = imap::fetch_raw(s, &message, true).await?;
                imap::parse_message(&raw, &message, false, &[], false)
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
    flag: MessageFlag,
    enabled: bool,
) -> AppResult<()> {
    for (folder, uids) in group_by_folder(&messages) {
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
                .with_session(&target.account_id, |s, _| {
                    let folder = folder.clone();
                    Box::pin(async move {
                        imap::set_flag(s, &folder, &[uid], MessageFlag::Flagged, true).await
                    })
                })
                .await?;
            note_index(
                &target.account_id,
                cache.set_flag(&folder, &[uid], MessageFlag::Flagged, true),
            );
            Ok(())
        }
        ToastActionKind::Delete => {
            let mapping = state.account(&target.account_id).await?.special_folders;
            imap::ensure_source_not_contested(&mapping, &target.folder)?;
            state
                .with_session_once(&target.account_id, |s, caps| {
                    let (folder, mapping) = (folder.clone(), mapping.clone());
                    Box::pin(async move {
                        let folders = imap::list_folders_mapped(s, caps, &mapping).await?;
                        // The same plan as the delete command; here a message already in Trash is refused.
                        match imap::delete_plan(&folders, &folder.folder)? {
                            imap::DeletePlan::ExpungeInPlace => Err(AppError::rejected(
                                invalid::MESSAGE_IN_TRASH,
                                "The message is already in the Trash",
                            )),
                            imap::DeletePlan::MoveTo(trash) => imap::move_messages(
                                s,
                                caps,
                                &folder,
                                &[uid],
                                &trash,
                                imap::MovePolicy::NativeOnly,
                            )
                            .await
                            .map(|_| ())
                            .map_err(AppError::from),
                        }
                    })
                })
                .await?;
            note_index(&target.account_id, cache.forget_messages(&folder, &[uid]));
            Ok(())
        }
    }
}

/// Moves messages of one folder to another folder of the same account.
/// Returns a session undo group id when the server reported an exact `COPYUID` mapping.
#[tauri::command]
pub async fn move_messages(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    undo_history: State<'_, UndoHistory>,
    messages: Vec<MessageRef>,
    target: String,
) -> AppResult<Option<u32>> {
    let (folder, uids) = one_folder(&messages)?;
    if target == folder.folder {
        return Ok(None);
    }
    // Archive, junk and every other move share this guard: no source folder in a conflicting mapping.
    imap::ensure_source_not_contested(
        &state.account(&folder.account_id).await?.special_folders,
        &folder.folder,
    )?;
    let copy_uid = state
        .with_session_once(&folder.account_id, |s, caps| {
            let (folder, uids, target) = (folder.clone(), uids.clone(), target.clone());
            Box::pin(async move {
                imap::move_messages(s, caps, &folder, &uids, &target, imap::MovePolicy::Any)
                    .await
                    .map_err(AppError::from)
            })
        })
        .await?;
    note_index(&folder.account_id, cache.forget_messages(&folder, &uids));
    let undo = undo_move::same_account_moves(&folder, &target, &uids, copy_uid)
        .and_then(|moves| undo_history.push(UndoKind::Move, moves));
    Ok(undo)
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
    undo_history: State<'_, UndoHistory>,
    messages: Vec<MessageRef>,
    target_account_id: String,
    target_folder: String,
) -> AppResult<Vec<MoveResult>> {
    use cross_move::MoveStatus;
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
    let mut undo_moves: Vec<MovedMessage> = Vec::with_capacity(uids.len());
    let mut all_mapped = true;
    // Why the rest of the batch was not attempted, once something stops it.
    let mut stopped: Option<Cause> = None;
    for &uid in &uids {
        let read = state
            .with_session(&source.account_id, |s, _| {
                let folder = source.clone();
                Box::pin(async move { cross_move::read_source(s, &folder, uid).await })
            })
            .await;
        let message = match read {
            Ok(message) => message,
            Err(e) => {
                all_mapped = false;
                results.push(cross_move::failed_read(uid, &e));
                if matches!(e, AppError::Network(_) | AppError::StaleFolder) {
                    stopped = Some(cross_move::not_attempted(&e));
                    break;
                }
                continue;
            }
        };
        let stored = state
            .with_session_once(&target_account_id, |s, _| {
                let (folder, message) = (target_folder.clone(), message.clone());
                Box::pin(async move { cross_move::store_copy(s, &folder, &message).await })
            })
            .await;
        let append_uid = match stored {
            Ok(append_uid) => append_uid,
            Err(e) => {
                all_mapped = false;
                results.push(cross_move::failed(uid, &e));
                if matches!(e, AppError::Network(_)) {
                    stopped = Some(cross_move::not_attempted(&e));
                    break;
                }
                continue;
            }
        };
        let removal = state
            .with_session_once(&source.account_id, |s, caps| {
                let folder = source.clone();
                Box::pin(async move { cross_move::remove_source(s, caps, &folder, uid).await })
            })
            .await;
        let broken = match &removal {
            Err(e @ AppError::Network(_)) => Some(cross_move::not_attempted(e)),
            _ => None,
        };
        let result = cross_move::after_removal(uid, removal);
        if result.status == MoveStatus::Moved {
            note_index(&source.account_id, cache.forget_messages(&source, &[uid]));
            if let Some((dest_uv, dest_uid)) = append_uid
                && dest_uv != 0
                && dest_uid != 0
            {
                undo_moves.push(MovedMessage {
                    source: source.clone(),
                    dest: MessageRef {
                        account_id: target_account_id.clone(),
                        folder: target_folder.clone(),
                        uid_validity: dest_uv,
                        uid: dest_uid,
                    },
                    cross_account: true,
                });
            } else {
                all_mapped = false;
            }
        } else {
            all_mapped = false;
        }
        results.push(result);
        if broken.is_some() {
            stopped = broken;
            break;
        }
    }
    if let Some(why) = stopped {
        all_mapped = false;
        for &uid in &uids[results.len()..] {
            results.push(MoveResult {
                uid,
                status: MoveStatus::Failed,
                reason: Some(why.clone()),
                undo: None,
            });
        }
    }
    if all_mapped
        && !undo_moves.is_empty()
        && let Some(id) = undo_history.push(UndoKind::Move, undo_moves)
    {
        for result in &mut results {
            if result.status == MoveStatus::Moved {
                result.undo = Some(id);
            }
        }
    }
    Ok(results)
}

/// Moves messages to Trash, or deletes them for good when they already are in
/// it (only with `allow_permanent`, which is true after the user confirmed).
/// Permanent deletes never return an undo group id.
#[tauri::command]
pub async fn delete_messages(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    undo_history: State<'_, UndoHistory>,
    messages: Vec<MessageRef>,
    allow_permanent: bool,
) -> AppResult<imap::DeleteResult> {
    let (folder, uids) = one_folder(&messages)?;
    let mapping = state.account(&folder.account_id).await?.special_folders;
    let effect = state
        .with_session_once(&folder.account_id, |s, caps| {
            let (folder, uids, mapping) = (folder.clone(), uids.clone(), mapping.clone());
            Box::pin(async move {
                imap::delete_messages(s, caps, &folder, &uids, &mapping, allow_permanent).await
            })
        })
        .await?;
    note_index(&folder.account_id, cache.forget_messages(&folder, &uids));
    let undo = if effect.outcome == imap::DeleteOutcome::Trashed {
        effect
            .target
            .as_deref()
            .and_then(|target| {
                undo_move::same_account_moves(&folder, target, &uids, effect.copy_uid)
            })
            .and_then(|moves| undo_history.push(UndoKind::Trash, moves))
    } else {
        None
    };
    Ok(imap::DeleteResult {
        outcome: effect.outcome,
        undo,
    })
}

/// "Es spam" / "No es spam": marks (spam only) read, sets or clears the
/// $Junk / $NotJunk keywords when the mailbox allows them, then moves the
/// messages to the resolved Junk folder (spam) or INBOX. Bound to the
/// UIDVALIDITY of the refs; a contested source is refused.
/// Returns a session undo group id when the server reported an exact `COPYUID` mapping.
#[tauri::command]
pub async fn report_spam(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    undo_history: State<'_, UndoHistory>,
    messages: Vec<MessageRef>,
    spam: bool,
) -> AppResult<Option<u32>> {
    let (folder, uids) = one_folder(&messages)?;
    let mapping = state.account(&folder.account_id).await?.special_folders;
    imap::ensure_source_not_contested(&mapping, &folder.folder)?;
    let (target, copy_uid) = state
        .with_session_once(&folder.account_id, |s, caps| {
            let (folder, uids, mapping) = (folder.clone(), uids.clone(), mapping.clone());
            Box::pin(async move {
                let folders = imap::list_folders_mapped(s, caps, &mapping).await?;
                let target = imap::spam_target(&folders, spam)?;
                if target == folder.folder {
                    return Err(AppError::rejected(
                        invalid::FOLDER_SAME,
                        "The messages are already in that folder",
                    ));
                }
                let copy_uid = imap::report_spam(s, caps, &folder, &uids, &target, spam).await?;
                Ok((target, copy_uid))
            })
        })
        .await?;
    note_index(&folder.account_id, cache.forget_messages(&folder, &uids));
    let undo = undo_move::same_account_moves(&folder, &target, &uids, copy_uid)
        .and_then(|moves| undo_history.push(UndoKind::Junk, moves));
    Ok(undo)
}

/// Undoes a recent move, archive, junk or Trash action by its session `group_id`.
/// Takes the group out of history so a second call is a no-op; checks destination
/// and source `UIDVALIDITY` and destination UID existence before mutating anything.
#[tauri::command]
pub async fn undo_move(
    state: State<'_, AppState>,
    cache: State<'_, CacheStore>,
    undo_history: State<'_, UndoHistory>,
    group_id: u32,
) -> AppResult<UndoOutcome> {
    let Some(group) = undo_history.take(group_id) else {
        return Ok(UndoOutcome::empty());
    };
    if group.moves.is_empty() {
        return Ok(UndoOutcome::empty());
    }
    let source = group.moves[0].source.clone();
    let dest_folder = group.moves[0].dest.folder_ref();
    let dest_uids: Vec<u32> = group.moves.iter().map(|m| m.dest.uid).collect();

    if !group.moves[0].cross_account {
        let outcome = state
            .with_session_once(&source.account_id, |s, caps| {
                let (source, dest_folder, dest_uids) =
                    (source.clone(), dest_folder.clone(), dest_uids.clone());
                Box::pin(async move {
                    undo_move::undo_same_account(s, caps, &source, &dest_folder, &dest_uids).await
                })
            })
            .await?;
        if outcome.restored > 0 {
            note_index(
                &dest_folder.account_id,
                cache.forget_messages(&dest_folder, &dest_uids),
            );
        }
        return Ok(outcome);
    }

    // Cross-account undo: check destination UIDVALIDITY + existence first, then source
    // UIDVALIDITY, then copy each message back and expunge only its exact destination UID.
    let (verified, dest_has_uidplus) = state
        .with_session(&dest_folder.account_id, |s, caps| {
            let (dest_folder, dest_uids) = (dest_folder.clone(), dest_uids.clone());
            Box::pin(async move {
                let verified =
                    undo_move::verify_dest_and_existing(s, &dest_folder, &dest_uids).await?;
                Ok((verified, caps.uidplus))
            })
        })
        .await?;
    let (present, mut skipped) = match verified {
        DestCheck::Ready { present, skipped } => (present, skipped),
        DestCheck::Refused(refusal) => return Ok(UndoOutcome::refused(refusal)),
    };
    if present.is_empty() {
        return Ok(UndoOutcome {
            restored: 0,
            skipped,
            refused: None,
        });
    }
    if !dest_has_uidplus {
        return Err(AppError::Unsupported(Capability::Uidplus));
    }
    let source_check = state
        .with_session(&source.account_id, |s, _| {
            let source = source.clone();
            Box::pin(async move { undo_move::verify_source_validity(s, &source).await })
        })
        .await?;
    if let Some(refusal) = source_check {
        return Ok(UndoOutcome::refused(refusal));
    }

    let mut restored = 0u32;
    for uid in present {
        let read = state
            .with_session(&dest_folder.account_id, |s, _| {
                let dest_folder = dest_folder.clone();
                Box::pin(async move { cross_move::read_source(s, &dest_folder, uid).await })
            })
            .await;
        let message = match read {
            Ok(m) => m,
            Err(AppError::NotFound(_)) => {
                skipped = skipped.saturating_add(1);
                continue;
            }
            Err(AppError::StaleFolder) if restored == 0 => {
                return Ok(UndoOutcome::refused(UndoRefusal::FolderChanged));
            }
            Err(e) => return Err(e),
        };
        state
            .with_session_once(&source.account_id, |s, _| {
                let (folder, message) = (source.folder.clone(), message.clone());
                Box::pin(async move { cross_move::store_copy(s, &folder, &message).await })
            })
            .await?;
        let removal = state
            .with_session_once(&dest_folder.account_id, |s, caps| {
                let dest_folder = dest_folder.clone();
                Box::pin(async move { cross_move::remove_source(s, caps, &dest_folder, uid).await })
            })
            .await?;
        match removal {
            cross_move::Removal::Removed => {
                restored = restored.saturating_add(1);
                note_index(
                    &dest_folder.account_id,
                    cache.forget_messages(&dest_folder, &[uid]),
                );
            }
            cross_move::Removal::Kept(_) | cross_move::Removal::MarkedDeleted(_) => {
                return Err(AppError::Imap(
                    "Copied back, but the destination copy could not be removed".into(),
                ));
            }
        }
    }
    Ok(UndoOutcome {
        restored,
        skipped,
        refused: None,
    })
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
    fn per_account_outcomes_become_pages_typed_failures() {
        let answered = Fetched {
            offset: 3,
            total: 7,
            uid_validity: Some(1),
            messages: Vec::new(),
            complete: true,
        };
        let collected = collect_pages(vec![
            ("a".to_string(), Ok(answered)),
            ("b".to_string(), Err(AppError::Timeout)),
        ]);
        assert_eq!(collected.pages.len(), 1);
        assert_eq!((collected.pages[0].offset, collected.total), (3, 7));
        assert_eq!(collected.failures.len(), 1);
        assert_eq!(collected.failures[0].kind, crate::error::ErrorKind::Timeout);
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
            let check = SenderCheck::from_headers(raw.as_bytes(), in_junk, Some("mx.example.com"));
            let honored = store.honored(&check).unwrap();
            imap::parse_message(raw.as_bytes(), &at, false, &honored, in_junk)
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
        let detail = imap::parse_message(raw, &r("INBOX", 1, 7), false, &[], false).unwrap();
        assert!(!detail.html.contains("https://example.test/tracker"));
        assert!(detail.html.contains("hello"));
        // The detail carries the identity it was read under.
        assert_eq!(detail.message, r("INBOX", 1, 7));
        let json = serde_json::to_value(&detail).unwrap();
        assert_eq!(json["accountId"], "a");
        assert_eq!(json["uidValidity"], 1);
        assert_eq!(json["uid"], 7);
        assert_eq!(json["folder"], "INBOX");
        assert_eq!(
            json["senderState"],
            serde_json::json!({ "kind": "unknown" })
        );
    }

    #[test]
    fn detail_sender_state_tracks_sender_check_and_suppresses_junk() {
        use crate::trusted::SenderState;
        let raw = b"Authentication-Results: mx.example.com; dmarc=pass header.from=example.com\r\nFrom: Ana <ana@example.com>\r\nSubject: hi\r\n\r\nhello";
        let at = r("INBOX", 1, 9);
        let mut inbox = imap::parse_message(raw, &at, false, &[], false).unwrap();
        let displayed = inbox.from.first().map(|a| a.email.as_str());
        inbox.sender_state = SenderCheck::from_headers(raw, false, Some("mx.example.com"))
            .for_displayed(displayed)
            .state();
        assert_eq!(
            inbox.sender_state,
            SenderState::Verified {
                domain: "example.com".into()
            }
        );
        let mut junk = imap::parse_message(raw, &r("Junk", 1, 9), false, &[], true).unwrap();
        let junk_displayed = junk.from.first().map(|a| a.email.as_str());
        junk.sender_state = SenderCheck::from_headers(raw, true, Some("mx.example.com"))
            .for_displayed(junk_displayed)
            .state();
        assert_eq!(junk.sender_state, SenderState::Unknown);
    }
}
