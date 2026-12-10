use crate::api::client::Client;
use crate::models::*;

/// Resolve which Kratos to authenticate against, mirroring
/// paas-frontend-react: an explicit `kratos_url` in the config wins;
/// otherwise ask the backend (`/api/auth/config`). A null answer means the
/// backend runs in legacy local mode (no Kratos), so return None and the
/// caller falls back to the backend's own /api/auth/login.
async fn resolve_kratos_url(client: &Client, config: &crate::config::Config) -> Option<String> {
    if let Some(url) = &config.kratos_url {
        return Some(url.clone());
    }
    client
        .get::<serde_json::Value>("/api/auth/config")
        .await
        .ok()
        .and_then(|body| body["kratos_public_url"].as_str().map(String::from))
}

/// The result of a first login step: either a complete session, or a pending
/// second factor (the AAL1 token must be kept to submit the MFA code).
pub enum LoginStep {
    Done(AuthResponse),
    MfaRequired { kratos_url: String, session_token: String },
}

fn is_aal2_required(error: &crate::error::Error) -> bool {
    matches!(error, crate::error::Error::Api { status: 403, message }
        if serde_json::from_str::<serde_json::Value>(message).ok()
            .is_some_and(|body| body["id"] == "session_aal2_required"))
}

/// Exchange a fresh Kratos session token for the backend user. On AAL2
/// required, returns the token back for the MFA step (session kept alive);
/// any other failure rolls the session back.
async fn finish_login(
    client: &mut Client,
    kratos_url: &str,
    token: String,
) -> crate::error::Result<LoginStep> {
    client.set_token(token.clone());
    match me(client).await {
        Ok(user) => Ok(LoginStep::Done(AuthResponse { token, user })),
        Err(error) => {
            if is_aal2_required(&error) {
                Ok(LoginStep::MfaRequired {
                    kratos_url: kratos_url.to_string(),
                    session_token: token,
                })
            } else {
                let _ = super::kratos::logout(kratos_url, &token).await;
                Err(error)
            }
        }
    }
}

/// Second-factor body, mirroring the web UI: a 6-digit numeric code is a
/// TOTP code, anything else is treated as a recovery (lookup_secret) code.
fn mfa_body(code: &str) -> serde_json::Value {
    if code.len() == 6 && code.bytes().all(|b| b.is_ascii_digit()) {
        serde_json::json!({ "method": "totp", "totp_code": code })
    } else {
        serde_json::json!({ "method": "lookup_secret", "lookup_secret": code })
    }
}

pub async fn login(
    client: &mut Client,
    config: &crate::config::Config,
    email: &str,
    password: &str,
    totp: Option<&str>,
) -> crate::error::Result<LoginStep> {
    match resolve_kratos_url(client, config).await {
        Some(kratos_url) => {
            let aal1 = super::kratos::login_password(&kratos_url, email, password).await?;
            let token = match totp {
                Some(code) => {
                    match super::kratos::login_mfa(&kratos_url, &aal1, mfa_body(code)).await {
                        Ok(t) => t,
                        Err(error) => {
                            let _ = super::kratos::logout(&kratos_url, &aal1).await;
                            return Err(error);
                        }
                    }
                }
                None => aal1,
            };
            finish_login(client, &kratos_url, token).await
        }
        None => {
            // Backend has no Kratos configured (legacy local mode): use
            // its own login endpoint, like paas-frontend-react does.
            let resp: AuthResponse = client
                .post("/api/auth/login", &LoginRequest {
                    email: email.to_string(),
                    password: password.to_string(),
                })
                .await?;
            client.set_token(resp.token.clone());
            Ok(LoginStep::Done(resp))
        }
    }
}

/// Submit a second-factor code against the pending AAL1 session. On failure
/// the AAL1 session is kept alive so the caller can retry with another code.
pub async fn login_mfa(
    client: &mut Client,
    kratos_url: &str,
    aal1_token: &str,
    code: &str,
) -> crate::error::Result<AuthResponse> {
    let token = super::kratos::login_mfa(kratos_url, aal1_token, mfa_body(code)).await?;
    match finish_login(client, kratos_url, token).await? {
        LoginStep::Done(resp) => Ok(resp),
        LoginStep::MfaRequired { .. } => Err(crate::error::Error::Auth(
            "two-factor authentication is still required after submitting the code".into(),
        )),
    }
}

/// Give up on a pending MFA login: log the AAL1 session back out.
pub async fn abandon_mfa(kratos_url: &str, session_token: &str) {
    let _ = super::kratos::logout(kratos_url, session_token).await;
}

/// Browser-based OIDC login (Google). `show_url` is called with the provider
/// authorize URL so the caller can print it and open a browser before we
/// start polling the flow for completion.
pub async fn login_google<F: FnOnce(&str, Option<&str>)>(
    client: &mut Client,
    config: &crate::config::Config,
    show_url: F,
    stdin_rx: &mut std::sync::mpsc::Receiver<String>,
) -> crate::error::Result<LoginStep> {
    let Some(kratos_url) = resolve_kratos_url(client, config).await else {
        return Err(crate::error::Error::Auth(
            "Google sign-in requires Kratos; this backend reports none configured (legacy local mode) — use `rabc login --email` instead".into(),
        ));
    };
    let pending = super::kratos::login_oidc_start(&kratos_url, "google").await?;
    show_url(&pending.authorize_url, pending.callback_url.as_deref());
    let token = super::kratos::login_oidc_wait(&kratos_url, pending, stdin_rx).await?;
    finish_login(client, &kratos_url, token).await
}

pub async fn logout(client: &Client, config: &crate::config::Config) -> crate::error::Result<SuccessResponse> {
    client
        .token()
        .ok_or_else(|| crate::error::Error::Auth("not logged in".into()))?;
    match resolve_kratos_url(client, config).await {
        Some(kratos_url) => {
            super::kratos::logout(&kratos_url, client.token().unwrap()).await?;
        }
        None => {
            client
                .post_empty("/api/auth/logout", &serde_json::json!({}))
                .await?;
        }
    }
    Ok(SuccessResponse { message: "Logged out successfully".into() })
}

pub async fn me(client: &Client) -> crate::error::Result<UserSafe> {
    client.get("/api/auth/me").await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_digits_is_totp_anything_else_is_recovery_code() {
        assert_eq!(mfa_body("123456")["method"], "totp");
        assert_eq!(mfa_body("123456")["totp_code"], "123456");
        assert_eq!(mfa_body("12345")["method"], "lookup_secret");
        assert_eq!(mfa_body("abcdefgh")["method"], "lookup_secret");
        assert_eq!(mfa_body("12345a")["method"], "lookup_secret");
    }
}
