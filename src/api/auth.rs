use crate::api::client::Client;
use crate::models::*;

pub async fn login(
    client: &Client,
    email: &str,
    password: &str,
) -> crate::error::Result<AuthResponse> {
    client
        .post(
            "/api/auth/login",
            &LoginRequest {
                email: email.to_string(),
                password: password.to_string(),
            },
        )
        .await
}

pub async fn logout(client: &Client) -> crate::error::Result<SuccessResponse> {
    client
        .post("/api/auth/logout", &serde_json::json!({}))
        .await
}

pub async fn me(client: &Client) -> crate::error::Result<UserSafe> {
    client.get("/api/auth/me").await
}
