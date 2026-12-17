use std::io::Cursor;
use std::path::{Path, PathBuf};

use futures::{SinkExt, StreamExt};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::api::shell::{self, ServerMessage};
use crate::cli::address::{self, Address};
use crate::config::Config;
use crate::error::Error;

fn ws_err(error: impl std::fmt::Display) -> Error {
    Error::Network(format!("websocket error: {}", error))
}

fn io_err(error: std::io::Error) -> Error {
    Error::Config(format!("io error: {}", error))
}

async fn resolve_address(
    config: &Config,
    raw: &str,
) -> crate::error::Result<(uuid::Uuid, uuid::Uuid)> {
    let client = crate::api::client::Client::new(config)?;
    let addr = Address::parse_app(raw)?;
    let r = address::resolve_app(&client, config, &addr).await?;
    Ok((r.project_id, r.id))
}

/// Resolve an address embedded in a larger argument (`address:/path`), so
/// ambiguity suggestions keep the `:/path` suffix.
async fn resolve_address_in_arg(
    config: &Config,
    raw: &str,
    arg: &str,
) -> crate::error::Result<(uuid::Uuid, uuid::Uuid)> {
    let client = crate::api::client::Client::new(config)?;
    let r = address::resolve_app_in_arg(&client, config, raw, arg).await?;
    Ok((r.project_id, r.id))
}

/// Run a one-shot command in an app container and collect its output.
pub(crate) async fn run_capture(
    config: &Config,
    project_id: uuid::Uuid,
    app_id: uuid::Uuid,
    container: Option<&str>,
    command: &[String],
    input: Option<&[u8]>,
) -> crate::error::Result<(i32, Vec<u8>, Vec<u8>)> {
    let socket = shell::connect(
        config,
        &project_id.to_string(),
        &app_id.to_string(),
        false,
        container,
        None,
    )
    .await?;
    let (mut sink, mut stream) = socket.split();

    sink.send(shell::start_message(command, input.map(|d| d.len())))
        .await
        .map_err(ws_err)?;
    if let Some(data) = input {
        for chunk in data.chunks(64 * 1024) {
            sink.send(shell::stdin_frame(chunk)).await.map_err(ws_err)?;
        }
        // Only signal EOF when we declared stdin_bytes: without a declared
        // size the backend treats stdin_eof as "close stdin", which kills
        // the exec mid-stream and loses the real exit status.
        sink.send(shell::stdin_eof_message())
            .await
            .map_err(ws_err)?;
    }

    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut exit = 0;
    while let Some(message) = stream.next().await {
        let message = message.map_err(ws_err)?;
        match shell::decode(message) {
            Some(ServerMessage::Stdout(data)) => stdout.extend_from_slice(&data),
            Some(ServerMessage::Stderr(data)) => stderr.extend_from_slice(&data),
            Some(ServerMessage::Exit(code)) => {
                exit = code;
                break;
            }
            Some(ServerMessage::Error(message)) => return Err(Error::Network(message)),
            None => {}
        }
    }

    Ok((exit, stdout, stderr))
}

/// Like [`run_capture`], but targets a specific pod.
pub(crate) async fn run_capture_pod(
    config: &Config,
    project_id: uuid::Uuid,
    app_id: uuid::Uuid,
    container: Option<&str>,
    pod: Option<&str>,
    command: &[String],
    input: Option<&[u8]>,
) -> crate::error::Result<(i32, Vec<u8>, Vec<u8>)> {
    let socket = shell::connect(
        config,
        &project_id.to_string(),
        &app_id.to_string(),
        false,
        container,
        pod,
    )
    .await?;
    let (mut sink, mut stream) = socket.split();

    sink.send(shell::start_message(command, input.map(|d| d.len())))
        .await
        .map_err(ws_err)?;
    if let Some(data) = input {
        for chunk in data.chunks(64 * 1024) {
            sink.send(shell::stdin_frame(chunk)).await.map_err(ws_err)?;
        }
        sink.send(shell::stdin_eof_message())
            .await
            .map_err(ws_err)?;
    }

    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut exit = 0;
    while let Some(message) = stream.next().await {
        let message = message.map_err(ws_err)?;
        match shell::decode(message) {
            Some(ServerMessage::Stdout(data)) => stdout.extend_from_slice(&data),
            Some(ServerMessage::Stderr(data)) => stderr.extend_from_slice(&data),
            Some(ServerMessage::Exit(code)) => {
                exit = code;
                break;
            }
            Some(ServerMessage::Error(message)) => return Err(Error::Network(message)),
            None => {}
        }
    }

    Ok((exit, stdout, stderr))
}

