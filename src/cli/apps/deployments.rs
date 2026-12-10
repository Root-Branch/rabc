use crate::api::client::Client;
use crate::cli::address::{Address, resolve_app};
use crate::config::Config;

pub async fn run(config: &Config, address: &str) -> crate::error::Result<()> {
    let client = Client::new(config)?;
    let addr = Address::parse_app(address)?;
    let resolved = resolve_app(&client, config, &addr).await?;
    list(&client, &resolved).await
}

async fn list(
    client: &Client,
    resolved: &crate::cli::address::ResolvedApp,
) -> crate::error::Result<()> {
    let deployments =
        crate::api::apps::list_deployments(client, &resolved.project_id, &resolved.id).await?;
    print_deployment_table(&deployments);
    Ok(())
}

/// Shared deployment table (apps and databases use the same shape).
pub(crate) fn print_deployment_table(deployments: &[crate::models::DeploymentResponse]) {
    let mut rows: Vec<_> = deployments.iter().collect();
    rows.sort_by_key(|d| d.started_at);

    println!(
        "{:<3} {:<9} {:<10} {:<10} {:<12} {:<8} {:<20} {}",
        "", "ID", "STATUS", "BUILD", "TRIGGER", "COMMIT", "STARTED", "BRANCH"
    );
    for d in rows {
        let active = if d.deploy_status == "active" { "●" } else { "" };
        println!(
            "{:<3} {:<9} {:<10} {:<10} {:<12} {:<8} {:<20} {}",
            active,
            &d.id.to_string()[..8],
            d.deploy_status,
            d.build_status,
            d.trigger_type,
            d.commit_sha.as_deref().map(|s| &s[..8.min(s.len())]).unwrap_or("-"),
            d.started_at
                .map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string())
                .unwrap_or_else(|| "-".into()),
            d.branch.as_deref().unwrap_or("-"),
        );
    }
}
