use clap::{Args, Subcommand};

use crate::config::Config;

#[derive(Debug, Args)]
#[command(arg_required_else_help = true)]
pub struct DatabaseArgs {
    #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_database_address))]
    pub target: Option<String>,
    #[command(subcommand)]
    pub cmd: Option<DatabaseCommand>,
}

#[derive(Debug, Subcommand)]
pub enum DatabaseCommand {
    // ── Target-less: `rabc database create ...` (not implemented yet) ──
    Create,
    // ── Target actions: `rabc database <address> <action>` ──
    Show {
        /// Print credentials (username, password, full connection strings)
        #[arg(long)]
        reveal: bool,
    },
    Rename {
        new_name: String,
    },
    Delete,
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
    Deployments,
    #[command(arg_required_else_help = true)]
    Logs {
        /// Deployment selector: `[run][~N]` — e.g. `~1` = previous deployment
        /// (databases have runtime logs only, no build logs)
        spec: Option<String>,
        #[arg(long, default_value = "100")]
        tail: i64,
        #[arg(long)]
        head: Option<i64>,
        #[arg(long)]
        since: Option<String>,
        #[arg(long, short = 'f')]
        watch: bool,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        duration: Option<String>,
    },
    Metrics {
        #[arg(long, short = 'f')]
        watch: bool,
    },
}

pub async fn handle(args: DatabaseArgs, config: &Config) -> crate::error::Result<()> {
    match (args.target, args.cmd) {
        (None, None) => unreachable!("arg_required_else_help"),
        (None, Some(DatabaseCommand::Create)) => Err(crate::error::Error::Config(
            "`database create` is not implemented yet".to_string(),
        )),
        (None, Some(cmd)) => Err(crate::error::Error::Config(format!(
            "`database {}` needs a target: rabc database <address> {}",
            cmd_name(&cmd),
            cmd_name(&cmd)
        ))),
        // Bare target defaults to show: `rabc database mydb`
        (Some(address), None) => show(&address, config, false).await,
        (Some(address), Some(cmd)) => match cmd {
            DatabaseCommand::Create => Err(crate::error::Error::Config(
                "`database create` does not take a target: rabc database create <project> <name>"
                    .to_string(),
            )),
            DatabaseCommand::Show { reveal } => show(&address, config, reveal).await,
            DatabaseCommand::Rename { new_name } => rename(&address, config, &new_name).await,
            DatabaseCommand::Delete => delete(&address, config).await,
            DatabaseCommand::Update {
                cpu_limit,
                memory_limit,
                storage_size,
                version,
            } => update(&address, config, cpu_limit, memory_limit, storage_size, version).await,
            DatabaseCommand::Deployments => deployments(&address, config).await,
            DatabaseCommand::Logs {
                spec,
                tail,
                head,
                since,
                watch,
                json,
                duration,
            } => logs(
                &address,
                config,
                spec,
                tail,
                head,
                since,
                watch,
                json,
                duration,
            )
            .await,
            DatabaseCommand::Metrics { watch } => metrics(&address, config, watch).await,
        },
    }
}

fn cmd_name(cmd: &DatabaseCommand) -> &'static str {
    match cmd {
        DatabaseCommand::Create => "create",
        DatabaseCommand::Show { .. } => "show",
        DatabaseCommand::Rename { .. } => "rename",
        DatabaseCommand::Delete => "delete",
        DatabaseCommand::Update { .. } => "update",
        DatabaseCommand::Deployments => "deployments",
        DatabaseCommand::Logs { .. } => "logs",
        DatabaseCommand::Metrics { .. } => "metrics",
    }
}

async fn resolve(
    config: &Config,
    address: &str,
) -> crate::error::Result<(
    crate::api::client::Client,
    crate::cli::address::ResolvedDatabase,
)> {
    let client = crate::api::client::Client::new(config)?;
    let addr = crate::cli::address::Address::parse_database(address)?;
    let resolved = crate::cli::address::resolve_database(&client, config, &addr).await?;
    Ok((client, resolved))
}

