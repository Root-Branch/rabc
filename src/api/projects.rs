use crate::api::client::Client;
use crate::models::*;

pub async fn list(client: &Client) -> crate::error::Result<Vec<ProjectResponse>> {
    client.get("/api/projects").await
}
