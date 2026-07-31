use uuid::Uuid;

use crate::api::client::Client;
use crate::models::*;

pub async fn list(client: &Client, project_id: &Uuid) -> crate::error::Result<Vec<AppResponse>> {
    client
        .get(&format!("/api/projects/{}/apps", project_id))
        .await
}

pub async fn get(
    client: &Client,
    project_id: &Uuid,
    app_id: &Uuid,
) -> crate::error::Result<AppDetailsResponse> {
    client
        .get(&format!("/api/projects/{}/apps/{}", project_id, app_id))
        .await
}
