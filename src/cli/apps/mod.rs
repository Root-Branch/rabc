pub mod browse;
pub mod create;
pub mod deployments;
pub mod env;
pub mod lifecycle;
pub mod logs;
pub mod shell;

use clap::{Args, Subcommand};

use crate::config::Config;

#[derive(Debug, Args)]
#[command(arg_required_else_help = true)]
pub struct AppArgs {
    #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_app_address))]
    pub target: Option<String>,
    #[command(subcommand)]
    pub cmd: Option<AppCommand>,
}

#[derive(Debug, Subcommand)]
pub enum AppCommand {
    /// Create an app: interactive form, or `--json` for agents
    Create(create::CreateArgs),
    // ── Target actions: `rabc app <address> <action>` ──
    Show,
    Containers,
    Start,
    Stop {
        #[arg(long, short = 'y')]
        yes: bool,
    },
    Scale {
        #[arg(value_parser = clap::value_parser!(u8).range(0..=10))]
        replicas: u8,
        #[arg(long, short = 'y')]
        yes: bool,
    },
    Redeploy,
    Resize {
        tier: lifecycle::ResourceTier,
        #[arg(long, short = 'y')]
        yes: bool,
    },
    Deployments,
    #[command(arg_required_else_help = true)]
    Logs {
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
        pod: Option<String>,
        #[arg(long)]
        json: bool,
        #[arg(long)]
        duration: Option<String>,
    },
    /// Edit the app's env vars in the local editor; saves changes back.
    /// With `--set KEY=VALUE` (repeatable) applies those vars directly instead.
    Env {
        #[arg(long = "set")]
        sets: Vec<String>,
        /// Remove an env var by key (repeatable)
        #[arg(long = "del")]
        dels: Vec<String>,
    },
    VarnishClear,
    Delete,
    Rename {
        new_name: String,
    },
    Metrics {
        #[arg(long, short = 'f')]
        watch: bool,
    },
    Browse {
        #[arg(long)]
        container: Option<String>,
        #[arg(long)]
        pod: Option<String>,
        #[arg(long)]
        path: Option<String>,
    },
    #[command(arg_required_else_help = true)]
    Cp {
        src: String,
        dst: String,
        #[arg(long)]
        container: Option<String>,
    },
    Shell {
        #[arg(long)]
        container: Option<String>,
        #[arg(long)]
        pod: Option<String>,
        #[arg(long)]
        shell: Option<String>,
    },
    Exec {
        #[arg(long)]
        container: Option<String>,
        #[arg(long)]
        pod: Option<String>,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, required = true)]
        command: Vec<String>,
    },
}

#[derive(Debug, clap::ValueEnum, Clone)]
pub enum OnOff {
    On,
    Off,
}

pub async fn handle(args: AppArgs, config: &Config) -> crate::error::Result<()> {
    match (args.target, args.cmd) {
        (None, None) => unreachable!("arg_required_else_help"),
        (None, Some(AppCommand::Create(args))) => create::run(args, config).await,
        (None, Some(AppCommand::Cp { src, dst, container })) => {
            shell::run_cp(config, src, dst, container).await
        }
        (None, Some(cmd)) => Err(crate::error::Error::Config(format!(
            "`app {}` needs a target: rabc app <address> {}",
            cmd_name(&cmd),
            cmd_name(&cmd)
        ))),
        // Bare target defaults to show: `rabc app wagtail`
        (Some(address), None) => show(address, config).await,
        (Some(address), Some(cmd)) => match cmd {
            AppCommand::Show => show(address, config).await,
            AppCommand::Containers => containers(address, config).await,
            AppCommand::Delete => lifecycle::delete(config, &address).await,
            AppCommand::Rename { new_name } => {
                let client = crate::api::client::Client::new(config)?;
                let addr = crate::cli::address::Address::parse_app(&address)?;
                let resolved =
                    crate::cli::address::resolve_app(&client, config, &addr).await?;
                let resp =
                    crate::api::apps::rename(&client, &resolved.project_id, &resolved.id, &new_name)
                        .await?;
                let name = resp["name"].as_str().unwrap_or(&new_name);
                println!("App {} renamed to \"{}\"", resolved.path, name);
                Ok(())
            }
            AppCommand::Metrics { watch } => {
                let client = crate::api::client::Client::new(config)?;
                let addr = crate::cli::address::Address::parse_app(&address)?;
                let resolved =
                    crate::cli::address::resolve_app(&client, config, &addr).await?;
                crate::cli::metrics::run(
                    &client,
                    &format!(
                        "/api/projects/{}/apps/{}/metrics",
                        resolved.project_id, resolved.id
                    ),
                    &resolved.path,
                    watch,
                )
                .await
            }
            AppCommand::Env { sets, dels } => env::run(config, &address, &sets, &dels).await,
            AppCommand::Redeploy => lifecycle::redeploy(config, &address).await,
            AppCommand::Start => lifecycle::start(config, &address).await,
            AppCommand::Stop { yes } => lifecycle::stop(config, &address, yes).await,
            AppCommand::Scale { replicas, yes } => {
                lifecycle::scale(config, &address, replicas, yes).await
            }
            AppCommand::Resize { tier, yes } => {
                lifecycle::resize(config, &address, tier, yes).await
            }
            AppCommand::Deployments => deployments::run(config, &address).await,
            AppCommand::Logs {
                spec,
                tail,
                head,
                since,
                watch,
                pod,
                json,
                duration,
            } => {
                logs::run_logs(
                    config,
                    &address,
                    spec,
                    logs::LogsOptions {
                        tail,
                        head,
                        since,
                        watch,
                        pod,
                        json,
                        duration,
                        kind: logs::LogKind::Runtime, // overwritten from spec
                    },
                )
                .await
            }
            AppCommand::VarnishClear => {
                todo!("apps storage commands not yet implemented")
            }
            AppCommand::Browse {
                container,
                pod,
                path,
            } => browse::run_browse(config, address, container, pod, path).await,
            AppCommand::Shell {
                container,
                pod,
                shell,
            } => shell::run_shell(config, address, container, pod, shell).await,
            AppCommand::Exec {
                container,
                pod,
                command,
            } => shell::run_exec(config, address, container, pod, command).await,
            AppCommand::Create(_) | AppCommand::Cp { .. } => {
                Err(crate::error::Error::Config(format!(
                    "`app {}` does not take a target",
                    cmd_name(&cmd)
                )))
            }
        },
    }
}

