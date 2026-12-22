use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub async fn server<F>(respond: F) -> (String, tokio::task::JoinHandle<()>)
where
    F: Fn(&str, &str, &str, Value) -> (u16, Value, Option<u64>) + Send + Sync + 'static,
{
    server_with_continuation(move |method, path, headers, body| {
        let (status, value, retry) = respond(method, path, headers, body);
        (status, value, retry, None)
    })
    .await
}

pub async fn server_with_continuation<F>(respond: F) -> (String, tokio::task::JoinHandle<()>)
where
    F: Fn(&str, &str, &str, Value) -> (u16, Value, Option<u64>, Option<String>)
        + Send
        + Sync
        + 'static,
{
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut raw = Vec::new();
            let end = loop {
                let mut chunk = [0; 4096];
                let count = socket.read(&mut chunk).await.unwrap();
                if count == 0 {
                    break None;
                }
                raw.extend_from_slice(&chunk[..count]);
                if let Some(end) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                    break Some(end + 4);
                }
            };
            let Some(end) = end else {
                continue;
            };
            let headers = String::from_utf8_lossy(&raw[..end]).into_owned();
            let len = headers
                .lines()
                .find_map(|line| {
                    line.to_ascii_lowercase()
                        .strip_prefix("content-length: ")
                        .and_then(|v| v.parse::<usize>().ok())
                })
                .unwrap_or(0);
            while raw.len() < end + len {
                let mut chunk = [0; 4096];
                let count = socket.read(&mut chunk).await.unwrap();
                if count == 0 {
                    break;
                }
                raw.extend_from_slice(&chunk[..count]);
            }
            let mut first = headers.lines().next().unwrap().split_whitespace();
            let method = first.next().unwrap();
            let path = first.next().unwrap();
            let body = serde_json::from_slice(&raw[end..]).unwrap_or(Value::Null);
            let (status, result, retry, continuation) = respond(method, path, &headers, body);
            // Status zero models a connection lost after the fixture's side effect.
            if status == 0 {
                continue;
            }
            let body = result.to_string();
            let extra = retry
                .map(|seconds| format!("Retry-After: {seconds}\r\n"))
                .unwrap_or_default();
            let extra = extra
                + &continuation
                    .map(|token| format!("x-ms-continuationtoken: {token}\r\n"))
                    .unwrap_or_default();
            let response=format!("HTTP/1.1 {status} Fixture\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len());
            let _ = socket.write_all(response.as_bytes()).await;
        }
    });
    (base, task)
}
