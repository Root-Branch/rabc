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
        #[arg(long, help = "Two-factor code (6-digit TOTP or recovery code); if omitted you are prompted when the account requires MFA")]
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

/// Spawn the single stdin line reader for the whole login command. Both the
/// OIDC paste fallback and the MFA prompt read from this channel, so no line
/// typed by the user is ever consumed by a leftover blocked reader.
fn spawn_stdin_reader() -> std::sync::mpsc::Receiver<String> {
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        let mut line = String::new();
        loop {
            line.clear();
            match std::io::stdin().read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    if tx.send(line.clone()).is_err() {
                        break;
                    }
                }
            }
        }
    });
    rx
}

/// Read one MFA code from the shared stdin channel (codes are ephemeral,
/// shown while typing like `gh auth login`). Returns None on EOF/empty.
fn read_code(prompt: &str, rx: &std::sync::mpsc::Receiver<String>) -> Option<String> {
    use std::io::Write;
    eprint!("{}", prompt);
    let _ = std::io::stderr().flush();
    let line = rx.recv().ok()?;
    let code = line.trim();
    (!code.is_empty()).then(|| code.to_string())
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
            let step = if google {
                // The stdin reader must only run when it is actually needed:
                // it competes with rpassword's /dev/tty read for the same
                // terminal input, so spawning it during a password login can
                // swallow the password.
                let mut stdin_rx = spawn_stdin_reader();
                crate::api::auth::login_google(&mut client, config, |url, _callback| {
                    println!("Opening your browser to sign in with Google…");
                    println!("If it doesn't open, visit:\n  \n{}\n", url);
                    println!("Waiting for you to finish in the browser…");
                    open_browser(url);
                }, &mut stdin_rx)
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
            let resp = match step {
                crate::api::auth::LoginStep::Done(resp) => resp,
                crate::api::auth::LoginStep::MfaRequired { kratos_url, session_token } => {
                    // Spawn the stdin reader only now — the password prompt
                    // above reads from /dev/tty and must not race a stdin
                    // reader for the same terminal input.
                    let stdin_rx = spawn_stdin_reader();
                    // Account has MFA: prompt for the second factor (up to 3
                    // attempts). 6-digit numeric → TOTP, anything else →
                    // recovery code, mirroring the web UI.
                    let mut attempt = 0;
                    loop {
                        attempt += 1;
                        let prompt = if attempt == 1 {
                            "Two-factor code (6-digit authenticator code or recovery code): "
                        } else {
                            &format!("Invalid code — try again ({}/3): ", attempt)
                        };
                        let Some(code) = read_code(prompt, &stdin_rx) else {
                            crate::api::auth::abandon_mfa(&kratos_url, &session_token).await;
                            return Err(crate::error::Error::Auth("no two-factor code provided".into()));
                        };
                        match crate::api::auth::login_mfa(&mut client, &kratos_url, &session_token, &code).await {
                            Ok(resp) => break resp,
                            Err(e) => {
                                if attempt >= 3 {
                                    crate::api::auth::abandon_mfa(&kratos_url, &session_token).await;
                                    return Err(e);
                                }
                                eprintln!("{}", e);
                            }
                        }
                    }
                }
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
