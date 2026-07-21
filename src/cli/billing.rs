use clap::Subcommand;

#[allow(dead_code)]
#[derive(Debug, Subcommand)]
pub enum BillingCommand {
    Prices,
    Status {
        workspace_id: Option<String>,
    },
    Setup {
        workspace_id: Option<String>,
    },
    Disconnect {
        workspace_id: Option<String>,
    },
    Estimate {
        workspace_id: Option<String>,
    },
    #[command(subcommand)]
    Invoices(InvoicesCommand),
}

#[derive(Debug, Subcommand)]
pub enum InvoicesCommand {
    List {
        workspace_id: Option<String>,
    },
    Get {
        workspace_id: Option<String>,
        #[arg(long)]
        invoice_id: String,
    },
    Pay {
        workspace_id: Option<String>,
        #[arg(long)]
        invoice_id: String,
    },
}

pub async fn handle(_cmd: BillingCommand) -> crate::error::Result<()> {
    todo!("billing commands not yet implemented")
}
