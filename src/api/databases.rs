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

pub async fn get(
    client: &Client,
    project_id: &Uuid,
    database_id: &Uuid,
) -> crate::error::Result<DatabaseDetailsResponse> {
    client
        .get(&format!(
            "/api/projects/{}/databases/{}",
            project_id, database_id
        ))
        .await
}

pub async fn update(
    client: &Client,
    project_id: &Uuid,
    database_id: &Uuid,
    req: &UpdateDatabaseRequest,
) -> crate::error::Result<String> {
    let resp: SuccessResponse = client
        .put(
            &format!("/api/projects/{}/databases/{}", project_id, database_id),
            req,
        )
        .await?;
    Ok(resp.message)
}

pub async fn delete(
    client: &Client,
    project_id: &Uuid,
    database_id: &Uuid,
) -> crate::error::Result<String> {
    let resp: SuccessResponse = client
        .delete(&format!(
            "/api/projects/{}/databases/{}",
            project_id, database_id
        ))
        .await?;
    Ok(resp.message)
}

/// Rename a database via the shared rename endpoint (same one the web UI uses).
pub async fn rename(
    client: &Client,
    project_id: &Uuid,
    database_id: &Uuid,
    name: &str,
) -> crate::error::Result<serde_json::Value> {
    client
        .put(
            &format!(
                "/api/projects/{}/databases/{}/rename",
                project_id, database_id
            ),
            &serde_json::json!({ "name": name }),
        )
        .await
}

pub async fn list_deployments(
    client: &Client,
    project_id: &Uuid,
    database_id: &Uuid,
) -> crate::error::Result<Vec<DeploymentResponse>> {
    client
        .get(&format!(
            "/api/projects/{}/databases/{}/deployments",
            project_id, database_id
        ))
        .await
}

/// Snapshot of runtime logs for a database deployment: JSON object mapping
/// `pod/container` to its log text (live pod logs when active, stored logs
/// otherwise).
pub async fn deployment_logs(
    client: &Client,
    project_id: &Uuid,
    database_id: &Uuid,
    deployment_id: &Uuid,
) -> crate::error::Result<serde_json::Value> {
    client
        .get_lenient(&format!(
            "/api/projects/{}/databases/{}/deployments/{}/logs/runtime",
            project_id, database_id, deployment_id
        ))
        .await
}
