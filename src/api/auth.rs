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

pub async fn login(
    client: &mut Client,
    config: &crate::config::Config,
    email: &str,
    password: &str,
    totp: Option<&str>,
) -> crate::error::Result<AuthResponse> {
    match resolve_kratos_url(client, config).await {
        Some(kratos_url) => {
            let token = super::kratos::login(&kratos_url, email, password, totp).await?;
            client.set_token(token.clone());
            let user = match me(client).await {
                Ok(user) => user,
                Err(error) => {
                    let _ = super::kratos::logout(&kratos_url, &token).await;
                    if let crate::error::Error::Api { status: 403, message } = &error {
                        if serde_json::from_str::<serde_json::Value>(message).ok()
                            .is_some_and(|body| body["id"] == "session_aal2_required") {
                            return Err(crate::error::Error::Auth(
                                "two-factor authentication required; retry login with --totp <code>".into(),
                            ));
                        }
                    }
                    return Err(error);
                }
            };
            Ok(AuthResponse { token, user })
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
            Ok(resp)
        }
    }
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
