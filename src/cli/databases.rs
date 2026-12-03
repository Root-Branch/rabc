use clap::Subcommand;

#[allow(dead_code)]
#[derive(Debug, Subcommand)]
pub enum DatabasesCommand {
    /// List databases in a project: db list [workspace/] project
    List {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_database_address))]
        address: String,
    },
    /// Create a database: db create [workspace/] project/db-name
    Create {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_database_address))]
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
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_database_address))]
        address: String,
    },
    Update {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_database_address))]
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
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_database_address))]
        address: String,
    },
    Status {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_database_address))]
        address: String,
        #[arg(long)]
        watch: bool,
    },
    Metrics {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_database_address))]
        address: String,
        #[arg(long)]
        watch: bool,
    },
    #[command(subcommand)]
    Backups(DatabaseBackupsCommand),
}

#[derive(Debug, Subcommand)]
pub enum DatabaseBackupsCommand {
    List {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_database_address))]
        address: String,
    },
    Create {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_database_address))]
        address: String,
    },
    Restore {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_database_address))]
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
