//! Politeness toward mail servers. Shared hosting firewalls (CSF/LFD and
//! similar) block IPs that open too many connections or keep hammering a
//! server that does not answer. Every new IMAP or SMTP connection goes through
//! a [`HostGuard`], keyed by the server's resolved address, so all accounts on
//! one server share:
//!
//! - a per-host priority gate allowing at most one handshake in flight at a
//!   time (interactive requests ahead of background watchers/status),
//! - a short pacing interval between consecutive connects to the same host,
//! - one exponential backoff after a connect timeout, a refused/aborted
//!   connection, or a server-busy response (30 s, 1, 2, 4, 8, then 15 minutes), and
//! - shared rolling burst and hourly connection budgets.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::sync::oneshot;
use tokio::time::Instant;

use crate::error::{AppError, AppResult, NetCause};

/// Most new connections per host in any rolling [`WINDOW`] (base for 1-2 accounts).
pub const MAX_CONNECTS_PER_WINDOW: usize = 30;
pub const MAX_CONNECTS_PER_WINDOW_CAP: usize = 96;
pub const WINDOW: Duration = Duration::from_secs(60 * 60);

/// Most new connections per host in any rolling [`BURST_WINDOW`] (base for 1-2 accounts).
pub const MAX_CONNECTS_PER_BURST: usize = 8;
pub const MAX_CONNECTS_PER_BURST_CAP: usize = 20;
pub const BURST_WINDOW: Duration = Duration::from_secs(60);

/// Burst and hourly slots reserved exclusively for [`Priority::Interactive`].
pub const INTERACTIVE_BURST_RESERVE: usize = 2;
pub const INTERACTIVE_WINDOW_RESERVE: usize = 6;

/// Rolling 60-second burst budget for a host with `accounts_on_host` accounts:
/// `max(8, 3 * N).min(20)`.
pub fn host_burst_budget(accounts_on_host: usize) -> usize {
    accounts_on_host
        .saturating_mul(3)
        .clamp(MAX_CONNECTS_PER_BURST, MAX_CONNECTS_PER_BURST_CAP)
}

/// Rolling 60-minute hourly budget for a host with `accounts_on_host` accounts:
/// `max(30, 12 * N).min(96)`.
pub fn host_window_budget(accounts_on_host: usize) -> usize {
    accounts_on_host
        .saturating_mul(12)
        .clamp(MAX_CONNECTS_PER_WINDOW, MAX_CONNECTS_PER_WINDOW_CAP)
}

/// Hard ceiling on concurrent open IMAP sessions per resolved host IP.
pub const MAX_ACTIVE_PER_HOST: usize = 8;

/// Maximum concurrent open IMAP sessions allowed for a host with `accounts_on_host`
/// configured accounts: `min(2 * N, 8)`, with a floor of `2`.
pub fn host_connection_cap(accounts_on_host: usize) -> usize {
    accounts_on_host
        .saturating_mul(2)
        .clamp(2, MAX_ACTIVE_PER_HOST)
}

/// Builds a [`AppError::HostPaused`] error for `host` with `wait`.
pub fn host_paused_error(host: &str, wait: Duration) -> AppError {
    AppError::HostPaused {
        host: host.to_string(),
        minutes: minutes(wait),
        wait,
    }
}

/// RAII permit representing one active open IMAP session against a host's
/// concurrency cap. Dropping it releases the slot.
#[derive(Debug)]
pub struct SessionPermit {
    active: Arc<Mutex<HashMap<String, usize>>>,
    key: String,
}

impl Drop for SessionPermit {
    fn drop(&mut self) {
        let mut active = crate::state::lock(&self.active);
        if let Some(count) = active.get_mut(&self.key) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                active.remove(&self.key);
            }
        }
    }
}

/// Minimum spacing between consecutive connection attempts to the same host.
const CONNECT_PACE: Duration = Duration::from_millis(250);

/// Waits after the 1st, 2nd, 3rd... consecutive failed connect; the last repeats.
pub const BACKOFF: [Duration; 6] = [
    Duration::from_secs(30),
    Duration::from_secs(60),
    Duration::from_secs(2 * 60),
    Duration::from_secs(4 * 60),
    Duration::from_secs(8 * 60),
    Duration::from_secs(15 * 60),
];

/// Priority for waiting at a host's connection gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    /// User-driven actions (opening folders, reading messages, sending mail).
    Interactive,
    /// Background work (watchers, periodic folder status).
    Background,
}

/// Consecutive connect timeouts after which the user is told about a block.
pub const TIMEOUTS_BEFORE_WARNING: u32 = 3;

/// Watchers poll this often while the budget is used up.
pub const BUDGET_POLL: Duration = Duration::from_secs(10 * 60);

/// While one attempt after a failure is in flight, others wait this long
/// (or until it reports), so accounts do not probe a sick server together.
const PROBE_HOLD: Duration = Duration::from_secs(60);

/// How a connection attempt ended, as far as the host's health goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The server answered (even if it then refused the login).
    Reached,
    /// Nothing came back before the timeout.
    NoAnswer,
    /// The connection was refused or aborted.
    Refused,
    /// The server answered that it is temporarily busy or limiting connections.
    Busy,
}

pub fn classify<T>(result: &AppResult<T>) -> Outcome {
    match result {
        Err(error) => classify_error(error),
        Ok(_) => Outcome::Reached,
    }
}

