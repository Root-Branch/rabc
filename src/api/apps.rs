use uuid::Uuid;

use crate::api::client::Client;
use crate::models::*;

pub async fn list(client: &Client, project_id: &Uuid) -> crate::error::Result<Vec<AppResponse>> {
    client
        .get(&format!("/api/projects/{}/apps", project_id))
        .await
}
