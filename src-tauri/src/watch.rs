//! Background INBOX watchers (IMAP IDLE).

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use async_imap::Session;
use async_imap::extensions::idle::IdleResponse;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::watch;
use tokio::time::Instant;

use crate::error::{AppError, AppResult, NetCause};
use crate::imap;
use crate::imap::{Capabilities, Stream};
use crate::logging::Stage;
use crate::model::Account;
use crate::notifications::{self, NewMessage, NotificationSettings};
use crate::rules::Progress;
use crate::state::AppState;
use crate::unified::INBOX;

/// Delay before background watchers dial on app startup so interactive boot
/// (`list_folders` + `list_messages("INBOX")`) runs first without contention.
pub const BOOT_WATCH_DELAY: Duration = Duration::from_secs(2);

/// The longest wait between reconnect attempts.
pub const BACKOFF_CAP: Duration = Duration::from_secs(5 * 60);

/// Deterministic 64-bit FNV-1a hash of `input` for per-account jitter.
fn fnv1a_64(input: &str) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in input.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// Returns a deterministic fraction in `[0.0, 1.0)` derived from `account_id` and `salt`.
fn account_jitter_unit(account_id: &str, salt: u64) -> f64 {
    let h = fnv1a_64(account_id).wrapping_add(salt.wrapping_mul(0x9e3779b97f4a7c15));
    let mixed = h ^ (h >> 30);
    let mixed = mixed.wrapping_mul(0xbf58476d1ce4e5b9);
    let mixed = mixed ^ (mixed >> 27);
    ((mixed >> 40) as f64) / ((1u64 << 24) as f64)
}

/// Adds bounded deterministic per-account jitter (`0..3s`) to a non-zero boot delay.
pub fn boot_delay_for(account_id: &str, base: Duration) -> Duration {
    if base.is_zero() {
        return Duration::ZERO;
    }
    let extra_ms = (account_jitter_unit(account_id, 0) * 3000.0) as u64;
    base + Duration::from_millis(extra_ms)
}

/// Subtracts bounded deterministic per-account jitter (`0..10%`) from an IDLE
/// renew interval so accounts on one host never renew simultaneously.
pub fn idle_renew_delay(account_id: &str, base: Duration) -> Duration {
    let factor = 1.0 - 0.10 * account_jitter_unit(account_id, 1);
    let jittered = base.mul_f64(factor);
    if base >= RENEW_MIN {
        jittered.max(RENEW_MIN)
    } else {
        jittered
    }
}

/// How long to wait before reconnect attempt number `attempt` (0-based):
/// 2 s, 4 s, 8 s, ... doubling up to [`BACKOFF_CAP`].
pub fn backoff_delay(attempt: u32) -> Duration {
    let secs = 2u64.saturating_pow(attempt.saturating_add(1));
    Duration::from_secs(secs).min(BACKOFF_CAP)
}

/// Reconnect backoff with bounded deterministic per-account jitter (`+0..25%`).
pub fn backoff_delay_for(account_id: &str, attempt: u32) -> Duration {
    let base = backoff_delay(attempt);
    let extra =
        base.mul_f64(0.25 * account_jitter_unit(account_id, u64::from(attempt).wrapping_add(2)));
    base + extra
}

/// How long to wait before automatically retrying a bare-NO password failure:
/// 5 min, 15 min, 60 min (and 60 min thereafter), while keeping `auth_paused`
/// active between probes to protect from account lockouts.
pub fn auth_backoff_delay(attempt: u32) -> Duration {
    match attempt {
        0 => Duration::from_secs(5 * 60),
        1 => Duration::from_secs(15 * 60),
        _ => Duration::from_secs(60 * 60),
    }
}

/// How long a watcher sleeps while its server is paused by the host guard:
/// until the pause ends, but at most [`BUDGET_POLL`] (10 minutes), the way
/// interval-mode watchers poll.
pub fn pause_delay(wait: Duration) -> Duration {
    wait.min(crate::host_guard::BUDGET_POLL)
        .max(Duration::from_secs(1))
}

/// Host-pause sleep with bounded deterministic per-account jitter (`+0..15s`)
/// so accounts sharing an IP do not wake up and probe at the exact same millisecond.
pub fn pause_delay_for(account_id: &str, wait: Duration) -> Duration {
    let extra_ms = (account_jitter_unit(account_id, 99) * 15_000.0) as u64;
    pause_delay(wait) + Duration::from_millis(extra_ms)
}

/// Upper bound of the per-account wake stagger after sleep/hibernation so
/// accounts on a shared host do not all reconnect at the exact same millisecond.
pub const WAKE_STAGGER_MAX: Duration = Duration::from_secs(6);

/// Deterministic per-account wake stagger in `[0, max)`.
pub fn wake_delay_for(account_id: &str, max: Duration) -> Duration {
    if max.is_zero() {
        return Duration::ZERO;
    }
    max.mul_f64(account_jitter_unit(account_id, 4))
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

/// Learned renew intervals stay within these bounds.
pub const RENEW_MIN: Duration = Duration::from_secs(20);
pub const RENEW_MAX: Duration = Duration::from_secs(10 * 60);

/// Two drops this close (as a fraction of the longer) count as consistent.
const DROP_TOLERANCE: f64 = 0.3;

/// IDLE is renewed at this fraction of the observed drop time.
const RENEW_FRACTION: f64 = 0.75;

/// Closed idle connections are logged only every this many in a row.
const QUIET_DROPS: u32 = 3;

/// How long to wait for the server to acknowledge DONE when stopping.
const DONE_TIMEOUT: Duration = Duration::from_secs(5);

/// The time limits of one watched connection (shortened in tests).
#[derive(Clone, Copy)]
struct Timing {
    op: Duration,
    idle: Duration,
    done: Duration,
    wake_max: Duration,
}

const TIMING: Timing = Timing {
    op: OP_TIMEOUT,
    idle: IDLE_REISSUE,
    done: DONE_TIMEOUT,
    wake_max: WAKE_STAGGER_MAX,
};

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
            Err(AppError::Network(net)) => {
                AppError::network(net.cause, format!("{} ({stage})", net.message))
            }
            Err(other) => other,
        }),
        Err(_) => Err(AppError::network(
            NetCause::NoAnswer,
            format!("the server stopped answering ({stage})"),
        )),
    }
}

/// Sorts freshly arrived INBOX mail before it is announced: it applies the
/// account's rules and returns the messages still in the INBOX afterwards.
/// `validity` is the INBOX's UIDVALIDITY the new UIDs were read under; no
/// mutation may happen under another one.
pub trait Triage: Sync {
    fn triage<S: Stream>(
        &self,
        session: &mut Session<S>,
        caps: &Capabilities,
        validity: Option<u32>,
        fresh: Vec<NewMessage>,
        progress: &Progress,
    ) -> impl Future<Output = Vec<NewMessage>> + Send;

    /// Called when the triage did not finish (it timed out); `announce` says
    /// whether the untouched mail is announced now or the batch stays pending.
    fn failed(&self, _error: &AppError, _announce: bool) {}

    /// The authserv-id of the account being watched (`None` until learned),
    /// which the sender check of its new mail needs. Read when asked (every
    /// check), so an id learned meanwhile is used at once. Required, so a
    /// triage cannot be built without saying whose mail it watches.
    fn authserv(&self) -> impl Future<Output = Option<String>> + Send;

    /// Lets the triage learn from the newly delivered INBOX mail of a check
    /// (before it is triaged). Nothing by default.
    fn learn(&self, _fresh: &[NewMessage]) -> impl Future<Output = ()> + Send {
        async {}
    }
}

/// Applies the account's enabled rules from the rule store.
struct StoreTriage {
    app: AppHandle,
    account_id: String,
    /// The account as this connection saw it (its mail server decides whether
    /// a learned id still applies).
    account: Account,
    /// The watcher's accumulation of authserv-id samples, kept across checks.
    learner: Arc<Mutex<crate::trusted::AuthservLearner>>,
}

impl Triage for StoreTriage {
    async fn triage<S: Stream>(
        &self,
        session: &mut Session<S>,
        caps: &Capabilities,
        validity: Option<u32>,
        fresh: Vec<NewMessage>,
        progress: &Progress,
    ) -> Vec<NewMessage> {
        let (rules, lock) = {
            let store = self.app.state::<crate::rules::RuleStore>();
            match store.enabled(&self.account_id) {
                Ok(rules) => (rules, store.account_lock(&self.account_id)),
                Err(e) => {
                    crate::logging::log_error(&self.account_id, Stage::Rules, &e);
                    return fresh;
                }
            }
        };
        // Junk resolves with the account's manual special-folder mapping, like the interface.
        let mapping = {
            let state = self.app.state::<crate::state::AppState>();
            state
                .account(&self.account_id)
                .await
                .map(|a| a.special_folders)
                .unwrap_or_default()
        };
        let env = crate::rules::RuleEnv {
            account_id: &self.account_id,
            lock: &lock,
            mapping: &mapping,
        };
        let (remaining, problems) =
            crate::rules::apply_new(session, caps, &env, &rules, fresh, validity, progress).await;
        for problem in &problems {
            crate::logging::log_problem(&self.account_id, Stage::Rules, problem);
        }
        remaining
    }

    async fn authserv(&self) -> Option<String> {
        self.app
            .state::<AppState>()
            .account(&self.account_id)
            .await
            .ok()
            .and_then(|a| a.authserv_id)
    }

    async fn learn(&self, fresh: &[NewMessage]) {
        if self.authserv().await.is_some() {
            return;
        }
        let learned = {
            let mut learner = self
                .learner
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            learner.observe_mail(
                fresh
                    .iter()
                    .map(|m| (m.uid_validity, m.uid, m.check.authserv_sample())),
            )
        };
        if let Some(id) = learned
            && let Err(e) = self
                .app
                .state::<AppState>()
                .learn_authserv(&self.account, &id)
                .await
        {
            crate::logging::log_error(&self.account_id, Stage::TrustedSenders, &e);
        }
    }

    fn failed(&self, error: &AppError, announce: bool) {
        crate::logging::log_error(&self.account_id, Stage::Rules, error);
        crate::logging::log_note(
            &self.account_id,
            Stage::Rules,
            if announce {
                "rules did not finish; announcing the untouched mail"
            } else {
                "rules did not finish; the batch stays pending and is retried"
            },
        );
    }
}

/// Runs the triage within the operation time limit. Returns what to announce
/// (`None`: nothing, the batch stays pending) and the error when the triage
/// did not finish.
///
/// A timeout before any mutation (for example while waiting for the account
/// lock) keeps the batch pending: the caller leaves its cursor where it is, so
/// the next cycle fetches the batch again (with its flags, skipping what is
/// gone or `\Deleted`) and triages it. After [`MAX_PENDING_RETRIES`] such
/// retries in a row the batch is announced untouched so mail is never stuck.
/// A timeout after some mutations announces only the messages not known to
/// have left the INBOX; the caller advances past the batch.
async fn triaged<S: Stream, R: Triage>(
    triage: &R,
    session: &mut Session<S>,
    caps: &Capabilities,
    validity: Option<u32>,
    fresh: Vec<NewMessage>,
    limit: Duration,
    retries: &mut u32,
) -> (Option<Vec<NewMessage>>, Option<AppError>) {
    let batch = fresh.clone();
    let progress = Progress::default();
    let outcome = bounded(limit, "rules", async {
        Ok::<_, AppError>(
            triage
                .triage(session, caps, validity, fresh, &progress)
                .await,
        )
    })
    .await;
    match outcome {
        Ok(remaining) => {
            *retries = 0;
            (Some(remaining), None)
        }
        Err(e) => {
            let keep = !progress.mutated() && *retries < MAX_PENDING_RETRIES;
            triage.failed(&e, !keep);
            if keep {
                *retries += 1;
                return (None, Some(e));
            }
            *retries = 0;
            let gone = progress.gone();
            (
                Some(
                    batch
                        .into_iter()
                        .filter(|m| !gone.contains(&m.uid))
                        .collect(),
                ),
                Some(e),
            )
        }
    }
}

/// How many cycles in a row a batch whose triage timed out before changing
/// anything stays pending before it is announced as it is.
const MAX_PENDING_RETRIES: u32 = 3;

#[derive(Debug, Clone, PartialEq, Eq)]
enum WatchState {
    Connected,
    Idle,
    Error(String),
}

#[derive(Serialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub(crate) enum WatcherState {
    Connected,
    Idle,
    Error,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "WatcherStatusEvent"))]
pub(crate) struct StatusEvent {
    account_id: String,
    state: WatcherState,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional))]
    error: Option<String>,
}

fn emit_status(app: &AppHandle, account_id: &str, state: WatchState) {
    let (state, error) = match state {
        WatchState::Connected => (WatcherState::Connected, None),
        WatchState::Idle => (WatcherState::Idle, None),
        WatchState::Error(e) => (WatcherState::Error, Some(e)),
    };
    let status = StatusEvent {
        account_id: account_id.to_string(),
        state,
        error,
    };
    if app.emit("watcher:status", status).is_err() {
        crate::logging::log_note(account_id, Stage::Watch, "could not tell the interface");
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub(crate) struct NewMailEvent {
    account_id: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "MailChangedEvent"))]
