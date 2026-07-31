use clap::Subcommand;

use crate::api::client::Client;
use crate::config::Config;

#[derive(Debug, Subcommand)]
pub enum CrudCommand {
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
        project_id: String,
        #[arg(long)]
        app_id: String,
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
}

pub async fn handle(cmd: CrudCommand, config: &Config) -> crate::error::Result<()> {
    match cmd {
        CrudCommand::List { project } => {
            let client = Client::new(config)?;
            let project_id = crate::cli::projects::resolve_project(&client, config, &project).await?;
            let apps = crate::api::apps::list(&client, &project_id).await?;

            let mut name_w = 4;  // "NAME".len()
            let mut type_w = 4;  // "TYPE".len()
            let mut status_w = 6; // "STATUS".len()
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
        }
        _ => todo!("apps crud command not yet implemented"),
    }
    Ok(())
}
