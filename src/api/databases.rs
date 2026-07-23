use uuid::Uuid;

use crate::api::client::Client;
use crate::models::*;

pub async fn list(
    client: &Client,
    project_id: &Uuid,
) -> crate::error::Result<Vec<DatabaseResponse>> {
    client
        .get(&format!("/api/projects/{}/databases", project_id))
        .await
}
