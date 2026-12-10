//! Background INBOX watchers (IMAP IDLE).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use async_imap::extensions::idle::IdleResponse;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;
use tokio::sync::watch;

use crate::error::AppResult;
use crate::imap::{self, ImapSession};
use crate::model::Account;
use crate::notifications::{self, NewMessage, NotificationSettings};
use crate::state::AppState;
use crate::unified::INBOX;

/// The longest wait between reconnect attempts.
pub const BACKOFF_CAP: Duration = Duration::from_secs(5 * 60);

/// How long to wait before reconnect attempt number `attempt` (0-based):
/// 2 s, 4 s, 8 s, ... doubling up to [`BACKOFF_CAP`].
pub fn backoff_delay(attempt: u32) -> Duration {
    let secs = 2u64.saturating_pow(attempt.saturating_add(1));
    Duration::from_secs(secs).min(BACKOFF_CAP)
}

/// The UIDs above `last_seen`, ascending and without repeats. A UID FETCH of
/// `n:*` always returns the newest message even when it is older than `n`,
/// so the result must be filtered.
pub fn new_uids(last_seen: u32, found: &[u32]) -> Vec<u32> {
    let mut uids: Vec<u32> = found.iter().copied().filter(|&u| u > last_seen).collect();
    uids.sort_unstable();
    uids.dedup();
    uids
}

/// IDLE is re-issued before this; Gmail drops idle connections at about 30
/// minutes and RFC 2177 asks clients to re-issue at least every 29.
pub const IDLE_REISSUE: Duration = Duration::from_secs(28 * 60);

/// How often servers without IDLE are polled.
pub const POLL_INTERVAL: Duration = Duration::from_secs(2 * 60);