/// Decided from the typed cause of the failure (`io::ErrorKind`, a timeout, or
/// a temporary busy/limit response), never from error text, which the operating
/// system words in its own language.
fn classify_error(error: &AppError) -> Outcome {
    match error {
        AppError::Network(net) => match net.cause {
            NetCause::NoAnswer => Outcome::NoAnswer,
            NetCause::Refused => Outcome::Refused,
            NetCause::Reset | NetCause::Tls | NetCause::Other => Outcome::Reached,
        },
        // An attempt cut off by its time limit got no answer either.
        AppError::Timeout => Outcome::NoAnswer,
        // Temporary server load or connection limits (UNAVAILABLE, LIMIT, INUSE, SERVERBUG).
        AppError::Busy(_) => Outcome::Busy,
        _ => Outcome::Reached,
    }
}

#[derive(Default)]
struct GateState {
    busy: bool,
    interactive: VecDeque<oneshot::Sender<()>>,
    background: VecDeque<oneshot::Sender<()>>,
}

/// Cancellation-safe per-host gate allowing at most one handshake in flight at
/// a time, serving [`Priority::Interactive`] waiters ahead of
/// [`Priority::Background`] waiters.
#[derive(Default)]
struct PriorityGate {
    state: Mutex<GateState>,
}

pub struct PriorityPermit {
    gate: Arc<PriorityGate>,
}

impl Drop for PriorityPermit {
    fn drop(&mut self) {
        self.gate.release();
    }
}

struct Waiting {
    gate: Arc<PriorityGate>,
    rx: oneshot::Receiver<()>,
    acquired: bool,
}

impl Drop for Waiting {
    fn drop(&mut self) {
        if !self.acquired {
            self.rx.close();
            // Case B: `release()` already sent a permit between poll and drop.
            // Pass ownership on so the gate never deadlocks.
            if self.rx.try_recv().is_ok() {
                self.gate.release();
            }
        }
    }
}

impl PriorityGate {
    fn release(&self) {
        let mut state = crate::state::lock(&self.state);
        while let Some(tx) = state
            .interactive
            .pop_front()
            .or_else(|| state.background.pop_front())
        {
            if tx.send(()).is_ok() {
                return;
            }
            // Case A: waiter was dropped before we sent; skip and wake next.
        }
        state.busy = false;
    }

    async fn acquire(self: &Arc<Self>, priority: Priority) -> PriorityPermit {
        let rx = {
            let mut state = crate::state::lock(&self.state);
            if !state.busy {
                state.busy = true;
                return PriorityPermit {
                    gate: Arc::clone(self),
                };
            }
            let (tx, rx) = oneshot::channel();
            match priority {
                Priority::Interactive => state.interactive.push_back(tx),
                Priority::Background => state.background.push_back(tx),
            }
            rx
        };
        let mut waiting = Waiting {
            gate: Arc::clone(self),
            rx,
            acquired: false,
        };
        let _ = (&mut waiting.rx).await;
        waiting.acquired = true;
        PriorityPermit {
            gate: Arc::clone(self),
        }
    }
}

#[derive(Default)]
struct Host {
    started: VecDeque<Instant>,
    blocked_until: Option<Instant>,
    failures: u32,
    timeouts: u32,
    rate_limited: bool,
    budget_logged: bool,
    accounts_on_host: usize,
    gate: Arc<PriorityGate>,
}

#[derive(Default)]
pub struct HostGuard {
    hosts: Mutex<HashMap<String, Host>>,
    active: Arc<Mutex<HashMap<String, usize>>>,
}

fn minutes(wait: Duration) -> u64 {
    wait.as_secs().div_ceil(60).max(1)
}

fn window_wait(
    started: &VecDeque<Instant>,
    now: Instant,
    window: Duration,
    limit: usize,
) -> Option<Duration> {
    let first = started
        .iter()
        .position(|t| now.duration_since(*t) < window)?;
    if started.len() - first >= limit {
        let wait = (started[first] + window).saturating_duration_since(now);
        if !wait.is_zero() {
            return Some(wait);
        }
    }
    None
}

fn budget_wait(
    started: &VecDeque<Instant>,
    now: Instant,
    accounts_on_host: usize,
    priority: Priority,
) -> Option<Duration> {
    let mut window_limit = host_window_budget(accounts_on_host);
    let mut burst_limit = host_burst_budget(accounts_on_host);
    if priority == Priority::Background {
        window_limit = window_limit
            .saturating_sub(INTERACTIVE_WINDOW_RESERVE)
            .max(1);
        burst_limit = burst_limit.saturating_sub(INTERACTIVE_BURST_RESERVE).max(1);
    }
    let hourly = window_wait(started, now, WINDOW, window_limit);
    let burst = window_wait(started, now, BURST_WINDOW, burst_limit);
    match (hourly, burst) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    }
}

fn check_ready(
    host: &mut Host,
    now: Instant,
    label: &str,
    accounts_on_host: usize,
    priority: Priority,
) -> AppResult<()> {
    host.accounts_on_host = accounts_on_host.max(1);
    while host
        .started
        .front()
        .is_some_and(|t| now.duration_since(*t) >= WINDOW)
    {
        host.started.pop_front();
    }
    if let Some(until) = host.blocked_until.filter(|u| *u > now) {
        let wait = until - now;
        return Err(if host.timeouts >= TIMEOUTS_BEFORE_WARNING {
            AppError::HostUnresponsive { wait }
        } else {
            AppError::HostPaused {
                host: label.to_string(),
                minutes: minutes(wait),
                wait,
            }
        });
    }
    if let Some(wait) = budget_wait(&host.started, now, host.accounts_on_host, priority) {
        if !host.budget_logged {
            host.budget_logged = true;
            crate::logging::log_host(crate::logging::HostEvent::BudgetPaused);
        }
        return Err(AppError::HostPaused {
            host: label.to_string(),
            minutes: minutes(wait),
            wait,
        });
    }
    Ok(())
}

