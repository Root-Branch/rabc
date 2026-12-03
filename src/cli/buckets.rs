use clap::Subcommand;

use crate::cli::address::{self, Address};
use crate::config::Config;

#[allow(dead_code)]
#[derive(Debug, Subcommand)]
pub enum BucketsCommand {
    /// List buckets in a project: bucket list [workspace/] project
    List {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_bucket_address))]
        address: String,
    },
    /// Create a bucket: bucket create [workspace/] project/bucket-name
    Create {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_bucket_address))]
        address: String,
        #[arg(long)]
        storage_size: Option<String>,
    },
    /// Show a bucket, including its S3 credentials: bucket show [workspace/] project/bucket
    Show {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_bucket_address))]
        address: String,
    },
    /// Grow bucket storage quota: bucket grow [workspace/] project/bucket
    Grow {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_bucket_address))]
        address: String,
        #[arg(long)]
        storage_size: String,
    },
    /// Delete a bucket: bucket delete [workspace/] project/bucket
    Delete {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_bucket_address))]
        address: String,
    },
    /// Show bucket storage usage vs quota
    Usage {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_bucket_address))]
        address: String,
    },
    #[command(subcommand)]
    Objects(BucketObjectsCommand),
}

#[allow(dead_code)]
#[derive(Debug, Subcommand)]
pub enum BucketObjectsCommand {
    /// List objects: bucket objects list [workspace/] project/bucket [--prefix]
    List {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_bucket_address))]
        address: String,
        #[arg(long)]
        prefix: Option<String>,
    },
    /// Upload a local file: bucket objects upload <address> <local> <key>
    Upload {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_bucket_address))]
        address: String,
        local: String,
        key: String,
    },
    /// Download an object: bucket objects download <address> <key> [local]
    Download {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_bucket_address))]
        address: String,
        key: String,
        local: Option<String>,
    },
    /// Delete objects: bucket objects delete <address> <key>...
    Delete {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_bucket_address))]
        address: String,
        keys: Vec<String>,
    },
    /// Create a folder: bucket objects mkdir <address> <folder>
    Mkdir {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_bucket_address))]
        address: String,
        folder: String,
    },
}

pub async fn handle(cmd: BucketsCommand, config: &Config) -> crate::error::Result<()> {
    match cmd {
        BucketsCommand::List { address } => list(address, config).await,
        BucketsCommand::Show { address } => show(address, config).await,
        _ => todo!("bucket commands not yet implemented"),
    }
}

async fn list(address: String, config: &Config) -> crate::error::Result<()> {
    let client = crate::api::client::Client::new(config)?;
    let addr = Address::parse_project(&address)?;
    let project = address::resolve_project(&client, config, &addr).await?;
    let buckets = crate::api::buckets::list(&client, &project.id).await?;

    let mut name_w = 4;    // "NAME".len()
    let mut status_w = 6;  // "STATUS".len()
    let mut size_w = 6;    // "STORAGE".len()
    for b in &buckets {
        name_w = name_w.max(b.name.len());
        status_w = status_w.max(b.status.len());
        size_w = size_w.max(b.storage_size.len());
    }

    println!(
        "{:<name_w$}  {:<status_w$}  {:<size_w$}  {}",
        "NAME", "STATUS", "STORAGE", "ID",
        name_w = name_w, status_w = status_w, size_w = size_w,
    );
    for b in &buckets {
        println!(
            "{:<name_w$}  {:<status_w$}  {:<size_w$}  {}",
            b.name, b.status, b.storage_size, b.id,
            name_w = name_w, status_w = status_w, size_w = size_w,
        );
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
