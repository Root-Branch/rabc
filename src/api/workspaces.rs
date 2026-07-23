use uuid::Uuid;

use crate::api::client::Client;
use crate::models::*;

pub async fn list(client: &Client) -> crate::error::Result<Vec<WorkspaceResponse>> {
    client.get("/api/workspaces").await
}

pub async fn create(
    client: &Client,
    name: &str,
) -> crate::error::Result<WorkspaceResponse> {
    client
        .post(
            "/api/workspaces",
            &CreateWorkspaceRequest {
                name: name.to_string(),
            },
        )
        .await
}

pub async fn get(client: &Client, workspace_id: &Uuid) -> crate::error::Result<WorkspaceResponse> {
    client
        .get(&format!("/api/workspaces/{}", workspace_id))
        .await
}

pub async fn delete(
    client: &Client,
    workspace_id: &Uuid,
) -> crate::error::Result<SuccessResponse> {
    client
        .delete(&format!("/api/workspaces/{}", workspace_id))
        .await
}

pub async fn current_member(
    client: &Client,
    workspace_id: &Uuid,
) -> crate::error::Result<WorkspaceMemberResponse> {
    client
        .get(&format!("/api/workspaces/{}/current-member", workspace_id))
        .await
}
