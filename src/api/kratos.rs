use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use super::client::Client;
use crate::error::Result;



#[derive(Deserialize)]
struct LoginFlow {
    id: Uuid,
}

#[derive(Deserialize)]
struct NativeSession {
    session_token: String,
}

fn http_client() -> Result<reqwest::Client> {
    Ok(reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()?)
}

async fn submit(
    client: &reqwest::Client, base_url: &str, body: Value, token: Option<&str>,
) -> Result<String> {
    let mut request = client.get(format!("{}/self-service/login/api", base_url))
        .header("Accept", "application/json");
    if let Some(token) = token {
        request = request.query(&[("aal", "aal2")]).header("X-Session-Token", token);
    }
    let flow: LoginFlow = Client::handle_response(request.send().await?).await?;
    let mut request = client.post(format!("{}/self-service/login", base_url))
        .header("Accept", "application/json").query(&[("flow", flow.id)]).json(&body);
    if let Some(token) = token {
        request = request.header("X-Session-Token", token);
    }
    let session: NativeSession = Client::handle_response(request.send().await?).await?;
    Ok(session.session_token)
}

/// Password login: returns an AAL1 session token. If the account has MFA,
/// that token is not enough — finish it with [`login_mfa`].
pub async fn login_password(base_url: &str, email: &str, password: &str) -> Result<String> {
    let client = http_client()?;
    submit(
        &client,
        base_url,
        json!({ "method": "password", "identifier": email, "password": password }),
        None,
    )
    .await
}

/// Second-factor submit against an AAL2 flow bound to the AAL1 session token.
/// `body` is `{ "method": "totp", "totp_code": … }` or
/// `{ "method": "lookup_secret", "lookup_secret": … }`.
pub async fn login_mfa(base_url: &str, aal1_token: &str, body: Value) -> Result<String> {
    let client = http_client()?;
    submit(&client, base_url, body, Some(aal1_token)).await
}

pub async fn logout(base_url: &str, token: &str) -> Result<()> {
    let response = http_client()?.delete(format!("{}/self-service/logout/api", base_url))
        .json(&json!({ "session_token": token })).send().await?;
    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Ok(());
    }
    Client::handle_empty_response(response).await
}

/// An OIDC login that has been started but not yet completed in the browser.
pub struct OidcLogin {
    pub flow_id: Uuid,
    /// First half of the session-token exchange code (present when the flow
    /// was created with `return_session_token_exchange_code=true`).
    pub init_code: Option<String>,
    /// The provider (e.g. Google) authorize URL to open in a browser.
    pub authorize_url: String,
    /// Local callback URL Kratos redirects the browser to after the provider
    /// login (`return_to`), carrying the second exchange code as `?code=`.
    pub callback_url: Option<String>,
    /// Receives the second half of the exchange code when the browser lands
    /// on our local callback URL.
    pub callback: Option<tokio::sync::oneshot::Receiver<String>>,
}

fn dbg(msg: &str) {
    if std::env::var("RABC_DEBUG").is_ok() {
        eprintln!("[rabc:oidc] {}", msg);
    }
}

/// The fixed loopback port for the OIDC callback. Kratos's
/// `allowed_return_urls` check compares scheme + host (which INCLUDES the
/// port) + path prefix, so a random port can never be allow-listed. A fixed
/// port lets the user allow `http://127.0.0.1:<port>` once. Override with
/// RABC_OIDC_CALLBACK_PORT; if the port is busy we fall back to an ephemeral
/// one (the paste-the-URL fallback still works then).
const DEFAULT_CALLBACK_PORT: u16 = 8471;

/// Start a small HTTP server on 127.0.0.1 that captures the `code` query
/// parameter Kratos appends to the flow's `return_to` URL after the browser
/// finishes the OIDC round trip. Browsers often open speculative preconnect
/// sockets first, so we keep accepting until a request with a code arrives.
/// Returns the callback URL and a receiver for the code.
fn spawn_callback_listener() -> Option<(String, tokio::sync::oneshot::Receiver<String>)> {
    let preferred: u16 = std::env::var("RABC_OIDC_CALLBACK_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(DEFAULT_CALLBACK_PORT);
    let listener = std::net::TcpListener::bind(("127.0.0.1", preferred))
        .or_else(|_| std::net::TcpListener::bind("127.0.0.1:0"))
        .ok()?;
    let port = listener.local_addr().ok()?.port();
    listener.set_nonblocking(true).ok()?;
    let listener = tokio::net::TcpListener::from_std(listener).ok()?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    let callback_url = format!("http://127.0.0.1:{}/callback", port);
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        loop {
            let Ok((mut socket, _)) = listener.accept().await else { return };
            let mut buf: Vec<u8> = Vec::new();
            let mut chunk = [0u8; 1024];
            loop {
                match socket.read(&mut chunk).await {
                    Ok(0) => break,
                    Ok(n) => {
                        buf.extend_from_slice(&chunk[..n]);
                        if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() > 16384 {
                            break;
                        }
                    }
                    Err(_) => break,
                }
            }
            let req = String::from_utf8_lossy(&buf);
            let code = code_from_http_request(&req);
            let body = if code.is_some() {
                "<html><body style='font-family:sans-serif;text-align:center;padding-top:4em'><h2>rabc login complete</h2><p>You can close this tab and return to the terminal.</p></body></html>"
            } else {
                // preconnect or non-callback request: keep the tab harmless
                "<html><body style='font-family:sans-serif;text-align:center;padding-top:4em'><h2>rabc login</h2><p>Waiting for sign-in to complete…</p></body></html>"
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = socket.write_all(resp.as_bytes()).await;
            let _ = socket.shutdown().await;
            if let Some(code) = code {
                dbg(&format!("callback received code (len {})", code.len()));
                let _ = tx.send(code);
                return;
            }
        }
    });
    Some((callback_url, rx))
}