pub(crate) struct ChangedEvent {
    account_id: String,
    folder: String,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub(crate) struct FolderStatusEvent {
    account_id: String,
    status: crate::model::FolderStatus,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS))]
pub(crate) struct RateLimitEvent {
    pub account_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(test, ts(optional, type = "number"))]
    pub retry_at_ms: Option<u64>,
}

/// The running watchers, one task per account. IDLE-capable accounts hold a
/// dedicated connection; `check_minutes` and non-IDLE accounts poll through
/// the account's shared cached command session, and no lock is held while a
/// watcher waits.
pub struct Watchers {
    running: Mutex<HashMap<String, watch::Sender<bool>>>,
    /// Bumped to make every watcher check for mail now (resume from sleep).
    wake: Arc<watch::Sender<u64>>,
}

impl Default for Watchers {
    fn default() -> Self {
        Self {
            running: Mutex::default(),
            wake: Arc::new(watch::channel(0u64).0),
        }
    }
}

/// Asks every watcher to check now.
fn bump(wake: &watch::Sender<u64>) {
    wake.send_modify(|n| *n = n.wrapping_add(1));
}

impl Watchers {
    /// Starts (or restarts) the watcher of an account. The restart re-reads
    /// the account, so a changed check interval applies at once.
    pub fn start(&self, app: &AppHandle, account_id: &str) {
        self.spawn(app, account_id, Duration::ZERO);
    }

    /// Starts (or restarts) the watcher after `delay` (with per-account jitter),
    /// unless woken or cancelled first. Used at boot so interactive INBOX sync goes first.
    pub fn start_deferred(&self, app: &AppHandle, account_id: &str, delay: Duration) {
        self.spawn(app, account_id, boot_delay_for(account_id, delay));
    }

    fn spawn(&self, app: &AppHandle, account_id: &str, delay: Duration) {
        let cancel = self.register(account_id);
        let wake = self.wake.subscribe();
        let (app, id) = (app.clone(), account_id.to_string());
        tauri::async_runtime::spawn(async move { run(app, id, delay, cancel, wake).await });
    }

    /// Records the watcher of an account, cancelling the one it replaces.
    fn register(&self, account_id: &str) -> watch::Receiver<bool> {
        let (stop, cancel) = watch::channel(false);
        if let Some(old) = crate::state::lock(&self.running).insert(account_id.to_string(), stop) {
            let _ = old.send(true);
        }
        cancel
    }

    /// Stops the watcher of an account; it logs out and ends its task.
    pub fn stop(&self, account_id: &str) {
        if let Some(stop) = crate::state::lock(&self.running).remove(account_id) {
            let _ = stop.send(true);
        }
    }

    /// Stops every running watcher; each cancels its wait and logs out.
    pub fn stop_all(&self) {
        let stops: Vec<_> = crate::state::lock(&self.running)
            .drain()
            .map(|(_, stop)| stop)
            .collect();
        for stop in stops {
            let _ = stop.send(true);
        }
    }

    /// Makes every watcher check for new mail now.
    pub fn check_now(&self) {
        bump(&self.wake);
    }

    /// Starts the clock-jump detector: after the computer sleeps, every
    /// watcher checks at once instead of waiting for its timers.
    pub fn watch_clock(&self) {
        let wake = self.wake.clone();
        tauri::async_runtime::spawn(clock_watch(CLOCK_TICK, SystemTime::now, move || {
            bump(&wake)
        }));
    }
}

/// How often the wall clock is compared with the monotonic timer.
pub const CLOCK_TICK: Duration = Duration::from_secs(30);

/// True when the wall clock advanced by more than twice the sleep `tick`:
/// the computer was suspended (or the clock was set forward). A clock set
/// backwards is not a resume.
pub fn clock_jumped(previous: SystemTime, now: SystemTime, tick: Duration) -> bool {
    now.duration_since(previous)
        .map(|elapsed| elapsed > tick * 2)
        .unwrap_or(false)
}

/// Sleeps `tick` at a time and calls `on_jump` whenever the wall clock
/// (`now`) moved much further than that.
async fn clock_watch(tick: Duration, now: impl Fn() -> SystemTime, on_jump: impl Fn()) {
    let mut previous = now();
    loop {
        tokio::time::sleep(tick).await;
        let current = now();
        if clock_jumped(previous, current, tick) {
            on_jump();
        }
        previous = current;
    }
}

