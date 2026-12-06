use clap::{Args, Subcommand};

use crate::config::Config;

#[derive(Debug, Args)]
#[command(arg_required_else_help = true)]
pub struct VolumeArgs {
    #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_app_address))]
    pub target: Option<String>,
    #[command(subcommand)]
    pub cmd: Option<VolumeCommand>,
}

#[derive(Debug, Subcommand)]
#[command(arg_required_else_help = true)]
pub enum VolumeCommand {
    List,
    #[command(arg_required_else_help = true)]
    Resize {
        #[arg(long)]
        pvc_name: String,
        #[arg(long)]
        size: String,
    },
}

pub async fn handle(args: VolumeArgs, _config: &Config) -> crate::error::Result<()> {
    match (args.target, args.cmd) {
        (None, None) => unreachable!("arg_required_else_help"),
        (None, Some(cmd)) => Err(crate::error::Error::Config(format!(
            "`volume {}` needs a target: rabc volume <app-address> {}",
            cmd_name(&cmd),
            cmd_name(&cmd)
        ))),
        // Bare target defaults to list: `rabc volume wagtail`
        (Some(_address), None) => todo!("volume commands not yet implemented"),
        (Some(_address), Some(_cmd)) => todo!("volume commands not yet implemented"),
    }
}

fn cmd_name(cmd: &VolumeCommand) -> &'static str {
    match cmd {
        VolumeCommand::List => "list",
        VolumeCommand::Resize { .. } => "resize",
    }
}
