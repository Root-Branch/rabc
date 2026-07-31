use clap::Subcommand;

use crate::api::client::Client;

#[derive(Debug, Subcommand)]
pub enum GithubCommand {
    Connect,
    Disconnect,
    Status,
    Repos {
        #[arg(long)]
        search: Option<String>,
    },
    Branches {
        #[arg(long)]
        owner: String,
        #[arg(long)]
        repo: String,
    },
}

pub async fn handle(cmd: GithubCommand, client: &Client) -> crate::error::Result<()> {
    match cmd {
        GithubCommand::Status => {
            let s = crate::api::github::status(client).await?;
            if s.installations.is_empty() {
                println!("connected:  false");
            } else {
                println!("connected:  true");
                println!("installations ({}):", s.installations.len());
                for inst in &s.installations {
                    println!(
                        "  {} ({})",
                        inst.account_login, inst.account_type
                    );
                }
            }
        }
        GithubCommand::Repos { search } => {
            let repos = crate::api::github::repos(client, search.as_deref()).await?;
            for r in &repos {
                println!("{}", r.full_name);
            }
        }
        _ => todo!("github command not yet implemented"),
    }
    Ok(())
}
