use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use super::client::Client;
use crate::error::Result;

const KRATOS_URL: &str = "https://kratos.app.rootandbranch.io";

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
    client: &reqwest::Client, body: Value, token: Option<&str>,
) -> Result<String> {
    let mut request = client.get(format!("{}/self-service/login/api", KRATOS_URL))
        .header("Accept", "application/json");
    if let Some(token) = token {
        request = request.query(&[("aal", "aal2")]).header("X-Session-Token", token);
    }
    let flow: LoginFlow = Client::handle_response(request.send().await?).await?;
    let mut request = client.post(format!("{}/self-service/login", KRATOS_URL))
        .header("Accept", "application/json").query(&[("flow", flow.id)]).json(&body);
    if let Some(token) = token {
        request = request.header("X-Session-Token", token);
    }
    let session: NativeSession = Client::handle_response(request.send().await?).await?;
    Ok(session.session_token)
}

pub async fn login(email: &str, password: &str, totp: Option<&str>) -> Result<String> {
    let client = http_client()?;
    let token = submit(&client, json!({
        "method": "password", "identifier": email, "password": password,
    }), None).await?;
    if let Some(code) = totp {
        match submit(&client, json!({ "method": "totp", "totp_code": code }), Some(&token)).await {
            Ok(token) => return Ok(token),
            Err(error) => {
                let _ = logout(&token).await;
                return Err(error);
            }
        }
    }
    Ok(token)
}

pub async fn logout(token: &str) -> Result<()> {
    let response = http_client()?.delete(format!("{}/self-service/logout/api", KRATOS_URL))
        .json(&json!({ "session_token": token })).send().await?;
    if response.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Ok(());
    }
    Client::handle_empty_response(response).await
}
