use clap::Subcommand;

#[allow(dead_code)]
#[derive(Debug, Subcommand)]
pub enum BucketsCommand {
    /// List buckets in a project: bucket list [workspace/] project
    #[command(visible_alias = "ls")]
    List {
        address: String,
    },
    /// Create a bucket: bucket create [workspace/] project/bucket-name
    Create {
        address: String,
        #[arg(long)]
        storage_size: Option<String>,
    },
    /// Show a bucket, including its S3 credentials: bucket show [workspace/] project/bucket
    Show {
        address: String,
    },
    /// Grow bucket storage quota: bucket grow [workspace/] project/bucket
    Grow {
        address: String,
        #[arg(long)]
        storage_size: String,
    },
    /// Delete a bucket: bucket delete [workspace/] project/bucket
    Delete {
        address: String,
    },
    /// Show bucket storage usage vs quota
    Usage {
        address: String,
    },
    #[command(subcommand)]
    Objects(BucketObjectsCommand),
}

#[allow(dead_code)]
#[derive(Debug, Subcommand)]
pub enum BucketObjectsCommand {
    /// List objects: bucket objects list [workspace/] project/bucket [--prefix]
    #[command(visible_alias = "ls")]
    List {
        address: String,
        #[arg(long)]
        prefix: Option<String>,
    },
    /// Upload a local file: bucket objects upload <address> <local> <key>
    Upload {
        address: String,
        local: String,
        key: String,
    },
    /// Download an object: bucket objects download <address> <key> [local]
    Download {
        address: String,
        key: String,
        local: Option<String>,
    },
    /// Delete objects: bucket objects delete <address> <key>...
    Delete {
        address: String,
        keys: Vec<String>,
    },
    /// Create a folder: bucket objects mkdir <address> <folder>
    Mkdir {
        address: String,
        folder: String,
    },
}

pub async fn handle(_cmd: BucketsCommand) -> crate::error::Result<()> {
    todo!("bucket commands not yet implemented")
}
