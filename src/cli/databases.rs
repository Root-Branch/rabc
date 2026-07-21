use clap::Subcommand;

#[allow(dead_code)]
#[derive(Debug, Subcommand)]
pub enum DatabasesCommand {
    List {
        #[arg(long)]
        project_id: String,
    },
    Create {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        name: String,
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
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        database_id: String,
    },
    Update {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        database_id: String,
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
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        database_id: String,
    },
    Status {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        database_id: String,
        #[arg(long)]
        watch: bool,
    },
    Metrics {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        database_id: String,
        #[arg(long)]
        watch: bool,
    },
    #[command(subcommand)]
    Backups(DatabaseBackupsCommand),
}

#[derive(Debug, Subcommand)]
pub enum DatabaseBackupsCommand {
    List {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        database_id: String,
    },
    Create {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        database_id: String,
    },
    Restore {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        database_id: String,
        #[arg(long)]
        backup_id: String,
        #[arg(long)]
        keep_current: bool,
    },
}

pub async fn handle(_cmd: DatabasesCommand) -> crate::error::Result<()> {
    todo!("databases commands not yet implemented")
}