pub async fn run_exec(
    config: &Config,
    address: String,
    container: Option<String>,
    pod: Option<String>,
    command: Vec<String>,
) -> crate::error::Result<()> {
    let (project_id, app_id) = resolve_address(config, &address).await?;

    let socket = shell::connect(
        config,
        &project_id.to_string(),
        &app_id.to_string(),
        false,
        container.as_deref(),
        pod.as_deref(),
    )
    .await?;
    let (mut sink, mut stream) = socket.split();

    sink.send(shell::start_message(&command, None))
        .await
        .map_err(ws_err)?;
    sink.send(shell::stdin_eof_message())
        .await
        .map_err(ws_err)?;

    let mut stdout = tokio::io::stdout();
    let mut stderr = tokio::io::stderr();
    let mut exit = 0;

    while let Some(message) = stream.next().await {
        let message = message.map_err(ws_err)?;
        match shell::decode(message) {
            Some(ServerMessage::Stdout(data)) => {
                stdout.write_all(&data).await?;
                stdout.flush().await?;
            }
            Some(ServerMessage::Stderr(data)) => {
                stderr.write_all(&data).await?;
                stderr.flush().await?;
            }
            Some(ServerMessage::Exit(code)) => {
                exit = code;
                break;
            }
            Some(ServerMessage::Error(message)) => {
                eprintln!("{}", message);
                exit = 1;
                break;
            }
            None => {}
        }
    }

    if exit != 0 {
        std::process::exit(exit);
    }
    Ok(())
}

struct RawModeGuard;

impl RawModeGuard {
    fn enable() -> crate::error::Result<Self> {
        crossterm::terminal::enable_raw_mode()
            .map_err(|e| Error::Config(format!("failed to enable raw mode: {}", e)))?;
        Ok(RawModeGuard)
    }
}

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        let _ = crossterm::terminal::disable_raw_mode();
    }
}

// SIGWINCH is unix-only; elsewhere this never resolves, so the interactive
// shell simply has no live resize notifications.
#[cfg(unix)]
async fn wait_for_resize(sig: &mut tokio::signal::unix::Signal) {
    sig.recv().await;
}

#[cfg(not(unix))]
async fn wait_for_resize(_: &mut ()) {
    std::future::pending::<()>().await;
}

