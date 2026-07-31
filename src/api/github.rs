use crate::api::client::Client;
use crate::models::{GitHubRepo, GitHubReposResponse, GitHubStatus};

pub async fn status(client: &Client) -> crate::error::Result<GitHubStatus> {
    client.get("/api/github/status").await
}

pub async fn repos(
    client: &Client,
    search: Option<&str>,
) -> crate::error::Result<Vec<GitHubRepo>> {
    let mut path = "/api/github/repos".to_string();
    if let Some(q) = search {
        path = format!("/api/github/repos?search={}", q);
    }
    let resp: GitHubReposResponse = client.get(&path).await?;
    Ok(resp.repos)
}
