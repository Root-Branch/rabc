use clap::Subcommand;

#[allow(dead_code)]
#[derive(Debug, Subcommand)]
pub enum GithubCommand {
    Connect,
    Disconnect,
    Status,
    Repos,
    Branches {
        #[arg(long)]
        owner: String,
        #[arg(long)]
        repo: String,
    },
}

pub async fn handle(_cmd: GithubCommand) -> crate::error::Result<()> {
    todo!("github commands not yet implemented")
}
