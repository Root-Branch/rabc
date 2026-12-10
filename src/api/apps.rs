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

/// Create an app. WordPress v2 apps go to the dedicated `/apps/wordpress`
/// endpoint; everything else to `/apps`.
pub async fn create(
    client: &Client,
    project_id: &Uuid,
    body: &CreateAppRequest,
) -> crate::error::Result<AppResponse> {
    let path = match body.service_type {
        ServiceType::Wordpress => format!("/api/projects/{}/apps/wordpress", project_id),
        ServiceType::GenericApp => format!("/api/projects/{}/apps", project_id),
    };
    client.post(&path, body).await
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

pub async fn redeploy(
    client: &Client,
    project_id: &Uuid,
    app_id: &Uuid,
) -> crate::error::Result<String> {
    let resp: crate::models::SuccessResponse = client
        .post(
            &format!("/api/projects/{}/apps/{}/redeploy", project_id, app_id),
            &serde_json::json!({}),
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

/// Resize a single PVC of an app. Returns the updated PVC info.
pub async fn resize_pvc(
    client: &Client,
    project_id: &Uuid,
    app_id: &Uuid,
    pvc_name: &str,
    size: &str,
) -> crate::error::Result<PvcInfoResponse> {
    client
        .put(
            &format!(
                "/api/projects/{}/apps/{}/pvcs/{}/resize",
                project_id, app_id, pvc_name
            ),
            &serde_json::json!({ "size": size }),
        )
        .await
}

/// PVCs attached to an app.
pub async fn list_pvcs(
    client: &Client,
    project_id: &Uuid,
    app_id: &Uuid,
) -> crate::error::Result<Vec<PvcInfoResponse>> {
    client
        .get(&format!(
            "/api/projects/{}/apps/{}/pvcs",
            project_id, app_id
        ))
        .await
}

pub async fn list_backups(
    client: &Client,
    project_id: &Uuid,
    app_id: &Uuid,
) -> crate::error::Result<AppBackupListResponse> {
    client
        .get(&format!(
            "/api/projects/{}/apps/{}/backups",
            project_id, app_id
        ))
        .await
}

pub async fn create_backup(
    client: &Client,
    project_id: &Uuid,
    app_id: &Uuid,
) -> crate::error::Result<AppBackupOperation> {
    client
        .post(
            &format!("/api/projects/{}/apps/{}/backups", project_id, app_id),
            &serde_json::json!({}),
        )
        .await
}

pub async fn get_env(
    client: &Client,
    project_id: &Uuid,
    app_id: &Uuid,
) -> crate::error::Result<Vec<EnvVar>> {
    client
        .get(&format!(
            "/api/projects/{}/apps/{}/env",
            project_id, app_id
        ))
        .await
}

/// Replaces the app's whole env secret; returns the stored vars.
pub async fn update_env(
    client: &Client,
    project_id: &Uuid,
    app_id: &Uuid,
    vars: &[EnvVar],
) -> crate::error::Result<Vec<EnvVar>> {
    client
        .put(
            &format!("/api/projects/{}/apps/{}/env", project_id, app_id),
            &vars,
        )
        .await
}

pub async fn restore_backup(
    client: &Client,
    project_id: &Uuid,
    app_id: &Uuid,
    backup_id: &str,
    keep_current_state: bool,
) -> crate::error::Result<AppBackupOperation> {
    client
        .post(
            &format!(
                "/api/projects/{}/apps/{}/backups/{}/restore",
                project_id, app_id, backup_id
            ),
            &serde_json::json!({ "keep_current_state_backup": keep_current_state }),
        )
        .await
}

pub async fn delete(
    client: &Client,
    project_id: &Uuid,
    app_id: &Uuid,
) -> crate::error::Result<String> {
    let resp: crate::models::SuccessResponse = client
        .delete(&format!("/api/projects/{}/apps/{}", project_id, app_id))
        .await?;
    Ok(resp.message)
}

/// Rename an app via the shared rename endpoint (same one the web UI uses).
pub async fn rename(
    client: &Client,
    project_id: &Uuid,
    app_id: &Uuid,
    name: &str,
) -> crate::error::Result<serde_json::Value> {
    client
        .put(
            &format!("/api/projects/{}/apps/{}/rename", project_id, app_id),
            &serde_json::json!({ "name": name }),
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
