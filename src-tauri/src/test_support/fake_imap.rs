//! Shared scripted in-memory IMAP server over `tokio::io::duplex`.

use std::future::Future;

use crate::imap::{Capabilities, read_capabilities};
use async_imap::{Client, Session};
use tokio::io::{
    AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, DuplexStream, ReadHalf, WriteHalf,
};
use tokio::task::JoinHandle;

/// What a custom command handler tells the server loop to do.
pub enum Action {
    /// Write `bytes` to the client and keep reading commands.
    Reply(String),
    /// Close the connection immediately (simulates an unexpected disconnect).
    Drop,
    /// Delegate to [`Script`]'s default rules (CAPABILITY, SELECT/EXAMINE, LIST, OK).
    Default,
}

/// Live server-side connection passed to custom handlers when they need to read
/// literals (`APPEND`) or send continuation / unsolicited lines.
pub struct Conn {
    read: BufReader<ReadHalf<DuplexStream>>,
    write: WriteHalf<DuplexStream>,
    pub commands: Vec<String>,
}

impl Conn {
    pub async fn read_line(&mut self) -> Option<(String, String)> {
        let mut line = String::new();
        if self.read.read_line(&mut line).await.unwrap_or(0) == 0 {
            return None;
        }
        let trimmed = line.trim_end();
        let (tag, command) = trimmed.split_once(' ')?;
        Some((tag.to_owned(), command.to_owned()))
    }

    pub async fn read_exact(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.read.read_exact(buf).await
    }

    pub async fn write(&mut self, data: &[u8]) {
        let _ = self.write.write_all(data).await;
    }
}

type Handler = Box<
    dyn for<'a> FnMut(
            &'a str,
            &'a str,
            &'a mut Conn,
        ) -> std::pin::Pin<Box<dyn Future<Output = Action> + Send + 'a>>
        + Send,
>;

/// Configurable scripted IMAP server for tests.
///
/// Handles `LOGIN`, `CAPABILITY`, `SELECT`/`EXAMINE` (reporting `exists` and `validity`),
/// `LIST`, prefix refusals (`refuse`), abrupt disconnects (`drop_on`), and arbitrary
/// per-command overrides via [`Script::with_handler`].
pub struct Script {
    pub caps: String,
    pub validity: Option<u32>,
    pub exists: u32,
    pub list: String,
    pub list_status: String,
    pub refuse_prefix: Option<String>,
    pub drop_on_prefix: Option<String>,
    handler: Option<Handler>,
}

impl Default for Script {
    fn default() -> Self {
        Self::new()
    }
}

impl Script {
    pub fn new() -> Self {
        Self {
            caps: String::new(),
            validity: Some(1),
            exists: 1,
            list: String::new(),
            list_status: "OK".into(),
            refuse_prefix: None,
            drop_on_prefix: None,
            handler: None,
        }
    }

    pub fn caps(mut self, caps: impl Into<String>) -> Self {
        self.caps = caps.into();
        self
    }

    pub fn validity(mut self, validity: u32) -> Self {
        self.validity = Some(validity);
        self
    }

    pub fn exists(mut self, exists: u32) -> Self {
        self.exists = exists;
        self
    }

    pub fn list(mut self, list: impl Into<String>) -> Self {
        self.list = list.into();
        self
    }

    pub fn list_status(mut self, status: impl Into<String>) -> Self {
        self.list_status = status.into();
        self
    }

    pub fn refuse(mut self, prefix: impl Into<String>) -> Self {
        let prefix = prefix.into();
        if !prefix.is_empty() {
            self.refuse_prefix = Some(prefix);
        }
        self
    }

    pub fn drop_on(mut self, prefix: impl Into<String>) -> Self {
        let prefix = prefix.into();
        if !prefix.is_empty() {
            self.drop_on_prefix = Some(prefix);
        }
        self
    }

    /// Synchronous per-command override for simple request/response rules.
    pub fn on_command<F>(mut self, mut f: F) -> Self
    where
        F: FnMut(&str, &str) -> Action + Send + 'static,
    {
        self.handler = Some(Box::new(move |tag, cmd, _conn| {
            let action = f(tag, cmd);
            Box::pin(async move { action })
        }));
        self
    }