pub async fn run_shell(
    config: &Config,
    address: String,
    container: Option<String>,
    pod: Option<String>,
    shell_path: Option<String>,
) -> crate::error::Result<()> {
    let (project_id, app_id) = resolve_address(config, &address).await?;

    let socket = shell::connect(
        config,
        &project_id.to_string(),
        &app_id.to_string(),
        true,
        container.as_deref(),
        pod.as_deref(),
    )
    .await?;
    let (mut sink, mut stream) = socket.split();

    let bootstrap = shell_bootstrap(shell_path.as_deref());
    let command = vec!["/bin/sh".to_string(), "-c".to_string(), bootstrap];
    sink.send(shell::start_message(&command, None))
        .await
        .map_err(ws_err)?;
    if let Ok((cols, rows)) = crossterm::terminal::size() {
        let _ = sink.send(shell::resize_message(cols, rows)).await;
    }

    let guard = RawModeGuard::enable()?;

    // SIGWINCH is unix-only; on other platforms there is no resize watcher.
    #[cfg(unix)]
    let mut sigwinch =
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::window_change())
            .map_err(|e| Error::Config(format!("failed to watch terminal size: {}", e)))?;
    #[cfg(not(unix))]
    let mut sigwinch = ();

    let mut stdin = tokio::io::stdin();
    let mut stdout = tokio::io::stdout();
    let mut buf = [0u8; 8192];
    let mut exit = 0;

    loop {
        tokio::select! {
            _ = wait_for_resize(&mut sigwinch) => {
                if let Ok((cols, rows)) = crossterm::terminal::size() {
                    let _ = sink.send(shell::resize_message(cols, rows)).await;
                }
            }
            read = stdin.read(&mut buf) => {
                match read {
                    Ok(0) => {
                        let _ = sink.send(shell::stdin_eof_message()).await;
                    }
                    Ok(n) => {
                        let _ = sink.send(shell::stdin_frame(&buf[..n])).await;
                    }
                    Err(_) => break,
                }
            }
            incoming = stream.next() => {
                match incoming {
                    Some(Ok(message)) => match shell::decode(message) {
                        Some(ServerMessage::Stdout(data)) | Some(ServerMessage::Stderr(data)) => {
                            let _ = stdout.write_all(&data).await;
                            let _ = stdout.flush().await;
                        }
                        Some(ServerMessage::Exit(code)) => {
                            exit = code;
                            break;
                        }
                        Some(ServerMessage::Error(message)) => {
                            let _ = stdout.write_all(format!("\r\n{}\r\n", message).as_bytes()).await;
                            let _ = stdout.flush().await;
                            break;
                        }
                        None => {}
                    },
                    Some(Err(_)) | None => break,
                }
            }
        }
    }

    drop(guard);
    std::process::exit(exit);
}

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// Build a shell bootstrap that sets a coloured prompt, colours for ls/grep and
/// persistent (per-container) history, then execs bash (or sh as a fallback).
fn shell_bootstrap(shell_override: Option<&str>) -> String {
    let target = match shell_override {
        Some(shell) => format!("RAB_TARGET_SHELL={}\n", shell_quote(shell)),
        None => "RAB_TARGET_SHELL=\n".to_string(),
    };

    format!(
        "{target}export TERM=xterm-256color\n\
if [ -z \"$RAB_TARGET_SHELL\" ]; then\n\
  if command -v bash >/dev/null 2>&1; then RAB_TARGET_SHELL=bash; else RAB_TARGET_SHELL=/bin/sh; fi\n\
fi\n\
case \"$RAB_TARGET_SHELL\" in\n\
  *bash)\n\
    RABRC=/tmp/.rab-shell_rc\n\
    if cat > \"$RABRC\" <<'RABRC'\n\
shopt -s checkwinsize histappend\n\
export HISTFILE=/tmp/.rab-shell_history\n\
export HISTSIZE=5000\n\
export HISTFILESIZE=10000\n\
alias ls='ls --color=auto'\n\
alias ll='ls -alF --color=auto'\n\
alias la='ls -A --color=auto'\n\
alias grep='grep --color=auto'\n\
PS1='\\[\\e[32m\\]\\u@\\h\\[\\e[0m\\]:\\[\\e[34m\\]\\w\\[\\e[0m\\]\\$ '\n\
RABRC\n\
    then\n\
      exec \"$RAB_TARGET_SHELL\" --rcfile \"$RABRC\" -i\n\
    fi\n\
    export PS1='\\[\\e[32m\\]\\u@\\h\\[\\e[0m\\]:\\[\\e[34m\\]\\w\\[\\e[0m\\]\\$ '\n\
    exec \"$RAB_TARGET_SHELL\" -i\n\
    ;;\n\
  *)\n\
    export PS1='\\h:\\w\\$ '\n\
    exec \"$RAB_TARGET_SHELL\" -i\n\
    ;;\n\
esac\n",
        target = target
    )
}

fn split_remote(value: &str) -> Option<(&str, &str)> {
    let (app, path) = value.split_once(':')?;
    if app.is_empty() || path.is_empty() {
        return None;
    }
    Some((app, path))
}

fn split_remote_path(remote: &str) -> crate::error::Result<(String, String)> {
    let trimmed = remote.trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(Error::Config("invalid remote path".into()));
    }
    match trimmed.rfind('/') {
        Some(index) => {
            let dir = &trimmed[..index];
            let dir = if dir.is_empty() { "/" } else { dir };
            Ok((dir.to_string(), trimmed[index + 1..].to_string()))
        }
        None => Ok((".".to_string(), trimmed.to_string())),
    }
}