impl HostGuard {
    /// Tries to acquire an active-session permit for `host_key` under `cap`.
    pub fn try_acquire_session(&self, host_key: &str, cap: usize) -> Option<SessionPermit> {
        let mut active = crate::state::lock(&self.active);
        let count = active.entry(host_key.to_string()).or_insert(0);
        if *count >= cap {
            return None;
        }
        *count += 1;
        Some(SessionPermit {
            active: Arc::clone(&self.active),
            key: host_key.to_string(),
        })
    }

    /// Current number of active open sessions tracked for `host_key`.
    pub fn active_sessions(&self, host_key: &str) -> usize {
        crate::state::lock(&self.active)
            .get(host_key)
            .copied()
            .unwrap_or(0)
    }

    fn gate(&self, key: &str) -> Arc<PriorityGate> {
        Arc::clone(
            &crate::state::lock(&self.hosts)
                .entry(key.to_string())
                .or_default()
                .gate,
        )
    }

    fn pace_delay(
        &self,
        key: &str,
        label: &str,
        accounts_on_host: usize,
        priority: Priority,
    ) -> AppResult<Option<Duration>> {
        let now = Instant::now();
        let mut hosts = crate::state::lock(&self.hosts);
        let host = hosts.entry(key.to_string()).or_default();
        check_ready(host, now, label, accounts_on_host, priority)?;
        Ok(host.started.back().and_then(|last| {
            let elapsed = now.duration_since(*last);
            (elapsed < CONNECT_PACE).then(|| CONNECT_PACE - elapsed)
        }))
    }

    /// Asks to open one interactive connection to `key` (shown to the user as `label`).
    /// On success the attempt is counted against the budget.
    pub fn acquire(&self, key: &str, label: &str) -> AppResult<()> {
        self.acquire_with(key, label, 1, Priority::Interactive)
    }

    /// Asks to open one connection to `key` with explicit `accounts_on_host` scaling
    /// and [`Priority`] headroom enforcement.
    pub fn acquire_with(
        &self,
        key: &str,
        label: &str,
        accounts_on_host: usize,
        priority: Priority,
    ) -> AppResult<()> {
        let now = Instant::now();
        let mut hosts = crate::state::lock(&self.hosts);
        let host = hosts.entry(key.to_string()).or_default();
        check_ready(host, now, label, accounts_on_host, priority)?;
        host.budget_logged = false;
        host.started.push_back(now);
        // After a failure, this is the one probe; others wait for its result.
        host.blocked_until = (host.failures > 0).then(|| now + PROBE_HOLD);
        Ok(())
    }

    /// Records how an attempt ended. Failures back off the whole host.
    pub fn report(&self, key: &str, outcome: Outcome) {
        let now = Instant::now();
        let mut hosts = crate::state::lock(&self.hosts);
        let host = hosts.entry(key.to_string()).or_default();
        match outcome {
            Outcome::Reached => {
                host.failures = 0;
                host.timeouts = 0;
                host.rate_limited = false;
                host.blocked_until = None;
            }
            Outcome::NoAnswer | Outcome::Refused | Outcome::Busy => {
                host.failures = host.failures.saturating_add(1);
                host.timeouts = if outcome == Outcome::NoAnswer {
                    host.timeouts + 1
                } else {
                    0
                };
                host.rate_limited = outcome == Outcome::Busy;
                let wait = BACKOFF[(host.failures as usize - 1).min(BACKOFF.len() - 1)];
                host.blocked_until = Some(now + wait);
                // Once per pause, not once per attempt.
                let event = match outcome {
                    Outcome::NoAnswer => crate::logging::HostEvent::NoAnswer,
                    Outcome::Refused => crate::logging::HostEvent::Refused,
                    Outcome::Busy => crate::logging::HostEvent::Busy,
                    Outcome::Reached => unreachable!(),
                };
                crate::logging::log_host(event);
            }
        }
    }

    /// Records a provider rate-limit / throttling response on `key` (for example
    /// on an already-open session) and returns the active backoff duration.
    pub fn report_rate_limit(&self, key: &str) -> Duration {
        self.report(key, Outcome::Busy);
        self.rate_limit_wait(key).unwrap_or(BACKOFF[0])
    }

    /// Remaining backoff duration when `key` is currently paused because the
    /// provider answered with a throttling / rate-limit response.
    pub fn rate_limit_wait(&self, key: &str) -> Option<Duration> {
        let now = Instant::now();
        let hosts = crate::state::lock(&self.hosts);
        let host = hosts.get(key)?;
        if !host.rate_limited {
            return None;
        }
        host.blocked_until.filter(|u| *u > now).map(|u| u - now)
    }

    /// How long `key` is paused for the user's accounts, if it is.
    pub fn wait(&self, key: &str) -> Option<Duration> {
        let now = Instant::now();
        let hosts = crate::state::lock(&self.hosts);
        let host = hosts.get(key)?;
        if let Some(until) = host.blocked_until.filter(|u| *u > now) {
            return Some(until - now);
        }
        budget_wait(
            &host.started,
            now,
            host.accounts_on_host.max(1),
            Priority::Interactive,
        )
    }

