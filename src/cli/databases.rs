use clap::{Args, Subcommand};

#[derive(Debug, Args)]
#[command(arg_required_else_help = true)]
pub struct DatabaseArgs {
    #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_database_address))]
    pub target: Option<String>,
    #[command(subcommand)]
    pub cmd: Option<DatabaseCommand>,
}

#[allow(dead_code)]
#[derive(Debug, Subcommand)]
pub enum DatabaseCommand {
    #[command(arg_required_else_help = true)]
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
    // ── Target actions: `rabc database <address> <action>` ──
    Get,
    Update {
        #[arg(long)]
        cpu_limit: Option<String>,
        #[arg(long)]
        memory_limit: Option<String>,
        #[arg(long)]
        storage_size: Option<String>,
        #[arg(long)]
        version: Option<String>,
    },
    Delete,
    Status {
        #[arg(long)]
        watch: bool,
    },
    Metrics {
        #[arg(long)]
        watch: bool,
    },
    #[command(subcommand)]
    Backups(BackupCommand),
}

#[derive(Debug, Subcommand)]
#[command(arg_required_else_help = true)]
pub enum BackupCommand {
    List,
    Create,
    #[command(arg_required_else_help = true)]
    Restore {
        #[arg(long)]
        backup_id: String,
        #[arg(long)]
        keep_current: bool,
    },
}

pub async fn handle(args: DatabaseArgs, _config: &crate::config::Config) -> crate::error::Result<()> {
    match (args.target, args.cmd) {
        _ => todo!("databases commands not yet implemented"),
    }
}

pub async fn list_all(
    config: &crate::config::Config,
    project: Option<&str>,
) -> crate::error::Result<()> {
    use crate::api::client::Client;
    let client = Client::new(config)?;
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
        let dbs = crate::api::databases::list(&client, &p.id).await.unwrap_or_default();
        dbs.into_iter()
            .map(move |d| (d.name, path.clone(), d.db_type, d.status, d.storage_size, d.id.to_string()))
            .collect::<Vec<_>>()
    }))
    .await;
    let mut rows: Vec<_> = per_project.into_iter().flatten().collect();
    rows.sort();

    println!("{:<20}  {:<30}  {:<12}  {:<10}  {:<8}  {}", "NAME", "PROJECT", "TYPE", "STATUS", "STORAGE", "ID");
    for (name, project, ty, status, storage, id) in &rows {
        println!("{:<20}  {:<30}  {:<12}  {:<10}  {:<8}  {}", name, project, ty, status, storage, id);
    }
    Ok(())
}
