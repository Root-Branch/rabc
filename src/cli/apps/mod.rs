pub mod config;
pub mod shell;
pub mod sync;

use clap::Subcommand;

use crate::config::Config;

#[derive(Debug, Subcommand)]
pub enum AppsCommand {
    List {
        #[arg(long)]
        project: String,
    },
    Create {
        #[arg(long)]
        project_id: String,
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
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        app: String,
    },
    Update {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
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
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    Redeploy {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    Start {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    Stop {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    Scale {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[arg(long)]
        replicas: i32,
    },
    Rebuild {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    Builds {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[command(subcommand)]
        cmd: BuildsSubCommand,
    },
    Deployments {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[command(subcommand)]
        cmd: DeploymentsSubCommand,
    },
    Logs {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    Status {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[arg(long)]
        watch: bool,
    },
    Events {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    Volume {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
        #[command(subcommand)]
        cmd: VolumeSubCommand,
    },
    VarnishClear {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    #[command(subcommand)]
    Config(config::AppConfigCommand),
    Shell {
        app: String,
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        container: Option<String>,
        #[arg(long)]
        pod: Option<String>,
        #[arg(long)]
        shell: Option<String>,
    },
    Exec {
        app: String,
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        container: Option<String>,
        #[arg(long)]
        pod: Option<String>,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true, required = true)]
        command: Vec<String>,
    },
    Cp {
        src: String,
        dst: String,
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        container: Option<String>,
    },
    Pull {
        app: String,
        remote: String,
        local: Option<String>,
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        container: Option<String>,
    },
    Push {
        app: String,
        local: String,
        remote: String,
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        container: Option<String>,
    },
    Sync {
        app: String,
        local: String,
        remote: String,
        #[arg(long)]
        project: Option<String>,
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
        AppsCommand::List { project } => list(project, config).await,
        AppsCommand::Create { .. } => todo!("apps create"),
        AppsCommand::Show { project, app } => show(project, app, config).await,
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
            app,
            project,
            container,
            pod,
            shell,
        } => shell::run_shell(config, app, project, container, pod, shell).await,
        AppsCommand::Exec {
            app,
            project,
            container,
            pod,
            command,
        } => shell::run_exec(config, app, project, container, pod, command).await,
        AppsCommand::Cp {
            src,
            dst,
            project,
            container,
        } => shell::run_cp(config, src, dst, project, container).await,
        AppsCommand::Pull {
            app,
            remote,
            local,
            project,
            container,
        } => shell::run_pull(config, app, remote, local, project, container).await,
        AppsCommand::Push {
            app,
            local,
            remote,
            project,
            container,
        } => shell::run_push(config, app, local, remote, project, container).await,
        AppsCommand::Sync {
            app,
            local,
            remote,
            project,
            container,
            on_conflict,
            no_delete,
            watch,
            poll,
            state,
            reset_state,
        } => {
            sync::run_sync(
                config, app, local, remote, project, container, on_conflict, no_delete, watch,
                poll, state, reset_state,
            )
            .await
        }
    }
}

async fn list(project: String, config: &Config) -> crate::error::Result<()> {
    let client = crate::api::client::Client::new(config)?;
    let project_id = crate::cli::projects::resolve_project(&client, config, &project).await?;
    let apps = crate::api::apps::list(&client, &project_id).await?;

    let mut name_w = 4;     // "NAME".len()
    let mut type_w = 4;     // "TYPE".len()
    let mut status_w = 6;   // "STATUS".len()
    for a in &apps {
        name_w = name_w.max(a.name.len());
        type_w = type_w.max(a.service_type.len());
        status_w = status_w.max(a.status.len());
    }

    println!(
        "{:<name_w$}  {:<type_w$}  {:<status_w$}  {}",
        "NAME", "TYPE", "STATUS", "ID",
        name_w = name_w, type_w = type_w, status_w = status_w,
    );
    for a in &apps {
        println!(
            "{:<name_w$}  {:<type_w$}  {:<status_w$}  {}",
            a.name, a.service_type, a.status, a.id,
            name_w = name_w, type_w = type_w, status_w = status_w,
        );
    }
    Ok(())
}

async fn show(
    project: Option<String>,
    app: String,
    config: &Config,
) -> crate::error::Result<()> {
    let client = crate::api::client::Client::new(config)?;
    let (project_id, app_id) = resolve_app(&client, config, project.as_deref(), &app).await?;
    let a = crate::api::apps::get(&client, &project_id, &app_id).await?;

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

pub(crate) async fn resolve_app(
    client: &crate::api::client::Client,
    config: &Config,
    project: Option<&str>,
    app_ident: &str,
) -> crate::error::Result<(uuid::Uuid, uuid::Uuid)> {
    let project_filter = match project {
        Some(p) => Some(crate::cli::projects::resolve_project(client, config, p).await?),
        None => None,
    };

    let projects = crate::api::projects::list(client).await?;
    let mut matches: Vec<(uuid::Uuid, uuid::Uuid, String)> = Vec::new();

    for p in &projects {
        if let Some(filter) = project_filter {
            if p.id != filter {
                continue;
            }
        }
        let apps = crate::api::apps::list(client, &p.id).await?;
        for a in apps {
            let is_match = if app_ident.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
                a.id.to_string().starts_with(app_ident)
            } else {
                a.name == app_ident
            };
            if is_match {
                matches.push((p.id, a.id, a.name));
            }
        }
    }

    match matches.len() {
        1 => Ok((matches[0].0, matches[0].1)),
        0 => Err(crate::error::Error::Config(format!(
            "app \"{}\" not found",
            app_ident
        ))),
        _ => {
            let candidates: Vec<_> = matches
                .iter()
                .map(|(pid, _, name)| {
                    let project_name = projects
                        .iter()
                        .find(|p| p.id == *pid)
                        .map(|p| p.name.clone())
                        .unwrap_or_else(|| pid.to_string());
                    format!("  {} in project {}", name, project_name)
                })
                .collect();
            Err(crate::error::Error::Config(format!(
                "\"{}\" matches multiple apps:\n{}\nUse --project to disambiguate",
                app_ident,
                candidates.join("\n")
            )))
        }
    }
}
