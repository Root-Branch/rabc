mod api;
mod cli;
mod config;
mod error;
mod models;

use clap::{CommandFactory, Parser, Subcommand, ValueEnum};

use config::Config;
use error::Error;

#[derive(Debug, Clone, ValueEnum)]
pub enum OutputFormat {
    Json,
    Table,
}

#[derive(Debug, Parser)]
#[command(name = "rabc", version, about = "CLI client for RAB Cloud")]
pub struct Cli {
    #[arg(long, global = true, help = "API base URL")]
    pub api_url: Option<String>,

    #[arg(long, global = true, help = "Output format")]
    pub output: Option<OutputFormat>,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
#[command(arg_required_else_help = true)]
pub enum Command {
    #[command(subcommand)]
    Config(ConfigCommand),

    #[command(flatten)]
    Auth(cli::auth::AuthCommand),

    Workspace(cli::workspaces::WorkspaceArgs),
    /// List workspaces, optionally filtered by account/address: `rabc workspaces rab`
    #[command(arg_required_else_help = false)]
    Workspaces {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_workspace_address))]
        address: Option<String>,
    },

    Project(cli::projects::ProjectArgs),
    /// List projects, optionally filtered to one workspace: `rabc projects rab/wagtail`
    #[command(arg_required_else_help = false)]
    Projects {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_workspace_address))]
        workspace: Option<String>,
    },

    App(cli::apps::AppArgs),
    /// List apps, optionally filtered to one project: `rabc apps rab/wagtail/wagtail`
    #[command(arg_required_else_help = false)]
    Apps {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_project_address))]
        project: Option<String>,
    },

    Volume(cli::volume::VolumeArgs),
    /// List volumes of one app (or all apps): `rabc volumes rab/wagtail/wagtail/wagtail`
    #[command(arg_required_else_help = false)]
    Volumes {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_app_or_db_address))]
        target: Option<String>,
    },

    Database(cli::databases::DatabaseArgs),
    /// List databases, optionally filtered to one project
    #[command(arg_required_else_help = false)]
    Databases {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_project_address))]
        project: Option<String>,
    },

    Bucket(cli::buckets::BucketArgs),
    /// List buckets, optionally filtered to one project
    #[command(arg_required_else_help = false)]
    Buckets {
        #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_project_address))]
        project: Option<String>,
    },
}

#[derive(Debug, Subcommand)]
#[command(arg_required_else_help = true)]
pub enum ConfigCommand {
    Show,
    #[command(arg_required_else_help = true)]
    SetUrl {
        url: String,
    },
    #[command(arg_required_else_help = true)]
    SetWorkspace {
        id: String,
    },
    #[command(arg_required_else_help = true)]
    SetProject {
        id: String,
    },
    #[command(arg_required_else_help = true)]
    SetKratosUrl {
        url: String,
    },
}

fn main() {
    // Shell completion: `source <(COMPLETE=bash rabc)` in the user's rc
    // file. No-op unless the COMPLETE env var is set. Must run outside the
    // tokio runtime: the address completer drives its own runtime, and
    // block_on panics if called from within a runtime.
    if try_filtered_complete() {
        return;
    }
    clap_complete::CompleteEnv::with_factory(Cli::command).complete();

    tokio_main();
}

