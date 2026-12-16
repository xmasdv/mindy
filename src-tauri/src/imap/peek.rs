//! Bounded server-response capture for IMAP login/authentication.
//!
//! `async-imap`'s `Client::login` and `Client::authenticate` return
//! `Error::No(String)` with RFC 5530 `[CODE]` brackets stripped from the text.
//! Wrapping the transport in [`PeekStream`] during the auth exchange records
//! only server-sent bytes (`AsyncRead`, never `AsyncWrite`) into a small
//! bounded buffer that is cleared immediately after login completes.

use std::io::IoSlice;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

const MAX_PEEK_BYTES: usize = 4096;

#[derive(Debug)]
struct PeekInner {
    active: bool,
    buf: Vec<u8>,
}

/// Control handle for a [`PeekStream`], allowing the caller to stop capture or
/// drain the captured server response bytes after authentication ends.
#[derive(Debug, Clone)]
pub struct PeekHandle(Arc<Mutex<PeekInner>>);

impl PeekHandle {
    /// Stops capturing and releases any buffered bytes.
    pub fn stop(&self) {
        let mut inner = self.0.lock().unwrap_or_else(|e| e.into_inner());
        inner.active = false;
        inner.buf.clear();
        inner.buf.shrink_to_fit();
    }

    /// Stops capturing and returns the buffered server bytes as lossy UTF-8.
    pub fn take_text(&self) -> String {
        let mut inner = self.0.lock().unwrap_or_else(|e| e.into_inner());
        inner.active = false;
        let bytes = std::mem::take(&mut inner.buf);
        inner.buf.shrink_to_fit();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn record(&self, data: &[u8]) {
        let mut inner = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if !inner.active || data.is_empty() {
            return;
        }
        if data.len() >= MAX_PEEK_BYTES {
            inner.buf.clear();
            inner
                .buf
                .extend_from_slice(&data[data.len() - MAX_PEEK_BYTES..]);
            return;
        }
        let overflow = (inner.buf.len() + data.len()).saturating_sub(MAX_PEEK_BYTES);
        if overflow > 0 {
            inner.buf.drain(..overflow);
        }
        inner.buf.extend_from_slice(data);
    }
}

/// Transparent stream wrapper that records server-sent bytes while active.
#[derive(Debug)]
pub struct PeekStream<S> {
    inner: S,
    handle: PeekHandle,
}

impl<S> PeekStream<S> {
    /// Wraps `inner` with active capture and returns the stream and its handle.
    pub fn new(inner: S) -> (Self, PeekHandle) {
        let handle = PeekHandle(Arc::new(Mutex::new(PeekInner {
            active: true,
            buf: Vec::new(),
        })));
        (
            Self {
                inner,
                handle: handle.clone(),
            },
            handle,
        )
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for PeekStream<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let before = buf.filled().len();
        let poll = Pin::new(&mut self.inner).poll_read(cx, buf);
        if matches!(poll, Poll::Ready(Ok(()))) {
            let newly_read = &buf.filled()[before..];
            if !newly_read.is_empty() {
                self.handle.record(newly_read);
            }
        }
        poll
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for PeekStream<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[IoSlice<'_>],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }
}
