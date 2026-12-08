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
    #[command(arg_required_else_help = true)]
    Resize {
        /// New size, e.g. `20Gi`.
        size: String,
        #[arg(long, short = 'y')]
        yes: bool,
    },
    /// List backups of the volume
    Backups,
    /// Take a new backup of the volume
    Backup,
    /// Restore the volume from a backup id
    #[command(arg_required_else_help = true)]
    Restore {
        /// Backup id, as shown by `rabc volume <target> backups`
        backup_id: String,
        #[arg(long, short = 'y')]
        yes: bool,
        /// Keep a rollback snapshot of the current state before restoring
        #[arg(long)]
        keep_current_state: bool,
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
        // Bare target: show the available subcommands (listing is `rabc volumes`)
        (Some(_), None) => {
            use clap::CommandFactory;
            let mut cli = crate::Cli::command();
            if let Some(vol) = cli.find_subcommand_mut("volume") {
                vol.print_help()?;
                println!();
            }
            Ok(())
        }
        (Some(target), Some(cmd)) => {
            let (address, pvc) = match target.split_once(':') {
                Some((a, p)) if !p.is_empty() => (a.to_string(), Some(p.to_string())),
                _ => (target, None),
            };
            match cmd {
                VolumeCommand::Resize { size, yes } => {
                    let pvc = pvc.ok_or_else(|| {
                        crate::error::Error::Config(
                            "resize needs a volume in the target: rabc volume <app-address>:<pvc> resize <size>"
                                .to_string(),
                        )
                    })?;
                    resize(config, &address, &pvc, &size, yes).await
                }
                VolumeCommand::Backups => backups(config, &address, pvc.as_deref()).await,
                VolumeCommand::Backup => backup(config, &address, pvc.as_deref()).await,
                VolumeCommand::Restore {
                    backup_id,
                    yes,
                    keep_current_state,
                } => restore(config, &address, pvc.as_deref(), &backup_id, yes, keep_current_state).await,
            }
        }
    }
}

