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

/// Snapshot of logs for a deployment: JSON object mapping pod name to its log
/// text (live pod logs when the deployment is active). `kind` is "build" or
/// "deploy".
pub async fn deployment_logs(
    client: &Client,
    project_id: &Uuid,
    app_id: &Uuid,
    deployment_id: &Uuid,
    kind: &str,
) -> crate::error::Result<serde_json::Value> {
    client
        .get_lenient(&format!(
            "/api/projects/{}/apps/{}/deployments/{}/logs/{}",
            project_id, app_id, deployment_id, kind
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

pub async fn start(
    client: &Client,
    project_id: &Uuid,
    app_id: &Uuid,
) -> crate::error::Result<String> {
    let resp: crate::models::SuccessResponse = client
        .post(
            &format!("/api/projects/{}/apps/{}/start", project_id, app_id),
            &serde_json::json!({}),
        )
        .await?;
    Ok(resp.message)
}

pub async fn stop(
    client: &Client,
    project_id: &Uuid,
    app_id: &Uuid,
) -> crate::error::Result<String> {
    let resp: crate::models::SuccessResponse = client
        .post(
            &format!("/api/projects/{}/apps/{}/stop", project_id, app_id),
            &serde_json::json!({}),
        )
        .await?;
    Ok(resp.message)
}

pub async fn scale(
    client: &Client,
    project_id: &Uuid,
    app_id: &Uuid,
    replicas: i32,
) -> crate::error::Result<String> {
    let resp: crate::models::SuccessResponse = client
        .post(
            &format!("/api/projects/{}/apps/{}/scale", project_id, app_id),
            &serde_json::json!({ "replicas": replicas }),
        )
        .await?;
    Ok(resp.message)
}

/// Update an app's resource limits (cpu/memory). Triggers a redeploy
/// server-side when the limits change.
pub async fn update_resources(
    client: &Client,
    project_id: &Uuid,
    app_id: &Uuid,
    cpu_limit: &str,
    memory_limit: &str,
) -> crate::error::Result<serde_json::Value> {
    client
        .put(
            &format!("/api/projects/{}/apps/{}", project_id, app_id),
            &serde_json::json!({
                "cpu_limit": cpu_limit,
                "memory_limit": memory_limit,
            }),
        )
        .await
}

/// Pods of an app, including each pod's container statuses.
pub async fn pods(
    client: &Client,
    project_id: &Uuid,
    app_id: &Uuid,
) -> crate::error::Result<Vec<crate::models::PodInfo>> {
    client
        .get(&format!("/api/projects/{}/apps/{}/pods", project_id, app_id))
        .await
}
