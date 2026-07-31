use clap::Subcommand;
use uuid::Uuid;

use crate::api::client::Client;
use crate::config::Config;

#[derive(Debug, Subcommand)]
pub enum ProjectsCommand {
    List,
    Create {
        #[arg(long)]
        name: String,
        #[arg(long)]
        workspace: String,
    },
    Show {
        project: String,
    },
    Delete {
        project: String,
    },
}

pub async fn handle(cmd: ProjectsCommand, config: &mut Config) -> crate::error::Result<()> {
    let client = Client::new(config)?;

    match cmd {
        ProjectsCommand::List => {
            let projects = crate::api::projects::list(&client).await?;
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
            let workspace_id = crate::cli::workspaces::resolve_workspace(&client, &workspace).await?;
            let p = crate::api::projects::create(&client, &name, workspace_id).await?;
            println!("Project \"{}\" created ({})", p.name, p.id);
        }
        ProjectsCommand::Show { project } => {
            let id = resolve_project(&client, config, &project).await?;
            let p = crate::api::projects::get(&client, &id).await?;
            let workspaces = crate::api::workspaces::list(&client).await?;
            let ws_alias = p
                .workspace_id
                .and_then(|ws_id| workspaces.iter().find(|ws| ws.id == ws_id))
                .map(|ws| format!("{}/{}", ws.owner_username, ws.name))
                .unwrap_or_else(|| "(unknown)".into());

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
        ProjectsCommand::Delete { project } => {
            let id = resolve_project(&client, config, &project).await?;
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

pub async fn resolve_project(
    client: &Client,
    config: &Config,
    ident: &str,
) -> crate::error::Result<Uuid> {
    let projects = crate::api::projects::list(client).await?;

    if ident.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        let matches: Vec<_> = projects
            .iter()
            .filter(|p| p.id.to_string().starts_with(ident))
            .collect();
        return match matches.len() {
            1 => Ok(matches[0].id),
            0 => Err(crate::error::Error::Config(format!(
                "no project with id starting with \"{}\"",
                ident
            ))),
            _ => Err(crate::error::Error::Config(format!(
                "\"{}\" matches multiple projects. Use a longer id prefix.",
                ident
            ))),
        };
    }

    let (workspace_id, name) = if let Some((workspace_ident, name)) = ident.split_once('/') {
        let workspace_id = crate::cli::workspaces::resolve_workspace(client, workspace_ident).await?;
        (Some(workspace_id), name.to_string())
    } else if let Some(ws_ident) = &config.workspace_id {
        let workspace_id = crate::cli::workspaces::resolve_workspace(client, ws_ident).await?;
        (Some(workspace_id), ident.to_string())
    } else {
        (None, ident.to_string())
    };

    let matches: Vec<_> = projects
        .iter()
        .filter(|p| {
            p.name == name
                && workspace_id
                    .map(|ws| p.workspace_id == Some(ws))
                    .unwrap_or(true)
        })
        .collect();

    match matches.len() {
        1 => Ok(matches[0].id),
        0 => Err(crate::error::Error::Config(format!(
            "project \"{}\" not found",
            ident
        ))),
        _ => {
            let candidates: Vec<_> = matches
                .iter()
                .map(|p| format!("  {}", project_alias(p)))
                .collect();
            Err(crate::error::Error::Config(format!(
                "\"{}\" matches multiple projects:\n{}\nSpecify as workspace/project (e.g. \"alice/myteam/{}\") or use the project namespace",
                ident,
                candidates.join("\n"),
                name,
            )))
        }
    }
}

fn project_alias(p: &crate::models::ProjectResponse) -> String {
    p.namespace.clone()
}
