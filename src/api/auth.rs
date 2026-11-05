use crate::api::client::Client;
use crate::models::*;

pub async fn login(
    client: &mut Client,
    email: &str,
    password: &str,
    totp: Option<&str>,
) -> crate::error::Result<AuthResponse> {
    let token = super::kratos::login(email, password, totp).await?;
    client.set_token(token.clone());
    let user = match me(client).await {
        Ok(user) => user,
        Err(error) => {
            let _ = super::kratos::logout(&token).await;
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

pub async fn logout(client: &Client) -> crate::error::Result<SuccessResponse> {
    let token = client.token().ok_or_else(|| crate::error::Error::Auth("not logged in".into()))?;
    super::kratos::logout(token).await?;
    Ok(SuccessResponse { message: "Logged out successfully".into() })
}

pub async fn me(client: &Client) -> crate::error::Result<UserSafe> {
    client.get("/api/auth/me").await
}
