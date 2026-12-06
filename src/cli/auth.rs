use clap::Subcommand;

use crate::config::Config;

#[derive(Debug, Subcommand)]
#[command(arg_required_else_help = true)]
pub enum AuthCommand {
    #[command(arg_required_else_help = true)]
    Login {
        #[arg(long)]
        email: String,
        #[arg(long, help = "Password; if omitted you are prompted securely (hidden input)")]
        password: Option<String>,
        #[arg(long, help = "Two-factor authentication code")]
        totp: Option<String>,
    },
    Logout,
    Me,
}

pub async fn handle(cmd: AuthCommand, config: &mut Config) -> crate::error::Result<()> {
    match cmd {
        AuthCommand::Login {
            email,
            password,
            totp,
        } => {
            let password = match password {
                Some(p) => p,
                None => rpassword::prompt_password("Password: ")
                    .map_err(|e| crate::error::Error::Config(format!("failed to read password: {}", e)))?,
            };
            let mut client = crate::api::client::Client::new(config)?;
            let resp = crate::api::auth::login(&mut client, config, &email, &password, totp.as_deref()).await?;
            config.token = Some(resp.token);
            config.save()?;
            println!("Logged in as {}", resp.user.username);
        }
        AuthCommand::Logout => {
            let client = crate::api::client::Client::new(config)?;
            crate::api::auth::logout(&client, config).await?;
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
