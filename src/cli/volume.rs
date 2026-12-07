use clap::{Args, Subcommand};

use crate::config::Config;

#[derive(Debug, Args)]
#[command(arg_required_else_help = true)]
pub struct VolumeArgs {
    /// `<app-address>` or `<app-address>:<pvc-name>` to target one volume.
    #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_volume_target))]
    pub target: Option<String>,
    #[command(subcommand)]
    pub cmd: Option<VolumeCommand>,
}

#[derive(Debug, Subcommand)]
#[command(arg_required_else_help = true)]
pub enum VolumeCommand {
    List,
    #[command(arg_required_else_help = true)]
    Resize {
        /// New size, e.g. `20Gi`.
        size: String,
    },
}

pub async fn handle(args: VolumeArgs, config: &Config) -> crate::error::Result<()> {
    match (args.target, args.cmd) {
        (None, None) => unreachable!("arg_required_else_help"),
        (None, Some(cmd)) => Err(crate::error::Error::Config(format!(
            "`volume {}` needs a target: rabc volume <app-address> {}",
            cmd_name(&cmd),
            cmd_name(&cmd)
        ))),
        (Some(target), cmd) => {
            let (address, pvc) = match target.split_once(':') {
                Some((a, p)) if !p.is_empty() => (a.to_string(), Some(p.to_string())),
                _ => (target, None),
            };
            match cmd {
                // Bare target defaults to list: `rabc volume wagtail`
                None | Some(VolumeCommand::List) => list(config, &address, pvc.as_deref()).await,
                Some(VolumeCommand::Resize { size }) => {
                    let pvc = pvc.ok_or_else(|| {
                        crate::error::Error::Config(
                            "resize needs a volume in the target: rabc volume <app-address>:<pvc> resize <size>"
                                .to_string(),
                        )
                    })?;
                    resize(config, &address, &pvc, &size).await
                }
            }
        }
    }
}

fn cmd_name(cmd: &VolumeCommand) -> &'static str {
    match cmd {
        VolumeCommand::List => "list",
        VolumeCommand::Resize { .. } => "resize",
    }
}

/// `rabc volumes [target]` — list volumes of one app, or of every app when
/// no target is given. Database volumes are not supported by the backend yet.
pub async fn list_parent(config: &Config, target: Option<&str>) -> crate::error::Result<()> {
    let client = crate::api::client::Client::new(config)?;
    match target {
        Some(addr) => {
            let parsed = crate::cli::address::Address::parse_app(addr)?;
            match crate::cli::address::resolve_app(&client, config, &parsed).await {
                Ok(resolved) => {
                    let pvcs =
                        crate::api::apps::list_pvcs(&client, &resolved.project_id, &resolved.id)
                            .await?;
                    if pvcs.is_empty() {
                        println!("{} has no volumes attached", resolved.path);
                    } else {
                        print_pvcs(&resolved.path, &pvcs);
                    }
                }
                Err(e) => {
                    return Err(crate::error::Error::Config(format!(
                        "could not resolve {} as an app ({}); listing volumes of databases is not supported yet",
                        addr, e
                    )))
                }
            }
        }
        None => {
            let workspaces = crate::api::workspaces::list(&client).await?;
            let projects = crate::api::projects::list(&client).await?;
            let ws_by_id: std::collections::HashMap<uuid::Uuid, String> = workspaces
                .iter()
                .map(|ws| {
                    (
                        ws.id,
                        format!(
                            "{}/{}",
                            crate::cli::address::escape_segment(&ws.owner_username),
                            crate::cli::address::escape_segment(&ws.name)
                        ),
                    )
                })
                .collect();
            let path_by_project: std::collections::HashMap<uuid::Uuid, String> = projects
                .iter()
                .map(|p| {
                    let ws = p
                        .workspace_id
                        .and_then(|id| ws_by_id.get(&id).cloned())
                        .unwrap_or_else(|| p.name.clone());
                    (p.id, format!("{}/{}", ws, p.name))
                })
                .collect();
            let apps = crate::api::apps::list_all(&client).await?;
            let per_app = futures::future::join_all(apps.iter().map(|a| async {
                let path = path_by_project
                    .get(&a.project_id)
                    .map(|p| format!("{}/{}", p, a.name))
                    .unwrap_or_else(|| a.name.clone());
                let pvcs = crate::api::apps::list_pvcs(&client, &a.project_id, &a.id)
                    .await
                    .unwrap_or_default();
                (path, pvcs)
            }))
            .await;
            let mut any = false;
            for (path, pvcs) in &per_app {
                if !pvcs.is_empty() {
                    any = true;
                    print_pvcs(path, pvcs);
                }
            }
            if !any {
                println!("no volumes attached to any app");
            }
        }
    }
    Ok(())
}

fn print_pvcs(path: &str, pvcs: &[crate::models::PvcInfoResponse]) {
    println!("{}", path);
    let mut name_w = 4; // "NAME".len()
    for p in pvcs {
        name_w = name_w.max(p.name.len());
    }
    println!(
        "  {:<name_w$}  {:<10}  {:<10}  {:<15}  {}",
        "NAME", "CAPACITY", "REQUESTED", "STORAGE_CLASS", "PHASE",
        name_w = name_w
    );
    for p in pvcs {
        println!(
            "  {:<name_w$}  {:<10}  {:<10}  {:<15}  {}",
            p.name,
            p.capacity,
            p.size_requested,
            p.storage_class,
            p.phase,
            name_w = name_w
        );
    }
}

async fn list(config: &Config, address: &str, pvc: Option<&str>) -> crate::error::Result<()> {
    let client = crate::api::client::Client::new(config)?;
    let addr = crate::cli::address::Address::parse_app(address)?;
    let resolved = crate::cli::address::resolve_app(&client, config, &addr).await?;
    let pvcs = crate::api::apps::list_pvcs(&client, &resolved.project_id, &resolved.id).await?;

    let pvcs: Vec<_> = match pvc {
        Some(name) => {
            let found: Vec<_> = pvcs.into_iter().filter(|p| p.name == name).collect();
            if found.is_empty() {
                println!("{} has no volume named {}", resolved.path, name);
                return Ok(());
            }
            found
        }
        None => pvcs,
    };

    if pvcs.is_empty() {
        println!("{} has no volumes attached", resolved.path);
        return Ok(());
    }
    let mut name_w = 4; // "NAME".len()
    for p in &pvcs {
        name_w = name_w.max(p.name.len());
    }
    println!(
        "{:<name_w$}  {:<10}  {:<10}  {:<15}  {}",
        "NAME", "CAPACITY", "REQUESTED", "STORAGE_CLASS", "PHASE",
        name_w = name_w
    );
    for p in &pvcs {
        println!(
            "{:<name_w$}  {:<10}  {:<10}  {:<15}  {}",
            p.name,
            p.capacity,
            p.size_requested,
            p.storage_class,
            p.phase,
            name_w = name_w
        );
    }
    Ok(())
}

async fn resize(config: &Config, address: &str, pvc: &str, size: &str) -> crate::error::Result<()> {
    let client = crate::api::client::Client::new(config)?;
    let addr = crate::cli::address::Address::parse_app(address)?;
    let resolved = crate::cli::address::resolve_app(&client, config, &addr).await?;
    let updated =
        crate::api::apps::resize_pvc(&client, &resolved.project_id, &resolved.id, pvc, size).await?;
    println!(
        "{}:{} resized to {} (requested {})",
        resolved.path, updated.name, updated.capacity, updated.size_requested
    );
    Ok(())
}
