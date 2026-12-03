use uuid::Uuid;

use crate::api::client::Client;
use crate::models::*;

pub async fn list(client: &Client) -> crate::error::Result<Vec<ProjectResponse>> {
    client.get("/api/projects").await
}

pub async fn create(
    client: &Client,
    name: &str,
    workspace_id: Uuid,
) -> crate::error::Result<ProjectResponse> {
    client
        .post(
            "/api/projects",
            &CreateProjectRequest {
                name: name.to_string(),
                workspace_id,
            },
        )
        .await
}

/// Rename a project via the shared rename endpoint (same one the web UI uses).
pub async fn rename(
    client: &Client,
    project_id: &Uuid,
    name: &str,
) -> crate::error::Result<serde_json::Value> {
    client
        .put(
            &format!("/api/projects/{}/rename", project_id),
            &serde_json::json!({ "name": name }),
        )
        .await
}

pub async fn get(client: &Client, project_id: &Uuid) -> crate::error::Result<ProjectResponse> {
    client
        .get(&format!("/api/projects/{}", project_id))
        .await
}

pub async fn delete(
    client: &Client,
    project_id: &Uuid,
) -> crate::error::Result<SuccessResponse> {
    client
        .delete(&format!("/api/projects/{}", project_id))
        .await
}