/// zsh registration script. Same as clap_complete's stock one, but with
/// command-scoped styles so TAB enters menu selection: typing narrows the
/// candidate list and Esc dismisses it. Scoped to `rabc` only
/// (`:completion:*:*:rabc:*`), so the user's global completion config for
/// other commands is untouched.
fn print_zsh_registration() {
    let bin = std::env::current_exe()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| "rabc".to_string());
    let bin = shlex_quote(&bin);
    print!(
        r#"#compdef rabc
# compdef only exists after compinit; run it if the user's zshrc didn't
if ! whence -w compdef >/dev/null 2>&1; then
    autoload -Uz compinit
    compinit
fi
zstyle ':completion:*:*:rabc:*' completer _complete
function _clap_dynamic_completer_rabc() {{
    local _CLAP_COMPLETE_INDEX=$(expr $CURRENT - 1)
    local _CLAP_IFS=$'\n'

    local completions=("${{(@f)$( \
        _CLAP_IFS="$_CLAP_IFS" \
        _CLAP_COMPLETE_INDEX="$_CLAP_COMPLETE_INDEX" \
        COMPLETE="zsh" \
        {bin} -- "${{words[@]}}" 2>/dev/null \
    )}}")

    # rabc has already fuzzy-matched the candidates against the typed word
    # (any-position subsequence match on the full address), so zsh must not
    # re-filter or "helpfully" insert part of a match: decide insertion
    # ourselves. Candidates are literal values and may contain ':' (e.g.
    # `rabc volume <address>:<pvc>`).
    (( ${{#completions[@]}} )) || return 1

    if (( ${{#completions[@]}} == 1 )); then
        # single match: replace the typed word with the full address
        compadd -U -- "$completions[1]"
    else
        # longest common prefix of all candidates
        local lcp="$completions[1]" c
        for c in "${{completions[@]:1}}"; do
            while [[ "$c" != "$lcp"* ]]; do lcp="${{lcp%?}}"; done
        done
        if [[ -n "$lcp" && "$lcp" == "$PREFIX"* && ${{#lcp}} -gt ${{#PREFIX}} ]]; then
            # every candidate extends the typed prefix (e.g. `rab` -> `rab/`):
            # normal prefix completion inserts the common part
            compadd -a completions
        else
            # ambiguous fuzzy matches: list only, never mangle the typed
            # word. The -n match pins the common prefix of all matches to
            # exactly the typed word (so insertion is a no-op) without
            # appearing in the list; -p hides the prefix from the listing.
            compadd -U -n -- "$PREFIX"
            compadd -U -p "$PREFIX" -a completions
        fi
    fi
}}
compdef _clap_dynamic_completer_rabc rabc"#
    );
}

fn shlex_quote(s: &str) -> String {
    if s.chars().all(|c| c.is_alphanumeric() || "/_.-".contains(c)) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// Handle a dynamic completion request ourselves so option flags can be
/// filtered out (we only complete subcommands and positional values).
/// Returns true if this run was a completion request. Registration script
/// requests (no args after `--`) are left to CompleteEnv.
fn try_filtered_complete() -> bool {
    use clap::CommandFactory;
    use std::ffi::OsString;

    if std::env::var_os("COMPLETE").is_none() {
        return false;
    }
    let args: Vec<OsString> = std::env::args_os().collect();
    let escape_index = args
        .iter()
        .position(|a| *a == "--")
        .map(|i| i + 1)
        .unwrap_or(args.len());
    if escape_index >= args.len() {
        // Registration request: for zsh emit our own script with menu
        // selection enabled (typing narrows the list, Esc dismisses it);
        // other shells fall through to CompleteEnv's stock script.
        let shell = std::env::var("COMPLETE").unwrap_or_default();
        log_complete(&format!("registration shell={}", shell));
        if shell == "zsh" {
            print_zsh_registration();
            return true;
        }
        return false;
    }

    // Prevent child completers from re-entering completion logic.
    std::env::remove_var("COMPLETE");

    let mut cmd = Cli::command();
    let mut rest = args.clone();
    rest.drain(0..escape_index);
    let index: usize = std::env::var("_CLAP_COMPLETE_INDEX")
        .ok()
        .and_then(|i| i.parse().ok())
        .unwrap_or_default();
    let ifs = std::env::var("_CLAP_IFS").unwrap_or_else(|_| "\n".to_string());
    let current_dir = std::env::current_dir().ok();

    log_complete(&format!("req index={} words={:?}", index, rest));

    // Target-first commands (`rabc <cmd> <address> <action>`): at the
    // address position (the word right after the command) offer only
    // addresses, not the subcommand list. Subcommands are still completed
    // after the address (`rabc app wagtail <TAB>`).
    let mut subcommand_names: Option<std::collections::HashSet<String>> = None;
    // `rabc app cp <src> <dst>` works without an address, so `cp` stays a
    // legitimate completion at the address position of the `app` command.
    let mut keep_at_address: Option<&str> = None;
    if index == 2 && rest.len() == 3 {
        if let Some(parent) = cmd.find_subcommand(rest[1].to_string_lossy().as_ref()) {
            const TARGET_FIRST: [&str; 6] =
                ["app", "project", "workspace", "database", "bucket", "volume"];
            if TARGET_FIRST.contains(&parent.get_name()) {
                if parent.get_name() == "app" {
                    keep_at_address = Some("cp");
                }
                subcommand_names = Some(
                    parent
                        .get_subcommands()
                        .flat_map(|sc| {
                            std::iter::once(sc.get_name().to_string())
                                .chain(sc.get_all_aliases().map(|a| a.to_string()))
                        })
                        // the auto-generated help subcommand only appears after build()
                        .chain(std::iter::once("help".to_string()))
                        .collect(),
                );
            }
        }
    }

    if let Ok(mut candidates) =
        clap_complete::engine::complete(&mut cmd, rest, index, current_dir.as_deref())
    {
        log_complete(&format!(
            "raw={:?} filter={:?}",
            candidates.iter().map(|c| c.get_value().to_string_lossy().into_owned()).collect::<Vec<_>>(),
            subcommand_names
        ));
        if let Some(names) = &subcommand_names {
            candidates.retain(|c| {
                let v = c.get_value().to_string_lossy().into_owned();
                !(names.contains(&v) && Some(v.as_str()) != keep_at_address)
            });
        }
        let mut out = String::new();
        let mut first = true;
        for c in &candidates {
            let value = c.get_value().to_string_lossy();
            if value.starts_with('-') {
                continue; // no option flags in completion
            }
            if !first {
                out.push_str(&ifs);
            }
            first = false;
            out.push_str(&value);
        }
        log_complete(&format!("candidates={:?}", out));
        print!("{}", out);
    }
    true
}

/// Append a line to the file named by RABC_COMPLETE_LOG. Debugging aid for
/// shell completion: shows whether the shell re-invokes the binary on every
/// keystroke. No-op unless the env var is set.
fn log_complete(msg: &str) {
    if let Ok(path) = std::env::var("RABC_COMPLETE_LOG") {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let ts = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0);
            let _ = writeln!(f, "[{}] {}", ts, msg);
        }
    }
}

#[tokio::main]
async fn tokio_main() {
    if let Err(e) = run().await {
        eprintln!("error: {}", e);
        std::process::exit(1);
    }
}

async fn run() -> error::Result<()> {
    let cli = Cli::parse();

    let mut config = Config::load().unwrap_or_default();

    if let Some(url) = cli.api_url {
        config.api_url = url;
    }
    match cli.command {
        Command::Config(cmd) => handle_config(cmd, &mut config).await?,
        Command::Auth(cmd) => {
            cli::auth::handle(cmd, &mut config).await?;
        }
        Command::Workspace(cmd) => {
            cli::workspaces::handle(cmd, &mut config).await?;
        }
        Command::Workspaces { address } => {
            cli::workspaces::list_all(&mut config, address.as_deref()).await?;
        }
        Command::Project(cmd) => {
            cli::projects::handle(cmd, &mut config).await?;
        }
        Command::Projects { workspace } => {
            cli::projects::list_all(&mut config, workspace.as_deref()).await?;
        }
        Command::App(cmd) => {
            cli::apps::handle(cmd, &config).await?;
        }
        Command::Apps { project } => {
            cli::apps::list(&config, project.as_deref()).await?;
        }
        Command::Volume(cmd) => {
            cli::volume::handle(cmd, &config).await?;
        }
        Command::Volumes { target } => {
            cli::volume::list_parent(&config, target.as_deref()).await?;
        }
        Command::Database(cmd) => {
            cli::databases::handle(cmd, &config).await?;
        }
        Command::Databases { project } => {
            cli::databases::list_all(&config, project.as_deref()).await?;
        }
        Command::Bucket(cmd) => {
            cli::buckets::handle(cmd, &config).await?;
        }
        Command::Buckets { project } => {
            cli::buckets::list_all(&config, project.as_deref()).await?;
        }
    }

    Ok(())
}

async fn handle_config(cmd: ConfigCommand, config: &mut Config) -> error::Result<()> {
    match cmd {
        ConfigCommand::Show => {
            let path = Config::config_path();
            println!("config path: {}", path);
            println!();
            println!(
                "{}",
                serde_json::to_string_pretty(config)
                    .map_err(|e| Error::Parse(e.to_string()))?
            );
        }
        ConfigCommand::SetUrl { url } => {
            config.api_url = url;
            config.save()?;
            println!("api_url set to {}", config.api_url);
        }
        ConfigCommand::SetWorkspace { id } => {
            config.workspace_id = Some(id);
            config.save()?;
            println!(
                "workspace_id set to {}",
                config.workspace_id.as_deref().unwrap_or("none")
            );
        }
        ConfigCommand::SetProject { id } => {
            config.project_id = Some(id);
            config.save()?;
            println!(
                "project_id set to {}",
                config.project_id.as_deref().unwrap_or("none")
            );
        }
        ConfigCommand::SetKratosUrl { url } => {
            config.kratos_url = if url.is_empty() { None } else { Some(url) };
            config.save()?;
            println!(
                "kratos_url set to {}",
                config.kratos_url.as_deref().unwrap_or("auto-discover")
            );
        }
    }
    Ok(())
}