fn cmd_name(cmd: &VolumeCommand) -> &'static str {
    match cmd {
        VolumeCommand::Resize { .. } => "resize",
        VolumeCommand::Backups => "backups",
        VolumeCommand::Backup => "backup",
        VolumeCommand::Restore { .. } => "restore",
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

/// `rabc volume <app-address>[:<pvc>] backups` — list backups. The backend
/// stores backups per app storage volume, so a `:pvc` target filters the
/// entries to that volume.
async fn backups(config: &Config, address: &str, pvc: Option<&str>) -> crate::error::Result<()> {
    let client = crate::api::client::Client::new(config)?;
    let addr = crate::cli::address::Address::parse_app(address)?;
    let resolved = crate::cli::address::resolve_app(&client, config, &addr).await?;
    let resp = crate::api::apps::list_backups(&client, &resolved.project_id, &resolved.id).await?;

    let mut entries = resp.backups;
    let _ = (resp.operation, resp.limit);
    if let Some(pvc) = pvc {
        entries.retain(|b| b.pvc == pvc);
    }

    if entries.is_empty() {
        println!("NO BACKUPS");
    } else {
        let mut id_w = 2; // "ID".len()
        let mut pvc_w = 3; // "PVC".len()
        for b in &entries {
            id_w = id_w.max(b.id.len());
            pvc_w = pvc_w.max(b.pvc.len());
        }
        println!(
            "{:<id_w$}  {:<20}  {:<8}  {:<9}  {:<7}  {:<pvc_w$}",
            "ID", "CREATED", "SIZE", "STATUS", "KIND", "PVC",
            id_w = id_w,
            pvc_w = pvc_w
        );
        for b in &entries {
            println!(
                "{:<id_w$}  {:<20}  {:<8}  {:<9}  {:<7}  {:<pvc_w$}",
                b.id,
                b.created_at,
                human_size(b.size),
                b.status,
                b.kind,
                b.pvc,
                id_w = id_w,
                pvc_w = pvc_w
            );
        }
    }
    Ok(())
}

/// `rabc volume <app-address>[:<pvc>] backup` — take a new backup now.
/// The backend snapshots the app's storage volume (202 Accepted; the
/// operation completes in the background).
async fn backup(config: &Config, address: &str, pvc: Option<&str>) -> crate::error::Result<()> {
    let client = crate::api::client::Client::new(config)?;
    let addr = crate::cli::address::Address::parse_app(address)?;
    let resolved = crate::cli::address::resolve_app(&client, config, &addr).await?;
    let op = crate::api::apps::create_backup(&client, &resolved.project_id, &resolved.id).await?;
    match pvc {
        Some(p) => println!("backup of {}:{} started", resolved.path, p),
        None => println!("backup of {} started", resolved.path),
    }
    println!("operation {} {} ({})", op.kind, op.status, op.id);
    if !op.message.is_empty() {
        println!("{}", op.message);
    }
    if let Some(err) = &op.error_message {
        println!("error: {}", err);
    }
    Ok(())
}

/// `rabc volume <app-address>[:<pvc>] restore <backup-id>` — restore the
/// volume from a backup. Overwrites current data and causes downtime, so it
/// asks for confirmation unless `-y` is given.
#[allow(clippy::too_many_arguments)]
async fn restore(
    config: &Config,
    address: &str,
    pvc: Option<&str>,
    backup_id: &str,
    yes: bool,
    keep_current_state: bool,
) -> crate::error::Result<()> {
    let client = crate::api::client::Client::new(config)?;
    let addr = crate::cli::address::Address::parse_app(address)?;
    let resolved = crate::cli::address::resolve_app(&client, config, &addr).await?;

    let target = match pvc {
        Some(p) => format!("{}:{}", resolved.path, p),
        None => resolved.path.clone(),
    };
    if !yes {
        println!(
            "\x1b[33mWarning: restoring {} from backup {} will overwrite the current data and cause downtime while the app redeploys.\x1b[0m",
            target, backup_id
        );
        if !keep_current_state {
            println!("\x1b[33m  the current state will NOT be backed up (use --keep-current-state to keep a rollback snapshot)\x1b[0m");
        }
        if !confirm("Continue with the restore? [y/N]: ")? {
            println!("aborted");
            return Ok(());
        }
    }

    let op = crate::api::apps::restore_backup(
        &client,
        &resolved.project_id,
        &resolved.id,
        backup_id,
        keep_current_state,
    )
    .await?;
    println!("restore of {} from {} started", target, backup_id);
    println!("operation {} {} ({})", op.kind, op.status, op.id);
    if !op.message.is_empty() {
        println!("{}", op.message);
    }
    if let Some(err) = &op.error_message {
        println!("error: {}", err);
    }
    Ok(())
}

fn human_size(bytes: i64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} {}", bytes, UNITS[unit])
    } else {
        format!("{:.1} {}", value, UNITS[unit])
    }
}

async fn resize(
    config: &Config,
    address: &str,
    pvc: &str,
    size: &str,
    yes: bool,
) -> crate::error::Result<()> {
    let client = crate::api::client::Client::new(config)?;
    let addr = crate::cli::address::Address::parse_app(address)?;
    let resolved = crate::cli::address::resolve_app(&client, config, &addr).await?;

    if !yes {
        println!(
            "\x1b[33mWarning: resizing {}:{} to {} may detach the volume and cause brief downtime while the app redeploys.\x1b[0m",
            resolved.path, pvc, size
        );
        if !confirm("Continue with the resize? [y/N]: ")? {
            println!("aborted");
            return Ok(());
        }
    }

    let updated =
        crate::api::apps::resize_pvc(&client, &resolved.project_id, &resolved.id, pvc, size).await?;
    println!(
        "{}:{} resized to {} (requested {})",
        resolved.path, updated.name, updated.capacity, updated.size_requested
    );
    Ok(())
}

fn confirm(prompt: &str) -> crate::error::Result<bool> {
    use std::io::{self, Write};
    print!("{}", prompt);
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    Ok(matches!(
        input.trim().to_lowercase().as_str(),
        "y" | "yes"
    ))
}
