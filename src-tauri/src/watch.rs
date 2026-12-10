//! Background INBOX watchers (IMAP IDLE).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

use async_imap::extensions::idle::IdleResponse;
use async_imap::Session;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::watch;

use crate::drafts::Stream;
use crate::error::{AppError, AppResult};
use crate::imap;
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

/// IDLE is re-issued this often. Well under the ~30 minute server and NAT
/// timeouts, so a silently dead connection is noticed within minutes.
pub const IDLE_REISSUE: Duration = Duration::from_secs(10 * 60);

/// How often servers without IDLE are polled.
pub const POLL_INTERVAL: Duration = Duration::from_secs(60);

/// The longest any single server exchange (connect, EXAMINE, FETCH, DONE,
/// NOOP...) may take before the connection is considered dead.
pub const OP_TIMEOUT: Duration = Duration::from_secs(60);

/// How long to wait for the server to acknowledge DONE when stopping.
const DONE_TIMEOUT: Duration = Duration::from_secs(5);

/// The time limits of one watched connection (shortened in tests).
#[derive(Clone, Copy)]
struct Timing {
    op: Duration,
    idle: Duration,
    poll: Duration,
    done: Duration,
}

const TIMING: Timing = Timing { op: OP_TIMEOUT, idle: IDLE_REISSUE, poll: POLL_INTERVAL, done: DONE_TIMEOUT };