/// Mask the userinfo (`user:password@`) of a connection string, keeping
/// scheme, host, port and path visible: `scheme://***:***@host:5432/db`.
fn mask_connection_string(s: &str) -> String {
    let Some(scheme_end) = s.find("://") else {
        return "***".to_string();
    };
    let rest = &s[scheme_end + 3..];
    match rest.find('@') {
        Some(at) => format!("{}://***:***@{}", &s[..scheme_end], &rest[at + 1..]),
        None => s.to_string(),
    }
}

async fn show(address: &str, config: &Config, reveal: bool) -> crate::error::Result<()> {
    let (client, resolved) = resolve(config, address).await?;
    let d = crate::api::databases::get(&client, &resolved.project_id, &resolved.id).await?;

    println!("address:     {}", resolved.path);
    println!("id:          {}", d.id);
    println!("name:        {}", d.name);
    println!("type:        {}", d.db_type);
    println!("status:      {}", d.status);
    if let Some(v) = &d.version {
        println!("version:     {}", v);
    }
    println!("storage:     {}", d.storage_size);
    println!("chart:       {}", d.chart_version);
    println!("cpu:         {}", d.cpu_limit);
    println!("memory:      {}", d.memory_limit);
    println!("host:        {}", d.host);
    println!("port:        {}", d.port);
    println!("database:    {}", d.database_name);
    if reveal {
        println!("username:    {}", d.username);
        println!("password:    {}", d.password);
        println!("connect:     {}", d.connection_string);
        if !d.internal_connection_string.is_empty() {
            println!("connect (in-cluster): {}", d.internal_connection_string);
        }
    } else {
        println!("username:    ***");
        println!("connect:     {}", mask_connection_string(&d.connection_string));
        println!("(credentials hidden — use --reveal to show them)");
    }
    Ok(())
}

async fn rename(address: &str, config: &Config, new_name: &str) -> crate::error::Result<()> {
    let (client, resolved) = resolve(config, address).await?;
    let resp =
        crate::api::databases::rename(&client, &resolved.project_id, &resolved.id, new_name)
            .await?;
    let name = resp["name"].as_str().unwrap_or(new_name);
    println!("Database {} renamed to \"{}\"", resolved.path, name);
    Ok(())
}

async fn delete(address: &str, config: &Config) -> crate::error::Result<()> {
    use crate::cli::prompt::confirm;
    let (client, resolved) = resolve(config, address).await?;
    let d = crate::api::databases::get(&client, &resolved.project_id, &resolved.id).await?;

    println!(
        "\x1b[33mWarning: deleting {} ({}) — type {}, status {}, storage {}\x1b[0m",
        resolved.path, d.id, d.db_type, d.status, d.storage_size
    );
    println!("\x1b[33m  all data in this database will be lost\x1b[0m");
    if !confirm("Continue with deletion? [y/N]: ")? {
        println!("Cancelled.");
        return Ok(());
    }
    if !confirm(&format!(
        "\x1b[31mDelete {}? This cannot be undone. [y/N]: \x1b[0m",
        resolved.path
    ))? {
        println!("Cancelled.");
        return Ok(());
    }

    let message = crate::api::databases::delete(&client, &resolved.project_id, &resolved.id).await?;
    println!("{}: {}", resolved.path, message);
    Ok(())
}

