use uuid::Uuid;

use crate::api::client::Client;
use crate::models::*;

pub async fn list(client: &Client, project_id: &Uuid) -> crate::error::Result<Vec<AppResponse>> {
    client
        .get(&format!("/api/projects/{}/apps", project_id))
        .await
}

/// All apps across every readable project, in one request.
pub async fn list_all(client: &Client) -> crate::error::Result<Vec<AppSummaryResponse>> {
    client.get("/api/apps").await
}

pub async fn list_deployments(
    client: &Client,
    project_id: &Uuid,
    app_id: &Uuid,
) -> crate::error::Result<Vec<DeploymentResponse>> {
    client
        .get(&format!(
            "/api/projects/{}/apps/{}/deployments",
            project_id, app_id
        ))
        .await
}

/// Snapshot of deploy logs for a deployment: JSON object mapping pod name to
/// its log text (live pod logs when the deployment is active).
pub async fn deploy_logs(
    client: &Client,
    project_id: &Uuid,
    app_id: &Uuid,
    deployment_id: &Uuid,
) -> crate::error::Result<serde_json::Value> {
    client
        .get(&format!(
            "/api/projects/{}/apps/{}/deployments/{}/logs/deploy",
            project_id, app_id, deployment_id
        ))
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
