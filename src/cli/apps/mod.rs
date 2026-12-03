pub mod browse;
pub mod logs;
pub mod shell;

use clap::Subcommand;

use crate::config::Config;

#[derive(Debug, Subcommand)]
pub enum AppsCommand {
    /// List apps, optionally scoped to a project address
    List {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_project_address))]
        address: Option<String>,
    },
    /// Create an app; the address is [workspace/] project/new-app-name
    Create {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_app_address))]
        address: String,
        #[arg(long)]
        name: String,
        #[arg(long)]
        domain: String,
        #[arg(long)]
        port: u16,
        #[arg(long)]
        image: Option<String>,
        #[arg(long, default_value = "generic-app")]
        service_type: String,
        #[arg(long, default_value = "500m")]
        cpu_limit: String,
        #[arg(long, default_value = "512Mi")]
        memory_limit: String,
        #[arg(long)]
        repo_url: Option<String>,
        #[arg(long)]
        branch: Option<String>,
    },
    Show {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_app_address))]
        address: String,
    },
    Delete {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_app_address))]
        address: String,
    },
    Redeploy {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_app_address))]
        address: String,
    },
    Start {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_app_address))]
        address: String,
    },
    Stop {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_app_address))]
        address: String,
    },
    Scale {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_app_address))]
        address: String,
        #[arg(long)]
        replicas: i32,
    },
    Deployments {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_app_address))]
        address: String,
        #[command(subcommand)]
        cmd: DeploymentsSubCommand,
    },
    /// Show app logs (last N lines by default); --watch streams live
    Logs {
        /// App address ([workspace/] [project/] app)
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_app_address))]
        address: String,
        /// Show the last N lines (default 100)
        #[arg(long, default_value = "100")]
        tail: i64,
        /// Show the first N lines instead of the tail
        #[arg(long)]
        head: Option<i64>,
        /// Only show logs newer than this (e.g. 30s, 5m, 1h, 2d)
        #[arg(long)]
        since: Option<String>,
        /// Follow live logs (SSE stream)
        #[arg(long, short = 'f')]
        watch: bool,
        /// Filter to a single pod
        #[arg(long)]
        pod: Option<String>,
        /// Use a specific deployment id instead of the active one
        #[arg(long)]
        deployment: Option<String>,
        /// Emit NDJSON ({"pod","line"} per line) for scripting/agents
        #[arg(long)]
        json: bool,
        /// With --watch, stop after this long (e.g. 10s, 5m) instead of following forever
        #[arg(long)]
        duration: Option<String>,
    },
    Volume {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_app_address))]
        address: String,
        #[command(subcommand)]
        cmd: VolumeSubCommand,
    },
    VarnishClear {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_app_address))]
        address: String,
    },
    /// Browse the container filesystem interactively (FTP-style file manager)
    Browse {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_app_address))]
        address: String,
        #[arg(long)]
        container: Option<String>,
        #[arg(long)]
        pod: Option<String>,
        #[arg(long)]
        path: Option<String>,
    },
    Shell {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_app_address))]
        address: String,
        #[arg(long)]
        container: Option<String>,
        #[arg(long)]
        pod: Option<String>,
        #[arg(long)]
        shell: Option<String>,
    },
    Exec {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_app_address))]
        address: String,
        #[arg(long)]
        container: Option<String>,
        #[arg(long)]
        pod: Option<String>,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, required = true)]
        command: Vec<String>,
    },
    /// Copy between local and remote; one side must be <address>:<path>
    Cp {
        src: String,
        dst: String,
        #[arg(long)]
        container: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum VolumeSubCommand {
    List,
    Resize {
        #[arg(long)]
        pvc_name: String,
        #[arg(long)]
        size: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum DeploymentsSubCommand {
    List,
    Get {
        #[arg(long)]
        deployment_id: String,
    },
    Rollback {
        #[arg(long)]
        deployment_id: String,
    },
    Logs {
        #[arg(long)]
        deployment_id: String,
        #[arg(long, default_value = "build")]
        kind: String,
        #[arg(long)]
        stream: bool,
    },
}

#[derive(Debug, clap::ValueEnum, Clone)]
pub enum OnOff {
    On,
    Off,
}

pub async fn handle(cmd: AppsCommand, config: &Config) -> crate::error::Result<()> {
    match cmd {
        AppsCommand::List { address } => list(address, config).await,
        AppsCommand::Create { .. } => todo!("apps create"),
        AppsCommand::Show { address } => show(address, config).await,
        AppsCommand::Delete { .. } => todo!("apps delete"),
        AppsCommand::Redeploy { .. }
        | AppsCommand::Start { .. }
        | AppsCommand::Stop { .. }
        | AppsCommand::Scale { .. }
        | AppsCommand::Deployments { .. } => todo!("apps lifecycle commands not yet implemented"),
        AppsCommand::Logs {
            address,
            tail,
            head,
            since,
            watch,
            pod,
            deployment,
            json,
            duration,
        } => {
            logs::run_logs(
                config,
                &address,
                logs::LogsOptions {
                    tail,
                    head,
                    since,
                    watch,
                    pod,
                    deployment,
                    json,
                    duration,
                },
            )
            .await
        }
        AppsCommand::Volume { .. } | AppsCommand::VarnishClear { .. } => {
            todo!("apps storage commands not yet implemented")
        }
        AppsCommand::Browse {
            address,
            container,
            pod,
            path,
        } => browse::run_browse(config, address, container, pod, path).await,
        AppsCommand::Shell {
            address,
            container,
            pod,
            shell,
        } => shell::run_shell(config, address, container, pod, shell).await,
        AppsCommand::Exec {
            address,
            container,
            pod,
            command,
        } => shell::run_exec(config, address, container, pod, command).await,
        AppsCommand::Cp { src, dst, container } => {
            shell::run_cp(config, src, dst, container).await
        }
    }
}

async fn list(address: Option<String>, config: &Config) -> crate::error::Result<()> {
    let client = crate::api::client::Client::new(config)?;

    // One summary request covers every project; filter if an address was given.
    let project_filter = match &address {
        Some(raw) => {
            let addr = crate::cli::address::Address::parse_project(raw)?;
            Some(crate::cli::address::resolve_project(&client, config, &addr).await?.id)
        }
        None => None,
    };

    let workspaces = crate::api::workspaces::list(&client).await?;
    let projects = crate::api::projects::list(&client).await?;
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
    let path_by_project: std::collections::HashMap<uuid::Uuid, String> = projects
        .iter()
        .map(|p| (p.id, project_path(p)))
        .collect();

    let apps = crate::api::apps::list_all(&client).await?;
    let mut rows: Vec<(String, String)> = apps
        .iter()
        .filter(|a| project_filter.is_none_or(|pid| pid == a.project_id))
        .filter_map(|a| {
            path_by_project
                .get(&a.project_id)
                .map(|p| (format!("{}/{}", p, a.name), a.id.to_string()))
        })
        .collect();
    rows.sort();

    let mut name_w = 4; // "NAME".len()
    for (name, _) in &rows {
        name_w = name_w.max(name.len());
    }
    println!("{:<name_w$}  {}", "NAME", "ID", name_w = name_w);
    for (name, id) in &rows {
        println!("{:<name_w$}  {}", name, id, name_w = name_w);
    }
    Ok(())
}

async fn show(address: String, config: &Config) -> crate::error::Result<()> {
    let client = crate::api::client::Client::new(config)?;
    let addr = crate::cli::address::Address::parse_app(&address)?;
    let resolved = crate::cli::address::resolve_app(&client, config, &addr).await?;
    let a = crate::api::apps::get(&client, &resolved.project_id, &resolved.id).await?;

    println!("address:     {}", resolved.path);
    println!("id:          {}", a.id);
    println!("name:        {}", a.name);
    println!("service:     {}", a.service_type);
    println!("status:      {}", a.status);
    println!("domain:      {}", a.domain);
    println!("port:        {}", a.port);
    println!("image:       {}", a.image);
    println!("replicas:    {}", a.replicas);
    println!("cpu:         {}", a.cpu_limit);
    println!("memory:      {}", a.memory_limit);
    Ok(())
}