/// Extract the provider authorize URL from Kratos's response to an OIDC
/// submit: either a 303 `Location` header, or a JSON body with
/// `redirect_browser_to` (API-flow style).
fn authorize_url_from_response(
    headers: &reqwest::header::HeaderMap,
    body: &str,
) -> Option<String> {
    if let Some(loc) = headers.get(reqwest::header::LOCATION) {
        if let Ok(s) = loc.to_str() {
            if !s.is_empty() {
                return Some(s.to_string());
            }
        }
    }
    let v: Value = serde_json::from_str(body).ok()?;
    v.get("redirect_browser_to")
        .or_else(|| v.pointer("/error/details/redirect_browser_to"))
        .and_then(|u| u.as_str())
        .map(String::from)
}

/// Start a browser-based OIDC login (e.g. Google): create an API login flow
/// (asking Kratos for a session-token exchange code and pointing `return_to`
/// at a local one-shot HTTP server), then submit `method=oidc` and return the
/// provider URL the user must open. Completing it in a browser finishes the
/// flow server-side and redirects the browser to the local callback.
pub async fn login_oidc_start(base_url: &str, provider: &str) -> Result<OidcLogin> {
    let client = http_client()?;
    let callback = spawn_callback_listener();
    let callback_url = callback.as_ref().map(|(u, _)| u.clone());

    // Create the flow. `return_to` at our local callback may be rejected by
    // Kratos's allowed_return_urls — retry without it in that case.
    let init_url = format!("{}/self-service/login/api", base_url);
    let with_return_to = callback_url.as_ref().map(|u| {
        format!(
            "{}?return_session_token_exchange_code=true&return_to={}",
            init_url,
            urlencoding_encode(u)
        )
    });
    let flow: Value = match &with_return_to {
        Some(url) => {
            let resp = client
                .get(url)
                .header("Accept", "application/json")
                .send()
                .await?;
            if resp.status().is_success() {
                dbg("flow created with local return_to");
                Client::handle_response(resp).await?
            } else {
                // fall back to a plain flow (no local return_to)
                dbg(&format!(
                    "flow creation with return_to failed (HTTP {}), retrying without it",
                    resp.status()
                ));
                Client::handle_response(
                    client
                        .get(format!(
                            "{}?return_session_token_exchange_code=true",
                            init_url
                        ))
                        .header("Accept", "application/json")
                        .send()
                        .await?,
                )
                .await?
            }
        }
        None => {
            Client::handle_response(
                client
                    .get(format!(
                        "{}?return_session_token_exchange_code=true",
                        init_url
                    ))
                    .header("Accept", "application/json")
                    .send()
                    .await?,
            )
            .await?
        }
    };
    let flow_id: Uuid = flow["id"]
        .as_str()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| crate::error::Error::Auth("Kratos login flow has no id".into()))?;
    let init_code = flow["session_token_exchange_code"]
        .as_str()
        .map(String::from);
    let action = flow["ui"]["action"]
        .as_str()
        .ok_or_else(|| crate::error::Error::Auth("Kratos login flow has no ui.action".into()))?
        .to_string();
    let csrf = flow["ui"]["nodes"]
        .as_array()
        .and_then(|nodes| {
            nodes
                .iter()
                .find(|n| n["attributes"]["name"] == "csrf_token")
                .and_then(|n| n["attributes"]["value"].as_str())
        })
        .map(String::from);

    let mut form = vec![
        ("method".to_string(), "oidc".to_string()),
        ("provider".to_string(), provider.to_string()),
    ];
    if let Some(csrf) = csrf {
        form.push(("csrf_token".to_string(), csrf));
    }
    // No `Accept: application/json` here so Kratos answers with a 303
    // redirect to the provider instead of a JSON error.
    let resp = client.post(action).form(&form).send().await?;
    let status = resp.status();
    let headers = resp.headers().clone();
    let body = resp.text().await.unwrap_or_default();
    let authorize_url = authorize_url_from_response(&headers, &body).ok_or_else(|| {
        crate::error::Error::Auth(format!(
            "Kratos did not return a {} authorize URL (HTTP {})",
            provider, status
        ))
    })?;
    Ok(OidcLogin {
        flow_id,
        init_code,
        authorize_url,
        callback_url,
        callback: callback.map(|(_, rx)| rx),
    })
}

