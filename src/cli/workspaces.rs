use clap::Subcommand;
use uuid::Uuid;

use crate::api::client::Client;
use crate::config::Config;

#[derive(Debug, Subcommand)]
pub enum WorkspacesCommand {
    List,
    Create {
        #[arg(long)]
        name: String,
    },
    Show {
        workspace: String,
    },
    Delete {
        workspace: String,
    },
    CurrentMember {
        workspace: String,
    },
    Permissions,
    #[command(subcommand)]
    Invitations(InvitationsCommand),
    #[command(subcommand)]
    Members(MembersCommand),
    Leave {
        workspace: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum InvitationsCommand {
    Pending,
    Accept { workspace: String },
}

#[derive(Debug, Subcommand)]
pub enum MembersCommand {
    List {
        workspace: String,
    },
    Add {
        workspace: String,
        #[arg(long)]
        email_or_username: String,
        #[arg(long, num_args = 1..)]
        permissions: Vec<String>,
    },
    Update {
        workspace: String,
        #[arg(long)]
        member_id: String,
        #[arg(long, num_args = 1..)]
        permissions: Vec<String>,
    },
    Remove {
        workspace: String,
        #[arg(long)]
        member_id: String,
    },
    Resend {
        workspace: String,
        #[arg(long)]
        member_id: String,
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
        WorkspacesCommand::Show { workspace } => {
            let id = resolve_workspace(&client, &workspace).await?;
            let ws = crate::api::workspaces::get(&client, &id).await?;
            println!("id:       {}", ws.id);
            println!("name:     {}", ws.name);
            println!("owner:    {}", ws.owner_username);
            println!("billing:  {}", ws.billing_mode);
            if ws.is_restricted {
                println!("restricted");
            }
        }
        WorkspacesCommand::Delete { workspace } => {
            let id = resolve_workspace(&client, &workspace).await?;
            crate::api::workspaces::get(&client, &id).await?;
            todo!("delete workspace")
        }
        WorkspacesCommand::CurrentMember { .. } => todo!("current-member"),
        WorkspacesCommand::Permissions => todo!("permissions"),
        WorkspacesCommand::Invitations(_) => todo!("invitations"),
        WorkspacesCommand::Members(_) => todo!("members"),
        WorkspacesCommand::Leave { .. } => todo!("leave"),
    }
    Ok(())
}

async fn resolve_workspace(client: &Client, ident: &str) -> crate::error::Result<Uuid> {
    let workspaces = crate::api::workspaces::list(client).await?;

    if let Some((owner, name)) = ident.split_once('/') {
        let matches: Vec<_> = workspaces
            .iter()
            .filter(|ws| ws.owner_username == owner && ws.name == name)
            .collect();
        return match matches.len() {
            1 => Ok(matches[0].id),
            0 => Err(crate::error::Error::Config(format!(
                "workspace \"{}\" not found",
                ident
            ))),
            _ => unreachable!(),
        };
    }

    if ident.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        let matches: Vec<_> = workspaces
            .iter()
            .filter(|ws| ws.id.to_string().starts_with(ident))
            .collect();
        return match matches.len() {
            1 => Ok(matches[0].id),
            0 => Err(crate::error::Error::Config(format!(
                "no workspace with id starting with \"{}\"",
                ident
            ))),
            _ => Err(crate::error::Error::Config(format!(
                "\"{}\" matches multiple workspaces. Use a longer id prefix.",
                ident
            ))),
        };
    }

    let matches: Vec<_> = workspaces
        .iter()
        .filter(|ws| ws.name == ident)
        .collect();
    match matches.len() {
        1 => Ok(matches[0].id),
        0 => Err(crate::error::Error::Config(format!(
            "workspace \"{}\" not found",
            ident
        ))),
        _ => {
            let candidates: Vec<_> = matches
                .iter()
                .map(|ws| format!("  {}/{}", ws.owner_username, ws.name))
                .collect();
            Err(crate::error::Error::Config(format!(
                "\"{}\" matches multiple workspaces:\n{}\nSpecify as owner/name (e.g. \"alice/{}\")",
                ident,
                candidates.join("\n"),
                ident,
            )))
        }
    }
}