pub async fn run_cp(
    config: &Config,
    src: String,
    dst: String,
    container: Option<String>,
) -> crate::error::Result<()> {
    match (split_remote(&src), split_remote(&dst)) {
        (Some((addr, remote)), None) => {
            run_pull_inner(config, addr, Some(src.as_str()), remote, Some(dst), container).await
        }
        (None, Some((addr, remote))) => {
            run_push_inner(config, addr, Some(dst.as_str()), src, remote, container).await
        }
        (Some(_), Some(_)) => Err(Error::Config(
            "both source and destination look remote".into(),
        )),
        (None, None) => Err(Error::Config(
            "one of source/destination must be <address>:<path>".into(),
        )),
    }
}

async fn run_pull_inner(
    config: &Config,
    address: &str,
    arg: Option<&str>,
    remote: &str,
    local: Option<String>,
    container: Option<String>,
) -> crate::error::Result<()> {
    let (project_id, app_id) = match arg {
        Some(a) => resolve_address_in_arg(config, address, a).await?,
        None => resolve_address(config, address).await?,
    };
    let (dir, name) = split_remote_path(remote)?;

    let command = vec![
        "tar".to_string(),
        "-C".to_string(),
        dir,
        "-cf".to_string(),
        "-".to_string(),
        name.clone(),
    ];
    let (code, stdout, stderr) = run_capture(
        config,
        project_id,
        app_id,
        container.as_deref(),
        &command,
        None,
    )
    .await?;
    if code != 0 {
        return Err(Error::Network(format!(
            "remote tar failed (exit {}): {}",
            code,
            String::from_utf8_lossy(&stderr).trim()
        )));
    }

    let local = local.unwrap_or_else(|| name.clone());
    extract_archive_into(&stdout, Path::new(&local))?;
    println!("{}", local);
    Ok(())
}

async fn run_push_inner(
    config: &Config,
    address: &str,
    arg: Option<&str>,
    local: String,
    remote: &str,
    container: Option<String>,
) -> crate::error::Result<()> {
    let (project_id, app_id) = match arg {
        Some(a) => resolve_address_in_arg(config, address, a).await?,
        None => resolve_address(config, address).await?,
    };

    let local_path = PathBuf::from(&local);
    if !local_path.exists() {
        return Err(Error::Config(format!("local path not found: {}", local)));
    }
    let name = local_path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| Error::Config("invalid local path".into()))?
        .to_string();
    let bytes = build_tar(&local_path, &name)?;

    // Standard cp semantics: an existing remote directory receives the file
    // inside it; anything else is treated as the target file path.
    let probe = vec!["test".to_string(), "-d".to_string(), remote.to_string()];
    let is_dir = run_capture(
        config,
        project_id,
        app_id,
        container.as_deref(),
        &probe,
        None,
    )
    .await
    .map(|(code, _, _)| code == 0)
    .unwrap_or(false);

    let remote_dir = if is_dir {
        remote.to_string()
    } else {
        match remote.rfind('/') {
            Some(0) => "/".to_string(),
            Some(idx) => remote[..idx].to_string(),
            None => ".".to_string(),
        }
    };

    let mkdir = vec!["mkdir".to_string(), "-p".to_string(), remote_dir.clone()];
    run_capture(
        config,
        project_id,
        app_id,
        container.as_deref(),
        &mkdir,
        None,
    )
    .await?;

    let command = vec![
        "tar".to_string(),
        "-C".to_string(),
        remote_dir,
        "-xf".to_string(),
        "-".to_string(),
    ];
    let (code, _stdout, stderr) = run_capture(
        config,
        project_id,
        app_id,
        container.as_deref(),
        &command,
        Some(&bytes),
    )
    .await?;
    if code != 0 {
        return Err(Error::Network(format!(
            "remote tar failed (exit {}): {}",
            code,
            String::from_utf8_lossy(&stderr).trim()
        )));
    }

    println!("{} -> {}:{}", local, address, remote);
    Ok(())
}

