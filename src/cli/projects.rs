use clap::{Args, Subcommand};
use uuid::Uuid;

use crate::api::client::Client;
use crate::config::Config;

#[derive(Debug, Args)]
#[command(arg_required_else_help = true)]
pub struct ProjectArgs {
    #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_project_address))]
    pub target: Option<String>,
    #[command(subcommand)]
    pub cmd: Option<ProjectCommand>,
}

#[derive(Debug, Subcommand)]
pub enum ProjectCommand {
    #[command(arg_required_else_help = true)]
    Create {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_project_address))]
        address: String,
    },
    // ── Target actions: `rabc project <address> <action>` ──
    Show,
    Delete,
    Rename {
        new_name: String,
    },
}

pub async fn handle(args: ProjectArgs, config: &mut Config) -> crate::error::Result<()> {
    let client = Client::new(config)?;

    match (args.target, args.cmd) {
        (None, None) => unreachable!("arg_required_else_help"),
        (None, Some(cmd)) => handle_top(cmd, config, &client).await,
        // Bare target defaults to show: `rabc project wagtail`
        (Some(address), None) => {
            handle_target(&address, ProjectCommand::Show, config, &client).await
        }
        (Some(address), Some(cmd)) => handle_target(&address, cmd, config, &client).await,
    }
}

pub async fn list_all(config: &mut Config, workspace: Option<&str>) -> crate::error::Result<()> {
    let client = Client::new(config)?;
    let mut projects = crate::api::projects::list(&client).await?;
    if let Some(addr) = workspace {
        let resolved = crate::cli::address::resolve_workspace(&client, config, addr).await?;
        projects.retain(|p| p.workspace_id == Some(resolved.id));
        if projects.is_empty() {
            println!("{} has no projects", resolved.path);
            return Ok(());
        }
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
    Ok(())
}

fn cmd_name(cmd: &ProjectCommand) -> &'static str {
    match cmd {
        ProjectCommand::Create { .. } => "create",
        ProjectCommand::Show => "show",
        ProjectCommand::Delete => "delete",
        ProjectCommand::Rename { .. } => "rename",
    }
}

async fn handle_top(
    cmd: ProjectCommand,
    config: &mut Config,
    client: &Client,
) -> crate::error::Result<()> {
    match cmd {
        ProjectCommand::Create { address } => {
            let addr = crate::cli::address::Address::parse_project(&address)?;
            let name = addr.project.clone().ok_or_else(|| {
                crate::error::Error::Config(format!(
                    "invalid address \"{}\": expected [workspace/] new-project-name",
                    address
                ))
            })?;
            let workspace_id = match &addr.workspace {
                Some(w) => match crate::cli::address::resolve_workspace(&client, config, w).await {
                    Ok(resolved) => resolved.id,
                    Err(e) if e.to_string().contains("not found") => {
                        // Offer to create the missing workspace.
                        use std::io::{self, Write};
                        print!("Workspace \"{}\" does not exist. Create it? [y/N]: ", w);
                        io::stdout().flush().ok();
                        let mut input = String::new();
                        io::stdin().read_line(&mut input)?;
                        if !matches!(input.trim().to_lowercase().as_str(), "y" | "yes") {
                            println!("Cancelled.");
                            return Ok(());
                        }
                        let name = w.rsplit('/').next().unwrap_or(w);
                        crate::api::workspaces::create(&client, name).await?.id
                    }
                    Err(e) => return Err(e),
                },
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
        cmd @ (ProjectCommand::Show | ProjectCommand::Delete | ProjectCommand::Rename { .. }) => {
            return Err(crate::error::Error::Config(format!(
                "`project {}` needs a target: rabc project <address> {}",
                cmd_name(&cmd),
                cmd_name(&cmd)
            )));
        }
    }
    Ok(())
}

async fn handle_target(
    address: &str,
    cmd: ProjectCommand,
    config: &mut Config,
    client: &Client,
) -> crate::error::Result<()> {
    match cmd {
        ProjectCommand::Create { .. } => unreachable!(),
        ProjectCommand::Show => {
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
        ProjectCommand::Delete => {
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

            use std::io::{self, Write};
            let confirm = |prompt: &str| -> crate::error::Result<bool> {
                print!("{}", prompt);
                io::stdout().flush().ok();
                let mut input = String::new();
                io::stdin().read_line(&mut input)?;
                Ok(matches!(input.trim().to_lowercase().as_str(), "y" | "yes"))
            };

            // Warn if the project still contains anything.
            let apps = crate::api::apps::list(&client, &id).await?;
            let databases = crate::api::databases::list(&client, &id).await?;
            let contents = apps.len() + databases.len();
            if contents > 0 {
                println!(
                    "\x1b[33mWarning: project {} is not empty — it contains {} app(s) and {} database(s):\x1b[0m",
                    p.name,
                    apps.len(),
                    databases.len()
                );
                for a in &apps {
                    println!("\x1b[33m  - app: {} ({})\x1b[0m", a.name, a.service_type);
                }
                for d in &databases {
                    println!("\x1b[33m  - database: {} ({})\x1b[0m", d.name, d.db_type);
                }
                if !confirm("Continue with deletion? [y/N]: ")? {
                    println!("Cancelled.");
                    return Ok(());
                }
            }

            let sure = confirm(&format!(
                "\x1b[31mDelete project {} in workspace {}? This cannot be undone. [y/N]: \x1b[0m",
                p.name, ws_alias
            ))?;
            if sure {
                crate::api::projects::delete(&client, &id).await?;
                println!("Project deleted.");
            } else {
                println!("Cancelled.");
            }
        }
        ProjectCommand::Rename { new_name } => {
            let addr = crate::cli::address::Address::parse_project(&address)?;
            let resolved = crate::cli::address::resolve_project(&client, config, &addr).await?;
            let resp = crate::api::projects::rename(&client, &resolved.id, &new_name).await?;
            let name = resp["name"].as_str().unwrap_or(&new_name);
            println!("Project {} renamed to \"{}\"", resolved.path, name);
        }
    }
    Ok(())
}