    /// The error to show for a failed attempt: after repeated timeouts it
    /// is the firewall warning, otherwise the original error.
    pub fn explain(&self, key: &str, error: AppError) -> AppError {
        let timeouts = crate::state::lock(&self.hosts)
            .get(key)
            .map_or(0, |h| h.timeouts);
        if timeouts >= TIMEOUTS_BEFORE_WARNING && classify_error(&error) == Outcome::NoAnswer {
            AppError::HostUnresponsive {
                wait: self.wait(key).unwrap_or_default(),
            }
        } else {
            error
        }
    }

    /// Runs `connect` as one counted interactive attempt on `key`.
    pub async fn run<T>(
        &self,
        key: &str,
        label: &str,
        connect: impl std::future::Future<Output = AppResult<T>>,
    ) -> AppResult<T> {
        self.run_with_priority(key, label, Priority::Interactive, connect)
            .await
    }

    /// Enters the per-host priority gate, allowing at most one handshake in
    /// flight per host while serving [`Priority::Interactive`] ahead of
    /// [`Priority::Background`].
    pub async fn enter_gate(&self, key: &str, priority: Priority) -> PriorityPermit {
        self.gate(key).acquire(priority).await
    }

    /// Runs `connect` as one counted attempt on `key` while holding `gate`.
    pub async fn run_after_gate<T>(
        &self,
        key: &str,
        label: &str,
        gate: &PriorityPermit,
        connect: impl std::future::Future<Output = AppResult<T>>,
    ) -> AppResult<T> {
        self.run_after_gate_with_budget(key, label, 1, Priority::Interactive, gate, connect)
            .await
    }