pub(crate) fn build_tar(path: &Path, name: &str) -> crate::error::Result<Vec<u8>> {
    let mut builder = tar::Builder::new(Vec::new());
    builder.follow_symlinks(false);
    if path.is_dir() {
        // append_path_with_name would add only the directory entry itself;
        // append_dir_all recurses so directory copies include their contents.
        builder
            .append_dir_all(name, path)
            .map_err(|e| Error::Config(format!("failed to build archive: {}", e)))?;
    } else {
        builder
            .append_path_with_name(path, name)
            .map_err(|e| Error::Config(format!("failed to build archive: {}", e)))?;
    }
    builder
        .into_inner()
        .map_err(|e| Error::Config(format!("failed to build archive: {}", e)))
}

pub(crate) fn extract_archive_into(bytes: &[u8], dest: &Path) -> crate::error::Result<()> {
    let temp = tempfile::tempdir().map_err(io_err)?;
    let mut archive = tar::Archive::new(Cursor::new(bytes));
    archive
        .unpack(temp.path())
        .map_err(|e| Error::Config(format!("failed to unpack archive: {}", e)))?;

    let mut roots: Vec<PathBuf> = std::fs::read_dir(temp.path())
        .map_err(io_err)?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .collect();
    if roots.len() != 1 {
        return Err(Error::Config("unexpected archive contents".into()));
    }
    let extracted = roots.remove(0);
    let name = extracted
        .file_name()
        .ok_or_else(|| Error::Config("invalid archive entry".into()))?
        .to_owned();

    let target = if dest.is_dir() {
        dest.join(&name)
    } else {
        dest.to_path_buf()
    };
    if let Some(parent) = target.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(io_err)?;
        }
    }
    copy_path(&extracted, &target)?;
    Ok(())
}

pub(crate) fn copy_path(from: &Path, to: &Path) -> crate::error::Result<()> {
    let metadata = std::fs::symlink_metadata(from).map_err(io_err)?;
    if metadata.is_dir() {
        std::fs::create_dir_all(to).map_err(io_err)?;
        for entry in std::fs::read_dir(from).map_err(io_err)? {
            let entry = entry.map_err(io_err)?;
            copy_path(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(from, to).map_err(io_err)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{build_tar, shell_bootstrap};

    #[test]
    fn build_tar_recurses_into_directories() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        std::fs::create_dir_all(src.join("sub")).unwrap();
        std::fs::write(src.join("a.txt"), b"a").unwrap();
        std::fs::write(src.join("sub/b.txt"), b"b").unwrap();

        let bytes = build_tar(&src, "src").unwrap();
        let mut archive = tar::Archive::new(std::io::Cursor::new(bytes));
        let paths: Vec<String> = archive
            .entries()
            .unwrap()
            .map(|e| {
                e.unwrap()
                    .path()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert!(paths.iter().any(|p| p.ends_with("a.txt")), "{paths:?}");
        assert!(
            paths.iter().any(|p| p.ends_with("sub/b.txt")),
            "{paths:?}"
        );
    }

    #[test]
    fn bootstrap_configures_bash_shell() {
        let script = shell_bootstrap(None);
        assert!(script.contains("command -v bash"));
        assert!(script.contains("exec \"$RAB_TARGET_SHELL\" --rcfile \"$RABRC\" -i"));
        assert!(script.contains("alias ls='ls --color=auto'"));
        assert!(script.contains("export HISTFILE=/tmp/.rab-shell_history"));
        assert!(script.contains("PS1="));
    }

    #[test]
    fn bootstrap_quotes_override_shell() {
        let script = shell_bootstrap(Some("/bin/bash"));
        assert!(script.contains("RAB_TARGET_SHELL='/bin/bash'"));
    }

    #[test]
    fn bootstrap_is_valid_posix_sh() {
        use std::io::Write;
        use std::process::{Command, Stdio};

        let script = shell_bootstrap(None);
        let mut child = Command::new("sh")
            .arg("-n")
            .stdin(Stdio::piped())
            .spawn()
            .expect("failed to run sh");
        child
            .stdin
            .as_mut()
            .expect("no stdin")
            .write_all(script.as_bytes())
            .expect("failed to write script");
        let status = child.wait().expect("failed to wait for sh");
        assert!(status.success(), "generated bootstrap is not valid sh");
    }
}
