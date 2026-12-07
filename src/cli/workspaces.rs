
use clap::{Args, Subcommand};

use crate::api::client::Client;
use crate::config::Config;

#[derive(Debug, Args)]
#[command(arg_required_else_help = true)]
pub struct WorkspaceArgs {
    #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_workspace_address))]
    pub target: Option<String>,
    #[command(subcommand)]
    pub cmd: Option<WorkspaceCommand>,
}

#[derive(Debug, Subcommand)]
pub enum WorkspaceCommand {
    #[command(arg_required_else_help = true)]
    Create {
        name: String,
    },
    // ── Target actions: `rabc workspace <address> <action>` ──
    Show,
    Rename {
        new_name: String,
    },
    Delete,
    Permissions,
}

pub async fn handle(args: WorkspaceArgs, config: &mut Config) -> crate::error::Result<()> {
    let client = Client::new(config)?;

    match (args.target, args.cmd) {
        (None, None) => unreachable!("arg_required_else_help"),
        (None, Some(cmd @ WorkspaceCommand::Create { .. })) => {
            handle_top(cmd, config, &client).await
        }
        (None, Some(cmd)) => Err(crate::error::Error::Config(format!(
            "`workspace {}` needs a target: rabc workspace <address> {}",
            cmd_name(&cmd),
            cmd_name(&cmd)
        ))),
        // Bare target defaults to show: `rabc ws rab`
        (Some(address), None) => handle_target(&address, WorkspaceCommand::Show, config, &client).await,
        (Some(address), Some(cmd)) => handle_target(&address, cmd, config, &client).await,
    }
}

pub async fn list_all(config: &mut Config, account: Option<&str>) -> crate::error::Result<()> {
    let client = Client::new(config)?;
    let workspaces = crate::api::workspaces::list(&client).await?;

    let workspaces: Vec<_> = match account {
        Some(a) => {
            let pat = a.to_lowercase();
            let found: Vec<_> = workspaces
                .into_iter()
                .filter(|ws| {
                    let full = format!("{}/{}", ws.owner_username, ws.name).to_lowercase();
                    crate::cli::address::fuzzy_subsequence(&full, &pat)
                })
                .collect();
            if found.is_empty() {
                println!("no workspaces matching {}", a);
                return Ok(());
            }
            found
        }
        None => workspaces,
    };

    let mut ident_w = 9; // "WORKSPACE".len()
    for ws in &workspaces {
        let ident = format!("{}/{}", ws.owner_username, ws.name);
        ident_w = ident_w.max(ident.len());
    }

    println!(
        "{:<ident_w$}  {}",
        "WORKSPACE", "ID",
        ident_w = ident_w,
    );
    for ws in &workspaces {
        println!(
            "{:<ident_w$}  {}",
            format!("{}/{}", ws.owner_username, ws.name),
            ws.id,
            ident_w = ident_w,
        );
    }
    Ok(())
}

fn cmd_name(cmd: &WorkspaceCommand) -> &'static str {
    match cmd {
        WorkspaceCommand::Create { .. } => "create",
        WorkspaceCommand::Show => "show",
        WorkspaceCommand::Rename { .. } => "rename",
        WorkspaceCommand::Delete => "delete",
        WorkspaceCommand::Permissions => "permissions",
    }
}

async fn handle_top(
    cmd: WorkspaceCommand,
    _config: &mut Config,
    client: &Client,
) -> crate::error::Result<()> {
    match cmd {
        WorkspaceCommand::Create { name } => {
            let ws = crate::api::workspaces::create(&client, &name).await?;
            println!("Workspace \"{}\" created ({})", ws.name, ws.id);
        }
        cmd @ (WorkspaceCommand::Show | WorkspaceCommand::Rename { .. } | WorkspaceCommand::Delete | WorkspaceCommand::Permissions) => {
            return Err(crate::error::Error::Config(format!(
                "`workspace {}` needs a target: rabc workspace <address> {}",
                cmd_name(&cmd),
                cmd_name(&cmd)
            )));
        }
    }
    Ok(())
}