fn cmd_name(cmd: &AppCommand) -> &'static str {
    match cmd {
        AppCommand::Create(_) => "create",
        AppCommand::Cp { .. } => "cp",
        AppCommand::Show => "show",
        AppCommand::Containers => "containers",
        AppCommand::Delete => "delete",
        AppCommand::Rename { .. } => "rename",
        AppCommand::Metrics { .. } => "metrics",
        AppCommand::Env { .. } => "env",        AppCommand::Redeploy => "redeploy",
        AppCommand::Start => "start",
        AppCommand::Stop { .. } => "stop",
        AppCommand::Scale { .. } => "scale",
        AppCommand::Resize { .. } => "resize",
        AppCommand::Deployments => "deployments",
        AppCommand::Logs { .. } => "logs",
        AppCommand::VarnishClear => "varnish-clear",
        AppCommand::Browse { .. } => "browse",
        AppCommand::Shell { .. } => "shell",
        AppCommand::Exec { .. } => "exec",
    }
}

pub async fn list(config: &Config, project: Option<&str>) -> crate::error::Result<()> {
    let client = crate::api::client::Client::new(config)?;

    // Optional parent filter: `rabc apps rab/wagtail/wagtail`
    let only_project: Option<uuid::Uuid> = match project {
        Some(addr) => {
            let parsed = crate::cli::address::Address::parse_project(addr)?;
            let resolved =
                crate::cli::address::resolve_project(&client, config, &parsed).await?;
            Some(resolved.id)
        }
        None => None,
    };

    // One summary request covers every project.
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
        .filter(|a| only_project.is_none_or(|pid| a.project_id == pid))
        .filter_map(|a| {
            path_by_project
                .get(&a.project_id)
                .map(|p| (format!("{}/{}", p, a.name), a.id.to_string()))
        })
        .collect();
    rows.sort();
    if rows.is_empty() {
        match project {
            Some(addr) => println!("no apps matching {}", addr),
            None => println!("no apps"),
        }
        return Ok(());
    }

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

async fn containers(address: String, config: &Config) -> crate::error::Result<()> {
    let client = crate::api::client::Client::new(config)?;
    let addr = crate::cli::address::Address::parse_app(&address)?;
    let resolved = crate::cli::address::resolve_app(&client, config, &addr).await?;
    let pods = crate::api::apps::pods(&client, &resolved.project_id, &resolved.id).await?;

    if pods.is_empty() {
        println!("{} has no running pods", resolved.path);
        return Ok(());
    }
    for pod in &pods {
        println!("pod {} ({})", pod.name, pod.phase);
        for c in &pod.container_statuses {
            println!(
                "  {:<20}  ready={}  restarts={}  {}",
                c.name, c.ready, c.restart_count, c.state
            );
        }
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
