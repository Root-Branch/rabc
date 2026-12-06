use tokio::net::TcpStream;
use tokio_tungstenite::{
    connect_async,
    tungstenite::{client::IntoClientRequest, http::HeaderValue, Message},
    MaybeTlsStream, WebSocketStream,
};

use crate::config::Config;

pub type ShellSocket = WebSocketStream<MaybeTlsStream<TcpStream>>;

const OP_STDIN: u8 = 0x00;
const OP_STDOUT: u8 = 0x01;
const OP_STDERR: u8 = 0x02;

#[derive(Debug)]
pub enum ServerMessage {
    Stdout(Vec<u8>),
    Stderr(Vec<u8>),
    Exit(i32),
    Error(String),
}

/// Open a WebSocket to the backend shell endpoint for an app.
pub async fn connect(
    config: &Config,
    project_id: &str,
    app_id: &str,
    tty: bool,
    container: Option<&str>,
    pod: Option<&str>,
) -> crate::error::Result<ShellSocket> {
    let base = config.api_url.trim_end_matches('/');
    let ws_base = if let Some(rest) = base.strip_prefix("https://") {
        format!("wss://{}", rest)
    } else if let Some(rest) = base.strip_prefix("http://") {
        format!("ws://{}", rest)
    } else {
        base.to_string()
    };

    let mut url = format!(
        "{}/api/projects/{}/apps/{}/shell?tty={}",
        ws_base, project_id, app_id, tty
    );
    if let Some(container) = container {
        url.push_str(&format!("&container={}", container));
    }
    if let Some(pod) = pod {
        url.push_str(&format!("&pod={}", pod));
    }

    let mut request = url
        .as_str()
        .into_client_request()
        .map_err(|e| crate::error::Error::Network(format!("invalid websocket url: {}", e)))?;

    if let Some(token) = &config.token {
        let value = HeaderValue::from_str(&format!("Bearer {}", token))
            .map_err(|e| crate::error::Error::Auth(format!("invalid token: {}", e)))?;
        request.headers_mut().insert("Authorization", value);
    }

    let (socket, _response) = connect_async(request).await.map_err(|e| {
        // Surface the backend's error body (e.g. "App has no running pod")
        // instead of a bare HTTP status.
        let detail = match &e {
            tokio_tungstenite::tungstenite::Error::Http(response) => {
                let status = response.status();
                let body = response
                    .body()
                    .as_deref()
                    .map(|b| String::from_utf8_lossy(b).trim().to_string())
                    .unwrap_or_default();
                let message = serde_json::from_str::<serde_json::Value>(&body)
                    .ok()
                    .and_then(|v| v.get("error").and_then(|m| m.as_str()).map(str::to_string));
                match message {
                    // Friendlier wording when the app has no default container.
                    Some(m) if m.contains("default container") => {
                        "container not found — use --container to specify the container you wish to use".to_string()
                    }
                    Some(m) => format!("HTTP {}: {}", status, m),
                    None if body.is_empty() => format!("HTTP {}", status),
                    None => format!("HTTP {}: {}", status, body),
                }
            }
            _ => e.to_string(),
        };
        crate::error::Error::Message(detail)
    })?;

    Ok(socket)
}

/// Build the start control message. `stdin_bytes` declares the exact number
/// of stdin bytes that will follow, letting the backend run the command
/// self-terminating (`head -c N | cmd`) so the real exit status is delivered
/// instead of the process being killed when stdin closes.
pub fn start_message(command: &[String], stdin_bytes: Option<usize>) -> Message {
    Message::Text(
        serde_json::json!({ "type": "start", "command": command, "stdin_bytes": stdin_bytes })
            .to_string(),
    )
}

pub fn resize_message(cols: u16, rows: u16) -> Message {
    Message::Text(serde_json::json!({ "type": "resize", "cols": cols, "rows": rows }).to_string())
}

pub fn stdin_eof_message() -> Message {
    Message::Text(serde_json::json!({ "type": "stdin_eof" }).to_string())
}

pub fn stdin_frame(data: &[u8]) -> Message {
    let mut frame = Vec::with_capacity(data.len() + 1);
    frame.push(OP_STDIN);
    frame.extend_from_slice(data);
    Message::Binary(frame)
}

pub fn decode(message: Message) -> Option<ServerMessage> {
    match message {
        Message::Binary(data) => {
            if data.is_empty() {
                return None;
            }
            match data[0] {
                OP_STDOUT => Some(ServerMessage::Stdout(data[1..].to_vec())),
                OP_STDERR => Some(ServerMessage::Stderr(data[1..].to_vec())),
                _ => None,
            }
        }
        Message::Text(text) => {
            let value: serde_json::Value = serde_json::from_str(&text).ok()?;
            match value.get("type").and_then(|t| t.as_str()) {
                Some("exit") => Some(ServerMessage::Exit(
                    value.get("code").and_then(|c| c.as_i64()).unwrap_or(1) as i32,
                )),
                Some("error") => Some(ServerMessage::Error(
                    value
                        .get("message")
                        .and_then(|m| m.as_str())
                        .unwrap_or("error")
                        .to_string(),
                )),
                _ => None,
            }
        }
        _ => None,
    }
}
