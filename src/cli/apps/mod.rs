pub mod config;
pub mod shell;
pub mod sync;

use clap::Subcommand;

use crate::config::Config;

#[derive(Debug, Subcommand)]
pub enum AppsCommand {
    /// List apps, optionally scoped to a project address
    #[command(visible_alias = "ls")]
    List {
        address: Option<String>,
    },
    /// Create an app; the address is [workspace/] project/new-app-name
    Create {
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
        address: String,
    },
    Update {
        address: String,
        #[arg(long)]
        domain: Option<String>,
        #[arg(long)]
        cpu_limit: Option<String>,
        #[arg(long)]
        memory_limit: Option<String>,
        #[arg(long)]
        image: Option<String>,
        #[arg(long)]
        tag: Option<String>,
    },
    Delete {
        address: String,
    },
    Redeploy {
        address: String,
    },
    Start {
        address: String,
    },
    Stop {
        address: String,
    },
    Scale {
        address: String,
        #[arg(long)]
        replicas: i32,
    },
    Rebuild {
        address: String,
    },
    Builds {
        address: String,
        #[command(subcommand)]
        cmd: BuildsSubCommand,
    },
    Deployments {
        address: String,
        #[command(subcommand)]
        cmd: DeploymentsSubCommand,
    },
    Logs {
        address: String,
    },
    Status {
        address: String,
        #[arg(long)]
        watch: bool,
    },
    Events {
        address: String,
    },
    Volume {
        address: String,
        #[command(subcommand)]
        cmd: VolumeSubCommand,
    },
    VarnishClear {
        address: String,
    },
    #[command(subcommand)]
    Config(config::AppConfigCommand),
    Shell {
        address: String,
        #[arg(long)]
        container: Option<String>,
        #[arg(long)]
        pod: Option<String>,
        #[arg(long)]
        shell: Option<String>,
    },
    Exec {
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
    Pull {
        address: String,
        remote: String,
        local: Option<String>,
        #[arg(long)]
        container: Option<String>,
    },
    Push {
        address: String,
        local: String,
        remote: String,
        #[arg(long)]
        container: Option<String>,
    },
    Sync {
        address: String,
        local: String,
        remote: String,
        #[arg(long)]
        container: Option<String>,
        #[arg(long, default_value = "keep-both")]
        on_conflict: String,
        #[arg(long)]
        no_delete: bool,
        #[arg(long)]
        watch: bool,
        #[arg(long, default_value_t = 2)]
        poll: u64,
        #[arg(long)]
        state: Option<String>,
        #[arg(long)]
        reset_state: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum BuildsSubCommand {
    #[command(visible_alias = "ls")]
    List,
    Status {
        #[arg(long)]
        run_name: String,
    },
    Logs {
        #[arg(long)]
        run_name: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum VolumeSubCommand {
    #[command(visible_alias = "ls")]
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
    #[command(visible_alias = "ls")]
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
        AppsCommand::Update { .. } => todo!("apps update"),
        AppsCommand::Delete { .. } => todo!("apps delete"),
        AppsCommand::Redeploy { .. }
        | AppsCommand::Start { .. }
        | AppsCommand::Stop { .. }
        | AppsCommand::Scale { .. }
        | AppsCommand::Rebuild { .. }
        | AppsCommand::Builds { .. }
        | AppsCommand::Deployments { .. }
        | AppsCommand::Logs { .. }
        | AppsCommand::Status { .. }
        | AppsCommand::Events { .. } => todo!("apps lifecycle commands not yet implemented"),
        AppsCommand::Volume { .. } | AppsCommand::VarnishClear { .. } => {
            todo!("apps storage commands not yet implemented")
        }
        AppsCommand::Config(cmd) => config::handle(cmd, config).await,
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
        AppsCommand::Pull {
            address,
            remote,
            local,
            container,
        } => shell::run_pull(config, address, remote, local, container).await,
        AppsCommand::Push {
            address,
            local,
            remote,
            container,
        } => shell::run_push(config, address, local, remote, container).await,
        AppsCommand::Sync {
            address,
            local,
            remote,
            container,
            on_conflict,
            no_delete,
            watch,
            poll,
            state,
            reset_state,
        } => {
            sync::run_sync(
                config, address, local, remote, container, on_conflict, no_delete, watch,
                poll, state, reset_state,
            )
            .await
        }
    }
}

async fn list(address: Option<String>, config: &Config) -> crate::error::Result<()> {
    let client = crate::api::client::Client::new(config)?;

    let rows: Vec<(String, String, String, String)> = match &address {
        Some(raw) => {
            let addr = crate::cli::address::Address::parse_project(raw)?;
            let project = crate::cli::address::resolve_project(&client, config, &addr).await?;
            let apps = crate::api::apps::list(&client, &project.id).await?;
            apps.iter()
                .map(|a| {
                    (
                        a.name.clone(),
                        a.service_type.clone(),
                        a.status.clone(),
                        a.id.to_string(),
                    )
                })
                .collect()
        }
        None => {
            let projects = crate::api::projects::list(&client).await?;
            let workspaces = crate::api::workspaces::list(&client).await?;
            let mut rows = Vec::new();
            for p in &projects {
                let ws = p
                    .workspace_id
                    .and_then(|id| workspaces.iter().find(|ws| ws.id == id))
                    .map(|ws| format!("{}/{}", ws.owner_username, ws.name))
                    .unwrap_or_else(|| p.name.clone());
                let apps = crate::api::apps::list(&client, &p.id).await?;
                for a in &apps {
                    rows.push((
                        format!("{}/{}/{}", ws, p.name, a.name),
                        a.service_type.clone(),
                        a.status.clone(),
                        a.id.to_string(),
                    ));
                }
            }
            rows
        }
    };

    let mut name_w = 4;     // "NAME".len()
    let mut type_w = 4;     // "TYPE".len()
    let mut status_w = 6;   // "STATUS".len()
    for (name, ty, status, _) in &rows {
        name_w = name_w.max(name.len());
        type_w = type_w.max(ty.len());
        status_w = status_w.max(status.len());
    }

    println!(
        "{:<name_w$}  {:<type_w$}  {:<status_w$}  {}",
        "NAME", "TYPE", "STATUS", "ID",
        name_w = name_w, type_w = type_w, status_w = status_w,
    );
    for (name, ty, status, id) in &rows {
        println!(
            "{:<name_w$}  {:<type_w$}  {:<status_w$}  {}",
            name, ty, status, id,
            name_w = name_w, type_w = type_w, status_w = status_w,
        );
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
