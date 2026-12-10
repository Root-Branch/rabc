use clap::Subcommand;

use crate::config::Config;

#[derive(Debug, Subcommand)]
#[command(arg_required_else_help = true)]
pub enum AuthCommand {
    #[command(arg_required_else_help = true)]
    Login {
        #[arg(long, required_unless_present = "google", conflicts_with = "google")]
        email: Option<String>,
        #[arg(long, help = "Password; if omitted you are prompted securely (hidden input)")]
        password: Option<String>,
        #[arg(long, help = "Two-factor authentication code")]
        totp: Option<String>,
        #[arg(long, help = "Sign in with Google: opens your browser to complete the login, then returns here")]
        google: bool,
    },
    Logout,
    Me,
}

/// Open a URL in the user's default browser. Honors $BROWSER (like xdg-open
/// does); falls back to the platform opener. Never fails hard — the caller
/// always prints the URL as a fallback.
fn open_browser(url: &str) {
    use std::process::Stdio;
    // Redirect the child's stdio so the browser's own stderr noise doesn't
    // pollute the terminal.
    let spawn = |program: &str, args: &[&str]| {
        std::process::Command::new(program)
            .args(args)
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
    };
    if let Ok(browser) = std::env::var("BROWSER") {
        let parts: Vec<&str> = browser.split_whitespace().collect();
        if let Some((cmd, rest)) = parts.split_first() {
            if spawn(cmd, rest) {
                return;
            }
        }
    }
    let opened = if cfg!(target_os = "macos") {
        spawn("open", &[])
    } else if cfg!(target_os = "windows") {
        spawn("cmd", &["/c", "start", ""])
    } else {
        spawn("xdg-open", &[])
    };
    if !opened {
        eprintln!("could not open a browser automatically — use the URL above");
    }
}

pub async fn handle(cmd: AuthCommand, config: &mut Config) -> crate::error::Result<()> {
    match cmd {
        AuthCommand::Login {
            email,
            password,
            totp,
            google,
        } => {
            let mut client = crate::api::client::Client::new(config)?;
            let resp = if google {
                crate::api::auth::login_google(&mut client, config, |url, _callback| {
                    println!("Opening your browser to sign in with Google…");
                    println!("If it doesn't open, visit:\n  \n{}\n", url);
                    println!("Waiting for you to finish in the browser…");
                    open_browser(url);
                })
                .await?
            } else {
                let email = email.ok_or_else(|| {
                    crate::error::Error::Config("--email is required (or use --google)".to_string())
                })?;
                let password = match password {
                    Some(p) => p,
                    None => rpassword::prompt_password("Password: ")
                        .map_err(|e| crate::error::Error::Config(format!("failed to read password: {}", e)))?,
                };
                crate::api::auth::login(&mut client, config, &email, &password, totp.as_deref()).await?
            };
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
