use clap::{Args, Subcommand};

use crate::cli::address::{self, Address};
use crate::config::Config;

#[derive(Debug, Args)]
#[command(arg_required_else_help = true)]
pub struct BucketArgs {
    #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_bucket_address))]
    pub target: Option<String>,
    #[command(subcommand)]
    pub cmd: Option<BucketCommand>,
}

#[allow(dead_code)]
#[derive(Debug, Subcommand)]
pub enum BucketCommand {
    #[command(arg_required_else_help = true)]
    Create {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_bucket_address))]
        address: String,
        #[arg(long)]
        storage_size: Option<String>,
    },
    // ── Target actions: `rabc bucket <address> <action>` ──
    Show,
    Grow {
        #[arg(long)]
        storage_size: String,
    },
    Delete,
    Usage,
    #[command(subcommand)]
    Objects(BucketObjectsCommand),
}

#[allow(dead_code)]
#[derive(Debug, Subcommand)]
#[command(arg_required_else_help = true)]
pub enum BucketObjectsCommand {
    #[command(arg_required_else_help = true)]
    List {
        #[arg(long)]
        prefix: Option<String>,
    },
    #[command(arg_required_else_help = true)]
    Upload {
        local: String,
        key: String,
    },
    #[command(arg_required_else_help = true)]
    Download {
        key: String,
        local: Option<String>,
    },
    #[command(arg_required_else_help = true)]
    Delete { keys: Vec<String> },
    #[command(arg_required_else_help = true)]
    Mkdir { folder: String },
}

pub async fn handle(args: BucketArgs, config: &Config) -> crate::error::Result<()> {
    match (args.target, args.cmd) {
        (None, None) => unreachable!("arg_required_else_help"),
        // Bare target defaults to show
        (Some(address), None) => show(address, config).await,
        (Some(address), Some(BucketCommand::Show)) => show(address, config).await,
        _ => todo!("bucket commands not yet implemented"),
    }
}

pub async fn list_all(config: &Config, project: Option<&str>) -> crate::error::Result<()> {
    let client = crate::api::client::Client::new(config)?;
    let mut projects = crate::api::projects::list(&client).await?;
    if let Some(addr) = project {
        let parsed = crate::cli::address::Address::parse_project(addr)?;
        let resolved = crate::cli::address::resolve_project(&client, config, &parsed).await?;
        projects.retain(|p| p.id == resolved.id);
        if projects.is_empty() {
            println!("no project matching {}", addr);
            return Ok(());
        }
    }
    let workspaces = crate::api::workspaces::list(&client).await?;
    let ws_by_id: std::collections::HashMap<uuid::Uuid, String> = workspaces
        .iter()
        .map(|ws| (ws.id, format!("{}/{}", ws.owner_username, ws.name)))
        .collect();
    let project_path = |p: &crate::models::ProjectResponse| -> String {
        match p.workspace_id.and_then(|id| ws_by_id.get(&id)) {
            Some(ws) => format!("{}/{}", ws, p.name),
            None => p.name.clone(),
        }
    };

    let per_project = futures::future::join_all(projects.iter().map(|p| async {
        let path = project_path(p);
        let buckets = crate::api::buckets::list(&client, &p.id).await.unwrap_or_default();
        buckets
            .into_iter()
            .map(move |b| (b.name, path.clone(), b.status, b.storage_size, b.id.to_string()))
            .collect::<Vec<_>>()
    }))
    .await;
    let mut rows: Vec<_> = per_project.into_iter().flatten().collect();
    rows.sort();

    println!(
        "{:<20}  {:<30}  {:<10}  {:<8}  {}",
        "NAME", "PROJECT", "STATUS", "STORAGE", "ID"
    );
    for (name, project, status, size, id) in &rows {
        println!("{:<20}  {:<30}  {:<10}  {:<8}  {}", name, project, status, size, id);
    }
    Ok(())
}

async fn show(address: String, config: &Config) -> crate::error::Result<()> {
    let client = crate::api::client::Client::new(config)?;
    let addr = Address::parse_app(&address)?;
    let bucket = address::resolve_bucket(&client, config, &addr).await?;
    let b = crate::api::buckets::get(&client, &bucket.project_id, &bucket.id).await?;
    let creds =
        crate::api::buckets::credentials(&client, &bucket.project_id, &bucket.id).await?;

    println!("address:        {}", bucket.path);
    println!("id:             {}", b.id);
    println!("name:           {}", b.name);
    println!("status:         {}", b.status);
    println!("bucket:         {}", b.bucket_name);
    println!("storage:        {}", b.storage_size);
    println!("website:        {}", b.website_url);
    println!("created:        {}", b.created_at);
    println!("\nS3 credentials:");
    println!("  endpoint:         {}", creds.endpoint);
    println!("  region:           {}", creds.region);
    println!("  bucket:           {}", creds.bucket_name);
    println!("  access key id:    {}", creds.access_key_id);
    println!("  secret access key: {}", creds.secret_access_key);
    Ok(())
}
