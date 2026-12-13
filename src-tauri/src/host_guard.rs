//! Politeness toward mail servers. Shared hosting firewalls (CSF/LFD and
//! similar) block IPs that open too many connections or keep hammering a
//! server that does not answer. Every new IMAP connection goes through a
//! [`HostGuard`], keyed by the server's resolved address, so all accounts on
//! one server share:
//!
//! - one backoff after a connect timeout or a refused/aborted connection
//!   (1, 5, 15, then 30 minutes),
//! - one in-flight handshake at a time per host (preventing simultaneous
//!   connection bursts), and
//! - a short-window burst cap plus a rolling hourly budget of new connections.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::time::Instant;

use crate::error::{AppError, AppResult, NetCause};

/// Most new connections per host in any rolling [`WINDOW`].
pub const MAX_CONNECTS_PER_WINDOW: usize = 30;
pub const WINDOW: Duration = Duration::from_secs(60 * 60);

/// Most new connections per host in any rolling [`BURST_WINDOW`].
pub const MAX_CONNECTS_PER_BURST: usize = 8;
pub const BURST_WINDOW: Duration = Duration::from_secs(60);

/// Waits after the 1st, 2nd, 3rd... consecutive failed connect; the last repeats.
pub const BACKOFF: [Duration; 4] = [
    Duration::from_secs(60),
    Duration::from_secs(5 * 60),
    Duration::from_secs(15 * 60),
    Duration::from_secs(30 * 60),
];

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
}

pub fn classify<T>(result: &AppResult<T>) -> Outcome {
    match result {
        Err(error) => classify_error(error),
        Ok(_) => Outcome::Reached,
    }
}

/// Decided from the typed cause of the failure (`io::ErrorKind`, a timeout),
/// never from error text, which the operating system words in its own language.
fn classify_error(error: &AppError) -> Outcome {
    match error {
        AppError::Network(net) => match net.cause {
            NetCause::NoAnswer => Outcome::NoAnswer,
            NetCause::Refused => Outcome::Refused,
            NetCause::Reset | NetCause::Tls | NetCause::Other => Outcome::Reached,
        },
        // An attempt cut off by its time limit got no answer either.
        AppError::Timeout => Outcome::NoAnswer,
        _ => Outcome::Reached,
    }
}

/// Connect priority on a host's serialized connect gate. Interactive calls
/// (folder lists, reading, sending) jump ahead of queued background connects
/// (watchers, badge status probes) when the gate is released.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    Interactive,
    Background,
}

#[derive(Default)]
struct GateState {
    busy: bool,
    interactive: VecDeque<tokio::sync::oneshot::Sender<()>>,
    background: VecDeque<tokio::sync::oneshot::Sender<()>>,
}

#[derive(Default)]
struct PriorityGate {
    state: Mutex<GateState>,
}