/// Extract the `code` query parameter from a raw HTTP request's request line,
/// e.g. `GET /callback?code=abc&x=1 HTTP/1.1` → `abc`.
fn code_from_http_request(req: &str) -> Option<String> {
    req.lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|target| target.split_once('?').map(|(_, q)| q.to_string()))
        .and_then(|q| {
            q.split('&').find_map(|pair| {
                let (k, v) = pair.split_once('=')?;
                (k == "code").then(|| v.to_string())
            })
        })
}

fn urlencoding_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// Exchange the two halves of the session-token exchange code for a session
/// token: `GET /sessions/token-exchange` (Kratos v1.x+ native/CLI flow).
/// Retries briefly because the session may not be fully persisted the instant
/// the browser is redirected.
async fn exchange_token(base_url: &str, init_code: &str, return_to_code: &str) -> Result<String> {
    let client = http_client()?;
    let mut last_err: Option<String> = None;
    for _ in 0..5 {
        let resp = client
            .get(format!("{}/sessions/token-exchange", base_url))
            .query(&[
                ("init_code", init_code),
                ("return_to_code", return_to_code),
                // some Kratos versions use camelCase query params
                ("initCode", init_code),
                ("returnToCode", return_to_code),
            ])
            .header("Accept", "application/json")
            .send()
            .await?;
        if resp.status().is_success() {
            let v: Value = Client::handle_response(resp).await?;
            if let Some(t) = v["session_token"].as_str() {
                return Ok(t.to_string());
            }
            return Err(crate::error::Error::Auth(
                "token exchange succeeded but returned no session_token".into(),
            ));
        }
        last_err = Some(format!("HTTP {}", resp.status()));
        tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    }
    Err(crate::error::Error::Auth(format!(
        "session token exchange failed ({})",
        last_err.unwrap_or_default()
    )))
}

/// Wait for the browser-side OIDC dance to complete, then return the session
/// token. The second half of the exchange code can arrive two ways, both
/// watched concurrently: the local callback (`?code=…` on our 127.0.0.1
/// return_to), or the user pasting the redirect URL (for when Kratos sends
/// the browser to the web UI instead). We also poll the flow for a
/// directly-embedded `session_token` (older Kratos). Times out after 5 min.
///
/// `stdin_rx` is the shared stdin line channel owned by the caller — a single
/// reader thread feeds it for the whole command, so lines pasted here are not
/// stolen by a leftover blocked reader later (e.g. at the MFA prompt).
pub async fn login_oidc_wait(
    base_url: &str,
    pending: OidcLogin,
    stdin_rx: &mut std::sync::mpsc::Receiver<String>,
) -> Result<String> {
    let client = http_client()?;
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(300);
    let mut callback = pending.callback;
    let init_code = pending.init_code.clone();

    async fn exchange(base_url: &str, init_code: &Option<String>, return_to_code: &str) -> Result<String> {
        match init_code {
            Some(init_code) => exchange_token(base_url, init_code, return_to_code).await,
            None => Err(crate::error::Error::Auth(
                "Kratos flow has no exchange code (return_session_token_exchange_code unsupported?)".into(),
            )),
        }
    }

    loop {
        // 1. Older Kratos: session_token embedded in the flow on success.
        let resp = client
            .get(format!("{}/self-service/login/flows", base_url))
            .query(&[("id", pending.flow_id.to_string())])
            .header("Accept", "application/json")
            .send()
            .await?;
        if resp.status() == reqwest::StatusCode::GONE {
            return Err(crate::error::Error::Auth(
                "login flow expired — run `rabc login --google` again".into(),
            ));
        }
        let v: Value = Client::handle_response(resp).await?;
        let state = v["state"].as_str().unwrap_or("");
        dbg(&format!("flow {} state={}", pending.flow_id, state));
        if state == "success" {
            if let Some(t) = v["session_token"].as_str() {
                return Ok(t.to_string());
            }
        }
        if let Some(err) = v.get("error") {
            let msg = err["message"].as_str().unwrap_or("login flow failed");
            return Err(crate::error::Error::Auth(format!(
                "Kratos login flow failed: {} (the Google account may not be registered — sign up via the web UI first)",
                msg
            )));
        }

        // 2. Local callback delivered the return_to code.
        if let Some(rx) = callback.as_mut() {
            match rx.try_recv() {
                Ok(code) => return exchange(base_url, &init_code, &code).await,
                Err(tokio::sync::oneshot::error::TryRecvError::Empty) => {}
                Err(tokio::sync::oneshot::error::TryRecvError::Closed) => callback = None,
            }
        }

        // 3. User pasted the redirect URL (browser went to the web UI).
        if let Ok(line) = stdin_rx.try_recv() {
            if let Some(code) = code_from_url(&line).or_else(|| {
                let t = line.trim();
                (!t.is_empty() && !t.contains('=') && !t.contains(' ')).then(|| t.to_string())
            }) {
                dbg("got return_to code from pasted input");
                return exchange(base_url, &init_code, &code).await;
            }
        }

        let now = tokio::time::Instant::now();
        if now >= deadline {
            return Err(crate::error::Error::Auth(
                "timed out waiting for Google sign-in in the browser".into(),
            ));
        }
        let wait = deadline
            .saturating_duration_since(now)
            .min(std::time::Duration::from_millis(500));
        tokio::time::sleep(wait).await;
    }
}

