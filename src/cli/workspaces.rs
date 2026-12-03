use clap::Subcommand;

use crate::api::client::Client;
use crate::config::Config;

#[derive(Debug, Subcommand)]
pub enum WorkspacesCommand {
    List,
    Create {
        /// Workspace name
        name: String,
    },
    /// Rename a workspace
    Rename {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_workspace_address))]
        address: String,
        /// New workspace name
        new_name: String,
    },
    Show {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_workspace_address))]
        address: String,
    },
    Delete {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_workspace_address))]
        address: String,
    },
    Permissions {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_workspace_address))]
        address: String,
    },
}

pub async fn handle(cmd: WorkspacesCommand, config: &mut Config) -> crate::error::Result<()> {
    let client = Client::new(config)?;

    match cmd {
        WorkspacesCommand::List => {
            let workspaces = crate::api::workspaces::list(&client).await?;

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
        }
        WorkspacesCommand::Create { name } => {
            let ws = crate::api::workspaces::create(&client, &name).await?;
            println!("Workspace \"{}\" created ({})", ws.name, ws.id);
        }
        WorkspacesCommand::Rename { address, new_name } => {
            let resolved = crate::cli::address::resolve_workspace(&client, config, &address).await?;
            let ws = crate::api::workspaces::rename(&client, &resolved.id, &new_name).await?;
            println!("Workspace renamed to \"{}\" ({})", ws.name, ws.id);
        }
        WorkspacesCommand::Show { address } => {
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
        WorkspacesCommand::Delete { address } => {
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
        WorkspacesCommand::Permissions { address } => {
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
