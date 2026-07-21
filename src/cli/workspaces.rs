use clap::Subcommand;

#[allow(dead_code)]
#[derive(Debug, Subcommand)]
pub enum WorkspacesCommand {
    List,
    Create {
        #[arg(long)]
        name: String,
    },
    Get {
        workspace_id: Option<String>,
    },
    Delete {
        workspace_id: Option<String>,
    },
    CurrentMember {
        workspace_id: Option<String>,
    },
    Permissions,
    #[command(subcommand)]
    Invitations(InvitationsCommand),
    #[command(subcommand)]
    Members(MembersCommand),
    Leave {
        workspace_id: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum InvitationsCommand {
    Pending,
    Accept {
        workspace_id: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
pub enum MembersCommand {
    List {
        workspace_id: Option<String>,
    },
    Add {
        workspace_id: Option<String>,
        #[arg(long)]
        email_or_username: String,
        #[arg(long, num_args = 1..)]
        permissions: Vec<String>,
    },
    Update {
        workspace_id: Option<String>,
        #[arg(long)]
        member_id: String,
        #[arg(long, num_args = 1..)]
        permissions: Vec<String>,
    },
    Remove {
        workspace_id: Option<String>,
        #[arg(long)]
        member_id: String,
    },
    Resend {
        workspace_id: Option<String>,
        #[arg(long)]
        member_id: String,
    },
}

pub async fn handle(_cmd: WorkspacesCommand) -> crate::error::Result<()> {
    todo!("workspaces commands not yet implemented")
}