/// Extract a `code` query parameter from a pasted URL or bare query string.
fn code_from_url(s: &str) -> Option<String> {
    let q = s.split_once('?').map(|(_, q)| q).unwrap_or(s.trim());
    q.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k == "code").then(|| v.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authorize_url_from_303_location() {
        let mut headers = reqwest::header::HeaderMap::new();
        headers.insert(
            reqwest::header::LOCATION,
            "https://accounts.google.com/o/oauth2/v2/auth?client_id=x".parse().unwrap(),
        );
        assert_eq!(
            authorize_url_from_response(&headers, ""),
            Some("https://accounts.google.com/o/oauth2/v2/auth?client_id=x".to_string())
        );
    }

    #[test]
    fn authorize_url_from_json_redirect() {
        let headers = reqwest::header::HeaderMap::new();
        let body = r#"{"error":{"id":"browser_location_change_required","details":{"redirect_browser_to":"https://accounts.google.com/o?y=1"}}}"#;
        assert_eq!(
            authorize_url_from_response(&headers, body),
            Some("https://accounts.google.com/o?y=1".to_string())
        );
        // top-level variant
        let body = r#"{"redirect_browser_to":"https://example.com/a"}"#;
        assert_eq!(
            authorize_url_from_response(&headers, body),
            Some("https://example.com/a".to_string())
        );
        // nothing usable
        assert_eq!(authorize_url_from_response(&headers, "{}"), None);
        assert_eq!(authorize_url_from_response(&headers, "not json"), None);
    }

    #[test]
    fn callback_code_extraction() {
        assert_eq!(
            code_from_http_request("GET /callback?code=abc123&foo=1 HTTP/1.1\r\nHost: x\r\n\r\n"),
            Some("abc123".to_string())
        );
        assert_eq!(
            code_from_http_request("GET /?code=zzz HTTP/1.0\n"),
            Some("zzz".to_string())
        );
        assert_eq!(code_from_http_request("GET /callback HTTP/1.1\r\n\r\n"), None);
        assert_eq!(code_from_http_request("garbage"), None);
    }

    #[test]
    fn pasted_url_code_extraction() {
        assert_eq!(
            code_from_url("https://app.example.com/login?flow=x&code=RET123&other=1"),
            Some("RET123".to_string())
        );
        assert_eq!(code_from_url("code=abc"), Some("abc".to_string()));
        assert_eq!(code_from_url("https://app.example.com/"), None);
    }

    #[tokio::test]
    async fn callback_listener_survives_preconnect() {
        // Chrome opens a speculative empty connection before the real one;
        // the listener must keep accepting until a request with ?code= arrives.
        let (url, rx) = spawn_callback_listener().expect("bind loopback");
        let port = url.rsplit(':').next().unwrap().split('/').next().unwrap();
        let addr = format!("127.0.0.1:{}", port);

        // 1: empty preconnect
        let mut s = tokio::net::TcpStream::connect(&addr).await.unwrap();
        drop(s);

        // 2: the real callback request
        let mut s = tokio::net::TcpStream::connect(&addr).await.unwrap();
        use tokio::io::AsyncWriteExt;
        s.write_all(b"GET /callback?code=the-code HTTP/1.1\r\nHost: x\r\n\r\n")
            .await
            .unwrap();
        drop(s);

        let code = tokio::time::timeout(std::time::Duration::from_secs(5), rx)
            .await
            .expect("listener should deliver the code")
            .expect("channel should carry the code");
        assert_eq!(code, "the-code");
    }
}
