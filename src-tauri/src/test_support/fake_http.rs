//! Shared loopback HTTP test server registered with `safe_http::test_destinations::Loopback`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::safe_http::test_destinations::Loopback;

/// Every raw request a recording server received, in arrival order.
pub type Requests = Arc<Mutex<Vec<String>>>;

#[derive(Clone)]
pub struct Reply {
    pub status: &'static str,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
    /// Close-delimited body: no `Content-Length`, so size limits must be enforced while streaming.
    pub stream: bool,
}

impl Reply {
    pub fn ok(content_type: &str, body: Vec<u8>) -> Self {
        Self {
            status: "200 OK",
            headers: vec![("Content-Type", content_type.into())],
            body,
            stream: false,
        }
    }

    pub fn text(body: &[u8]) -> Self {
        Self::ok("text/plain; charset=utf-8", body.to_vec())
    }

    pub fn redirect(location: impl Into<String>) -> Self {
        Self {
            status: "302 Found",
            headers: vec![("Location", location.into())],
            body: Vec::new(),
            stream: false,
        }
    }
}

/// Starts a local HTTP server (allowed only for the calling test thread via `Loopback::allow`)
/// and returns `(base_url, request_counter)`.
pub async fn serve(routes: Vec<(&'static str, Reply)>) -> (String, Arc<AtomicUsize>) {
    let (base, hits, _) = serve_recording(routes).await;
    (base, hits)
}

/// Like [`serve`], and also keeps every request it got (head and body) so a test
/// can assert the exact fields a client sent.
pub async fn serve_recording(
    routes: Vec<(&'static str, Reply)>,
) -> (String, Arc<AtomicUsize>, Requests) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    Loopback::allow(listener.local_addr().unwrap().port());
    let base = format!("http://{}", listener.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = hits.clone();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let sink = requests.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let routes = routes.clone();
            let counter = counter.clone();
            let sink = sink.clone();
            tokio::spawn(async move {
                let request = read_request(&mut socket).await;
                sink.lock().unwrap().push(request.clone());
                let path = request.split_whitespace().nth(1).unwrap_or("/").to_string();
                counter.fetch_add(1, Ordering::SeqCst);
                let found = routes
                    .iter()
                    .find(|(p, _)| *p == path)
                    .map(|(_, r)| r.clone());
                let r = found.unwrap_or(Reply {
                    status: "404 Not Found",
                    headers: Vec::new(),
                    body: Vec::new(),
                    stream: false,
                });
                let mut head = format!("HTTP/1.1 {}\r\nConnection: close\r\n", r.status);
                for (k, v) in &r.headers {
                    head.push_str(&format!("{k}: {v}\r\n"));
                }
                if !r.stream {
                    head.push_str(&format!("Content-Length: {}\r\n", r.body.len()));
                }
                head.push_str("\r\n");
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(&r.body).await;
                let _ = socket.shutdown().await;
            });
        }
    });
    (base, hits, requests)
}

/// Reads one HTTP request: its head, then the `Content-Length` bytes after it.
async fn read_request(socket: &mut tokio::net::TcpStream) -> String {
    let mut data = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let n = socket.read(&mut chunk).await.unwrap_or(0);
        if n == 0 {
            break;
        }
        data.extend_from_slice(&chunk[..n]);
        let Some(head_end) = data.windows(4).position(|w| w == b"\r\n\r\n") else {
            continue;
        };
        let head = String::from_utf8_lossy(&data[..head_end]).to_ascii_lowercase();
        let body_len = head
            .lines()
            .find_map(|line| line.strip_prefix("content-length:"))
            .and_then(|v| v.trim().parse::<usize>().ok())
            .unwrap_or(0);
        if data.len() >= head_end + 4 + body_len {
            break;
        }
    }
    String::from_utf8_lossy(&data).into_owned()
}

/// A loopback TCP listener that counts accepted connections without answering;
/// its port is intentionally NOT added to `Loopback::allow`.
pub async fn counting_listener() -> (u16, Arc<AtomicUsize>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = hits.clone();
    tokio::spawn(async move {
        while listener.accept().await.is_ok() {
            counter.fetch_add(1, Ordering::SeqCst);
        }
    });
    (port, hits)
}

/// Starts a local HTTP server that answers every request with `200 OK` and the given body.
pub async fn serve_any(content_type: &'static str, body: Vec<u8>) -> (String, Arc<AtomicUsize>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    Loopback::allow(listener.local_addr().unwrap().port());
    let base = format!("http://{}", listener.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let counter = hits.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let (body, counter) = (body.clone(), counter.clone());
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                let _ = socket.read(&mut buf).await;
                counter.fetch_add(1, Ordering::SeqCst);
                let head = format!(
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(head.as_bytes()).await;
                let _ = socket.write_all(&body).await;
                let _ = socket.shutdown().await;
            });
        }
    });
    (base, hits)
}
