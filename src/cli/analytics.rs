use clap::Subcommand;

#[allow(dead_code)]
#[derive(Debug, Subcommand)]
pub enum AnalyticsCommand {
    Get {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
    Status {
        #[arg(long)]
        project_id: String,
        #[arg(long)]
        app_id: String,
    },
}

pub async fn handle(_cmd: AnalyticsCommand) -> crate::error::Result<()> {
    todo!("analytics commands not yet implemented")
}