/// Completes when a check is requested; never when the requester is gone.
async fn woken(wake: &mut watch::Receiver<u64>) {
    if wake.changed().await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// Learns, per account, when the server or a middlebox closes idle
/// connections, so IDLE can be renewed (DONE + IDLE) just before that.
#[derive(Debug, Default)]
pub struct IdleLearner {
    last_drop: Option<Duration>,
    renew: Option<Duration>,
    consecutive_drops: u32,
    dropped: bool,
}

impl IdleLearner {
    /// The learned renew interval, when drops have been consistent.
    pub fn renew(&self) -> Option<Duration> {
        self.renew
    }

    /// Notes that the connection was closed `elapsed` after IDLE started.
    /// Two drops within [`DROP_TOLERANCE`] of each other set the renew
    /// interval to [`RENEW_FRACTION`] of the shorter one. Returns whether the
    /// learned interval changed.
    pub fn record_drop(&mut self, elapsed: Duration) -> bool {
        self.consecutive_drops = self.consecutive_drops.saturating_add(1);
        self.dropped = true;
        let Some(previous) = self.last_drop.replace(elapsed) else {
            return false;
        };
        let (short, long) = (previous.min(elapsed), previous.max(elapsed));
        if long.is_zero() || (long - short).as_secs_f64() > DROP_TOLERANCE * long.as_secs_f64() {
            return false;
        }
        let learned = short.mul_f64(RENEW_FRACTION).clamp(RENEW_MIN, RENEW_MAX);
        let changed = self.renew != Some(learned);
        self.renew = Some(learned);
        changed
    }

    /// Notes an IDLE that ended without the connection being closed.
    pub fn record_healthy(&mut self) {
        self.consecutive_drops = 0;
    }

    /// Whether the last failure was a (quiet) drop; clears the mark.
    pub fn take_dropped(&mut self) -> bool {
        std::mem::take(&mut self.dropped)
    }

    /// Drops are logged only every [`QUIET_DROPS`] in a row.
    pub fn should_log_drop(&self) -> bool {
        self.consecutive_drops > 0 && self.consecutive_drops.is_multiple_of(QUIET_DROPS)
    }
}

/// What ended one pass of the watcher loop.
#[derive(Debug, PartialEq, Eq)]
enum Flow {
    /// Cancelled or removed: end the task.
    Stop,
    /// An interval check completed: sleep, then check again.
    Checked,
    /// Server lacks IDLE: initial sync done on dedicated connection, switch
    /// subsequent polls to the cached command session.
    PollOnCommandSession,
}

/// Waits a bounded per-account wake stagger; returns `false` if cancelled meanwhile.
async fn wait_wake_stagger(delay: Duration, cancel: &mut watch::Receiver<bool>) -> bool {
    if *cancel.borrow() {
        return false;
    }
    if delay.is_zero() {
        return true;
    }
    tokio::select! {
        _ = tokio::time::sleep(delay) => true,
        _ = cancel.changed() => false,
    }
}

/// Waits until the next interval check is due. `false` means cancelled.
async fn wait_for_next_check(
    every: Duration,
    wake_stagger: Duration,
    cancel: &mut watch::Receiver<bool>,
    wake: &mut watch::Receiver<u64>,
) -> bool {
    tokio::select! {
        _ = tokio::time::sleep(every) => true,
        _ = woken(wake) => wait_wake_stagger(wake_stagger, cancel).await,
        _ = cancel.changed() => false,
    }
}

/// Waits after a watcher error before the next attempt. Returns `true` to try
/// again or `false` when cancelled.
///
/// Authentication failures never retry on a timer: hammering a server with a
/// rejected password or expired token triggers IP bans. The watcher parks until
/// the user triggers a manual retry (`wake`) or the account is edited/removed
/// (`cancel`).
fn should_emit_status_error(error: &AppError, quiet: bool) -> bool {
    !quiet && !matches!(error, AppError::HostPaused { .. } | AppError::Busy(_))
}

async fn wait_after_error(
    account_id: &str,
    error: &AppError,
    attempt: &mut u32,
    every: Option<Duration>,
    host_wait: Option<Duration>,
    cancel: &mut watch::Receiver<bool>,
    wake: &mut watch::Receiver<u64>,
) -> bool {
    if error.is_auth() {
        wake.borrow_and_update();
        if error.is_auth_retryable() {
            let delay = auth_backoff_delay(*attempt);
            *attempt = attempt.saturating_add(1);
            return tokio::select! {
                _ = tokio::time::sleep(delay) => true,
                _ = woken(wake) => true,
                _ = cancel.changed() => false,
            };
        }
        return tokio::select! {
            _ = woken(wake) => true,
            _ = cancel.changed() => false,
        };
    }
    let mut delay = backoff_delay_for(account_id, *attempt);
    if let Some(every) = every {
        delay = delay.min(every);
    }
    *attempt = attempt.saturating_add(1);
    if let Some(wait) = host_wait {
        // The whole server is paused: wait for it together with the other
        // accounts (with bounded per-account jitter) instead of stampeding.
        delay = pause_delay_for(account_id, wait);
    }
    tokio::select! {
        _ = tokio::time::sleep(delay) => true,
        _ = cancel.changed() => false,
    }
}

/// Waits `delay` before starting; returns `false` if cancelled meanwhile,
/// or `true` when the delay elapsed or a wake-up arrived.
async fn wait_initial_delay(
    delay: Duration,
    cancel: &mut watch::Receiver<bool>,
    wake: &mut watch::Receiver<u64>,
) -> bool {
    if *cancel.borrow() {
        return false;
    }
    if delay.is_zero() {
        return true;
    }
    tokio::select! {
        _ = tokio::time::sleep(delay) => true,
        _ = woken(wake) => true,
        _ = cancel.changed() => false,
    }
}

/// Keeps one account watched until it is cancelled or removed, reconnecting
/// with exponential backoff after transient failures and halting automatic
/// retries after an authentication error until the user asks to retry.
/// Depending on the account's setting it holds an IDLE connection or checks
/// every few minutes.
async fn run(
    app: AppHandle,
    account_id: String,
    delay: Duration,
    mut cancel: watch::Receiver<bool>,
    mut wake: watch::Receiver<u64>,
) {
    if !wait_initial_delay(delay, &mut cancel, &mut wake).await {
        return;
    }
    let mut attempt = 0u32;
    let mut last_seen: Option<u32> = None;
    let mut validity: Option<u32> = None;
    let mut retries = 0u32;
    let mut poll_on_command_session = false;
    let mut auth_retry_pending = false;
    let mut learner = IdleLearner::default();
    let authserv_learner = Arc::new(Mutex::new(crate::trusted::AuthservLearner::default()));
    loop {
        if *cancel.borrow() {
            return;
        }
        let account = match app.state::<AppState>().account(&account_id).await {
            Ok(account) => account,
            Err(_) => return, // the account was removed
        };
        let every = account
            .check_minutes
            .map(|m| Duration::from_secs(u64::from(m) * 60));
        let renew_before = learner.renew();
        let result = {
            let emit_new = |app: &AppHandle, account: &Account, fresh: Vec<NewMessage>| {
                announce_new(app, account, fresh);
                let changed = ChangedEvent {
                    account_id: account.id.clone(),
                    folder: INBOX.to_string(),
                };
                if app.emit("mail:changed", changed).is_err() {
                    crate::logging::log_note(
                        &account.id,
                        Stage::Watch,
                        "could not tell the interface",
                    );
                }
            };
            let mut on_state = |state: WatchState| {
                if matches!(state, WatchState::Connected | WatchState::Idle) {
                    app.state::<AppState>().clear_rate_limited(&account.id);
                }
                emit_status(&app, &account.id, state);
            };
            let emit_status_ev =
                |app: &AppHandle, account_id: &str, status: crate::model::FolderStatus| {
                    let event = FolderStatusEvent {
                        account_id: account_id.to_string(),
                        status,
                    };
                    if app.emit("mail:folder-status", event).is_err() {
                        crate::logging::log_note(
                            account_id,
                            Stage::Watch,
                            "could not tell the interface",
                        );
                    }
                };
            let triage = Arc::new(StoreTriage {
                app: app.clone(),
                account_id: account.id.clone(),
                account: account.clone(),
                learner: Arc::clone(&authserv_learner),
            });
            async {
                let retrying_auth = std::mem::take(&mut auth_retry_pending);
                if every.is_some() || poll_on_command_session {
                    let state = app.state::<AppState>();
                    if retrying_auth
                        && let Err(e) = state.retry_auth_pause_background(&account.id).await
                    {
                        return Err(e);
                    }
                    let poll_state =
                        Arc::new(tokio::sync::Mutex::new((last_seen, validity, retries)));
                    let outcome = tokio::select! {
                        r = state.with_background_session(&account.id, |session, caps| {
                            let poll_state = Arc::clone(&poll_state);
                            let triage = Arc::clone(&triage);
                            let app = app.clone();
                            let account = account.clone();
                            Box::pin(async move {
                                let mut st = poll_state.lock().await;
                                let (ls, val, ret) = &mut *st;
                                let mut on_new_cb = |m| emit_new(&app, &account, m);
                                let mut on_status_cb = |s| emit_status_ev(&app, &account.id, s);
                                check_once_on_session(
                                    session,
                                    caps,
                                    ls,
                                    val,
                                    TIMING,
                                    &*triage,
                                    ret,
                                    &mut on_new_cb,
                                    &mut on_status_cb,
                                )
                                .await
                            })
                        }) => r.map(|()| Flow::Checked),
                        _ = cancel.changed() => Ok(Flow::Stop),
                    };
                    (last_seen, validity, retries) = *poll_state.lock().await;
                    outcome
                } else {
                    let (session, caps, _permit) = if retrying_auth {
                        bounded(
                            TIMING.op,
                            "connect",
                            app.state::<AppState>().connect_for_auth_retry(&account),
                        )
                        .await?
                    } else {
                        bounded(
                            TIMING.op,
                            "connect",
                            app.state::<AppState>().connect(&account),
                        )
                        .await?
                    }
                    .into_parts();
                    let mut on_new_cb = |m| emit_new(&app, &account, m);
                    let mut on_status_cb = |s| emit_status_ev(&app, &account.id, s);
                    watch_session(
                        session,
                        &caps,
                        SessionLoop {
                            account_id: &account.id,
                            last_seen: &mut last_seen,
                            validity: &mut validity,
                            attempt: &mut attempt,
                            cancel: &mut cancel,
                            wake: &mut wake,
                            learner: &mut learner,
                            timing: TIMING,
                            triage: &*triage,
                            retries: &mut retries,
                            on_new: &mut on_new_cb,
                            on_state: &mut on_state,
                            on_folder_status: &mut on_status_cb,
                        },
                    )
                    .await
                }
            }
            .await
        };
        if learner.renew() != renew_before && learner.renew().is_some() {
            crate::logging::log_note(
                &account.id,
                Stage::Watch,
                "the server closes idle connections; IDLE is renewed early",
            );
        }
        match result {
            Ok(Flow::Stop) => return,
            Ok(Flow::PollOnCommandSession) => {
                poll_on_command_session = true;
                attempt = 0;
                app.state::<AppState>().clear_rate_limited(&account.id);
                emit_status(&app, &account.id, WatchState::Connected);
                let stagger = wake_delay_for(&account.id, WAKE_STAGGER_MAX);
                if !wait_for_next_check(POLL_INTERVAL, stagger, &mut cancel, &mut wake).await {
                    return;
                }
                continue;
            }
            Ok(Flow::Checked) => {
                attempt = 0;
                app.state::<AppState>().clear_rate_limited(&account.id);
                emit_status(&app, &account.id, WatchState::Connected);
                let stagger = wake_delay_for(&account.id, WAKE_STAGGER_MAX);
                if !wait_for_next_check(
                    every.unwrap_or(POLL_INTERVAL),
                    stagger,
                    &mut cancel,
                    &mut wake,
                )
                .await
                {
                    return;
                }
                continue;
            }
            Err(e) => {
                // A closed idle connection is routine: reconnect quietly and
                // only speak up when it keeps happening or cannot recover.
                let is_auth = e.is_auth();
                auth_retry_pending = e.is_auth_retryable();
                if matches!(e, AppError::Busy(_)) {
                    app.state::<AppState>()
                        .report_rate_limit_for_account(&account)
                        .await;
                }
                let e_wait = e.retry_after();
                let quiet = !is_auth && learner.take_dropped();
                let text = e.to_string();
                // A host-level pause is logged once by the host guard, not per attempt.
                if e_wait.is_none() && (!quiet || learner.should_log_drop()) {
                    crate::logging::log_error(&account.id, Stage::Watch, &e);
                }
                if should_emit_status_error(&e, quiet) {
                    emit_status(&app, &account.id, WatchState::Error(text));
                }
                let host_wait = if is_auth {
                    None
                } else {
                    match e_wait {
                        Some(wait) => Some(wait),
                        None => app.state::<AppState>().host_wait(&account).await,
                    }
                };
                if !wait_after_error(
                    &account.id,
                    &e,
                    &mut attempt,
                    every,
                    host_wait,
                    &mut cancel,
                    &mut wake,
                )
                .await
                {
                    return;
                }
            }
        }
    }
}

/// Examines INBOX and settles the UID baseline, returning the last UID seen and
/// the UIDVALIDITY this very examine reported (`None` when the server gave none).
///
/// `last_seen` and `validity` outlive the connection: mail that arrived while
/// disconnected is announced, unless UIDVALIDITY changed (UIDs were
/// renumbered), which restarts from the mailbox's current end. Existing mail
/// never notifies.
async fn examine_inbox<S: Stream>(
    session: &mut Session<S>,
    last_seen: &mut Option<u32>,
    validity: &mut Option<u32>,
    op: Duration,
) -> AppResult<(u32, Option<u32>, u32)> {
    let mailbox = bounded(op, "examine", session.examine(INBOX)).await?;
    if mailbox.uid_validity.is_some() && *validity != mailbox.uid_validity {
        if validity.is_some() {
            *last_seen = None;
        }
        *validity = mailbox.uid_validity;
    }
    let baseline = match mailbox.uid_next {
        Some(next) => next.saturating_sub(1),
        None => bounded(op, "baseline", imap::highest_uid(session)).await?,
    };
    Ok((
        *last_seen.get_or_insert(baseline),
        mailbox.uid_validity,
        mailbox.exists,
    ))
}

/// Queries `INBOX` unread/total counts before `EXAMINE` (RFC 3501 forbids
/// `STATUS` on the currently selected mailbox). Best-effort: any error is
/// ignored so watching still proceeds.
async fn fetch_inbox_status<S: Stream>(
    session: &mut Session<S>,
    op: Duration,
    on_status: &mut impl FnMut(crate::model::FolderStatus),
) {
    let inbox = [INBOX.to_string()];
    if let Ok(mut statuses) = bounded(op, "status", imap::folder_status(session, &inbox)).await
        && let Some(status) = statuses.pop()
    {
        on_status(status);
    }
}

#[allow(clippy::too_many_arguments)]
async fn check_once_on_session<S, R, N, F>(
    session: &mut Session<S>,
    caps: &Capabilities,
    last_seen: &mut Option<u32>,
    validity: &mut Option<u32>,
    timing: Timing,
    triage: &R,
    retries: &mut u32,
    on_new: &mut N,
    on_folder_status: &mut F,
) -> AppResult<()>
where
    S: Stream,
    R: Triage,
    N: FnMut(Vec<NewMessage>),
    F: FnMut(crate::model::FolderStatus),
{
    let (last, observed, exists) = examine_inbox(session, last_seen, validity, timing.op).await?;
    if exists == 0 {
        on_folder_status(crate::model::FolderStatus {
            path: INBOX.to_string(),
            unseen: 0,
            total: 0,
        });
    } else if let Ok(uids) = bounded(timing.op, "unseen", session.uid_search("UNSEEN")).await {
        on_folder_status(crate::model::FolderStatus {
            path: INBOX.to_string(),
            unseen: u32::try_from(uids.len()).unwrap_or(u32::MAX),
            total: exists,
        });
    }
    let authserv = triage.authserv().await;
    let fresh = bounded(
        timing.op,
        "fetch",
        imap::fetch_new(session, last, observed, authserv.as_deref()),
    )
    .await?;
    triage.learn(&fresh).await;
    if let Some(newest) = fresh.last().map(|m| m.uid) {
        // The cursor moves only once the batch is triaged and announced.
        let (shown, failure) =
            triaged(triage, session, caps, *validity, fresh, timing.op, retries).await;
        if let Some(shown) = shown {
            on_new(shown);
            *last_seen = Some(newest);
        }
        if let Some(e) = failure {
            return Err(e);
        }
    }
    Ok(())
}

/// One interval check: examine INBOX, announce what is above `last_seen`
/// (after the account's rules ran on it), and log out. No connection is held
/// between checks.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
async fn check_once<S, R, N, F>(
    mut session: Session<S>,
    last_seen: &mut Option<u32>,
    validity: &mut Option<u32>,
    timing: Timing,
    triage: &R,
    retries: &mut u32,
    on_new: &mut N,
    on_folder_status: &mut F,
) -> AppResult<()>
where
    S: Stream,
    R: Triage,
    N: FnMut(Vec<NewMessage>),
    F: FnMut(crate::model::FolderStatus),
{
    let caps = crate::imap::read_capabilities(&mut session).await?;
    check_once_on_session(
        &mut session,
        &caps,
        last_seen,
        validity,
        timing,
        triage,
        retries,
        on_new,
        on_folder_status,
    )
    .await?;
    let _ = tokio::time::timeout(timing.done, session.logout()).await;
    Ok(())
}

/// What ended a wait inside IDLE.
enum Woken {
    Server(async_imap::error::Result<IdleResponse>),
    Cancelled,
    CheckNow,
}

/// Everything one watched connection works with besides its session: the
/// state that outlives the connection (cursor, learner, retry count), the
/// cancellation and wake-up channels, the limits and the callbacks.
struct SessionLoop<'a, R, N, T, F> {
    account_id: &'a str,
    last_seen: &'a mut Option<u32>,
    validity: &'a mut Option<u32>,
    attempt: &'a mut u32,
    cancel: &'a mut watch::Receiver<bool>,
    wake: &'a mut watch::Receiver<u64>,
    learner: &'a mut IdleLearner,
    timing: Timing,
    triage: &'a R,
    retries: &'a mut u32,
    on_new: &'a mut N,
    on_state: &'a mut T,
    on_folder_status: &'a mut F,
}

/// One connection's lifetime: examine INBOX, then wait for changes (IDLE, or
/// polling when the server lacks it) and fetch what is new after every wait.
/// `Ok` means cancelled; `Err` means the connection must be rebuilt.
///
/// IDLE is renewed (DONE + IDLE) at the interval `learner` has learned, so it
/// ends before the server would close it. A closed IDLE is recorded in
/// `learner`, which outlives the connection.
async fn watch_session<S, R, N, T, F>(
    mut session: Session<S>,
    caps: &Capabilities,
    state: SessionLoop<'_, R, N, T, F>,
) -> AppResult<Flow>
where
    S: Stream,
    R: Triage,
    N: FnMut(Vec<NewMessage>),
    T: FnMut(WatchState),
    F: FnMut(crate::model::FolderStatus),
{
    let SessionLoop {
        account_id,
        last_seen,
        validity,
        attempt,
        cancel,
        wake,
        learner,
        timing,
        triage,
        retries,
        on_new,
        on_state,
        on_folder_status,
    } = state;
    let can_idle = caps.idle;
    fetch_inbox_status(&mut session, timing.op, on_folder_status).await;
    // Existing mail never notifies; after a reconnect, mail that arrived in
    // the meantime does.
    let (mut last, observed, _) =
        examine_inbox(&mut session, last_seen, validity, timing.op).await?;
    *attempt = 0;
    on_state(WatchState::Connected);

    loop {
        // Always fetch after a wait: a timeout, or an EXISTS that arrived
        // before IDLE started or while it was ending, must not be missed.
        let authserv = triage.authserv().await;
        let fresh = bounded(
            timing.op,
            "fetch",
            imap::fetch_new(&mut session, last, observed, authserv.as_deref()),
        )
        .await?;
        triage.learn(&fresh).await;
        if let Some(newest) = fresh.last().map(|m| m.uid) {
            // The cursor moves only once the batch is triaged and announced.
            let (shown, failure) = triaged(
                triage,
                &mut session,
                caps,
                *validity,
                fresh,
                timing.op,
                retries,
            )
            .await;
            if let Some(shown) = shown {
                on_new(shown);
                last = newest;
                *last_seen = Some(newest);
            }
            if let Some(e) = failure {
                return Err(e);
            }
        }
        if !can_idle {
            let _ = tokio::time::timeout(timing.done, session.logout()).await;
            return Ok(Flow::PollOnCommandSession);
        }

        on_state(WatchState::Idle);
        let mut handle = session.idle();
        bounded(timing.op, "idle", handle.init()).await?;
        let idle_started = Instant::now();
        let renew = idle_renew_delay(account_id, learner.renew().unwrap_or(timing.idle));
        let outcome = {
            let (wait, stop) = handle.wait_with_timeout(renew);
            let outcome = tokio::select! {
                r = wait => Woken::Server(r),
                _ = cancel.changed() => Woken::Cancelled,
                _ = woken(wake) => Woken::CheckNow,
            };
            drop(stop);
            outcome
        };
        match outcome {
            Woken::Cancelled => {
                // Cancelled: end IDLE politely, but never hang on a dead link.
                if let Ok(Ok(mut s)) = tokio::time::timeout(timing.done, handle.done()).await {
                    let _ = tokio::time::timeout(timing.done, s.logout()).await;
                }
                return Ok(Flow::Stop);
            }
            Woken::CheckNow => {
                // Resume or network change: stagger across accounts on shared
                // hosts before probing, then fail fast if the link died.
                if !wait_wake_stagger(wake_delay_for(account_id, timing.wake_max), cancel).await {
                    if let Ok(Ok(mut s)) = tokio::time::timeout(timing.done, handle.done()).await {
                        let _ = tokio::time::timeout(timing.done, s.logout()).await;
                    }
                    return Ok(Flow::Stop);
                }
                match tokio::time::timeout(timing.done, handle.done()).await {
                    Ok(Ok(s)) => session = s,
                    _ => {
                        learner.dropped = true;
                        return Err(AppError::network(
                            NetCause::Reset,
                            "the connection was lost while the computer slept",
                        ));
                    }
                }
                continue;
            }
            Woken::Server(response) => {
                // The wait ends with a manual interrupt only when the stream
                // ended: we never interrupt it before this point. That is a
                // closed connection, not a quiet mailbox.
                let closed = match response {
                    Ok(IdleResponse::ManualInterrupt) => Some(AppError::network(
                        NetCause::Reset,
                        "the server closed the connection (idle)",
                    )),
                    Err(e) => Some(AppError::from(e)),
                    Ok(_) => None,
                };
                if let Some(error) = closed {
                    learner.record_drop(idle_started.elapsed());
                    return Err(error);
                }
                learner.record_healthy();
            }
        }
        session = bounded(timing.op, "idle done", handle.done()).await?;
    }
}