/// How long to wait for the server to acknowledge DONE when stopping.
const DONE_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct NewMailEvent {
    account_id: String,
    messages: Vec<NewMessage>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct ChangedEvent {
    account_id: String,
    folder: String,
}

/// The running watchers, one task per account. Each owns a dedicated IMAP
/// connection; the shared command sessions are never used here, and no lock
/// is held while a watcher waits.
#[derive(Default)]
pub struct Watchers {
    running: Mutex<HashMap<String, watch::Sender<bool>>>,
}

impl Watchers {
    /// Starts (or restarts) the watcher of an account.
    pub fn start(&self, app: &AppHandle, account_id: &str) {
        let (stop, cancel) = watch::channel(false);
        if let Some(old) = self.running.lock().unwrap().insert(account_id.to_string(), stop) {
            let _ = old.send(true);
        }
        let (app, id) = (app.clone(), account_id.to_string());
        tauri::async_runtime::spawn(async move { run(app, id, cancel).await });
    }

    /// Stops the watcher of an account; it logs out and ends its task.
    pub fn stop(&self, account_id: &str) {
        if let Some(stop) = self.running.lock().unwrap().remove(account_id) {
            let _ = stop.send(true);
        }
    }
}

/// Keeps one account watched until it is cancelled or removed, reconnecting
/// with exponential backoff after every failure.
async fn run(app: AppHandle, account_id: String, mut cancel: watch::Receiver<bool>) {
    let mut attempt = 0u32;
    let mut last_seen: Option<u32> = None;
    loop {
        if *cancel.borrow() {
            return;
        }
        let account = match app.state::<AppState>().account(&account_id).await {
            Ok(account) => account,
            Err(_) => return, // the account was removed
        };
        match watch_inbox(&app, &account, &mut last_seen, &mut attempt, &mut cancel).await {
            Ok(()) => return,
            Err(e) => eprintln!("mindy: watcher for {} will reconnect: {e}", account.email),
        }
        let delay = backoff_delay(attempt);
        attempt = attempt.saturating_add(1);
        tokio::select! {
            _ = tokio::time::sleep(delay) => {}
            _ = cancel.changed() => return,
        }
    }
}

type Snapshot = (u32, Option<u32>, Option<u32>);

async fn snapshot(session: &mut ImapSession) -> AppResult<Snapshot> {
    let status = session.status(INBOX, "(MESSAGES UNSEEN UIDNEXT)").await?;
    Ok((status.exists, status.unseen, status.uid_next))
}

/// One connection's lifetime: examine INBOX, then wait for changes (IDLE, or
/// polling when the server lacks it). `Ok` means cancelled; `Err` means the
/// connection must be rebuilt.
async fn watch_inbox(
    app: &AppHandle,
    account: &Account,
    last_seen: &mut Option<u32>,
    attempt: &mut u32,
    cancel: &mut watch::Receiver<bool>,
) -> AppResult<()> {
    let mut session = app.state::<AppState>().connect(account).await?;
    let can_idle = session.capabilities().await?.has_str("IDLE");
    let mailbox = session.examine(INBOX).await?;
    let baseline = match mailbox.uid_next {
        Some(next) => next.saturating_sub(1),
        None => imap::highest_uid(&mut session).await?,
    };
    // Existing mail never notifies; after a reconnect, mail that arrived in
    // the meantime does.
    let mut last = *last_seen.get_or_insert(baseline);
    let mut previous = if can_idle { None } else { Some(snapshot(&mut session).await?) };
    *attempt = 0;

    let mut check = true;
    let mut announce = false;
    loop {
        if check {
            let fresh = imap::fetch_new(&mut session, last).await?;
            if let Some(newest) = fresh.last() {
                last = newest.uid;
                *last_seen = Some(last);
                announce_new(app, account, fresh);
                announce = true;
            }
            if announce {
                let _ = app.emit(
                    "mail:changed",
                    ChangedEvent { account_id: account.id.clone(), folder: INBOX.to_string() },
                );
            }
        }

        if can_idle {
            let mut handle = session.idle();
            handle.init().await?;
            let outcome = {
                let (wait, stop) = handle.wait_with_timeout(IDLE_REISSUE);
                let outcome = tokio::select! {
                    r = wait => Some(r),
                    _ = cancel.changed() => None,
                };
                drop(stop);
                outcome
            };
            let Some(response) = outcome else {
                // Cancelled: end IDLE politely, but never hang on a dead link.
                if let Ok(Ok(mut s)) = tokio::time::timeout(DONE_TIMEOUT, handle.done()).await {
                    let _ = s.logout().await;
                }
                return Ok(());
            };
            let response = response?;
            session = handle.done().await?;
            check = matches!(response, IdleResponse::NewData(_));
        } else {
            tokio::select! {
                _ = tokio::time::sleep(POLL_INTERVAL) => {}
                _ = cancel.changed() => {
                    let _ = session.logout().await;
                    return Ok(());
                }
            }
            session.noop().await?;
            let now = snapshot(&mut session).await?;
            check = previous != Some(now);
            previous = Some(now);
        }
        announce = check;
    }
}

/// Tells the interface about new mail and, when enabled, the desktop. The
/// watcher keeps running with notifications off so badges stay current.
fn announce_new(app: &AppHandle, account: &Account, messages: Vec<NewMessage>) {
    if app.state::<NotificationSettings>().enabled() {
        let locale = app.state::<crate::language::Language>().read();
        for notice in notifications::plan(&account.email, &messages, locale) {
            // The id lets a click find its message (see shell::notification_clicked).
            let id = app.state::<crate::shell::NotificationTargets>().register(&account.id, notice.uid);
            if let Err(e) = app.notification().builder().id(id).title(notice.title).body(notice.body).show() {
                eprintln!("mindy: could not show a notification: {e}");
            }
        }
    }
    let _ = app.emit("mail:new", NewMailEvent { account_id: account.id.clone(), messages });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_and_stops_at_five_minutes() {
        let secs: Vec<u64> = (0..10).map(|a| backoff_delay(a).as_secs()).collect();
        assert_eq!(secs, [2, 4, 8, 16, 32, 64, 128, 256, 300, 300]);
        assert_eq!(backoff_delay(1000), BACKOFF_CAP);
        assert_eq!(backoff_delay(u32::MAX), BACKOFF_CAP);
    }

    #[test]
    fn only_uids_above_the_last_seen_are_new() {
        assert_eq!(new_uids(10, &[12, 11, 12, 13]), vec![11, 12, 13]);
    }

    #[test]
    fn the_star_range_quirk_returning_an_old_message_yields_nothing() {
        assert_eq!(new_uids(10, &[10]), Vec::<u32>::new());
        assert_eq!(new_uids(10, &[7]), Vec::<u32>::new());
        assert_eq!(new_uids(0, &[]), Vec::<u32>::new());
    }
}
