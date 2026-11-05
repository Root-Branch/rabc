use clap::Subcommand;

#[allow(dead_code)]
#[derive(Debug, Subcommand)]
pub enum DatabasesCommand {
    /// List databases in a project: db list [workspace/] project
    #[command(visible_alias = "ls")]
    List {
        address: String,
    },
    /// Create a database: db create [workspace/] project/db-name
    Create {
        address: String,
        #[arg(long)]
        db_type: String,
        #[arg(long)]
        version: String,
        #[arg(long)]
        storage_size: String,
        #[arg(long)]
        cpu_limit: Option<String>,
        #[arg(long)]
        memory_limit: Option<String>,
        #[arg(long)]
        instances: Option<i32>,
    },
    Get {
        address: String,
    },
    Update {
        address: String,
        #[arg(long)]
        cpu_limit: Option<String>,
        #[arg(long)]
        memory_limit: Option<String>,
        #[arg(long)]
        storage_size: Option<String>,
        #[arg(long)]
        version: Option<String>,
    },
    Delete {
        address: String,
    },
    Status {
        address: String,
        #[arg(long)]
        watch: bool,
    },
    Metrics {
        address: String,
        #[arg(long)]
        watch: bool,
    },
    #[command(subcommand)]
    Backups(DatabaseBackupsCommand),
}

#[derive(Debug, Subcommand)]
pub enum DatabaseBackupsCommand {
    #[command(visible_alias = "ls")]
    List {
        address: String,
    },
    Create {
        address: String,
    },
    Restore {
        address: String,
        #[arg(long)]
        backup_id: String,
        #[arg(long)]
        keep_current: bool,
    },
}

pub async fn handle(_cmd: DatabasesCommand) -> crate::error::Result<()> {
    todo!("databases commands not yet implemented")
}