/// Tells the interface about new mail and, when enabled, the desktop. The
/// watcher keeps running with notifications off so badges stay current.
fn announce_new(app: &AppHandle, account: &Account, messages: Vec<NewMessage>) {
    if !messages.is_empty() && app.state::<NotificationSettings>().enabled() {
        let locale = app.state::<crate::language::Language>().read();
        let sound = app.state::<NotificationSettings>().sound();
        for notice in notifications::plan(&account.email, &messages, locale, sound) {
            // The id lets a click find its message (see shell::notification_clicked).
            let target = notifications::target_for(&account.id, &notice);
            let id = app
                .state::<crate::shell::NotificationTargets>()
                .register(&account.id, target);
            let _ = notifications::show_logged(app, &account.id, id, &notice);
        }
    }
    if !messages.is_empty()
        && app
            .emit(
                "mail:new",
                NewMailEvent {
                    account_id: account.id.clone(),
                },
            )
            .is_err()
    {
        crate::logging::log_note(&account.id, Stage::Watch, "could not tell the interface");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::imap::read_capabilities;
    use async_imap::Client;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream};

    /// No rules: everything stays in the INBOX.
    struct NoTriage;

    impl Triage for NoTriage {
        async fn triage<S: Stream>(
            &self,
            _session: &mut Session<S>,
            _caps: &Capabilities,
            _validity: Option<u32>,
            fresh: Vec<NewMessage>,
            _progress: &Progress,
        ) -> Vec<NewMessage> {
            fresh
        }

        async fn authserv(&self) -> Option<String> {
            None
        }
    }

    const FAST: Timing = Timing {
        op: Duration::from_millis(300),
        idle: Duration::from_millis(100),
        done: Duration::from_millis(300),
        wake_max: Duration::ZERO,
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
        /// Closes the connection this long after IDLE starts (a middlebox timeout).
        drop_idle_after: Option<Duration>,
        fetches: Vec<Vec<u32>>,
    }

    impl Script {
        fn new(fetches: Vec<Vec<u32>>) -> Self {
            Script {
                idle: true,
                validity: 1,
                uid_next: 5,
                exists_before_plus: false,
                hang: "",
                close_on_idle: false,
                drop_idle_after: None,
                fetches,
            }
        }
    }

    async fn serve(server: DuplexStream, script: Script) -> Vec<String> {
        let (read, mut write) = tokio::io::split(server);
        let mut read = BufReader::new(read);
        let mut commands = Vec::new();
        let mut fetches = script.fetches.into_iter();
        let mut idle_tag = String::new();
        let mut drop_at: Option<tokio::time::Instant> = None;
        loop {
            let mut line = String::new();
            let read_bytes = match drop_at {
                Some(at) => tokio::select! {
                    r = read.read_line(&mut line) => r.unwrap(),
                    _ = tokio::time::sleep_until(at) => break,
                },
                None => read.read_line(&mut line).await.unwrap(),
            };
            if read_bytes == 0 {
                break;
            }
            let line = line.trim_end();
            if line == "DONE" {
                drop_at = None;
                commands.push("DONE".to_string());
                if script.hang != "DONE" {
                    let _ = write
                        .write_all(format!("{idle_tag} OK idle done\r\n").as_bytes())
                        .await;
                }
                continue;
            }
            let (tag, command) = line.split_once(' ').unwrap();
            commands.push(command.to_string());
            if !script.hang.is_empty() && command.starts_with(script.hang) {
                continue;
            }
            let response = if command == "CAPABILITY" {
                format!(
                    "* CAPABILITY IMAP4rev1{}\r\n{tag} OK capability\r\n",
                    if script.idle { " IDLE" } else { "" }
                )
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
                drop_at = script
                    .drop_idle_after
                    .map(|d| tokio::time::Instant::now() + d);
                format!(
                    "{}+ idling\r\n",
                    if script.exists_before_plus {
                        "* 2 EXISTS\r\n"
                    } else {
                        ""
                    }
                )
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
        result: AppResult<Flow>,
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
        let mut session = Client::new(client).login("user", "password").await.unwrap();
        let caps = read_capabilities(&mut session).await.unwrap();
        let (stop, mut cancel) = watch::channel(false);
        let (_wake_tx, mut wake) = watch::channel(0u64);
        let mut learner = IdleLearner::default();
        let (mut last_seen, mut validity, mut attempt) = (last_seen, validity, 3u32);
        let mut announced = Vec::new();
        let result = {
            let mut on_new = |m: Vec<NewMessage>| {
                announced.extend(m);
                let _ = stop.send(true);
            };
            let mut on_state = |_: WatchState| {};
            let mut on_folder_status = |_: crate::model::FolderStatus| {};
            tokio::time::timeout(
                Duration::from_secs(5),
                watch_session(
                    session,
                    &caps,
                    SessionLoop {
                        account_id: "test",
                        last_seen: &mut last_seen,
                        validity: &mut validity,
                        attempt: &mut attempt,
                        cancel: &mut cancel,
                        wake: &mut wake,
                        learner: &mut learner,
                        timing: FAST,
                        triage: &NoTriage,
                        retries: &mut 0,
                        on_new: &mut on_new,
                        on_state: &mut on_state,
                        on_folder_status: &mut on_folder_status,
                    },
                ),
            )
            .await
            .expect("the watcher hung instead of failing")
        };
        let commands = server.await.unwrap();
        Outcome {
            result,
            announced,
            commands,
            last_seen,
            validity,
        }
    }

    fn uids(announced: &[NewMessage]) -> Vec<u32> {
        announced.iter().map(|m| m.uid).collect()
    }

    #[tokio::test]
    async fn a_server_that_never_answers_fetch_ends_in_a_connection_error() {
        let out = run_script(
            Script {
                hang: "UID FETCH",
                ..Script::new(vec![])
            },
            None,
            None,
        )
        .await;
        assert!(
            matches!(out.result, Err(AppError::Network(_))),
            "{:?}",
            out.result
        );
        assert!(out.announced.is_empty());
    }

    #[tokio::test]
    async fn a_server_that_never_acknowledges_idle_ends_in_a_connection_error() {
        let out = run_script(
            Script {
                hang: "IDLE",
                ..Script::new(vec![])
            },
            None,
            None,
        )
        .await;
        assert!(
            matches!(out.result, Err(AppError::Network(_))),
            "{:?}",
            out.result
        );
    }

    #[tokio::test]
    async fn a_server_that_never_acknowledges_done_ends_in_a_connection_error() {
        let out = run_script(
            Script {
                hang: "DONE",
                ..Script::new(vec![])
            },
            None,
            None,
        )
        .await;
        assert!(
            matches!(out.result, Err(AppError::Network(_))),
            "{:?}",
            out.result
        );
        assert!(out.commands.contains(&"DONE".to_string()));
    }

    #[tokio::test]
    async fn a_server_that_closes_the_connection_during_idle_ends_in_a_connection_error() {
        let out = run_script(
            Script {
                close_on_idle: true,
                ..Script::new(vec![])
            },
            None,
            None,
        )
        .await;
        match out.result {
            Err(AppError::Network(net)) => assert!(
                net.cause == NetCause::Reset
                    && (net.message.contains("closed the connection")
                        || net.message.contains("connection lost")),
                "{net:?}"
            ),
            other => panic!("expected a connection error, got {other:?}"),
        }
    }

    /// Watches with the real time limits on a paused clock, cancelling after
    /// `cancel_after` of simulated time and, when asked, requesting an
    /// immediate check at `check_at`. The server stays quiet throughout.
    async fn run_with(
        script: Script,
        cancel_after: Duration,
        learner: &mut IdleLearner,
        check_at: Option<Duration>,
    ) -> (AppResult<Flow>, Vec<String>) {
        let (client, server) = tokio::io::duplex(65536);
        let server = tokio::spawn(serve(server, script));
        let mut session = Client::new(client).login("user", "password").await.unwrap();
        let caps = read_capabilities(&mut session).await.unwrap();
        let (stop, mut cancel) = watch::channel(false);
        let (wake_tx, mut wake) = watch::channel(0u64);
        let canceller = tokio::spawn(async move {
            tokio::time::sleep(cancel_after).await;
            let _ = stop.send(true);
        });
        let waker = tokio::spawn(async move {
            if let Some(at) = check_at {
                tokio::time::sleep(at).await;
                bump(&wake_tx);
            }
            std::future::pending::<()>().await; // keep the sender alive
        });
        let (mut last_seen, mut validity, mut attempt) = (None, None, 0u32);
        let mut on_new = |_: Vec<NewMessage>| {};
        let mut on_state = |_: WatchState| {};
        let mut on_folder_status = |_: crate::model::FolderStatus| {};
        let result = watch_session(
            session,
            &caps,
            SessionLoop {
                account_id: "test",
                last_seen: &mut last_seen,
                validity: &mut validity,
                attempt: &mut attempt,
                cancel: &mut cancel,
                wake: &mut wake,
                learner,
                timing: TIMING,
                triage: &NoTriage,
                retries: &mut 0,
                on_new: &mut on_new,
                on_state: &mut on_state,
                on_folder_status: &mut on_folder_status,
            },
        )
        .await;
        canceller.abort();
        waker.abort();
        (result, server.await.unwrap())
    }

    async fn run_quiet(script: Script, cancel_after: Duration) -> (AppResult<Flow>, Vec<String>) {
        run_with(script, cancel_after, &mut IdleLearner::default(), None).await
    }

    #[tokio::test(start_paused = true)]
    async fn a_quiet_idle_session_outlives_the_operation_timeout() {
        // Far longer than OP_TIMEOUT (60 s), shorter than IDLE_REISSUE.
        let (result, commands) = run_quiet(Script::new(vec![]), Duration::from_secs(300)).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(
            commands.iter().filter(|c| *c == "IDLE").count(),
            1,
            "{commands:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_quiet_idle_session_is_renewed_every_ten_minutes_without_error() {
        // 25 minutes: IDLE at 0, 10 and 20 minutes, each ended with DONE.
        let (result, commands) = run_quiet(Script::new(vec![]), Duration::from_secs(25 * 60)).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(
            commands.iter().filter(|c| *c == "IDLE").count(),
            3,
            "{commands:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_quiet_server_without_idle_hands_off_to_command_session_polling() {
        let out = run_script(
            Script {
                idle: false,
                ..Script::new(vec![])
            },
            None,
            None,
        )
        .await;
        assert!(
            matches!(out.result, Ok(Flow::PollOnCommandSession)),
            "{:?}",
            out.result
        );
        assert!(
            out.commands.iter().any(|c| c == "LOGOUT"),
            "{:?}",
            out.commands
        );
        assert!(
            !out.commands.iter().any(|c| c == "NOOP"),
            "{:?}",
            out.commands
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_server_that_stops_answering_still_errors_after_the_operation_timeout() {
        let started = tokio::time::Instant::now();
        let (result, _) = run_quiet(
            Script {
                hang: "UID FETCH",
                ..Script::new(vec![])
            },
            Duration::from_secs(3600),
        )
        .await;
        assert!(
            matches!(&result, Err(AppError::Network(t)) if t.cause == NetCause::NoAnswer && t.message.contains("stopped answering")),
            "{result:?}"
        );
        assert_eq!(started.elapsed(), OP_TIMEOUT);
    }

    #[tokio::test]
    async fn exists_sent_before_idle_starts_is_fetched_after_the_timeout() {
        let script = Script {
            exists_before_plus: true,
            ..Script::new(vec![vec![4], vec![5]])
        };
        let out = run_script(script, None, None).await;
        assert!(out.result.is_ok(), "{:?}", out.result);
        assert_eq!(uids(&out.announced), [5]);
        assert_eq!(out.last_seen, Some(5));
        let fetches = out
            .commands
            .iter()
            .filter(|c| c.starts_with("UID FETCH "))
            .count();
        assert_eq!(fetches, 2);
    }

    #[tokio::test]
    async fn a_server_without_idle_is_polled_with_fetch_not_status() {
        let (client, server) = tokio::io::duplex(65536);
        let script = Script {
            idle: false,
            ..Script::new(vec![vec![4], vec![5]])
        };
        let server = tokio::spawn(serve(server, script));
        let mut session = Client::new(client).login("user", "password").await.unwrap();
        let caps = read_capabilities(&mut session).await.unwrap();
        let (mut last_seen, mut validity, mut retries) = (None, None, 0u32);
        let mut announced = Vec::new();
        check_once_on_session(
            &mut session,
            &caps,
            &mut last_seen,
            &mut validity,
            FAST,
            &NoTriage,
            &mut retries,
            &mut |m| announced.extend(m),
            &mut |_| {},
        )
        .await
        .unwrap();
        assert!(announced.is_empty());
        assert_eq!(last_seen, Some(4));

        // Reusing the same session (no LOGOUT was sent) fetches the new message.
        check_once_on_session(
            &mut session,
            &caps,
            &mut last_seen,
            &mut validity,
            FAST,
            &NoTriage,
            &mut retries,
            &mut |m| announced.extend(m),
            &mut |_| {},
        )
        .await
        .unwrap();
        assert_eq!(uids(&announced), [5]);
        drop(session);
        let commands = server.await.unwrap();
        assert!(!commands.iter().any(|c| c == "LOGOUT"), "{commands:?}");
        let after_examine: Vec<_> = commands
            .iter()
            .skip_while(|c| !c.starts_with("EXAMINE"))
            .collect();
        assert!(!after_examine.is_empty());
        assert!(
            after_examine
                .iter()
                .all(|c| *c != "IDLE" && !c.starts_with("STATUS"))
        );
    }

    #[tokio::test]
    async fn check_once_on_reused_session_never_sends_status_on_selected_inbox() {
        use crate::test_support::fake_imap::{Action, Script as ImapScript};
        use std::sync::Arc;
        use std::sync::atomic::{AtomicBool, Ordering};

        let examined = Arc::new(AtomicBool::new(false));
        let examined_hook = Arc::clone(&examined);
        let (mut session, handle) = ImapScript::new()
            .on_command(move |tag, cmd| {
                if cmd.starts_with("EXAMINE ") {
                    examined_hook.store(true, Ordering::SeqCst);
                    Action::Reply(format!(
                        "* 4 EXISTS\r\n* OK [UIDVALIDITY 1] ok\r\n* OK [UIDNEXT 5] next\r\n{tag} OK [READ-ONLY] done\r\n"
                    ))
                } else if cmd.starts_with("STATUS ") && examined_hook.load(Ordering::SeqCst) {
                    Action::Reply(format!("{tag} BAD STATUS on selected mailbox\r\n"))
                } else if cmd == "UID SEARCH UNSEEN" {
                    Action::Reply(format!("* SEARCH 2 4\r\n{tag} OK search\r\n"))
                } else if cmd.starts_with("UID FETCH ") {
                    Action::Reply(format!("{tag} OK fetch\r\n"))
                } else {
                    Action::Default
                }
            })
            .spawn()
            .await;
        let caps = read_capabilities(&mut session).await.unwrap();

        let (mut last_seen, mut validity, mut retries) = (None, None, 0u32);
        let mut statuses = Vec::new();
        for _ in 0..2 {
            check_once_on_session(
                &mut session,
                &caps,
                &mut last_seen,
                &mut validity,
                FAST,
                &NoTriage,
                &mut retries,
                &mut |_| {},
                &mut |st| statuses.push(st),
            )
            .await
            .unwrap();
        }
        drop(session);
        let commands = handle.await.unwrap();
        let after_examine: Vec<_> = commands
            .iter()
            .skip_while(|c| !c.starts_with("EXAMINE "))
            .collect();
        assert!(
            after_examine.iter().all(|c| !c.starts_with("STATUS ")),
            "{commands:?}"
        );
        assert_eq!(statuses.len(), 2, "{statuses:?}");
        assert_eq!(statuses[1].unseen, 2);
        assert_eq!(statuses[1].total, 4);
    }

    #[tokio::test]
    async fn a_changed_uidvalidity_restarts_from_the_new_end_and_announces_new_mail() {
        // The old numbering reached 99; the server now numbers from 5.
        let script = Script {
            validity: 2,
            ..Script::new(vec![vec![4], vec![5]])
        };
        let out = run_script(script, Some(99), Some(1)).await;
        assert!(out.result.is_ok(), "{:?}", out.result);
        assert_eq!(uids(&out.announced), [5]);
        assert_eq!(out.validity, Some(2));
        assert!(
            out.commands
                .iter()
                .any(|c| c == &format!("UID FETCH 5:* {}", crate::imap::NEW_MAIL_ITEMS))
        );
    }

    #[tokio::test]
    async fn an_unchanged_uidvalidity_keeps_the_saved_baseline() {
        let out = run_script(Script::new(vec![vec![100]]), Some(99), Some(1)).await;
        assert!(out.result.is_ok(), "{:?}", out.result);
        assert_eq!(uids(&out.announced), [100]);
        assert!(
            out.commands
                .iter()
                .any(|c| c == &format!("UID FETCH 100:* {}", crate::imap::NEW_MAIL_ITEMS))
        );
    }

    const SECS: fn(u64) -> Duration = Duration::from_secs;

    fn close_enough(a: Duration, b: Duration) -> bool {
        a.max(b) - a.min(b) < Duration::from_millis(100)
    }

    /// One connection whose idle session the server closes after `after`.
    async fn dropped_after(learner: &mut IdleLearner, after: Duration) -> AppResult<Flow> {
        let script = Script {
            drop_idle_after: Some(after),
            ..Script::new(vec![])
        };
        run_with(script, SECS(3600), learner, None).await.0
    }

    #[tokio::test(start_paused = true)]
    async fn repeated_idle_drops_teach_the_renew_interval() {
        let mut learner = IdleLearner::default();
        let first = dropped_after(&mut learner, SECS(60)).await;
        assert!(matches!(first, Err(AppError::Network(_))), "{first:?}");
        assert_eq!(learner.renew(), None, "one drop is not a pattern");
        assert!(learner.take_dropped());
        assert!(!learner.take_dropped());

        let second = dropped_after(&mut learner, SECS(54)).await;
        assert!(matches!(second, Err(AppError::Network(_))), "{second:?}");
        // 75 % of the shorter observed lifetime.
        assert!(
            close_enough(learner.renew().unwrap(), Duration::from_millis(40_500)),
            "{:?}",
            learner.renew()
        );
    }

    #[test]
    fn inconsistent_drops_learn_nothing_and_the_interval_is_bounded() {
        let mut learner = IdleLearner::default();
        assert!(!learner.record_drop(SECS(60)));
        assert!(!learner.record_drop(SECS(120)));
        assert_eq!(learner.renew(), None);
        // Consistent drops pair with the previous one, even after a stray.
        assert!(learner.record_drop(SECS(100)));
        assert_eq!(learner.renew(), Some(SECS(75)));
        assert!(
            !learner.record_drop(SECS(100)),
            "an unchanged interval is not news"
        );

        let mut short = IdleLearner::default();
        short.record_drop(SECS(10));
        short.record_drop(SECS(10));
        assert_eq!(short.renew(), Some(RENEW_MIN));
        let mut long = IdleLearner::default();
        long.record_drop(SECS(3000));
        long.record_drop(SECS(3000));
        assert_eq!(long.renew(), Some(RENEW_MAX));
    }

    #[test]
    fn drops_are_logged_only_when_they_repeat_and_healthy_idles_reset_the_count() {
        let mut learner = IdleLearner::default();
        let logged: Vec<bool> = (0..6)
            .map(|_| {
                learner.record_drop(SECS(60));
                learner.should_log_drop()
            })
            .collect();
        assert_eq!(logged, [false, false, true, false, false, true]);
        learner.record_healthy();
        learner.record_drop(SECS(60));
        assert!(!learner.should_log_drop());
        assert_eq!(learner.renew(), Some(SECS(45)));
    }

    #[tokio::test(start_paused = true)]
    async fn idle_is_renewed_before_the_learned_drop_time_so_the_connection_survives() {
        let mut learner = IdleLearner::default();
        learner.record_drop(SECS(60));
        learner.record_drop(SECS(60));
        assert_eq!(learner.renew(), Some(SECS(45)));
        assert!(
            learner.take_dropped(),
            "the two setup drops leave the mark set; clear it before the run"
        );
        // The server would close each IDLE after 60 s; renewing at 45 s avoids it.
        let script = Script {
            drop_idle_after: Some(SECS(60)),
            ..Script::new(vec![])
        };
        let (result, commands) = run_with(script, SECS(200), &mut learner, None).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(
            commands.iter().filter(|c| *c == "IDLE").count(),
            5,
            "{commands:?}"
        );
        assert_eq!(
            commands.iter().filter(|c| *c == "DONE").count(),
            5,
            "{commands:?}"
        );
        assert!(!learner.take_dropped());
    }

    #[tokio::test(start_paused = true)]
    async fn learned_idle_renew_persists_across_long_healthy_session() {
        let mut learner = IdleLearner::default();
        learner.record_drop(SECS(60));
        learner.record_drop(SECS(60));
        let expected = learner.renew();
        assert!(expected.is_some());
        let (result, _) = run_with(
            Script::new(vec![]),
            Duration::from_secs(60 * 60 + 100),
            &mut learner,
            None,
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(learner.renew(), expected);
    }

    #[tokio::test(start_paused = true)]
    async fn a_check_request_ends_idle_early_and_fetches_without_waiting_ten_minutes() {
        let started = Instant::now();
        let (result, commands) = run_with(
            Script::new(vec![]),
            SECS(30),
            &mut IdleLearner::default(),
            Some(SECS(5)),
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(started.elapsed(), SECS(30));
        let fetches = commands
            .iter()
            .filter(|c| c.starts_with("UID FETCH "))
            .count();
        assert_eq!(
            fetches, 2,
            "one at start, one right after the request: {commands:?}"
        );
        assert_eq!(
            commands.iter().filter(|c| *c == "IDLE").count(),
            2,
            "{commands:?}"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_check_request_on_a_dead_connection_reconnects_quietly() {
        // The server never answers DONE, as after a night of sleep.
        let script = Script {
            hang: "DONE",
            ..Script::new(vec![])
        };
        let mut learner = IdleLearner::default();
        let (result, _) = run_with(script, SECS(3600), &mut learner, Some(SECS(5))).await;
        assert!(matches!(result, Err(AppError::Network(_))), "{result:?}");
        assert!(
            learner.take_dropped(),
            "a quiet reconnect, not a status error"
        );
    }

    #[tokio::test]
    async fn an_interval_check_connects_fetches_and_logs_out_without_idling() {
        let (client, server) = tokio::io::duplex(65536);
        let server = tokio::spawn(serve(server, Script::new(vec![vec![5]])));
        let session = Client::new(client).login("user", "password").await.unwrap();
        let (mut last_seen, mut validity) = (Some(4), Some(1));
        let mut announced = Vec::new();
        let mut on_new = |m: Vec<NewMessage>| announced.extend(m);
        check_once(
            session,
            &mut last_seen,
            &mut validity,
            FAST,
            &NoTriage,
            &mut 0,
            &mut on_new,
            &mut |_| {},
        )
        .await
        .unwrap();
        let commands = server.await.unwrap();
        assert_eq!(uids(&announced), [5]);
        assert_eq!(last_seen, Some(5));
        let at = |p: &dyn Fn(&String) -> bool| {
            commands
                .iter()
                .position(p)
                .unwrap_or_else(|| panic!("{commands:?}"))
        };
        let examine = at(&|c| c.starts_with("EXAMINE "));
        let fetch = at(&|c| *c == format!("UID FETCH 5:* {}", crate::imap::NEW_MAIL_ITEMS));
        let logout = at(&|c| c == "LOGOUT");
        assert!(examine < fetch && fetch < logout, "{commands:?}");
        assert!(
            commands.iter().all(|c| c != "IDLE" && c != "NOOP"),
            "{commands:?}"
        );
        // Capabilities are read once, at connection start, never per check.
        let capability = at(&|c| c == "CAPABILITY");
        assert!(capability < examine, "{commands:?}");
        assert_eq!(
            commands.iter().filter(|c| *c == "CAPABILITY").count(),
            1,
            "{commands:?}"
        );
    }

    #[tokio::test]
    async fn the_first_interval_check_only_sets_the_baseline_and_a_new_uidvalidity_restarts_it() {
        // (saved last_seen, saved validity, server validity, fetched UIDs) -> (announced, last_seen)
        let cases = [
            (None, None, 1, vec![4], vec![], 4),
            (Some(99), Some(1), 2, vec![5], vec![5], 5),
        ];
        for (saved, saved_validity, server_validity, fetched, expected_announced, expected_last) in
            cases
        {
            let (client, server) = tokio::io::duplex(65536);
            let script = Script {
                validity: server_validity,
                ..Script::new(vec![fetched])
            };
            let server = tokio::spawn(serve(server, script));
            let session = Client::new(client).login("user", "password").await.unwrap();
            let (mut last_seen, mut validity) = (saved, saved_validity);
            let mut announced = Vec::new();
            let mut on_new = |m: Vec<NewMessage>| announced.extend(m);
            check_once(
                session,
                &mut last_seen,
                &mut validity,
                FAST,
                &NoTriage,
                &mut 0,
                &mut on_new,
                &mut |_| {},
            )
            .await
            .unwrap();
            let commands = server.await.unwrap();
            let want = format!("UID FETCH 5:* {}", crate::imap::NEW_MAIL_ITEMS);
            assert!(commands.contains(&want), "{commands:?}");
            assert_eq!(uids(&announced), expected_announced);
            assert_eq!(last_seen, Some(expected_last));
            assert_eq!(validity, Some(server_validity));
        }
    }

    #[tokio::test]
    async fn a_failed_interval_check_reports_a_connection_error() {
        let (client, server) = tokio::io::duplex(65536);
        let server = tokio::spawn(serve(
            server,
            Script {
                hang: "UID FETCH",
                ..Script::new(vec![])
            },
        ));
        let session = Client::new(client).login("user", "password").await.unwrap();
        let (mut last_seen, mut validity) = (None, None);
        let mut on_new = |_: Vec<NewMessage>| {};
        let result = check_once(
            session,
            &mut last_seen,
            &mut validity,
            FAST,
            &NoTriage,
            &mut 0,
            &mut on_new,
            &mut |_| {},
        )
        .await;
        assert!(matches!(result, Err(AppError::Network(_))), "{result:?}");
        server.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn interval_mode_sleeps_for_its_interval_unless_woken_or_cancelled() {
        let (stop, mut cancel) = watch::channel(false);
        let (wake_tx, mut wake) = watch::channel(0u64);
        let started = Instant::now();
        assert!(wait_for_next_check(SECS(180), Duration::ZERO, &mut cancel, &mut wake).await);
        assert_eq!(started.elapsed(), SECS(180));

        bump(&wake_tx);
        let before = Instant::now();
        assert!(wait_for_next_check(SECS(180), Duration::ZERO, &mut cancel, &mut wake).await);
        assert_eq!(
            before.elapsed(),
            Duration::ZERO,
            "a check request does not wait when stagger is zero"
        );

        // With non-zero wake stagger, wake-up waits the stagger duration and stays cancellable.
        bump(&wake_tx);
        let before_stagger = Instant::now();
        assert!(wait_for_next_check(SECS(180), SECS(4), &mut cancel, &mut wake).await);
        assert_eq!(before_stagger.elapsed(), SECS(4));

        stop.send(true).unwrap();
        assert!(!wait_for_next_check(SECS(180), SECS(4), &mut cancel, &mut wake).await);
    }

    #[test]
    fn wake_delay_for_is_deterministic_bounded_and_spreads_accounts() {
        assert_eq!(wake_delay_for("acc-1", Duration::ZERO), Duration::ZERO);
        let d1 = wake_delay_for("acc-1", WAKE_STAGGER_MAX);
        let d1_again = wake_delay_for("acc-1", WAKE_STAGGER_MAX);
        let d2 = wake_delay_for("acc-2", WAKE_STAGGER_MAX);
        assert_eq!(d1, d1_again);
        assert!(d1 < WAKE_STAGGER_MAX);
        assert!(d2 < WAKE_STAGGER_MAX);
        assert_ne!(d1, d2);
    }

    #[tokio::test(start_paused = true)]
    async fn wake_stagger_cancels_immediately_without_waiting() {
        let (stop, mut cancel) = watch::channel(false);
        let handle = tokio::spawn(async move {
            tokio::time::sleep(SECS(1)).await;
            let _ = stop.send(true);
        });
        let started = Instant::now();
        assert!(!wait_wake_stagger(SECS(10), &mut cancel).await);
        assert_eq!(started.elapsed(), SECS(1));
        handle.await.unwrap();
    }

    #[test]
    fn changing_the_setting_restarts_the_watcher() {
        let watchers = Watchers::default();
        let first = watchers.register("a1");
        let other = watchers.register("a2");
        assert!(!*first.borrow());
        let second = watchers.register("a1");
        assert!(*first.borrow(), "the old watcher is told to stop");
        assert!(!*second.borrow(), "the new one runs");
        assert!(!*other.borrow(), "other accounts are untouched");
        watchers.stop("a1");
        assert!(*second.borrow());
    }

    #[test]
    fn a_wall_clock_jump_of_more_than_twice_the_tick_is_a_resume() {
        let t0 = SystemTime::UNIX_EPOCH + SECS(1_000_000);
        let tick = SECS(30);
        assert!(!clock_jumped(t0, t0 + SECS(30), tick));
        assert!(!clock_jumped(t0, t0 + SECS(60), tick));
        assert!(clock_jumped(t0, t0 + SECS(61), tick));
        assert!(clock_jumped(t0, t0 + SECS(3600), tick));
        assert!(
            !clock_jumped(t0, t0 - SECS(3600), tick),
            "going back is not a resume"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_clock_jump_triggers_an_immediate_check_for_every_watcher() {
        use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
        let offset = Arc::new(AtomicU64::new(0));
        let start = Instant::now();
        let base = SystemTime::UNIX_EPOCH + SECS(1_000_000);
        let clock = {
            let offset = offset.clone();
            move || base + start.elapsed() + SECS(offset.load(Ordering::SeqCst))
        };
        let jumps = Arc::new(AtomicUsize::new(0));
        let counter = jumps.clone();
        let task = tokio::spawn(clock_watch(SECS(30), clock, move || {
            counter.fetch_add(1, Ordering::SeqCst);
        }));
        tokio::time::sleep(SECS(100)).await;
        assert_eq!(
            jumps.load(Ordering::SeqCst),
            0,
            "a steady clock never triggers"
        );
        offset.store(3600, Ordering::SeqCst); // the computer slept for an hour
        tokio::time::sleep(SECS(30)).await;
        assert_eq!(jumps.load(Ordering::SeqCst), 1);
        tokio::time::sleep(SECS(90)).await;
        assert_eq!(
            jumps.load(Ordering::SeqCst),
            1,
            "only the jump triggers, not the time after it"
        );
        task.abort();

        // The request reaches every subscribed watcher.
        let watchers = Watchers::default();
        let (mut a, b) = (watchers.wake.subscribe(), watchers.wake.subscribe());
        watchers.check_now();
        assert!(a.has_changed().unwrap() && b.has_changed().unwrap());
        a.borrow_and_update();
        assert!(!a.has_changed().unwrap());
    }

    #[test]
    fn a_paused_host_makes_watchers_wait_for_the_pause_but_poll_at_most_every_ten_minutes() {
        assert_eq!(
            pause_delay(Duration::from_secs(60)),
            Duration::from_secs(60)
        );
        assert_eq!(
            pause_delay(Duration::from_secs(30 * 60)),
            Duration::from_secs(10 * 60)
        );
        assert_eq!(pause_delay(Duration::ZERO), Duration::from_secs(1));
    }

    #[test]
    fn backoff_doubles_and_stops_at_five_minutes() {
        let secs: Vec<u64> = (0..10).map(|a| backoff_delay(a).as_secs()).collect();
        assert_eq!(secs, [2, 4, 8, 16, 32, 64, 128, 256, 300, 300]);
        assert_eq!(backoff_delay(1000), BACKOFF_CAP);
        assert_eq!(backoff_delay(u32::MAX), BACKOFF_CAP);
    }

    #[test]
    fn auth_backoff_waits_5_15_and_60_minutes() {
        let mins: Vec<u64> = (0..5)
            .map(|a| auth_backoff_delay(a).as_secs() / 60)
            .collect();
        assert_eq!(mins, [5, 15, 60, 60, 60]);
    }

    /// Applies fixed rules, as the store-backed triage does (same `RuleEnv`, with the account's mapping).
    struct FixedRules(Vec<crate::rules::Rule>, crate::model::SpecialFolders);

    impl FixedRules {
        fn new(rules: Vec<crate::rules::Rule>) -> Self {
            FixedRules(rules, Default::default())
        }
    }

    impl Triage for FixedRules {
        async fn triage<S: Stream>(
            &self,
            session: &mut Session<S>,
            caps: &Capabilities,
            validity: Option<u32>,
            fresh: Vec<NewMessage>,
            progress: &Progress,
        ) -> Vec<NewMessage> {
            let lock = tokio::sync::Mutex::new(());
            let env = crate::rules::RuleEnv {
                account_id: "a",
                lock: &lock,
                mapping: &self.1,
            };
            crate::rules::apply_new(session, caps, &env, &self.0, fresh, validity, progress)
                .await
                .0
        }

        async fn authserv(&self) -> Option<String> {
            None
        }
    }

    /// A triage that never finishes (a hung server).
    struct Hanging;

    impl Triage for Hanging {
        async fn triage<S: Stream>(
            &self,
            _session: &mut Session<S>,
            _caps: &Capabilities,
            _validity: Option<u32>,
            _fresh: Vec<NewMessage>,
            _progress: &Progress,
        ) -> Vec<NewMessage> {
            std::future::pending().await
        }

        async fn authserv(&self) -> Option<String> {
            None
        }
    }

    /// A triage that moved UID 5 and then hangs.
    struct MovedFiveThenHangs;

    impl Triage for MovedFiveThenHangs {
        async fn triage<S: Stream>(
            &self,
            _session: &mut Session<S>,
            _caps: &Capabilities,
            _validity: Option<u32>,
            _fresh: Vec<NewMessage>,
            progress: &Progress,
        ) -> Vec<NewMessage> {
            progress.begin();
            progress.record_gone(&[5]);
            std::future::pending().await
        }

        async fn authserv(&self) -> Option<String> {
            None
        }
    }

    /// A scripted server for rules: UID 5 is from Bob, UID 6 from Carol.
    /// Every command is appended to `log`, as is whatever the test adds.
    async fn serve_rules(server: DuplexStream, log: Arc<Mutex<Vec<String>>>) {
        serve_rules_with(server, log, Vec::new()).await
    }

    /// [`serve_rules`] where the UIDs in `deleted` carry the `\Deleted` flag.
    async fn serve_rules_with(
        server: DuplexStream,
        log: Arc<Mutex<Vec<String>>>,
        deleted: Vec<u32>,
    ) {
        let (read, mut write) = tokio::io::split(server);
        let mut read = BufReader::new(read);
        loop {
            let mut line = String::new();
            if read.read_line(&mut line).await.unwrap() == 0 {
                break;
            }
            let (tag, command) = line.trim_end().split_once(' ').unwrap();
            log.lock().unwrap().push(command.to_string());
            let envelope = |uid: u32, name: &str, host: &str| {
                let flags = if deleted.contains(&uid) {
                    " FLAGS (\\Deleted)"
                } else {
                    ""
                };
                format!(
                    "* {uid} FETCH (UID {uid}{flags} ENVELOPE (\"Mon, 1 Jan 2024 00:00:00 +0000\" \"Hi\" ((NIL NIL \"{name}\" \"{host}\")) NIL NIL NIL NIL NIL NIL NIL))\r\n"
                )
            };
            let response = if command == "CAPABILITY" {
                format!("* CAPABILITY IMAP4rev1 IDLE MOVE\r\n{tag} OK capability\r\n")
            } else if command.starts_with("EXAMINE ") || command.starts_with("SELECT ") {
                format!(
                    "* 1 EXISTS\r\n* OK [UIDVALIDITY 1] ok\r\n* OK [UIDNEXT 7] next\r\n{tag} OK [READ-WRITE] done\r\n"
                )
            } else if command.starts_with("UID FETCH ") {
                format!(
                    "{}{}{tag} OK fetch\r\n",
                    envelope(5, "bob", "ex.com"),
                    envelope(6, "carol", "ex.com")
                )
            } else if command.starts_with("LIST ") {
                format!(
                    "* LIST (\\HasNoChildren) \"/\" \"INBOX\"\r\n* LIST (\\HasNoChildren) \"/\" \"Basura\"\r\n{tag} OK list\r\n"
                )
            } else if command == "LOGOUT" {
                format!("* BYE bye\r\n{tag} OK logout\r\n")
            } else {
                format!("{tag} OK done\r\n")
            };
            let _ = write.write_all(response.as_bytes()).await;
            if command == "LOGOUT" {
                break;
            }
        }
    }

    fn move_bob_rule() -> crate::rules::Rule {
        use crate::rules::*;
        Rule {
            id: "r1".into(),
            account_id: "a".into(),
            enabled: true,
            name: "Bob".into(),
            conditions: vec![Condition {
                field: Field::From,
                op: Op::Contains,
                value: "BOB@ex.com".into(),
            }],
            match_mode: MatchMode::All,
            actions: vec![Action::Move {
                folder: "Bob".into(),
            }],
            stop_processing: false,
        }
    }

    #[tokio::test]
    async fn rules_move_new_mail_before_it_is_announced_and_only_what_stays_is_announced() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let (client, server) = tokio::io::duplex(65536);
        let server = tokio::spawn(serve_rules(server, log.clone()));
        let session = Client::new(client).login("user", "password").await.unwrap();
        let (mut last_seen, mut validity) = (Some(4), Some(1));
        let mut announced = Vec::new();
        let mut on_new = |m: Vec<NewMessage>| {
            log.lock().unwrap().push("ANNOUNCE".to_string());
            announced.extend(m);
        };
        let triage = FixedRules::new(vec![move_bob_rule()]);
        check_once(
            session,
            &mut last_seen,
            &mut validity,
            FAST,
            &triage,
            &mut 0,
            &mut on_new,
            &mut |_| {},
        )
        .await
        .unwrap();
        server.await.unwrap();
        let commands = log.lock().unwrap().clone();
        let position = |p: &dyn Fn(&String) -> bool| {
            commands
                .iter()
                .position(p)
                .unwrap_or_else(|| panic!("{commands:?}"))
        };
        let moved = position(&|c| c.starts_with("UID MOVE 5 ") && c.contains("Bob"));
        let announce = position(&|c| c == "ANNOUNCE");
        assert!(
            moved < announce,
            "the move happens before the announcement: {commands:?}"
        );
        assert!(
            commands
                .iter()
                .all(|c| !c.contains("EXPUNGE") && !c.starts_with("UID MOVE 6")),
            "{commands:?}"
        );
        assert_eq!(uids(&announced), [6], "the moved message is not announced");
        assert_eq!(last_seen, Some(6));
    }

    #[tokio::test]
    async fn the_watcher_sends_junk_mail_to_the_folder_the_account_mapped() {
        // The watcher's triage resolves Junk through the account's manual mapping, never a default.
        let mut mapping = crate::model::SpecialFolders::default();
        assert!(mapping.set(crate::model::SpecialRole::Junk, Some("Basura".into())));
        let mut junk_bob = move_bob_rule();
        junk_bob.actions = vec![crate::rules::Action::Junk];
        let log = Arc::new(Mutex::new(Vec::new()));
        let (client, server) = tokio::io::duplex(65536);
        let server = tokio::spawn(serve_rules(server, log.clone()));
        let session = Client::new(client).login("user", "password").await.unwrap();
        let (mut last_seen, mut validity) = (Some(4), Some(1));
        let mut announced = Vec::new();
        let mut on_new = |m: Vec<NewMessage>| announced.extend(m);
        let triage = FixedRules(vec![junk_bob], mapping);
        check_once(
            session,
            &mut last_seen,
            &mut validity,
            FAST,
            &triage,
            &mut 0,
            &mut on_new,
            &mut |_| {},
        )
        .await
        .unwrap();
        server.await.unwrap();
        let commands = log.lock().unwrap().clone();
        assert!(
            commands.iter().any(|c| c == "UID MOVE 5 \"Basura\""),
            "{commands:?}"
        );
        assert_eq!(uids(&announced), [6], "the junked message is not announced");
    }

    #[tokio::test]
    async fn a_move_the_server_refuses_leaves_the_message_in_the_inbox_and_announced() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let (client, server) = tokio::io::duplex(65536);
        // Same server, but a rule whose target does not exist is simulated by Bob's UID MOVE failing.
        let failing = {
            let log = log.clone();
            tokio::spawn(async move {
                let (read, mut write) = tokio::io::split(server);
                let mut read = BufReader::new(read);
                loop {
                    let mut line = String::new();
                    if read.read_line(&mut line).await.unwrap() == 0 {
                        break;
                    }
                    let (tag, command) = line.trim_end().split_once(' ').unwrap();
                    log.lock().unwrap().push(command.to_string());
                    let env = |uid: u32| {
                        format!(
                            "* {uid} FETCH (UID {uid} ENVELOPE (\"Mon, 1 Jan 2024 00:00:00 +0000\" \"Hi\" ((NIL NIL \"bob\" \"ex.com\")) NIL NIL NIL NIL NIL NIL NIL))\r\n"
                        )
                    };
                    let response = if command == "CAPABILITY" {
                        format!("* CAPABILITY IMAP4rev1 MOVE\r\n{tag} OK capability\r\n")
                    } else if command.starts_with("EXAMINE ") || command.starts_with("SELECT ") {
                        format!(
                            "* 1 EXISTS\r\n* OK [UIDVALIDITY 1] ok\r\n* OK [UIDNEXT 6] next\r\n{tag} OK done\r\n"
                        )
                    } else if command.starts_with("UID FETCH ") {
                        format!("{}{tag} OK fetch\r\n", env(5))
                    } else if command.starts_with("UID MOVE ") {
                        format!("{tag} NO [TRYCREATE] no such folder\r\n")
                    } else if command == "LOGOUT" {
                        format!("* BYE bye\r\n{tag} OK logout\r\n")
                    } else {
                        format!("{tag} OK done\r\n")
                    };
                    let _ = write.write_all(response.as_bytes()).await;
                    if command == "LOGOUT" {
                        break;
                    }
                }
            })
        };
        let session = Client::new(client).login("user", "password").await.unwrap();
        let (mut last_seen, mut validity) = (Some(4), Some(1));
        let mut announced = Vec::new();
        let mut on_new = |m: Vec<NewMessage>| announced.extend(m);
        let triage = FixedRules::new(vec![move_bob_rule()]);
        check_once(
            session,
            &mut last_seen,
            &mut validity,
            FAST,
            &triage,
            &mut 0,
            &mut on_new,
            &mut |_| {},
        )
        .await
        .unwrap();
        failing.await.unwrap();
        assert_eq!(uids(&announced), [5]);
        assert!(
            log.lock()
                .unwrap()
                .iter()
                .any(|c| c.starts_with("UID MOVE 5 "))
        );
    }

    /// One interval check against a fresh scripted server (UIDs 5 and 6 are new).
    /// Returns the result, what was announced and the commands the server saw.
    async fn check<R: Triage>(
        triage: &R,
        last_seen: &mut Option<u32>,
        retries: &mut u32,
        deleted: &[u32],
    ) -> (AppResult<()>, Vec<NewMessage>, Vec<String>) {
        let log = Arc::new(Mutex::new(Vec::new()));
        let (client, server) = tokio::io::duplex(65536);
        let server = tokio::spawn(serve_rules_with(server, log.clone(), deleted.to_vec()));
        let session = Client::new(client).login("user", "password").await.unwrap();
        let mut validity = Some(1);
        let mut announced = Vec::new();
        let mut on_new = |m: Vec<NewMessage>| announced.extend(m);
        let result = check_once(
            session,
            last_seen,
            &mut validity,
            FAST,
            triage,
            retries,
            &mut on_new,
            &mut |_| {},
        )
        .await;
        server.abort();
        let commands = log.lock().unwrap().clone();
        (result, announced, commands)
    }

    #[tokio::test]
    async fn a_triage_that_times_out_before_any_change_keeps_the_batch_pending_and_gives_up_after_three_retries()
     {
        let (mut last_seen, mut retries) = (Some(4), 0);
        for attempt in 1..=MAX_PENDING_RETRIES {
            let (result, announced, commands) =
                check(&Hanging, &mut last_seen, &mut retries, &[]).await;
            assert!(
                matches!(result, Err(AppError::Network(_))),
                "the connection is rebuilt: {result:?}"
            );
            assert!(
                announced.is_empty(),
                "attempt {attempt}: nothing is announced yet"
            );
            assert_eq!(
                last_seen,
                Some(4),
                "attempt {attempt}: the cursor stays so the batch is fetched again"
            );
            assert_eq!(retries, attempt);
            assert!(
                commands
                    .iter()
                    .all(|c| !c.starts_with("UID MOVE") && !c.contains("STORE")),
                "{commands:?}"
            );
        }
        // Still stuck: the mail is announced rather than silently held back.
        let (result, announced, _) = check(&Hanging, &mut last_seen, &mut retries, &[]).await;
        assert!(matches!(result, Err(AppError::Network(_))), "{result:?}");
        assert_eq!(uids(&announced), [5, 6]);
        assert_eq!(last_seen, Some(6), "it is not replayed after that");
        assert_eq!(retries, 0);
    }

    #[tokio::test]
    async fn a_pending_batch_is_triaged_on_the_next_cycle_and_a_success_resets_the_retries() {
        let (mut last_seen, mut retries) = (Some(4), 0);
        let (result, announced, _) = check(&Hanging, &mut last_seen, &mut retries, &[]).await;
        assert!(result.is_err() && announced.is_empty());
        assert_eq!((last_seen, retries), (Some(4), 1));
        // Next cycle: UID 5 has meanwhile been marked \Deleted (by apply-now), so only 6 is handled.
        let triage = FixedRules::new(vec![move_bob_rule()]);
        let (result, announced, commands) =
            check(&triage, &mut last_seen, &mut retries, &[5]).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(uids(&announced), [6]);
        assert_eq!((last_seen, retries), (Some(6), 0));
        assert!(
            commands
                .iter()
                .all(|c| !c.starts_with("UID MOVE") && !c.contains("COPY") && !c.contains("STORE")),
            "{commands:?}"
        );
    }

    #[tokio::test]
    async fn a_triage_that_times_out_after_moving_some_mail_announces_only_the_untouched_messages()
    {
        let (mut last_seen, mut retries) = (Some(4), 0);
        let (result, announced, _) =
            check(&MovedFiveThenHangs, &mut last_seen, &mut retries, &[]).await;
        assert!(
            matches!(result, Err(AppError::Network(_))),
            "the connection is rebuilt: {result:?}"
        );
        assert_eq!(uids(&announced), [6], "the moved message is not announced");
        assert_eq!(last_seen, Some(6), "the batch is not replayed");
        assert_eq!(retries, 0);
    }

    #[tokio::test]
    async fn mail_marked_deleted_is_neither_announced_nor_triaged() {
        let (mut last_seen, mut retries) = (Some(4), 0);
        let triage = FixedRules::new(vec![move_bob_rule()]);
        let (result, announced, commands) =
            check(&triage, &mut last_seen, &mut retries, &[5]).await;
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(uids(&announced), [6]);
        assert_eq!(last_seen, Some(6));
        assert!(
            commands
                .iter()
                .all(|c| !c.starts_with("UID MOVE") && !c.contains("COPY")),
            "{commands:?}"
        );
        assert!(
            commands
                .iter()
                .any(|c| c.starts_with("UID FETCH") && c.contains("FLAGS")),
            "{commands:?}"
        );
    }

    #[tokio::test]
    async fn the_cursor_stays_put_when_the_check_is_cancelled_before_the_batch_is_triaged() {
        let log = Arc::new(Mutex::new(Vec::new()));
        let (client, server) = tokio::io::duplex(65536);
        let server = tokio::spawn(serve_rules(server, log.clone()));
        let session = Client::new(client).login("user", "password").await.unwrap();
        let (mut last_seen, mut validity) = (Some(4), Some(1));
        let mut announced = Vec::new();
        let mut on_new = |m: Vec<NewMessage>| announced.extend(m);
        let slow = Timing {
            op: Duration::from_secs(30),
            ..FAST
        };
        let outcome = tokio::time::timeout(
            Duration::from_millis(100),
            check_once(
                session,
                &mut last_seen,
                &mut validity,
                slow,
                &Hanging,
                &mut 0,
                &mut on_new,
                &mut |_| {},
            ),
        )
        .await;
        server.abort();
        assert!(outcome.is_err(), "the check was cancelled");
        assert!(announced.is_empty());
        assert_eq!(
            last_seen,
            Some(4),
            "nothing was announced, so nothing is skipped"
        );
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

    #[tokio::test]
    async fn watcher_learns_authserv_id_across_checks_and_verifies_subsequent_mail() {
        use crate::test_support::fake_imap::{Action, Script as ImapScript};

        struct LearningTriage {
            learner: Mutex<crate::trusted::AuthservLearner>,
            authserv: Mutex<Option<String>>,
        }

        impl Triage for LearningTriage {
            async fn triage<S: Stream>(
                &self,
                _session: &mut Session<S>,
                _caps: &Capabilities,
                _validity: Option<u32>,
                fresh: Vec<NewMessage>,
                _progress: &Progress,
            ) -> Vec<NewMessage> {
                fresh
            }

            async fn authserv(&self) -> Option<String> {
                self.authserv.lock().unwrap().clone()
            }

            async fn learn(&self, fresh: &[NewMessage]) {
                if self.authserv().await.is_some() {
                    return;
                }
                let learned = self.learner.lock().unwrap().observe_mail(
                    fresh
                        .iter()
                        .map(|m| (m.uid_validity, m.uid, m.check.authserv_sample())),
                );
                if let Some(id) = learned {
                    *self.authserv.lock().unwrap() = Some(id);
                }
            }
        }

        fn fetch_item(uid: u32, user: &str, domain: &str, authserv: &str) -> String {
            let hdrs = format!(
                "From: {user}@{domain}\r\nAuthentication-Results: {authserv}; dmarc=pass header.from={domain}\r\n\r\n"
            );
            format!(
                "* {uid} FETCH (UID {uid} FLAGS () ENVELOPE (\"Mon, 1 Jan 2024 00:00:00 +0000\" \"Hi\" ((NIL NIL \"{user}\" \"{domain}\")) NIL NIL NIL NIL NIL NIL NIL) BODY[HEADER.FIELDS (CONTENT-TYPE CONTENT-TRANSFER-ENCODING MIME-VERSION FROM AUTHENTICATION-RESULTS)] {{{}}}\r\n{hdrs} BODY[TEXT]<0> {{2}}\r\nhi)\r\n",
                hdrs.len()
            )
        }

        async fn run_check(
            triage: &LearningTriage,
            last_seen: &mut Option<u32>,
            validity: &mut Option<u32>,
            uidnext: u32,
            items: Vec<String>,
        ) -> Vec<NewMessage> {
            let payload = items.concat();
            let (session, handle) = ImapScript::new()
                .caps("IDLE")
                .on_command(move |tag, cmd| {
                    if cmd.starts_with("EXAMINE ") || cmd.starts_with("SELECT ") {
                        Action::Reply(format!(
                            "* 1 EXISTS\r\n* OK [UIDVALIDITY 1] ok\r\n* OK [UIDNEXT {uidnext}] next\r\n{tag} OK [READ-ONLY] done\r\n"
                        ))
                    } else if cmd.starts_with("UID FETCH ") {
                        Action::Reply(format!("{payload}{tag} OK fetch\r\n"))
                    } else {
                        Action::Default
                    }
                })
                .spawn()
                .await;
            let mut announced = Vec::new();
            let mut on_new = |m: Vec<NewMessage>| announced.extend(m);
            check_once(
                session,
                last_seen,
                validity,
                FAST,
                triage,
                &mut 0,
                &mut on_new,
                &mut |_| {},
            )
            .await
            .unwrap();
            let _ = handle.await.unwrap();
            announced
        }

        let triage = LearningTriage {
            learner: Mutex::new(crate::trusted::AuthservLearner::default()),
            authserv: Mutex::new(None),
        };
        let (mut last_seen, mut validity) = (Some(10), Some(1));

        // Check 1: 2 messages from 2 domains (below quorum of 5 messages / 3 domains).
        let batch1 = run_check(
            &triage,
            &mut last_seen,
            &mut validity,
            13,
            vec![
                fetch_item(11, "a", "alpha.example", "mx.receiver.test"),
                fetch_item(12, "b", "beta.example", "mx.receiver.test"),
            ],
        )
        .await;
        assert_eq!(batch1.len(), 2);
        assert_eq!(triage.authserv().await, None);
        assert!(batch1.iter().all(|m| !m.check.verified()));

        // Check 2: 3 more messages covering a 3rd domain -> reaches quorum and learns authserv-id.
        let batch2 = run_check(
            &triage,
            &mut last_seen,
            &mut validity,
            16,
            vec![
                fetch_item(13, "c", "gamma.example", "mx.receiver.test"),
                fetch_item(14, "d", "alpha.example", "mx.receiver.test"),
                fetch_item(15, "e", "beta.example", "mx.receiver.test"),
            ],
        )
        .await;
        assert_eq!(batch2.len(), 3);
        assert_eq!(triage.authserv().await.as_deref(), Some("mx.receiver.test"));

        // Check 3: subsequent mail matching the learned authserv-id is verified end-to-end;
        // mail carrying a foreign authserv-id is not.
        let batch3 = run_check(
            &triage,
            &mut last_seen,
            &mut validity,
            18,
            vec![
                fetch_item(16, "alice", "delta.example", "mx.receiver.test"),
                fetch_item(17, "mallory", "epsilon.example", "mx.foreign.test"),
            ],
        )
        .await;
        assert_eq!(batch3.len(), 2);
        assert!(
            batch3[0].check.verified(),
            "matching authserv-id must verify"
        );
        assert!(
            !batch3[1].check.verified(),
            "foreign authserv-id must not verify"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn auth_failure_halts_automatic_retries_until_manual_wake() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let (stop, mut cancel) = watch::channel(false);
        let (wake_tx, mut wake) = watch::channel(0u64);
        let attempts = Arc::new(AtomicUsize::new(0));
        let errors = Arc::new(Mutex::new(Vec::<String>::new()));

        let task = {
            let attempts = Arc::clone(&attempts);
            let errors = Arc::clone(&errors);
            tokio::spawn(async move {
                let mut attempt = 0u32;
                loop {
                    if *cancel.borrow() {
                        return;
                    }
                    attempts.fetch_add(1, Ordering::SeqCst);
                    let err = AppError::Auth("Invalid credentials".into());
                    errors.lock().unwrap().push(err.to_string());
                    if !wait_after_error(
                        "test",
                        &err,
                        &mut attempt,
                        Some(Duration::from_secs(60)),
                        None,
                        &mut cancel,
                        &mut wake,
                    )
                    .await
                    {
                        return;
                    }
                }
            })
        };

        // Let the initial connect attempt run and park on the auth error.
        tokio::task::yield_now().await;
        assert_eq!(attempts.load(Ordering::SeqCst), 1);
        assert_eq!(errors.lock().unwrap().len(), 1);

        // Advance virtual time by 30 minutes: zero automatic retries.
        tokio::time::advance(Duration::from_secs(30 * 60)).await;
        tokio::task::yield_now().await;
        assert_eq!(
            attempts.load(Ordering::SeqCst),
            1,
            "auth failures must not trigger automatic retries"
        );

        // A manual wake (Retry / check_now) triggers exactly one more attempt, not a loop.
        bump(&wake_tx);
        tokio::task::yield_now().await;
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
        assert_eq!(errors.lock().unwrap().len(), 2);

        tokio::time::advance(Duration::from_secs(30 * 60)).await;
        tokio::task::yield_now().await;
        assert_eq!(
            attempts.load(Ordering::SeqCst),
            2,
            "second auth failure must park again instead of looping"
        );

        // Cancelling (account edit/removal) exits cleanly.
        let _ = stop.send(true);
        tokio::time::timeout(Duration::from_secs(1), task)
            .await
            .expect("watcher did not exit on cancel")
            .unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn deferred_watcher_waits_delay_cancels_cleanly_and_wakes_early() {
        // Case 1: waits full delay then proceeds.
        let (_stop, mut cancel) = watch::channel(false);
        let (_wake_tx, mut wake) = watch::channel(0u64);
        let start = tokio::time::Instant::now();
        assert!(wait_initial_delay(BOOT_WATCH_DELAY, &mut cancel, &mut wake).await);
        assert_eq!(start.elapsed(), BOOT_WATCH_DELAY);

        // Case 2: cancels immediately during delay without waiting.
        let (stop, mut cancel) = watch::channel(false);
        let (_wake_tx, mut wake) = watch::channel(0u64);
        let task = tokio::spawn(async move {
            wait_initial_delay(BOOT_WATCH_DELAY, &mut cancel, &mut wake).await
        });
        tokio::task::yield_now().await;
        let _ = stop.send(true);
        assert!(!task.await.unwrap());

        // Case 3: wakes early on check_now (bump).
        let (_stop, mut cancel) = watch::channel(false);
        let (wake_tx, mut wake) = watch::channel(0u64);
        let start = tokio::time::Instant::now();
        let task = tokio::spawn(async move {
            wait_initial_delay(BOOT_WATCH_DELAY, &mut cancel, &mut wake).await
        });
        tokio::task::yield_now().await;
        bump(&wake_tx);
        assert!(task.await.unwrap());
        assert!(start.elapsed() < BOOT_WATCH_DELAY);
    }

    #[tokio::test]
    async fn watcher_sends_status_before_examine_and_ignores_status_failure() {
        use crate::test_support::fake_imap::{Action, Script as ImapScript};
        // Success path in watch_session: STATUS before EXAMINE emits FolderStatus.
        let (mut session, handle) = ImapScript::new()
            .on_command(|tag, cmd| {
                if cmd.starts_with("STATUS ") {
                    Action::Reply(format!(
                        "* STATUS INBOX (MESSAGES 12 UNSEEN 4)\r\n{tag} OK status\r\n"
                    ))
                } else if cmd.starts_with("EXAMINE ") {
                    Action::Reply(format!(
                        "* 12 EXISTS\r\n* OK [UIDVALIDITY 1] ok\r\n* OK [UIDNEXT 13] next\r\n{tag} OK [READ-ONLY] done\r\n"
                    ))
                } else if cmd.starts_with("UID FETCH ") {
                    Action::Reply(format!("{tag} OK fetch\r\n"))
                } else {
                    Action::Default
                }
            })
            .spawn()
            .await;
        let caps = read_capabilities(&mut session).await.unwrap();
        let (stop, mut cancel) = watch::channel(false);
        let (_wake_tx, mut wake) = watch::channel(0u64);
        let mut learner = IdleLearner::default();
        let (mut last_seen, mut validity, mut attempt) = (None, None, 0u32);
        let mut statuses = Vec::new();
        let mut on_state = |s: WatchState| {
            if matches!(s, WatchState::Idle) {
                let _ = stop.send(true);
            }
        };
        let mut on_folder_status = |st: crate::model::FolderStatus| statuses.push(st);
        let result = watch_session(
            session,
            &caps,
            SessionLoop {
                account_id: "test",
                last_seen: &mut last_seen,
                validity: &mut validity,
                attempt: &mut attempt,
                cancel: &mut cancel,
                wake: &mut wake,
                learner: &mut learner,
                timing: FAST,
                triage: &NoTriage,
                retries: &mut 0,
                on_new: &mut |_| {},
                on_state: &mut on_state,
                on_folder_status: &mut on_folder_status,
            },
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
        let commands = handle.await.unwrap();
        let status_pos = commands
            .iter()
            .position(|c| c.starts_with("STATUS "))
            .unwrap();
        let examine_pos = commands
            .iter()
            .position(|c| c.starts_with("EXAMINE "))
            .unwrap();
        assert!(status_pos < examine_pos, "{commands:?}");
        assert_eq!(
            statuses,
            vec![crate::model::FolderStatus {
                path: INBOX.to_string(),
                unseen: 4,
                total: 12,
            }]
        );

        // Failure path in watch_session: STATUS NO does not stop EXAMINE.
        let (mut session, handle) = ImapScript::new()
            .on_command(|tag, cmd| {
                if cmd.starts_with("STATUS ") {
                    Action::Reply(format!("{tag} NO status failed\r\n"))
                } else if cmd.starts_with("EXAMINE ") {
                    Action::Reply(format!(
                        "* 1 EXISTS\r\n* OK [UIDVALIDITY 1] ok\r\n* OK [UIDNEXT 2] next\r\n{tag} OK [READ-ONLY] done\r\n"
                    ))
                } else if cmd.starts_with("UID FETCH ") {
                    Action::Reply(format!("{tag} OK fetch\r\n"))
                } else {
                    Action::Default
                }
            })
            .spawn()
            .await;
        let caps = read_capabilities(&mut session).await.unwrap();
        let (stop, mut cancel) = watch::channel(false);
        let (_wake_tx, mut wake) = watch::channel(0u64);
        let mut learner = IdleLearner::default();
        let (mut last_seen, mut validity, mut attempt) = (None, None, 0u32);
        let mut statuses = Vec::new();
        let mut on_state = |s: WatchState| {
            if matches!(s, WatchState::Idle) {
                let _ = stop.send(true);
            }
        };
        let mut on_folder_status = |st: crate::model::FolderStatus| statuses.push(st);
        let result = watch_session(
            session,
            &caps,
            SessionLoop {
                account_id: "test",
                last_seen: &mut last_seen,
                validity: &mut validity,
                attempt: &mut attempt,
                cancel: &mut cancel,
                wake: &mut wake,
                learner: &mut learner,
                timing: FAST,
                triage: &NoTriage,
                retries: &mut 0,
                on_new: &mut |_| {},
                on_state: &mut on_state,
                on_folder_status: &mut on_folder_status,
            },
        )
        .await;
        assert!(result.is_ok(), "{result:?}");
        let commands = handle.await.unwrap();
        assert!(commands.iter().any(|c| c.starts_with("EXAMINE ")));
        assert!(statuses.is_empty());
    }

    #[test]
    fn per_account_jitter_is_deterministic_and_bounded() {
        let ids = ["acc-1", "acc-2", "acc-3", "acc-4"];
        let boot_delays: Vec<Duration> = ids
            .iter()
            .map(|id| boot_delay_for(id, BOOT_WATCH_DELAY))
            .collect();
        assert_eq!(boot_delays[0], boot_delay_for("acc-1", BOOT_WATCH_DELAY));
        for d in &boot_delays {
            assert!(*d >= BOOT_WATCH_DELAY && *d <= BOOT_WATCH_DELAY + Duration::from_secs(3));
        }
        assert!(boot_delays.windows(2).any(|w| w[0] != w[1]));

        let base_idle = Duration::from_secs(600);
        let idle = idle_renew_delay("acc-1", base_idle);
        assert_eq!(idle, idle_renew_delay("acc-1", base_idle));
        assert!(idle >= Duration::from_secs(540) && idle <= base_idle);

        let base_backoff = backoff_delay(2);
        let backoff = backoff_delay_for("acc-1", 2);
        assert!(backoff >= base_backoff && backoff <= base_backoff + base_backoff.mul_f64(0.25));

        let base_pause = pause_delay(Duration::from_secs(30));
        let pause = pause_delay_for("acc-1", Duration::from_secs(30));
        assert!(pause >= base_pause && pause <= base_pause + Duration::from_secs(15));
    }

    #[test]
    fn host_paused_does_not_emit_watcher_status_error() {
        let paused = AppError::HostPaused {
            host: "mail.example.com".into(),
            minutes: 2,
            wait: Duration::from_secs(120),
        };
        assert!(!should_emit_status_error(&paused, false));
        assert!(!should_emit_status_error(
            &AppError::Busy("[THROTTLED] Connection throttled".into()),
            false
        ));
        assert!(should_emit_status_error(
            &AppError::HostUnresponsive {
                wait: Duration::from_secs(120)
            },
            false
        ));
        assert!(should_emit_status_error(
            &AppError::Auth("bad".into()),
            false
        ));
        assert!(!should_emit_status_error(&AppError::Timeout, true));
    }
}