    /// Runs `connect` as one counted attempt on `key` while holding `gate`,
    /// enforcing scaled budgets and [`Priority`] interactive headroom.
    pub async fn run_after_gate_with_budget<T>(
        &self,
        key: &str,
        label: &str,
        accounts_on_host: usize,
        priority: Priority,
        _gate: &PriorityPermit,
        connect: impl std::future::Future<Output = AppResult<T>>,
    ) -> AppResult<T> {
        struct AttemptGuard<'a> {
            guard: &'a HostGuard,
            key: &'a str,
            armed: bool,
        }
        impl Drop for AttemptGuard<'_> {
            fn drop(&mut self) {
                if self.armed {
                    self.guard.report(self.key, Outcome::NoAnswer);
                }
            }
        }

        if let Some(pace) = self.pace_delay(key, label, accounts_on_host, priority)? {
            tokio::time::sleep(pace).await;
        }
        self.acquire_with(key, label, accounts_on_host, priority)?;
        let mut attempt = AttemptGuard {
            guard: self,
            key,
            armed: true,
        };
        let result = connect.await;
        attempt.armed = false;
        self.report(key, classify(&result));
        result.map_err(|e| self.explain(key, e))
    }

    /// Runs `connect` as one counted attempt on `key`, waiting at the per-host
    /// priority gate so at most one handshake is in flight per host and
    /// failures pause the host before queued waiters proceed.
    pub async fn run_with_priority<T>(
        &self,
        key: &str,
        label: &str,
        priority: Priority,
        connect: impl std::future::Future<Output = AppResult<T>>,
    ) -> AppResult<T> {
        self.run_with_budget(key, label, 1, priority, connect).await
    }

    /// Runs `connect` with explicit `accounts_on_host` budget scaling and [`Priority`].
    pub async fn run_with_budget<T>(
        &self,
        key: &str,
        label: &str,
        accounts_on_host: usize,
        priority: Priority,
        connect: impl std::future::Future<Output = AppResult<T>>,
    ) -> AppResult<T> {
        let gate = self.enter_gate(key, priority).await;
        self.run_after_gate_with_budget(key, label, accounts_on_host, priority, &gate, connect)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// A scripted server: each connect pops the next scripted result, and
    /// `connects` counts how many really reached it.
    struct Server {
        script: Mutex<VecDeque<AppResult<()>>>,
        connects: Cell<u32>,
    }

    impl Server {
        fn new(script: Vec<AppResult<()>>) -> Self {
            Self {
                script: Mutex::new(script.into()),
                connects: Cell::new(0),
            }
        }
        async fn connect(&self, guard: &HostGuard, key: &str) -> AppResult<()> {
            guard
                .run(key, "mail.example.com", async {
                    self.connects.set(self.connects.get() + 1);
                    self.script.lock().unwrap().pop_front().unwrap_or(Ok(()))
                })
                .await
        }
    }

    fn no_answer() -> AppResult<()> {
        Err(AppError::network(
            NetCause::NoAnswer,
            "mail.example.com did not answer",
        ))
    }

    fn refused() -> AppResult<()> {
        Err(AppError::network(NetCause::Refused, "connection refused"))
    }

    fn busy() -> AppResult<()> {
        Err(AppError::Busy("UNAVAILABLE".into()))
    }

    async fn advance(d: Duration) {
        tokio::time::advance(d).await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_timeout_on_one_account_backs_off_every_account_on_the_host() {
        let guard = HostGuard::default();
        let server = Server::new(vec![no_answer()]);
        // Account A times out; account B, same host key, is held back.
        assert!(server.connect(&guard, "1.2.3.4").await.is_err());
        let err = server.connect(&guard, "1.2.3.4").await.unwrap_err();
        assert_eq!(server.connects.get(), 1, "B never reached the network");
        // Typed, not text: the interface words it in its own language from the kind and detail.
        assert_eq!(err.kind(), crate::error::ErrorKind::HostPaused);
        assert_eq!(err.detail().as_deref(), Some("mail.example.com"));
        assert!(
            matches!(err, AppError::HostPaused { minutes: 1, .. }),
            "{err:?}"
        );
        assert_eq!(err.retry_after(), Some(BACKOFF[0]));
        // Another host is unaffected.
        assert!(server.connect(&guard, "5.6.7.8").await.is_ok());
        // After the pause one probe goes through and success resets everything.
        advance(BACKOFF[0] + Duration::from_secs(1)).await;
        assert!(server.connect(&guard, "1.2.3.4").await.is_ok());
        assert!(server.connect(&guard, "1.2.3.4").await.is_ok());
        assert_eq!(guard.wait("1.2.3.4"), None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_refused_connection_also_backs_off_the_host() {
        let guard = HostGuard::default();
        let server = Server::new(vec![refused()]);
        assert!(server.connect(&guard, "h").await.is_err());
        assert!(matches!(
            server.connect(&guard, "h").await,
            Err(AppError::HostPaused { .. })
        ));
        assert_eq!(server.connects.get(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn busy_response_backs_off_the_host_without_triggering_firewall_warning() {
        let guard = HostGuard::default();
        let server = Server::new(vec![busy(), busy(), busy(), busy()]);
        for (i, expected_wait) in BACKOFF[..4].iter().copied().enumerate() {
            let err = server.connect(&guard, "h").await.unwrap_err();
            assert!(
                matches!(err, AppError::Busy(_)),
                "attempt {}: expected Busy, got {err:?}",
                i + 1
            );
            assert_eq!(guard.wait("h"), Some(expected_wait));
            assert_eq!(crate::state::lock(&guard.hosts)["h"].timeouts, 0);
            assert_eq!(crate::state::lock(&guard.hosts)["h"].failures, i as u32 + 1);

            // Another account on the same host is held back with HostPaused, not HostUnresponsive.
            let paused = server.connect(&guard, "h").await.unwrap_err();
            assert_eq!(paused.kind(), crate::error::ErrorKind::HostPaused);
            assert_eq!(server.connects.get(), i as u32 + 1);

            advance(expected_wait + Duration::from_secs(1)).await;
        }

        // Probe succeeds -> Outcome::Reached clears failures and pause.
        server.connect(&guard, "h").await.unwrap();
        assert_eq!(guard.wait("h"), None);
        assert_eq!(crate::state::lock(&guard.hosts)["h"].failures, 0);
        assert_eq!(crate::state::lock(&guard.hosts)["h"].timeouts, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn busy_response_resets_prior_timeout_streak() {
        let guard = HostGuard::default();
        let server = Server::new(vec![no_answer(), no_answer(), busy()]);
        for _ in 0..2 {
            let _ = server.connect(&guard, "h").await;
            advance(guard.wait("h").unwrap() + Duration::from_secs(1)).await;
        }
        assert_eq!(crate::state::lock(&guard.hosts)["h"].timeouts, 2);

        let err = server.connect(&guard, "h").await.unwrap_err();
        assert!(matches!(err, AppError::Busy(_)), "{err:?}");
        assert_eq!(crate::state::lock(&guard.hosts)["h"].timeouts, 0);
        assert_eq!(crate::state::lock(&guard.hosts)["h"].failures, 3);
        assert_eq!(guard.wait("h"), Some(BACKOFF[2]));
        assert!(matches!(
            server.connect(&guard, "h").await,
            Err(AppError::HostPaused { .. })
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn only_one_probe_runs_after_the_pause_while_it_is_in_flight() {
        let guard = HostGuard::default();
        let server = Server::new(vec![no_answer()]);
        let _ = server.connect(&guard, "h").await;
        advance(BACKOFF[0] + Duration::from_secs(1)).await;
        guard.acquire("h", "x").unwrap(); // the probe, still running
        assert!(matches!(
            guard.acquire("h", "x"),
            Err(AppError::HostPaused { .. })
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn connect_timeouts_back_off_exponentially_from_30s_to_15m() {
        let guard = HostGuard::default();
        let server = Server::new((0..8).map(|_| no_answer()).collect());
        let mut waits = Vec::new();
        for _ in 0..7 {
            let _ = server.connect(&guard, "h").await;
            let wait = guard.wait("h").unwrap();
            waits.push(wait);
            // Just before the pause ends nothing is opened; right after, one probe is.
            advance(wait - Duration::from_secs(1)).await;
            assert!(guard.acquire("h", "x").is_err());
            advance(Duration::from_secs(1)).await;
        }
        assert_eq!(
            waits,
            vec![
                Duration::from_secs(30),
                Duration::from_secs(60),
                Duration::from_secs(2 * 60),
                Duration::from_secs(4 * 60),
                Duration::from_secs(8 * 60),
                Duration::from_secs(15 * 60),
                Duration::from_secs(15 * 60),
            ]
        );
        assert_eq!(server.connects.get(), 7);
    }

    #[tokio::test(start_paused = true)]
    async fn three_timeouts_in_a_row_show_the_firewall_warning_and_success_clears_it() {
        let guard = HostGuard::default();
        let server = Server::new(vec![no_answer(), no_answer(), no_answer()]);
        for n in 1..=3 {
            let err = server.connect(&guard, "h").await.unwrap_err();
            if n < 3 {
                assert_eq!(err.kind(), crate::error::ErrorKind::Network);
                assert!(err.to_string().contains("did not answer"), "{err}");
            } else {
                assert_eq!(err.kind(), crate::error::ErrorKind::HostUnresponsive);
            }
            advance(guard.wait("h").unwrap() + Duration::from_secs(1)).await;
        }
        // While paused, the user keeps seeing the warning.
        assert!(server.connect(&guard, "h").await.is_ok()); // script exhausted: reachable again
        assert_eq!(guard.wait("h"), None);
        assert_eq!(crate::state::lock(&guard.hosts)["h"].timeouts, 0);
    }

    #[tokio::test(start_paused = true)]
    async fn the_hourly_budget_pauses_new_connections_and_resumes_after_the_window() {
        let guard = HostGuard::default();
        let server = Server::new(vec![]);
        for _ in 0..MAX_CONNECTS_PER_WINDOW {
            server.connect(&guard, "h").await.unwrap();
            advance(Duration::from_secs(60)).await; // 30 minutes pass in total
        }
        let err = server.connect(&guard, "h").await.unwrap_err();
        assert_eq!(server.connects.get() as usize, MAX_CONNECTS_PER_WINDOW);
        // The oldest connection is 30 min old, so 30 min remain.
        assert_eq!(err.kind(), crate::error::ErrorKind::HostPaused);
        assert!(
            matches!(err, AppError::HostPaused { minutes: 30, .. }),
            "{err:?}"
        );
        assert_eq!(err.detail().as_deref(), Some("mail.example.com"));
        // Still exhausted shortly before the oldest slot expires.
        advance(Duration::from_secs(29 * 60)).await;
        assert!(server.connect(&guard, "h").await.is_err());
        assert_eq!(guard.wait("h"), Some(Duration::from_secs(60)));
        // Once the window has passed, connections resume.
        advance(Duration::from_secs(61)).await;
        server.connect(&guard, "h").await.unwrap();
        assert_eq!(server.connects.get() as usize, MAX_CONNECTS_PER_WINDOW + 1);
    }

    #[tokio::test(start_paused = true)]
    async fn the_budget_is_shared_by_every_account_on_the_host() {
        let guard = HostGuard::default();
        for _ in 0..MAX_CONNECTS_PER_WINDOW / 2 {
            guard.acquire("h", "x").unwrap(); // account A: watcher reconnects
            guard.acquire("h", "x").unwrap(); // account B
            // Space pairs out so we test the hourly cap without tripping the 60 s burst cap.
            advance(Duration::from_secs(16)).await;
        }
        assert!(matches!(
            guard.acquire("h", "x"),
            Err(AppError::HostPaused { .. })
        ));
        assert!(guard.acquire("other", "y").is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn the_burst_budget_caps_connections_per_minute_and_resumes_after_window() {
        let guard = HostGuard::default();
        for _ in 0..MAX_CONNECTS_PER_BURST {
            guard.acquire("h", "x").unwrap();
        }
        let err = guard.acquire("h", "x").unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::HostPaused);
        assert_eq!(err.retry_after(), Some(BURST_WINDOW));
        assert_eq!(guard.wait("h"), Some(BURST_WINDOW));

        advance(BURST_WINDOW - Duration::from_secs(1)).await;
        assert!(matches!(
            guard.acquire("h", "x"),
            Err(AppError::HostPaused { .. })
        ));
        assert_eq!(guard.wait("h"), Some(Duration::from_secs(1)));

        advance(Duration::from_secs(1)).await;
        assert_eq!(guard.wait("h"), None);
        guard.acquire("h", "x").unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn concurrent_connects_to_one_host_never_exceed_one_in_flight() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let guard = Arc::new(HostGuard::default());
        let in_flight = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let completed = Arc::new(AtomicUsize::new(0));

        let mut handles = Vec::new();
        for _ in 0..8 {
            let guard = Arc::clone(&guard);
            let in_flight = Arc::clone(&in_flight);
            let peak = Arc::clone(&peak);
            let completed = Arc::clone(&completed);
            handles.push(tokio::spawn(async move {
                guard
                    .run("1.2.3.4", "mail.example.com", async {
                        let current = in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                        peak.fetch_max(current, Ordering::SeqCst);
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        in_flight.fetch_sub(1, Ordering::SeqCst);
                        completed.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    })
                    .await
            }));
        }

        for h in handles {
            h.await.unwrap().unwrap();
        }
        assert_eq!(peak.load(Ordering::SeqCst), 1);
        assert_eq!(completed.load(Ordering::SeqCst), 8);
    }

    #[tokio::test(start_paused = true)]
    async fn blocked_host_counts_one_failure_for_eight_concurrent_connects() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let guard = Arc::new(HostGuard::default());
        let reached = Arc::new(AtomicUsize::new(0));

        let mut handles = Vec::new();
        for _ in 0..8 {
            let guard = Arc::clone(&guard);
            let reached = Arc::clone(&reached);
            handles.push(tokio::spawn(async move {
                guard
                    .run("1.2.3.4", "mail.example.com", async {
                        reached.fetch_add(1, Ordering::SeqCst);
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        no_answer()
                    })
                    .await
            }));
        }

        let mut paused = 0usize;
        let mut net_err = 0usize;
        for h in handles {
            match h.await.unwrap() {
                Err(AppError::HostPaused { .. }) => paused += 1,
                Err(AppError::Network(_)) => net_err += 1,
                other => panic!("unexpected result: {other:?}"),
            }
        }
        assert_eq!(reached.load(Ordering::SeqCst), 1);
        assert_eq!(net_err, 1);
        assert_eq!(paused, 7);
        assert_eq!(crate::state::lock(&guard.hosts)["1.2.3.4"].timeouts, 1);
        assert_eq!(crate::state::lock(&guard.hosts)["1.2.3.4"].failures, 1);
    }

    #[tokio::test(start_paused = true)]
    async fn interactive_connect_is_served_before_queued_background_connects() {
        let guard = Arc::new(HostGuard::default());
        let order = Arc::new(Mutex::new(Vec::new()));
        let (hold_tx, hold_rx) = oneshot::channel::<()>();
        let (entered_tx, entered_rx) = oneshot::channel::<()>();

        let holder = {
            let guard = Arc::clone(&guard);
            let order = Arc::clone(&order);
            tokio::spawn(async move {
                guard
                    .run_with_priority("h", "mail.example.com", Priority::Background, async {
                        let _ = entered_tx.send(());
                        let _ = hold_rx.await;
                        order.lock().unwrap().push("holder");
                        Ok(())
                    })
                    .await
            })
        };
        entered_rx.await.unwrap();

        let bg1 = {
            let guard = Arc::clone(&guard);
            let order = Arc::clone(&order);
            tokio::spawn(async move {
                guard
                    .run_with_priority("h", "mail.example.com", Priority::Background, async {
                        order.lock().unwrap().push("bg1");
                        Ok(())
                    })
                    .await
            })
        };
        tokio::task::yield_now().await;

        let bg2 = {
            let guard = Arc::clone(&guard);
            let order = Arc::clone(&order);
            tokio::spawn(async move {
                guard
                    .run_with_priority("h", "mail.example.com", Priority::Background, async {
                        order.lock().unwrap().push("bg2");
                        Ok(())
                    })
                    .await
            })
        };
        tokio::task::yield_now().await;

        let interactive = {
            let guard = Arc::clone(&guard);
            let order = Arc::clone(&order);
            tokio::spawn(async move {
                guard
                    .run_with_priority("h", "mail.example.com", Priority::Interactive, async {
                        order.lock().unwrap().push("interactive");
                        Ok(())
                    })
                    .await
            })
        };
        tokio::task::yield_now().await;

        let _ = hold_tx.send(());
        holder.await.unwrap().unwrap();
        interactive.await.unwrap().unwrap();
        bg1.await.unwrap().unwrap();
        bg2.await.unwrap().unwrap();

        assert_eq!(
            *order.lock().unwrap(),
            vec!["holder", "interactive", "bg1", "bg2"]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn dropped_waiters_case_a_and_b_never_deadlock_the_gate() {
        let gate = Arc::new(PriorityGate::default());

        // Case A: waiter is dropped before the holder releases.
        let holder = gate.acquire(Priority::Interactive).await;
        let waiter_a = tokio::spawn({
            let gate = Arc::clone(&gate);
            async move {
                let _permit = gate.acquire(Priority::Background).await;
            }
        });
        tokio::task::yield_now().await;
        waiter_a.abort();
        let _ = waiter_a.await;
        drop(holder);

        // Gate must still be acquirable.
        let holder2 =
            tokio::time::timeout(Duration::from_secs(1), gate.acquire(Priority::Interactive))
                .await
                .expect("gate deadlocked after Case A drop");

        // Case B: holder releases (sending permit to waiter_b), then waiter_b
        // is dropped BEFORE being polled again.
        let mut waiter_b = Box::pin(gate.acquire(Priority::Interactive));
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(waiter_b.as_mut().poll(&mut cx).is_pending());

        // Queue waiter_c behind waiter_b so we verify baton handoff.
        let mut waiter_c = Box::pin(gate.acquire(Priority::Background));
        assert!(waiter_c.as_mut().poll(&mut cx).is_pending());

        // Holder releases -> sends permit to waiter_b's oneshot.
        drop(holder2);
        // Drop waiter_b without polling it again!
        drop(waiter_b);

        // waiter_c must now immediately receive the permit.
        let permit_c = tokio::time::timeout(Duration::from_secs(1), waiter_c)
            .await
            .expect("gate deadlocked after Case B drop");
        drop(permit_c);

        // And a fresh acquire succeeds with no stuck `busy` flag.
        let _final_permit =
            tokio::time::timeout(Duration::from_secs(1), gate.acquire(Priority::Background))
                .await
                .expect("gate busy flag leaked after Case B drop");
    }

    #[test]
    fn server_answers_that_are_not_connect_failures_do_not_back_off() {
        assert_eq!(
            classify::<()>(&Err(AppError::Auth("bad password".into()))),
            Outcome::Reached
        );
        assert_eq!(
            classify::<()>(&Err(AppError::network(NetCause::Reset, "connection lost"))),
            Outcome::Reached
        );
        assert_eq!(classify::<()>(&Ok(())), Outcome::Reached);
    }

    /// The outcome follows the typed cause, whatever language the OS message is in.
    #[test]
    fn the_outcome_follows_the_typed_cause_and_never_the_text() {
        let net = |cause, text: &str| classify::<()>(&Err(AppError::network(cause, text)));
        assert_eq!(
            net(NetCause::NoAnswer, "Intento de conexión fallido"),
            Outcome::NoAnswer
        );
        assert_eq!(net(NetCause::Refused, "se rechazó"), Outcome::Refused);
        // Words that used to trigger a back-off mean nothing without the cause.
        assert_eq!(net(NetCause::Other, "timed out"), Outcome::Reached);
        assert_eq!(net(NetCause::Reset, "connection refused"), Outcome::Reached);
        assert_eq!(net(NetCause::Tls, "refused"), Outcome::Reached);
        assert_eq!(classify::<()>(&Err(AppError::Timeout)), Outcome::NoAnswer);
        assert_eq!(
            classify::<()>(&Err(AppError::Busy("UNAVAILABLE".into()))),
            Outcome::Busy
        );
    }

    #[tokio::test(start_paused = true)]
    async fn cancelling_a_connect_mid_flight_reports_no_answer_and_pauses_the_host() {
        let guard = HostGuard::default();
        let timed_out = tokio::time::timeout(
            Duration::from_secs(30),
            guard.run("h", "mail.example.com", async {
                tokio::time::sleep(Duration::from_secs(60)).await;
                Ok(())
            }),
        )
        .await;
        assert!(timed_out.is_err(), "outer timeout should cancel connect");
        assert_eq!(guard.wait("h"), Some(BACKOFF[0]));
        assert_eq!(crate::state::lock(&guard.hosts)["h"].timeouts, 1);
    }

    #[test]
    fn host_connection_cap_scales_with_accounts_and_caps_at_eight() {
        assert_eq!(host_connection_cap(0), 2);
        assert_eq!(host_connection_cap(1), 2);
        assert_eq!(host_connection_cap(2), 4);
        assert_eq!(host_connection_cap(3), 6);
        assert_eq!(host_connection_cap(4), 8);
        assert_eq!(host_connection_cap(5), 8);
        assert_eq!(host_connection_cap(6), 8);
    }

    #[test]
    fn session_permit_enforces_cap_and_releases_on_drop() {
        let guard = HostGuard::default();
        let cap = host_connection_cap(1); // 2
        let p1 = guard.try_acquire_session("1.2.3.4", cap).expect("permit 1");
        let p2 = guard.try_acquire_session("1.2.3.4", cap).expect("permit 2");
        assert_eq!(guard.active_sessions("1.2.3.4"), 2);
        assert!(guard.try_acquire_session("1.2.3.4", cap).is_none());

        // Another host has its own independent cap.
        let p_other = guard
            .try_acquire_session("5.6.7.8", cap)
            .expect("other host");
        assert_eq!(guard.active_sessions("5.6.7.8"), 1);

        drop(p1);
        assert_eq!(guard.active_sessions("1.2.3.4"), 1);
        let p3 = guard
            .try_acquire_session("1.2.3.4", cap)
            .expect("permit 3 after drop");
        assert_eq!(guard.active_sessions("1.2.3.4"), 2);

        drop(p2);
        drop(p3);
        drop(p_other);
        assert_eq!(guard.active_sessions("1.2.3.4"), 0);
        assert_eq!(guard.active_sessions("5.6.7.8"), 0);
    }

    #[test]
    fn budget_scales_with_accounts_on_host_within_caps() {
        assert_eq!(host_burst_budget(0), 8);
        assert_eq!(host_burst_budget(1), 8);
        assert_eq!(host_burst_budget(2), 8);
        assert_eq!(host_burst_budget(3), 9);
        assert_eq!(host_burst_budget(4), 12);
        assert_eq!(host_burst_budget(6), 18);
        assert_eq!(host_burst_budget(7), 20);
        assert_eq!(host_burst_budget(12), 20);

        assert_eq!(host_window_budget(0), 30);
        assert_eq!(host_window_budget(1), 30);
        assert_eq!(host_window_budget(3), 36);
        assert_eq!(host_window_budget(4), 48);
        assert_eq!(host_window_budget(8), 96);
        assert_eq!(host_window_budget(12), 96);
    }

    #[tokio::test(start_paused = true)]
    async fn rate_limit_wait_tracks_busy_backoff_and_clears_on_success() {
        let guard = HostGuard::default();

        // Non-busy failures do not set rate_limit_wait.
        guard.report("h", Outcome::NoAnswer);
        assert_eq!(guard.rate_limit_wait("h"), None);
        guard.report("h", Outcome::Reached);

        // Throttling responses set rate_limit_wait to the real exponential backoff.
        assert_eq!(guard.report_rate_limit("h"), BACKOFF[0]);
        assert_eq!(guard.rate_limit_wait("h"), Some(BACKOFF[0]));

        advance(Duration::from_secs(10)).await;
        assert_eq!(
            guard.rate_limit_wait("h"),
            Some(BACKOFF[0] - Duration::from_secs(10))
        );

        // A second throttling response advances the backoff.
        assert_eq!(guard.report_rate_limit("h"), BACKOFF[1]);
        assert_eq!(guard.rate_limit_wait("h"), Some(BACKOFF[1]));

        // A successful command/connect clears the rate-limit state immediately.
        guard.report("h", Outcome::Reached);
        assert_eq!(guard.rate_limit_wait("h"), None);
        assert_eq!(guard.wait("h"), None);
    }

    #[tokio::test(start_paused = true)]
    async fn background_budget_reserves_headroom_for_interactive() {
        let guard = HostGuard::default();
        let bg_burst = host_burst_budget(1) - INTERACTIVE_BURST_RESERVE;
        for _ in 0..bg_burst {
            guard
                .acquire_with("h", "mail.example.com", 1, Priority::Background)
                .unwrap();
        }
        let err = guard
            .acquire_with("h", "mail.example.com", 1, Priority::Background)
            .unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::HostPaused);

        // Interactive still has its reserved burst slots available.
        for _ in 0..INTERACTIVE_BURST_RESERVE {
            guard
                .acquire_with("h", "mail.example.com", 1, Priority::Interactive)
                .unwrap();
        }
        let err = guard
            .acquire_with("h", "mail.example.com", 1, Priority::Interactive)
            .unwrap_err();
        assert_eq!(err.kind(), crate::error::ErrorKind::HostPaused);
    }
}
