use clap::Subcommand;

#[allow(dead_code)]
#[derive(Debug, Subcommand)]
pub enum ProjectsCommand {
    List {
        workspace_id: Option<String>,
    },
    Create {
        #[arg(long)]
        name: String,
        #[arg(long)]
        workspace_id: String,
    },
    Get {
        project_id: Option<String>,
    },
    Delete {
        project_id: Option<String>,
    },
    Energy {
        project_id: Option<String>,
    },
}

pub async fn handle(_cmd: ProjectsCommand) -> crate::error::Result<()> {
    todo!("projects commands not yet implemented")
}