struct PriorityPermit {
    gate: Arc<PriorityGate>,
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
        }
        state.busy = false;
    }

    async fn lock(self: &Arc<Self>, priority: Priority) -> PriorityPermit {
        let rx = {
            let mut state = crate::state::lock(&self.state);
            if !state.busy {
                state.busy = true;
                return PriorityPermit {
                    gate: Arc::clone(self),
                };
            }
            let (tx, rx) = tokio::sync::oneshot::channel();
            match priority {
                Priority::Interactive => state.interactive.push_back(tx),
                Priority::Background => state.background.push_back(tx),
            }
            rx
        };

        struct Waiting {
            gate: Arc<PriorityGate>,
            rx: tokio::sync::oneshot::Receiver<()>,
            acquired: bool,
        }

        impl Drop for Waiting {
            fn drop(&mut self) {
                if self.acquired {
                    return;
                }
                self.rx.close();
                if self.rx.try_recv().is_ok() {
                    self.gate.release();
                }
            }
        }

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

impl Drop for PriorityPermit {
    fn drop(&mut self) {
        self.gate.release();
    }
}

#[derive(Default)]
struct Host {
    started: VecDeque<Instant>,
    blocked_until: Option<Instant>,
    failures: u32,
    timeouts: u32,
    budget_logged: bool,
    connect_gate: Arc<PriorityGate>,
}

#[derive(Default)]
pub struct HostGuard {
    hosts: Mutex<HashMap<String, Host>>,
}

fn minutes(wait: Duration) -> u64 {
    wait.as_secs().div_ceil(60).max(1)
}

impl HostGuard {
    /// Asks to open one connection to `key` (shown to the user as `label`).
    /// On success the attempt is counted against the budget.
    pub fn acquire(&self, key: &str, label: &str) -> AppResult<()> {
        let now = Instant::now();
        let mut hosts = crate::state::lock(&self.hosts);
        let host = hosts.entry(key.to_string()).or_default();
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
        if host.started.len() >= MAX_CONNECTS_PER_WINDOW
            && let Some(oldest) = host.started.front().copied()
        {
            let wait = (oldest + WINDOW).saturating_duration_since(now);
            if !host.budget_logged {
                host.budget_logged = true;
                crate::logging::log_note(
                    label,
                    crate::logging::Stage::Host,
                    "connection budget used up; pausing new connections",
                );
            }
            return Err(AppError::HostPaused {
                host: label.to_string(),
                minutes: minutes(wait),
                wait,
            });
        }
        if let Some(burst_start) = host
            .started
            .iter()
            .position(|t| now.duration_since(*t) < BURST_WINDOW)
            && host.started.len() - burst_start >= MAX_CONNECTS_PER_BURST
        {
            let oldest = host.started[burst_start];
            let wait = (oldest + BURST_WINDOW).saturating_duration_since(now);
            if !host.budget_logged {
                host.budget_logged = true;
                crate::logging::log_note(
                    label,
                    crate::logging::Stage::Host,
                    "connection burst budget used up; pausing new connections",
                );
            }
            return Err(AppError::HostPaused {
                host: label.to_string(),
                minutes: minutes(wait),
                wait,
            });
        }
        host.budget_logged = false;
        host.started.push_back(now);
        // After a failure, this is the one probe; others wait for its result.
        host.blocked_until = (host.failures > 0).then(|| now + PROBE_HOLD);
        Ok(())
    }

    /// Records how an attempt ended. Failures back off the whole host.
    pub fn report(&self, key: &str, label: &str, outcome: Outcome) {
        let now = Instant::now();
        let mut hosts = crate::state::lock(&self.hosts);
        let host = hosts.entry(key.to_string()).or_default();
        match outcome {
            Outcome::Reached => {
                host.failures = 0;
                host.timeouts = 0;
                host.blocked_until = None;
            }
            Outcome::NoAnswer | Outcome::Refused => {
                host.failures = host.failures.saturating_add(1);
                host.timeouts = if outcome == Outcome::NoAnswer {
                    host.timeouts + 1
                } else {
                    0
                };
                let wait = BACKOFF[(host.failures as usize - 1).min(BACKOFF.len() - 1)];
                host.blocked_until = Some(now + wait);
                // Once per pause, not once per attempt.
                crate::logging::log_note(
                    label,
                    crate::logging::Stage::Host,
                    if outcome == Outcome::NoAnswer {
                        "no answer; pausing all connections to this server"
                    } else {
                        "connection refused; pausing all connections to this server"
                    },
                );
            }
        }
    }

    /// How long `key` is paused for the user's accounts, if it is.
    pub fn wait(&self, key: &str) -> Option<Duration> {
        let now = Instant::now();
        let hosts = crate::state::lock(&self.hosts);
        let host = hosts.get(key)?;
        if let Some(until) = host.blocked_until.filter(|u| *u > now) {
            return Some(until - now);
        }
        if let Some(window_start) = host
            .started
            .iter()
            .position(|t| now.duration_since(*t) < WINDOW)
            && host.started.len() - window_start >= MAX_CONNECTS_PER_WINDOW
        {
            let oldest = host.started[window_start];
            return Some((oldest + WINDOW).saturating_duration_since(now)).filter(|d| !d.is_zero());
        }
        if let Some(burst_start) = host
            .started
            .iter()
            .position(|t| now.duration_since(*t) < BURST_WINDOW)
            && host.started.len() - burst_start >= MAX_CONNECTS_PER_BURST
        {
            let oldest = host.started[burst_start];
            return Some((oldest + BURST_WINDOW).saturating_duration_since(now))
                .filter(|d| !d.is_zero());
        }
        None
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

    fn connect_gate(&self, key: &str) -> Arc<PriorityGate> {
        let mut hosts = crate::state::lock(&self.hosts);
        hosts
            .entry(key.to_string())
            .or_default()
            .connect_gate
            .clone()
    }

    /// Runs `connect` as one counted attempt on `key`, serialized per host so
    /// accounts on the same server never open simultaneous handshakes.
    pub async fn run<T>(
        &self,
        key: &str,
        label: &str,
        connect: impl std::future::Future<Output = AppResult<T>>,
    ) -> AppResult<T> {
        self.run_with_priority(key, label, Priority::Interactive, connect)
            .await
    }

    /// Like [`run`](Self::run), with explicit connect priority on the per-host gate.
    pub async fn run_with_priority<T>(
        &self,
        key: &str,
        label: &str,
        priority: Priority,
        connect: impl std::future::Future<Output = AppResult<T>>,
    ) -> AppResult<T> {
        let gate = self.connect_gate(key);
        let _in_flight = gate.lock(priority).await;
        self.acquire(key, label)?;
        let result = connect.await;
        self.report(key, label, classify(&result));
        result.map_err(|e| self.explain(key, e))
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
        assert_eq!(err.retry_after(), Some(Duration::from_secs(60)));
        // Another host is unaffected.
        assert!(server.connect(&guard, "5.6.7.8").await.is_ok());
        // After the pause one probe goes through and success resets everything.
        advance(Duration::from_secs(61)).await;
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
    async fn only_one_probe_runs_after_the_pause_while_it_is_in_flight() {
        let guard = HostGuard::default();
        let server = Server::new(vec![no_answer()]);
        let _ = server.connect(&guard, "h").await;
        advance(Duration::from_secs(61)).await;
        guard.acquire("h", "x").unwrap(); // the probe, still running
        assert!(matches!(
            guard.acquire("h", "x"),
            Err(AppError::HostPaused { .. })
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn connect_timeouts_back_off_for_1_5_15_then_30_minutes() {
        let guard = HostGuard::default();
        let server = Server::new((0..6).map(|_| no_answer()).collect());
        let mut waits = Vec::new();
        for _ in 0..5 {
            let _ = server.connect(&guard, "h").await;
            let wait = guard.wait("h").unwrap();
            waits.push(wait.as_secs() / 60);
            // Just before the pause ends nothing is opened; right after, one probe is.
            advance(wait - Duration::from_secs(1)).await;
            assert!(guard.acquire("h", "x").is_err());
            advance(Duration::from_secs(1)).await;
        }
        assert_eq!(waits, vec![1, 5, 15, 30, 30]);
        assert_eq!(server.connects.get(), 5);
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
            advance(BURST_WINDOW).await;
        }
        assert!(matches!(
            guard.acquire("h", "x"),
            Err(AppError::HostPaused { .. })
        ));
        assert!(guard.acquire("other", "y").is_ok());
    }

    #[tokio::test(start_paused = true)]
    async fn the_burst_budget_caps_connections_per_minute_and_recovers() {
        let guard = HostGuard::default();
        for _ in 0..MAX_CONNECTS_PER_BURST {
            guard.acquire("h", "mail.example.com").unwrap();
        }
        let err = guard.acquire("h", "mail.example.com").unwrap_err();
        assert!(matches!(err, AppError::HostPaused { .. }), "{err:?}");
        assert_eq!(guard.wait("h"), Some(BURST_WINDOW));
        advance(BURST_WINDOW + Duration::from_secs(1)).await;
        assert_eq!(guard.wait("h"), None);
        guard.acquire("h", "mail.example.com").unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn concurrent_connects_on_one_host_are_serialized() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let guard = Arc::new(HostGuard::default());
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let completed = Arc::new(AtomicUsize::new(0));

        // 4 accounts × 2 connections (interactive + watcher) on the same host key.
        let mut tasks = Vec::new();
        for _ in 0..8 {
            let guard = Arc::clone(&guard);
            let active = Arc::clone(&active);
            let peak = Arc::clone(&peak);
            let completed = Arc::clone(&completed);
            tasks.push(tokio::spawn(async move {
                guard
                    .run("1.2.3.4", "mail.example.com", async {
                        let now_active = active.fetch_add(1, Ordering::SeqCst) + 1;
                        peak.fetch_max(now_active, Ordering::SeqCst);
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        active.fetch_sub(1, Ordering::SeqCst);
                        completed.fetch_add(1, Ordering::SeqCst);
                        Ok(())
                    })
                    .await
            }));
        }

        for task in tasks {
            task.await.unwrap().unwrap();
        }
        assert_eq!(peak.load(Ordering::SeqCst), 1);
        assert_eq!(completed.load(Ordering::SeqCst), 8);
    }

    #[tokio::test(start_paused = true)]
    async fn first_concurrent_timeout_pauses_remaining_waiters_without_extra_attempts() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        let guard = Arc::new(HostGuard::default());
        let attempts = Arc::new(AtomicUsize::new(0));

        let mut tasks = Vec::new();
        for _ in 0..8 {
            let guard = Arc::clone(&guard);
            let attempts = Arc::clone(&attempts);
            tasks.push(tokio::spawn(async move {
                guard
                    .run("1.2.3.4", "mail.example.com", async {
                        attempts.fetch_add(1, Ordering::SeqCst);
                        tokio::time::sleep(Duration::from_millis(50)).await;
                        no_answer()
                    })
                    .await
            }));
        }

        let mut network_errors = 0;
        let mut paused_errors = 0;
        for task in tasks {
            match task.await.unwrap() {
                Err(AppError::Network(_)) => network_errors += 1,
                Err(AppError::HostPaused { .. }) => paused_errors += 1,
                other => panic!("unexpected result: {other:?}"),
            }
        }

        assert_eq!(attempts.load(Ordering::SeqCst), 1);
        assert_eq!(network_errors, 1);
        assert_eq!(paused_errors, 7);
        assert_eq!(crate::state::lock(&guard.hosts)["1.2.3.4"].timeouts, 1);
    }

    #[tokio::test]
    async fn interactive_connect_is_served_before_queued_background_connects() {
        let guard = Arc::new(HostGuard::default());
        let order = Arc::new(Mutex::new(Vec::<&'static str>::new()));
        let (entered_tx, entered_rx) = tokio::sync::oneshot::channel::<()>();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();

        let holder = {
            let guard = Arc::clone(&guard);
            let order = Arc::clone(&order);
            tokio::spawn(async move {
                guard
                    .run_with_priority("1.2.3.4", "mail.example.com", Priority::Background, async {
                        order.lock().unwrap().push("holder");
                        let _ = entered_tx.send(());
                        let _ = release_rx.await;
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
                    .run_with_priority("1.2.3.4", "mail.example.com", Priority::Background, async {
                        order.lock().unwrap().push("status");
                        Ok(())
                    })
                    .await
            })
        };
        let bg2 = {
            let guard = Arc::clone(&guard);
            let order = Arc::clone(&order);
            tokio::spawn(async move {
                guard
                    .run_with_priority("1.2.3.4", "mail.example.com", Priority::Background, async {
                        order.lock().unwrap().push("watcher");
                        Ok(())
                    })
                    .await
            })
        };
        let gate = guard.connect_gate("1.2.3.4");
        while crate::state::lock(&gate.state).background.len() < 2 {
            tokio::task::yield_now().await;
        }

        let interactive = {
            let guard = Arc::clone(&guard);
            let order = Arc::clone(&order);
            tokio::spawn(async move {
                guard
                    .run_with_priority(
                        "1.2.3.4",
                        "mail.example.com",
                        Priority::Interactive,
                        async {
                            order.lock().unwrap().push("list");
                            Ok(())
                        },
                    )
                    .await
            })
        };
        while crate::state::lock(&gate.state).interactive.is_empty() {
            tokio::task::yield_now().await;
        }

        let _ = release_tx.send(());
        holder.await.unwrap().unwrap();
        interactive.await.unwrap().unwrap();
        bg1.await.unwrap().unwrap();
        bg2.await.unwrap().unwrap();

        let ran = order.lock().unwrap().clone();
        assert_eq!(ran[0], "holder");
        assert_eq!(ran[1], "list");
        assert!(ran[2..].contains(&"status"));
        assert!(ran[2..].contains(&"watcher"));
    }

    #[tokio::test(start_paused = true)]
    async fn dropped_waiter_does_not_deadlock_the_priority_gate() {
        let guard = Arc::new(HostGuard::default());
        let (entered_tx, entered_rx) = tokio::sync::oneshot::channel::<()>();
        let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();

        let holder = {
            let guard = Arc::clone(&guard);
            tokio::spawn(async move {
                guard
                    .run("1.2.3.4", "mail.example.com", async {
                        let _ = entered_tx.send(());
                        let _ = release_rx.await;
                        Ok(())
                    })
                    .await
            })
        };
        entered_rx.await.unwrap();

        // Waiter 1 times out while queued on the gate.
        let timed_out = tokio::time::timeout(
            Duration::from_millis(10),
            guard.run_with_priority(
                "1.2.3.4",
                "mail.example.com",
                Priority::Interactive,
                async { Ok(()) },
            ),
        )
        .await;
        assert!(timed_out.is_err());

        // Waiter 2 is dropped right after the holder releases (handoff-race case).
        let gate = guard.connect_gate("1.2.3.4");
        let mut waiter2 = Box::pin(gate.lock(Priority::Interactive));
        // Poll once so waiter2 registers on the queue.
        assert!(futures::poll!(&mut waiter2).is_pending());
        let _ = release_tx.send(());
        holder.await.unwrap().unwrap();
        // Holder has handed off the permit to waiter2's oneshot; dropping waiter2
        // without polling it again must still release the gate.
        drop(waiter2);

        // A subsequent waiter must acquire the gate immediately without deadlocking.
        let next = tokio::time::timeout(
            Duration::from_millis(10),
            guard.run("1.2.3.4", "mail.example.com", async { Ok(42) }),
        )
        .await
        .expect("gate must not deadlock after dropped waiters")
        .unwrap();
        assert_eq!(next, 42);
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
    }
}
