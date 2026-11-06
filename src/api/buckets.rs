use uuid::Uuid;

use crate::api::client::Client;
use crate::models::*;

pub async fn list(
    client: &Client,
    project_id: &Uuid,
) -> crate::error::Result<Vec<BucketResponse>> {
    client
        .get(&format!("/api/projects/{}/buckets", project_id))
        .await
}

pub async fn get(
    client: &Client,
    project_id: &Uuid,
    bucket_id: &Uuid,
) -> crate::error::Result<BucketResponse> {
    client
        .get(&format!("/api/projects/{}/buckets/{}", project_id, bucket_id))
        .await
}

pub async fn credentials(
    client: &Client,
    project_id: &Uuid,
    bucket_id: &Uuid,
) -> crate::error::Result<BucketCredentialsResponse> {
    client
        .get(&format!(
            "/api/projects/{}/buckets/{}/credentials",
            project_id, bucket_id
        ))
        .await
}