async fn update(
    address: &str,
    config: &Config,
    cpu_limit: Option<String>,
    memory_limit: Option<String>,
    storage_size: Option<String>,
    version: Option<String>,
) -> crate::error::Result<()> {
    if cpu_limit.is_none() && memory_limit.is_none() && storage_size.is_none() && version.is_none()
    {
        return Err(crate::error::Error::Config(
            "nothing to update: pass --cpu-limit, --memory-limit, --storage-size and/or --version"
                .to_string(),
        ));
    }
    let (client, resolved) = resolve(config, address).await?;
    let req = crate::models::UpdateDatabaseRequest {
        cpu_limit,
        memory_limit,
        storage_size,
        version,
        chart_version: None,
    };
    let message =
        crate::api::databases::update(&client, &resolved.project_id, &resolved.id, &req).await?;
    println!("{}: {}", resolved.path, message);
    Ok(())
}

async fn deployments(address: &str, config: &Config) -> crate::error::Result<()> {
    let (client, resolved) = resolve(config, address).await?;
    let ds =
        crate::api::databases::list_deployments(&client, &resolved.project_id, &resolved.id)
            .await?;
    crate::cli::apps::deployments::print_deployment_table(&ds);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn logs(
    address: &str,
    config: &Config,
    spec: Option<String>,
    tail: i64,
    head: Option<i64>,
    since: Option<String>,
    watch: bool,
    json: bool,
    duration: Option<String>,
) -> crate::error::Result<()> {
    use crate::cli::apps::logs::{self, LogKind, LogsOptions};

    let (client, resolved) = resolve(config, address).await?;

    let (kind, recency) = logs::parse_log_spec(spec.as_deref())?;
    if kind == LogKind::Build {
        return Err(crate::error::Error::Config(
            "databases only have runtime logs (no build logs); drop `build` from the spec"
                .to_string(),
        ));
    }
    let opts = LogsOptions {
        tail,
        head,
        since,
        watch,
        pod: None,
        json,
        duration,
        kind,
    };

    let deployments =
        crate::api::databases::list_deployments(&client, &resolved.project_id, &resolved.id)
            .await?;
    let deployment = match &recency {
        Some(s) => logs::resolve_deployment_spec(&deployments, s, "database", &resolved.path)?,
        None => deployments
            .iter()
            .find(|d| d.deploy_status == "active")
            .or_else(|| deployments.iter().max_by_key(|d| d.started_at))
            .ok_or_else(|| {
                crate::error::Error::Config(format!(
                    "database {} has no deployments",
                    resolved.path
                ))
            })?,
    };
    let deployment_id = deployment.id;

    let body = crate::api::databases::deployment_logs(
        &client,
        &resolved.project_id,
        &resolved.id,
        &deployment_id,
    )
    .await?;
    if watch {
        let stream_path = format!(
            "/api/projects/{}/databases/{}/deployments/{}/logs/runtime/stream",
            resolved.project_id, resolved.id, deployment_id
        );
        logs::watch_logs(&client, &resolved.path, deployment_id, &body, &stream_path, &opts).await
    } else {
        logs::snapshot_logs(&resolved.path, deployment_id, &body, &opts)?;
        Ok(())
    }
}

async fn metrics(address: &str, config: &Config, watch: bool) -> crate::error::Result<()> {
    let (client, resolved) = resolve(config, address).await?;
    crate::cli::metrics::run(
        &client,
        &format!(
            "/api/projects/{}/databases/{}/metrics",
            resolved.project_id, resolved.id
        ),
        &resolved.path,
        watch,
    )
    .await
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

#[cfg(test)]
mod tests {
    use super::mask_connection_string;

    #[test]
    fn masks_userinfo_but_keeps_target() {
        assert_eq!(
            mask_connection_string(
                "postgresql://usr_abc:secretpw@pg.example.io:5432/db_123?sslmode=require"
            ),
            "postgresql://***:***@pg.example.io:5432/db_123?sslmode=require"
        );
        assert_eq!(
            mask_connection_string("mysql://root:hunter2@db.internal/db"),
            "mysql://***:***@db.internal/db"
        );
        // no scheme: hide everything (could still contain a secret)
        assert_eq!(mask_connection_string("db.internal:5432/db"), "***");
        assert_eq!(mask_connection_string("not-a-url"), "***");
    }
}
