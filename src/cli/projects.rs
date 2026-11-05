use clap::Subcommand;
use uuid::Uuid;

use crate::api::client::Client;
use crate::config::Config;

#[derive(Debug, Subcommand)]
pub enum ProjectsCommand {
    #[command(visible_alias = "ls")]
    List {
        /// Optional workspace address to filter by
        workspace: Option<String>,
    },
    Create {
        #[arg(long)]
        name: String,
        /// Workspace address; defaults to the configured workspace
        workspace: Option<String>,
    },
    Show {
        address: String,
    },
    Delete {
        address: String,
    },
}

pub async fn handle(cmd: ProjectsCommand, config: &mut Config) -> crate::error::Result<()> {
    let client = Client::new(config)?;

    match cmd {
        ProjectsCommand::List { workspace } => {
            let workspace_id = match &workspace {
                Some(w) => Some(
                    crate::cli::address::resolve_workspace(&client, config, w)
                        .await?
                        .id,
                ),
                None => match &config.workspace_id {
                    Some(w) => Some(
                        crate::cli::address::resolve_workspace(&client, config, w)
                            .await?
                            .id,
                    ),
                    None => None,
                },
            };
            let mut projects = crate::api::projects::list(&client).await?;
            if let Some(ws_id) = workspace_id {
                projects.retain(|p| p.workspace_id == Some(ws_id));
            }
            let workspaces = crate::api::workspaces::list(&client).await?;
            let ws_map: std::collections::HashMap<Uuid, String> = workspaces
                .into_iter()
                .map(|ws| (ws.id, format!("{}/{}", ws.owner_username, ws.name)))
                .collect();

            let mut rows: Vec<(String, String, String)> = projects
                .iter()
                .map(|p| {
                    let ws_alias = p
                        .workspace_id
                        .and_then(|id| ws_map.get(&id).cloned())
                        .unwrap_or_else(|| "(unknown)".into());
                    (p.name.clone(), ws_alias, p.id.to_string())
                })
                .collect();
            rows.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));

            let mut name_w = 7; // "PROJECT".len()
            let mut ws_w = 9;   // "WORKSPACE".len()
            let mut id_w = 2;   // "ID".len()
            for (name, ws, id) in &rows {
                name_w = name_w.max(name.len());
                ws_w = ws_w.max(ws.len());
                id_w = id_w.max(id.len());
            }

            println!(
                "{:<name_w$}  {:<ws_w$}  {:<id_w$}",
                "PROJECT", "WORKSPACE", "ID",
                name_w = name_w, ws_w = ws_w, id_w = id_w,
            );
            for (name, ws, id) in &rows {
                println!(
                    "{:<name_w$}  {:<ws_w$}  {:<id_w$}",
                    name, ws, id,
                    name_w = name_w, ws_w = ws_w, id_w = id_w,
                );
            }
        }
        ProjectsCommand::Create { name, workspace } => {
            let workspace_id = match &workspace {
                Some(w) => crate::cli::address::resolve_workspace(&client, config, w)
                    .await?
                    .id,
                None => {
                    let cfg = config.workspace_id.clone().ok_or_else(|| {
                        crate::error::Error::Config(
                            "no workspace given and none configured (use `rabc config set-workspace`)"
                                .into(),
                        )
                    })?;
                    crate::cli::address::resolve_workspace(&client, config, &cfg)
                        .await?
                        .id
                }
            };
            let p = crate::api::projects::create(&client, &name, workspace_id).await?;
            println!("Project \"{}\" created ({})", p.name, p.id);
        }
        ProjectsCommand::Show { address } => {
            let addr = crate::cli::address::Address::parse_project(&address)?;
            let resolved = crate::cli::address::resolve_project(&client, config, &addr).await?;
            let id = resolved.id;
            let p = crate::api::projects::get(&client, &id).await?;
            let workspaces = crate::api::workspaces::list(&client).await?;
            let ws_alias = p
                .workspace_id
                .and_then(|ws_id| workspaces.iter().find(|ws| ws.id == ws_id))
                .map(|ws| format!("{}/{}", ws.owner_username, ws.name))
                .unwrap_or_else(|| "(unknown)".into());

            println!("address:    {}", resolved.path);
            println!("id:         {}", p.id);
            println!("name:       {}", p.name);
            println!("workspace:  {}", ws_alias);

            let apps = crate::api::apps::list(&client, &id).await?;
            if apps.is_empty() {
                println!("\napps:       none");
            } else {
                println!("\napps:");
                for a in &apps {
                    println!("  {}  ({})", a.name, a.service_type);
                }
            }

            let databases = crate::api::databases::list(&client, &id).await?;
            if databases.is_empty() {
                println!("\ndatabases:  none");
            } else {
                println!("\ndatabases:");
                for db in &databases {
                    println!("  {}  ({})", db.name, db.db_type);
                }
            }
        }
        ProjectsCommand::Delete { address } => {
            let addr = crate::cli::address::Address::parse_project(&address)?;
            let id = crate::cli::address::resolve_project(&client, config, &addr)
                .await?
                .id;
            let p = crate::api::projects::get(&client, &id).await?;
            let workspaces = crate::api::workspaces::list(&client).await?;
            let ws_alias = p
                .workspace_id
                .and_then(|ws_id| workspaces.iter().find(|ws| ws.id == ws_id))
                .map(|ws| format!("{}/{}", ws.owner_username, ws.name))
                .unwrap_or_else(|| "(unknown)".into());
            println!("Delete project {} in workspace {}?", p.name, ws_alias);
            print!("This cannot be undone. [y/N]: ");

            use std::io::{self, Write};
            io::stdout().flush().ok();

            let mut input = String::new();
            io::stdin().read_line(&mut input)?;
            let input = input.trim().to_lowercase();

            if input == "y" || input == "yes" {
                crate::api::projects::delete(&client, &id).await?;
                println!("Project deleted.");
            } else {
                println!("Cancelled.");
            }
        }
    }
    Ok(())
}
