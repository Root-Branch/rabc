use clap::Subcommand;

#[allow(dead_code)]
#[derive(Debug, Subcommand)]
pub enum BucketsCommand {
    /// List buckets in a project: bucket ls [workspace/] project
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
    /// Show a bucket: bucket show [workspace/] project/bucket
    Show {
        address: String,
    },
    /// Update bucket storage quota: bucket update [workspace/] project/bucket
    Update {
        address: String,
        #[arg(long)]
        storage_size: String,
    },
    /// Delete a bucket: bucket delete [workspace/] project/bucket
    Delete {
        address: String,
    },
    /// Show S3 credentials for a bucket
    Credentials {
        address: String,
    },
    /// Show bucket usage
    Usage {
        address: String,
    },
    #[command(subcommand)]
    Objects(BucketObjectsCommand),
}

#[allow(dead_code)]
#[derive(Debug, Subcommand)]
pub enum BucketObjectsCommand {
    /// List objects: bucket objects ls [workspace/] project/bucket [--prefix]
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