    /// Async per-command override with access to [`Conn`] (e.g. for `APPEND` literals).
    pub fn on_command_async<F>(mut self, f: F) -> Self
    where
        F: for<'a> FnMut(
                &'a str,
                &'a str,
                &'a mut Conn,
            )
                -> std::pin::Pin<Box<dyn Future<Output = Action> + Send + 'a>>
            + Send
            + 'static,
    {
        self.handler = Some(Box::new(f));
        self
    }

    /// Spawns the server on a duplex stream and returns an authenticated client `Session`
    /// plus the server task handle (which resolves to the recorded commands).
    pub async fn spawn(mut self) -> (Session<DuplexStream>, JoinHandle<Vec<String>>) {
        let (client, server) = tokio::io::duplex(65536);
        let handle = tokio::spawn(async move {
            let (read, write) = tokio::io::split(server);
            let mut conn = Conn {
                read: BufReader::new(read),
                write,
                commands: Vec::new(),
            };
            while let Some((tag, command)) = conn.read_line().await {
                conn.commands.push(command.clone());
                if self
                    .drop_on_prefix
                    .as_deref()
                    .is_some_and(|p| command.starts_with(p))
                {
                    break;
                }
                let action = if let Some(handler) = self.handler.as_mut() {
                    handler(&tag, &command, &mut conn).await
                } else {
                    Action::Default
                };
                let reply = match action {
                    Action::Reply(bytes) => bytes,
                    Action::Drop => break,
                    Action::Default => {
                        if self
                            .refuse_prefix
                            .as_deref()
                            .is_some_and(|p| command.starts_with(p))
                        {
                            format!("{tag} NO [CANNOT] refused\r\n")
                        } else if command == "CAPABILITY" {
                            if self.caps.is_empty() {
                                format!("* CAPABILITY IMAP4rev1\r\n{tag} OK capability\r\n")
                            } else {
                                format!(
                                    "* CAPABILITY IMAP4rev1 {}\r\n{tag} OK capability\r\n",
                                    self.caps
                                )
                            }
                        } else if command.starts_with("LIST ") {
                            format!("{}{tag} {} list\r\n", self.list, self.list_status)
                        } else if command.starts_with("SELECT ") || command.starts_with("EXAMINE ")
                        {
                            let validity = self
                                .validity
                                .map(|v| format!("* OK [UIDVALIDITY {v}] ok\r\n"))
                                .unwrap_or_default();
                            format!(
                                "* {} EXISTS\r\n{validity}{tag} OK [READ-WRITE] selected\r\n",
                                self.exists
                            )
                        } else if command == "LOGOUT" {
                            conn.write(format!("* BYE bye\r\n{tag} OK logout\r\n").as_bytes())
                                .await;
                            break;
                        } else {
                            format!("{tag} OK done\r\n")
                        }
                    }
                };
                conn.write(reply.as_bytes()).await;
            }
            conn.commands
        });
        let session = Client::new(client).login("user", "password").await.unwrap();
        (session, handle)
    }

    /// Runs `f` against a spawned session, closes it cleanly, strips the initial `LOGIN`,
    /// and returns `(result, commands)`.
    pub async fn run<T, F, Fut>(self, f: F) -> (T, Vec<String>)
    where
        F: FnOnce(Session<DuplexStream>) -> Fut,
        Fut: Future<Output = (T, Session<DuplexStream>)>,
    {
        let (session, handle) = self.spawn().await;
        let (result, session) = f(session).await;
        (result, finish(session, handle).await)
    }

    /// [`run`](Self::run) for a session opened the way the app opens one: the
    /// capabilities are read once, right after LOGIN, and handed to `f` with it.
    pub async fn run_connected<T, F, Fut>(self, f: F) -> (T, Vec<String>)
    where
        F: FnOnce(Session<DuplexStream>, Capabilities) -> Fut,
        Fut: Future<Output = (T, Session<DuplexStream>)>,
    {
        let (mut session, handle) = self.spawn().await;
        let caps = read_capabilities(&mut session).await.unwrap();
        let (result, session) = f(session, caps).await;
        (result, finish(session, handle).await)
    }
}

/// Drops `session`, awaits the server task, asserts and strips the initial `LOGIN` command,
/// and returns the remaining commands recorded by the server.
pub async fn finish(
    session: Session<DuplexStream>,
    handle: JoinHandle<Vec<String>>,
) -> Vec<String> {
    drop(session);
    let mut commands = handle.await.unwrap();
    assert!(
        commands.first().is_some_and(|c| c.starts_with("LOGIN ")),
        "expected LOGIN first, got {commands:?}"
    );
    commands.remove(0);
    commands
}