/// Fails with a connection error when `fut` does not finish within `limit`,
/// so a hung server leads to a reconnect instead of a stuck watcher.
async fn bounded<T, E: Into<AppError>>(
    limit: Duration,
    stage: &str,
    fut: impl std::future::Future<Output = Result<T, E>>,
) -> AppResult<T> {
    match tokio::time::timeout(limit, fut).await {
        Ok(result) => Err(match result.map_err(Into::into) {
            Ok(value) => return Ok(value),
            // Say where the connection failed: the log is the only evidence.
            Err(AppError::Network(text)) => AppError::Network(format!("{text} ({stage})")),
            Err(other) => other,
        }),
        Err(_) => Err(AppError::Network(format!("the server stopped answering ({stage})"))),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum WatchState {
    Connected,
    Idle,
    Error(String),
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct StatusEvent {
    account_id: String,
    state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

fn emit_status(app: &AppHandle, account_id: &str, state: WatchState) {
    let (state, error) = match state {
        WatchState::Connected => ("connected", None),
        WatchState::Idle => ("idle", None),
        WatchState::Error(e) => ("error", Some(e)),
    };
    let _ = app.emit("watcher:status", StatusEvent { account_id: account_id.to_string(), state, error });
}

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
    let mut validity: Option<u32> = None;
    loop {
        if *cancel.borrow() {
            return;
        }
        let account = match app.state::<AppState>().account(&account_id).await {
            Ok(account) => account,
            Err(_) => return, // the account was removed
        };
        let result = {
            let mut on_new = |fresh: Vec<NewMessage>| {
                announce_new(&app, &account, fresh);
                let _ = app.emit(
                    "mail:changed",
                    ChangedEvent { account_id: account.id.clone(), folder: INBOX.to_string() },
                );
            };
            let mut on_state = |state: WatchState| emit_status(&app, &account.id, state);
            let outcome = async {
                let session = bounded(TIMING.op, "connect", app.state::<AppState>().connect(&account)).await?;
                watch_session(
                    session,
                    &mut last_seen,
                    &mut validity,
                    &mut attempt,
                    &mut cancel,
                    TIMING,
                    &mut on_new,
                    &mut on_state,
                )
                .await
            }
            .await;
            outcome
        };
        match result {
            Ok(()) => return,
            Err(e) => {
                let text = e.to_string();
                crate::logging::log(&account.id, "watch", &text);
                emit_status(&app, &account.id, WatchState::Error(text));
            }
        }
        let delay = backoff_delay(attempt);
        attempt = attempt.saturating_add(1);
        tokio::select! {
            _ = tokio::time::sleep(delay) => {}
            _ = cancel.changed() => return,
        }
    }
}

/// One connection's lifetime: examine INBOX, then wait for changes (IDLE, or
/// polling when the server lacks it) and fetch what is new after every wait.
/// `Ok` means cancelled; `Err` means the connection must be rebuilt.
///
/// `last_seen` and `validity` outlive the connection: mail that arrived while
/// disconnected is announced, unless UIDVALIDITY changed (UIDs were
/// renumbered), which restarts from the mailbox's current end.
#[allow(clippy::too_many_arguments)]
async fn watch_session<S, N, T>(
    mut session: Session<S>,
    last_seen: &mut Option<u32>,
    validity: &mut Option<u32>,
    attempt: &mut u32,
    cancel: &mut watch::Receiver<bool>,
    timing: Timing,
    on_new: &mut N,
    on_state: &mut T,
) -> AppResult<()>
where
    S: Stream,
    N: FnMut(Vec<NewMessage>),
    T: FnMut(WatchState),
{
    let can_idle = bounded(timing.op, "capability", session.capabilities()).await?.has_str("IDLE");
    let mailbox = bounded(timing.op, "examine", session.examine(INBOX)).await?;
    if mailbox.uid_validity.is_some() && *validity != mailbox.uid_validity {
        if validity.is_some() {
            *last_seen = None;
        }
        *validity = mailbox.uid_validity;
    }
    let baseline = match mailbox.uid_next {
        Some(next) => next.saturating_sub(1),
        None => bounded(timing.op, "baseline", imap::highest_uid(&mut session)).await?,
    };
    // Existing mail never notifies; after a reconnect, mail that arrived in
    // the meantime does.
    let mut last = *last_seen.get_or_insert(baseline);
    *attempt = 0;
    on_state(WatchState::Connected);

    loop {
        // Always fetch after a wait: a timeout, or an EXISTS that arrived
        // before IDLE started or while it was ending, must not be missed.
        let fresh = bounded(timing.op, "fetch", imap::fetch_new(&mut session, last)).await?;
        if let Some(newest) = fresh.last() {
            last = newest.uid;
            *last_seen = Some(last);
            on_new(fresh);
        }
        on_state(WatchState::Idle);

        if can_idle {
            let mut handle = session.idle();
            bounded(timing.op, "idle", handle.init()).await?;
            let outcome = {
                let (wait, stop) = handle.wait_with_timeout(timing.idle);
                let outcome = tokio::select! {
                    r = wait => Some(r),
                    _ = cancel.changed() => None,
                };
                drop(stop);
                outcome
            };
            let Some(response) = outcome else {
                // Cancelled: end IDLE politely, but never hang on a dead link.
                if let Ok(Ok(mut s)) = tokio::time::timeout(timing.done, handle.done()).await {
                    let _ = tokio::time::timeout(timing.done, s.logout()).await;
                }
                return Ok(());
            };
            // The wait ends with a manual interrupt only when the stream ended:
            // we never interrupt it before this point. That is a closed
            // connection, not a quiet mailbox.
            if matches!(response?, IdleResponse::ManualInterrupt) {
                return Err(AppError::Network("the server closed the connection (idle)".into()));
            }
            session = bounded(timing.op, "idle done", handle.done()).await?;
        } else {
            tokio::select! {
                _ = tokio::time::sleep(timing.poll) => {}
                _ = cancel.changed() => {
                    let _ = tokio::time::timeout(timing.done, session.logout()).await;
                    return Ok(());
                }
            }
            bounded(timing.op, "noop", session.noop()).await?;
        }
    }
}

/// Tells the interface about new mail and, when enabled, the desktop. The
/// watcher keeps running with notifications off so badges stay current.
fn announce_new(app: &AppHandle, account: &Account, messages: Vec<NewMessage>) {
    if app.state::<NotificationSettings>().enabled() {
        let locale = app.state::<crate::language::Language>().read();
        let sound = app.state::<NotificationSettings>().sound();
        for notice in notifications::plan(&account.email, &messages, locale, sound) {
            // The id lets a click find its message (see shell::notification_clicked).
            let id = app.state::<crate::shell::NotificationTargets>().register(&account.id, notice.uid);
            let _ = notifications::show_logged(app, &account.id, id, &notice);
        }
    }
    let _ = app.emit("mail:new", NewMailEvent { account_id: account.id.clone(), messages });
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_imap::Client;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};

    const FAST: Timing = Timing {
        op: Duration::from_millis(300),
        idle: Duration::from_millis(100),
        poll: Duration::from_millis(50),
        done: Duration::from_millis(300),
    };

    /// A scripted IMAP server. `fetches` holds the UIDs each successive
    /// `UID FETCH` returns; a command starting with `hang` is never answered.
    struct Script {
        idle: bool,
        validity: u32,
        uid_next: u32,
        exists_before_plus: bool,
        hang: &'static str,
        close_on_idle: bool,
        fetches: Vec<Vec<u32>>,
    }

    impl Script {
        fn new(fetches: Vec<Vec<u32>>) -> Self {
            Script { idle: true, validity: 1, uid_next: 5, exists_before_plus: false, hang: "", close_on_idle: false, fetches }
        }
    }

    async fn serve(server: DuplexStream, script: Script) -> Vec<String> {
        let (read, mut write) = tokio::io::split(server);
        let mut read = BufReader::new(read);
        let mut commands = Vec::new();
        let mut fetches = script.fetches.into_iter();
        let mut idle_tag = String::new();
        loop {
            let mut line = String::new();
            if read.read_line(&mut line).await.unwrap() == 0 {
                break;
            }
            let line = line.trim_end();
            if line == "DONE" {
                commands.push("DONE".to_string());
                if script.hang != "DONE" {
                    let _ = write.write_all(format!("{idle_tag} OK idle done\r\n").as_bytes()).await;
                }
                continue;
            }
            let (tag, command) = line.split_once(' ').unwrap();
            commands.push(command.to_string());
            if !script.hang.is_empty() && command.starts_with(script.hang) {
                continue;
            }
            let response = if command == "CAPABILITY" {
                format!("* CAPABILITY IMAP4rev1{}\r\n{tag} OK capability\r\n", if script.idle { " IDLE" } else { "" })
            } else if command.starts_with("EXAMINE ") {
                format!(
                    "* 1 EXISTS\r\n* OK [UIDVALIDITY {}] ok\r\n* OK [UIDNEXT {}] next\r\n{tag} OK [READ-ONLY] done\r\n",
                    script.validity, script.uid_next
                )
            } else if command.starts_with("UID FETCH ") {
                let mut out = String::new();
                for uid in fetches.next().unwrap_or_default() {
                    out.push_str(&format!(
                        "* {uid} FETCH (UID {uid} ENVELOPE (\"Mon, 1 Jan 2024 00:00:00 +0000\" \"Hi\" ((\"Bob\" NIL \"bob\" \"ex.com\")) NIL NIL NIL NIL NIL NIL NIL))\r\n"
                    ));
                }
                format!("{out}{tag} OK fetch\r\n")
            } else if command == "IDLE" {
                idle_tag = tag.to_string();
                format!("{}+ idling\r\n", if script.exists_before_plus { "* 2 EXISTS\r\n" } else { "" })
            } else if command == "LOGOUT" {
                format!("* BYE bye\r\n{tag} OK logout\r\n")
            } else {
                format!("{tag} OK done\r\n")
            };
            let _ = write.write_all(response.as_bytes()).await;
            if script.close_on_idle && command == "IDLE" {
                break;
            }
        }
        commands
    }

    struct Outcome {
        result: AppResult<()>,
        announced: Vec<NewMessage>,
        commands: Vec<String>,
        last_seen: Option<u32>,
        validity: Option<u32>,
    }

    /// Watches until something is announced (then cancels), an error occurs,
    /// or five seconds pass (a hang: the test fails).
    async fn run_script(script: Script, last_seen: Option<u32>, validity: Option<u32>) -> Outcome {
        let (client, server) = tokio::io::duplex(65536);
        let server = tokio::spawn(serve(server, script));
        let session = Client::new(client).login("user", "password").await.unwrap();
        let (stop, mut cancel) = watch::channel(false);
        let (mut last_seen, mut validity, mut attempt) = (last_seen, validity, 3u32);
        let mut announced = Vec::new();
        let result = {
            let mut on_new = |m: Vec<NewMessage>| {
                announced.extend(m);
                let _ = stop.send(true);
            };
            let mut on_state = |_: WatchState| {};
            tokio::time::timeout(
                Duration::from_secs(5),
                watch_session(session, &mut last_seen, &mut validity, &mut attempt, &mut cancel, FAST, &mut on_new, &mut on_state),
            )
            .await
            .expect("the watcher hung instead of failing")
        };
        let commands = server.await.unwrap();
        Outcome { result, announced, commands, last_seen, validity }
    }

    fn uids(announced: &[NewMessage]) -> Vec<u32> {
        announced.iter().map(|m| m.uid).collect()
    }

    #[tokio::test]
    async fn a_server_that_never_answers_fetch_ends_in_a_connection_error() {
        let out = run_script(Script { hang: "UID FETCH", ..Script::new(vec![]) }, None, None).await;
        assert!(matches!(out.result, Err(AppError::Network(_))), "{:?}", out.result);
        assert!(out.announced.is_empty());
    }

    #[tokio::test]
    async fn a_server_that_never_acknowledges_idle_ends_in_a_connection_error() {
        let out = run_script(Script { hang: "IDLE", ..Script::new(vec![]) }, None, None).await;
        assert!(matches!(out.result, Err(AppError::Network(_))), "{:?}", out.result);
    }

    #[tokio::test]
    async fn a_server_that_never_acknowledges_done_ends_in_a_connection_error() {
        let out = run_script(Script { hang: "DONE", ..Script::new(vec![]) }, None, None).await;
        assert!(matches!(out.result, Err(AppError::Network(_))), "{:?}", out.result);
        assert!(out.commands.contains(&"DONE".to_string()));
    }

    #[tokio::test]
    async fn a_server_that_closes_the_connection_during_idle_ends_in_a_connection_error() {
        let out = run_script(Script { close_on_idle: true, ..Script::new(vec![]) }, None, None).await;
        match out.result {
            Err(AppError::Network(text)) => assert!(text.contains("closed the connection") || text.contains("connection lost"), "{text}"),
            other => panic!("expected a connection error, got {other:?}"),
        }
    }

    /// Watches with the real time limits on a paused clock, cancelling after
    /// `cancel_after` of simulated time. The server stays quiet throughout.
    async fn run_quiet(script: Script, cancel_after: Duration) -> (AppResult<()>, Vec<String>) {
        let (client, server) = tokio::io::duplex(65536);
        let server = tokio::spawn(serve(server, script));
        let session = Client::new(client).login("user", "password").await.unwrap();
        let (stop, mut cancel) = watch::channel(false);
        let canceller = tokio::spawn(async move {
            tokio::time::sleep(cancel_after).await;
            let _ = stop.send(true);
        });
        let (mut last_seen, mut validity, mut attempt) = (None, None, 0u32);
        let mut on_new = |_: Vec<NewMessage>| {};
        let mut on_state = |_: WatchState| {};
        let result =
            watch_session(session, &mut last_seen, &mut validity, &mut attempt, &mut cancel, TIMING, &mut on_new, &mut on_state).await;
        canceller.abort();
        (result, server.await.unwrap())
    }

    #[tokio::test(start_paused = true)]
    async fn a_quiet_idle_session_outlives_the_operation_timeout() {
        // Far longer than OP_TIMEOUT (60 s), shorter than IDLE_REISSUE.
        let (result, commands) = run_quiet(Script::new(vec![]), Duration::from_secs(300)).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(commands.iter().filter(|c| *c == "IDLE").count(), 1, "{commands:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_quiet_idle_session_is_renewed_every_ten_minutes_without_error() {
        // 25 minutes: IDLE at 0, 10 and 20 minutes, each ended with DONE.
        let (result, commands) = run_quiet(Script::new(vec![]), Duration::from_secs(25 * 60)).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(commands.iter().filter(|c| *c == "IDLE").count(), 3, "{commands:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_quiet_server_without_idle_is_polled_each_minute_without_error() {
        let (result, commands) = run_quiet(Script { idle: false, ..Script::new(vec![]) }, Duration::from_secs(5 * 60 + 30)).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(commands.iter().filter(|c| *c == "NOOP").count(), 5, "{commands:?}");
    }

    #[tokio::test(start_paused = true)]
    async fn a_server_that_stops_answering_still_errors_after_the_operation_timeout() {
        let started = tokio::time::Instant::now();
        let (result, _) = run_quiet(Script { hang: "UID FETCH", ..Script::new(vec![]) }, Duration::from_secs(3600)).await;
        assert!(matches!(&result, Err(AppError::Network(t)) if t.contains("stopped answering")), "{result:?}");
        assert_eq!(started.elapsed(), OP_TIMEOUT);
    }

    #[tokio::test]
    async fn exists_sent_before_idle_starts_is_fetched_after_the_timeout() {
        let script = Script { exists_before_plus: true, ..Script::new(vec![vec![4], vec![5]]) };
        let out = run_script(script, None, None).await;
        assert!(out.result.is_ok(), "{:?}", out.result);
        assert_eq!(uids(&out.announced), [5]);
        assert_eq!(out.last_seen, Some(5));
        let fetches = out.commands.iter().filter(|c| c.starts_with("UID FETCH ")).count();
        assert_eq!(fetches, 2);
    }

    #[tokio::test]
    async fn a_server_without_idle_is_polled_with_fetch_not_status() {
        let script = Script { idle: false, ..Script::new(vec![vec![4], vec![5]]) };
        let out = run_script(script, None, None).await;
        assert!(out.result.is_ok(), "{:?}", out.result);
        assert_eq!(uids(&out.announced), [5]);
        assert!(out.commands.iter().all(|c| !c.starts_with("STATUS") && c != "IDLE"));
        assert!(out.commands.iter().any(|c| c == "NOOP"));
    }

    #[tokio::test]
    async fn a_changed_uidvalidity_restarts_from_the_new_end_and_announces_new_mail() {
        // The old numbering reached 99; the server now numbers from 5.
        let script = Script { validity: 2, ..Script::new(vec![vec![4], vec![5]]) };
        let out = run_script(script, Some(99), Some(1)).await;
        assert!(out.result.is_ok(), "{:?}", out.result);
        assert_eq!(uids(&out.announced), [5]);
        assert_eq!(out.validity, Some(2));
        assert!(out.commands.iter().any(|c| c == &format!("UID FETCH 5:* {}", crate::imap::NEW_MAIL_ITEMS)));
    }

    #[tokio::test]
    async fn an_unchanged_uidvalidity_keeps_the_saved_baseline() {
        let out = run_script(Script::new(vec![vec![100]]), Some(99), Some(1)).await;
        assert!(out.result.is_ok(), "{:?}", out.result);
        assert_eq!(uids(&out.announced), [100]);
        assert!(out.commands.iter().any(|c| c == &format!("UID FETCH 100:* {}", crate::imap::NEW_MAIL_ITEMS)));
    }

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
