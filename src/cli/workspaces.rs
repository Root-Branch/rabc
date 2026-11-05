use clap::Subcommand;

use crate::api::client::Client;
use crate::config::Config;

#[derive(Debug, Subcommand)]
pub enum WorkspacesCommand {
    #[command(visible_alias = "ls")]
    List,
    Create {
        #[arg(long)]
        name: String,
    },
    Show {
        address: String,
    },
    Delete {
        address: String,
    },
    Permissions {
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
        WorkspacesCommand::Show { address } => {
            let resolved = crate::cli::address::resolve_workspace(&client, config, &address).await?;
            let id = resolved.id;
            let ws = crate::api::workspaces::get(&client, &id).await?;
            println!("address:  {}", resolved.path);
            println!("id:       {}", ws.id);
            println!("name:     {}", ws.name);
            println!("owner:    {}", ws.owner_username);
            println!("billing:  {}", ws.billing_mode);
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
            println!("Delete workspace {}/{}?", ws.owner_username, ws.name);
            print!("This cannot be undone. [y/N]: ");

            use std::io::{self, Write};
            io::stdout().flush().ok();

            let mut input = String::new();
            io::stdin().read_line(&mut input)?;
            let input = input.trim().to_lowercase();

            if input == "y" || input == "yes" {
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
