use clap::Subcommand;

#[allow(dead_code)]
#[derive(Debug, Subcommand)]
pub enum GitlabCommand {
    Connect,
    Disconnect,
    Status,
    Repos,
    Branches {
        #[arg(long)]
        project_id: String,
    },
}

pub async fn handle(_cmd: GitlabCommand) -> crate::error::Result<()> {
    todo!("gitlab commands not yet implemented")
}
