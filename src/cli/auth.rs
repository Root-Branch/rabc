use clap::Subcommand;

use crate::config::Config;

#[derive(Debug, Subcommand)]
pub enum AuthCommand {
    Login {
        #[arg(long)]
        email: String,
        #[arg(long)]
        password: String,
        #[arg(long, help = "Two-factor authentication code")]
        totp: Option<String>,
    },
    Logout,
    Me,
}

pub async fn handle(cmd: AuthCommand, config: &mut Config) -> crate::error::Result<()> {
    match cmd {
        AuthCommand::Login { email, password, totp } => {
            let mut client = crate::api::client::Client::new(config)?;
            let resp = crate::api::auth::login(&mut client, &email, &password, totp.as_deref()).await?;
            config.token = Some(resp.token);
            config.save()?;
            println!("Logged in as {}", resp.user.username);
        }
        AuthCommand::Logout => {
            let client = crate::api::client::Client::new(config)?;
            crate::api::auth::logout(&client).await?;
            config.token = None;
            config.save()?;
            println!("Logged out");
        }
        AuthCommand::Me => {
            let client = crate::api::client::Client::new(config)?;
            let user = crate::api::auth::me(&client).await?;
            println!("{} ({})", user.username, user.email);
        }
    }
    Ok(())
}