async fn handle_target(
    address: &str,
    cmd: WorkspaceCommand,
    config: &mut Config,
    client: &Client,
) -> crate::error::Result<()> {
    match cmd {
        WorkspaceCommand::Create { .. } => unreachable!(),
        WorkspaceCommand::Rename { new_name } => {
            let resolved = crate::cli::address::resolve_workspace(&client, config, &address).await?;
            let ws = crate::api::workspaces::rename(&client, &resolved.id, &new_name).await?;
            println!("Workspace renamed to \"{}\" ({})", ws.name, ws.id);
        }
        WorkspaceCommand::Show => {
            let resolved = crate::cli::address::resolve_workspace(&client, config, &address).await?;
            let id = resolved.id;
            let ws = crate::api::workspaces::get(&client, &id).await?;
            println!("address:  {}", resolved.path);
            println!("id:       {}", ws.id);
            println!("name:     {}", ws.name);
            println!("owner:    {}", ws.owner_username);
            if ws.is_restricted {
                println!("restricted");
            }

            let projects = crate::api::projects::list(&client).await?;
            let workspace_projects: Vec<_> = projects
                .into_iter()
                .filter(|p| p.workspace_id == Some(id))
                .collect();
            if workspace_projects.is_empty() {
                println!("\nprojects: none");
            } else {
                println!("\nprojects:");
                for p in &workspace_projects {
                    println!(
                        "  {}  ({} apps, {} databases)",
                        p.name, p.app_count, p.database_count
                    );
                }
            }
        }
        WorkspaceCommand::Delete => {
            let id = crate::cli::address::resolve_workspace(&client, config, &address)
                .await?
                .id;
            let ws = crate::api::workspaces::get(&client, &id).await?;

            use std::io::{self, Write};
            let confirm = |prompt: &str| -> crate::error::Result<bool> {
                print!("{}", prompt);
                io::stdout().flush().ok();
                let mut input = String::new();
                io::stdin().read_line(&mut input)?;
                Ok(matches!(input.trim().to_lowercase().as_str(), "y" | "yes"))
            };

            // Warn if the workspace still contains anything.
            let projects = crate::api::projects::list(&client).await?;
            let workspace_projects: Vec<_> = projects
                .into_iter()
                .filter(|p| p.workspace_id == Some(id))
                .collect();
            if !workspace_projects.is_empty() {
                println!(
                    "\x1b[33mWarning: workspace {}/{} is not empty — it contains {} project(s):\x1b[0m",
                    ws.owner_username,
                    ws.name,
                    workspace_projects.len()
                );
                for p in &workspace_projects {
                    println!(
                        "\x1b[33m  - {} ({} apps, {} databases)\x1b[0m",
                        p.name, p.app_count, p.database_count
                    );
                }
                if !confirm("Continue with deletion? [y/N]: ")? {
                    println!("Cancelled.");
                    return Ok(());
                }
            }

            let sure = confirm(&format!(
                "\x1b[31mDelete workspace {}/{}? This cannot be undone. [y/N]: \x1b[0m",
                ws.owner_username, ws.name
            ))?;
            if sure {
                crate::api::workspaces::delete(&client, &id).await?;
                println!("Workspace deleted.");
            } else {
                println!("Cancelled.");
            }
        }
        WorkspaceCommand::Permissions => {
            let id = crate::cli::address::resolve_workspace(&client, config, &address)
                .await?
                .id;
            let member = crate::api::workspaces::current_member(&client, &id).await?;
            if member.is_owner {
                println!("Owner (all permissions)");
            } else if member.permissions.is_empty() {
                println!("No permissions assigned");
            } else {
                for perm in &member.permissions {
                    println!("{}", perm);
                }
            }
        }

    }
    Ok(())
}
