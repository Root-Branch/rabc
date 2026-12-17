//! Interactive FTP-style file manager for an app container.
//!
//! Two-pane layout (like mc / classic FTP clients): the left pane shows the
//! local filesystem, the right pane the container filesystem. Both are
//! browsed over the same model; the remote side uses the shell WebSocket.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use ratatui::crossterm::event::{
    read, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent,
    MouseEventKind,
};
use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, List, ListItem, ListState, Paragraph};
use ratatui::{DefaultTerminal, Frame};

use crate::cli::address::{self, Address};
use crate::cli::apps::shell::{build_tar, extract_archive_into, run_capture_pod};
use crate::config::Config;
use crate::error::Error;

// ---------------------------------------------------------------------------
// Entries
// ---------------------------------------------------------------------------

/// One remote directory entry as reported by `stat` inside the container.
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub kind: String,
    pub size: u64,
    pub mtime: i64,
}

impl Entry {
    pub fn is_dir(&self) -> bool {
        self.kind == "directory"
    }

    pub fn is_symlink(&self) -> bool {
        self.kind == "symbolic link"
    }
}

/// One local directory entry.
#[derive(Debug, Clone)]
pub struct LocalEntry {
    pub name: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
    pub mtime: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pane {
    Local,
    Remote,
}

impl Pane {
    fn other(self) -> Pane {
        match self {
            Pane::Local => Pane::Remote,
            Pane::Remote => Pane::Local,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Pane::Local => "local",
            Pane::Remote => "remote",
        }
    }
}

// ---------------------------------------------------------------------------
// Path helpers
// ---------------------------------------------------------------------------

fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

/// Normalize a remote path: absolute, `.`/`..` resolved, no trailing slash.
fn normalize_path(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() || trimmed == "." {
        return "/".to_string();
    }
    let trimmed = if trimmed.starts_with('/') {
        trimmed.to_string()
    } else {
        format!("/{}", trimmed)
    };
    let trimmed = trimmed.as_str();
    let mut normalized = String::with_capacity(trimmed.len());
    for segment in trimmed.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                if let Some(idx) = normalized.rfind('/') {
                    normalized.truncate(idx);
                }
                if normalized.is_empty() {
                    normalized.push('/');
                }
            }
            other => {
                normalized.push('/');
                normalized.push_str(other);
            }
        }
    }
    if normalized.is_empty() {
        "/".to_string()
    } else {
        normalized
    }
}

fn join_path(dir: &str, name: &str) -> String {
    if dir == "/" {
        format!("/{}", name)
    } else {
        format!("{}/{}", dir, name)
    }
}

fn parent_path(dir: &str) -> Option<String> {
    if dir == "/" {
        return None;
    }
    match dir.rfind('/') {
        Some(0) | None => Some("/".to_string()),
        Some(idx) => Some(dir[..idx].to_string()),
    }
}

/// Expand a leading `~` against the given home directory.
fn expand_tilde_with(path: &str, home: Option<String>) -> String {
    if path == "~" {
        if let Some(home) = home {
            return home;
        }
    } else if let Some(rest) = path.strip_prefix("~/") {
        if let Some(home) = home {
            return format!("{}/{}", home.trim_end_matches('/'), rest);
        }
    }
    path.to_string()
}

fn expand_tilde(path: &str) -> String {
    expand_tilde_with(path, std::env::var("HOME").ok())
}

/// A name is usable if it is a single path segment without control characters.
fn valid_new_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.chars().any(|c| c.is_control())
}

// ---------------------------------------------------------------------------
// Listing
// ---------------------------------------------------------------------------

/// Parse one `stat -c '%F|%s|%Y|%a|%U|%G|%n'` output line. The name is the
/// last field, so names containing `|` survive via `splitn(7, '|')`.
fn parse_entry_line(line: &str) -> Option<Entry> {
    let mut parts = line.splitn(7, '|');
    let kind = parts.next()?.trim().to_string();
    let size: u64 = parts.next()?.trim().parse().ok()?;
    let mtime: i64 = parts.next()?.trim().parse().ok()?;
    let _perms = parts.next()?.trim();
    let _owner = parts.next()?.trim();
    let _group = parts.next()?.trim();
    let name = parts.next()?.trim().trim_start_matches("./").to_string();
    if name.is_empty() {
        return None;
    }
    Some(Entry {
        name,
        kind,
        size,
        mtime,
    })
}

fn sort_dirs_first_remote(entries: &mut [Entry]) {
    entries.sort_by(|a, b| {
        match (a.is_dir(), b.is_dir()) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        }
    });
}

fn sort_dirs_first_local(entries: &mut [LocalEntry]) {
    entries.sort_by(|a, b| {
        match (a.is_dir, b.is_dir) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => a.name.to_lowercase().cmp(&b.name.to_lowercase()),
        }
    });
}

/// List one remote directory using `stat` (works with GNU coreutils and busybox).
async fn list_dir(
    config: &Config,
    project_id: uuid::Uuid,
    app_id: uuid::Uuid,
    container: Option<&str>,
    pod: Option<&str>,
    dir: &str,
) -> crate::error::Result<Vec<Entry>> {
    let script = format!(
        "cd {dir} || exit 3\n\
         for f in * .[!.]* ..?*; do\n\
         \x20 [ -e \"./$f\" ] || [ -L \"./$f\" ] || continue\n\
         \x20 stat -c '%F|%s|%Y|%a|%U|%G|%n' \"./$f\" 2>/dev/null \\\n\
         \x20   || printf 'unknown|0|0|0|||%s\\n' \"$f\"\n\
         done\n\
         exit 0\n",
        dir = shell_quote(dir)
    );
    let command = vec!["/bin/sh".to_string(), "-c".to_string(), script];
    let (code, stdout, stderr) =
        run_capture_pod(config, project_id, app_id, container, pod, &command, None).await?;
    if code != 0 {
        return Err(Error::Network(format!(
            "cannot list {}: {}",
            dir,
            String::from_utf8_lossy(&stderr).trim()
        )));
    }

    let mut entries: Vec<Entry> = String::from_utf8_lossy(&stdout)
        .lines()
        .filter_map(parse_entry_line)
        .collect();
    sort_dirs_first_remote(&mut entries);
    Ok(entries)
}

/// List one local directory.
fn list_local(dir: &Path) -> crate::error::Result<Vec<LocalEntry>> {
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(|e| Error::Config(format!("io error: {}", e)))? {
        let entry = entry.map_err(|e| Error::Config(format!("io error: {}", e)))?;
        let name = entry.file_name().to_string_lossy().to_string();
        let md = std::fs::symlink_metadata(entry.path())
            .map_err(|e| Error::Config(format!("io error: {}", e)))?;
        let is_symlink = md.file_type().is_symlink();
        let mtime = md
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        entries.push(LocalEntry {
            name,
            is_dir: md.is_dir(),
            is_symlink,
            size: md.len(),
            mtime,
        });
    }
    sort_dirs_first_local(&mut entries);
    Ok(entries)
}

// ---------------------------------------------------------------------------
// Formatting
// ---------------------------------------------------------------------------

fn human_size(size: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    if size < 1024 {
        return format!("{} B", size);
    }
    let mut value = size as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{:.1} {}", value, UNITS[unit])
}

fn format_mtime(mtime: i64) -> String {
    match chrono::DateTime::from_timestamp(mtime, 0) {
        Some(ts) => ts
            .with_timezone(&chrono::Local)
            .format("%Y-%m-%d %H:%M")
            .to_string(),
        None => "-".to_string(),
    }
}

// ---------------------------------------------------------------------------
// Local editor
// ---------------------------------------------------------------------------

/// Pick the local editor: `$VISUAL` wins over `$EDITOR`, `vi` as fallback.
fn pick_editor(visual: Option<String>, editor: Option<String>) -> String {
    [visual, editor]
        .into_iter()
        .find_map(|value| {
            let value = value?.trim().to_string();
            (!value.is_empty()).then_some(value)
        })
        .unwrap_or_else(|| "vi".to_string())
}

pub(crate) fn resolve_editor() -> String {
    pick_editor(std::env::var("VISUAL").ok(), std::env::var("EDITOR").ok())
}

/// GUI editors detach by default (zed hands the file to the running instance
/// and exits immediately), which would make us upload the file before it is
/// saved. `--wait` makes them block until the file is closed.
fn editor_command(editor: &str) -> String {
    let base = editor
        .split_whitespace()
        .next()
        .unwrap_or("")
        .rsplit('/')
        .next()
        .unwrap_or("");
    match base {
        "zed" => "zed --wait".to_string(),
        // GUI editors whose CLI supports --wait (blocks until the file is
        // closed): VS Code, Sublime Text, Xcode's xed, and the JetBrains
        // launchers (IntelliJ IDEA, WebStorm, PhpStorm, PyCharm, GoLand,
        // Rider, CLion, RubyMine, DataGrip, AppCode, Android Studio).
        "code" | "code-insiders" | "subl" | "xed" | "idea" | "webstorm" | "phpstorm"
        | "pycharm" | "goland" | "rubymine" | "clion" | "rider" | "datagrip"
        | "appcode" | "studio" => format!("{} --wait", editor),
        _ => editor.to_string(),
    }
}

/// A file staged locally for editing a remote file.
struct EditPrep {
    _temp: tempfile::TempDir,
    local: PathBuf,
    remote: String,
    name: String,
    original: Vec<u8>,
}

/// Download `remote` into a temp file while the TUI is still visible, so the
/// only blank gap is the editor launch itself.
async fn prepare_edit(
    config: &Config,
    project_id: uuid::Uuid,
    app_id: uuid::Uuid,
    container: Option<&str>,
    pod: Option<&str>,
    remote: &str,
    name: &str,
) -> crate::error::Result<EditPrep> {
    let cat = vec!["cat".to_string(), remote.to_string()];
    let (code, stdout, stderr) =
        run_capture_pod(config, project_id, app_id, container, pod, &cat, None).await?;
    if code != 0 {
        return Err(Error::Network(format!(
            "cannot read {}: {}",
            remote,
            String::from_utf8_lossy(&stderr).trim()
        )));
    }

    let temp = tempfile::tempdir().map_err(|e| Error::Config(format!("io error: {}", e)))?;
    let safe_name = Path::new(name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let local = temp.path().join(safe_name);
    std::fs::write(&local, &stdout).map_err(|e| Error::Config(format!("io error: {}", e)))?;

    Ok(EditPrep {
        _temp: temp,
        local,
        remote: remote.to_string(),
        name: name.to_string(),
        original: stdout,
    })
}

/// Launch the local editor on a file. Blocking; the caller suspends the TUI
/// immediately before and restores it immediately after this call.
pub(crate) fn spawn_editor(local: &Path) -> crate::error::Result<std::process::ExitStatus> {
    let editor = editor_command(&resolve_editor());
    std::process::Command::new("sh")
        .arg("-c")
        .arg(format!("{} \"$@\"", editor))
        .arg("rabc-editor")
        .arg(local)
        .status()
        .map_err(|e| Error::Config(format!("failed to launch editor '{}': {}", editor, e)))
}

/// After the editor exits on a staged remote file: push it back if it changed.
async fn finish_edit(
    config: &Config,
    project_id: uuid::Uuid,
    app_id: uuid::Uuid,
    container: Option<&str>,
    pod: Option<&str>,
    prep: &EditPrep,
) -> crate::error::Result<String> {
    let updated =
        std::fs::read(&prep.local).map_err(|e| Error::Config(format!("io error: {}", e)))?;
    if updated == prep.original {
        return Ok(format!("no changes to {}", prep.name));
    }
    let write = vec![
        "/bin/sh".to_string(),
        "-c".to_string(),
        "cat > \"$1\"".to_string(),
        "sh".to_string(),
        prep.remote.clone(),
    ];
    let (code, _out, stderr) = run_capture_pod(
        config,
        project_id,
        app_id,
        container,
        pod,
        &write,
        Some(&updated),
    )
    .await?;
    if code != 0 {
        return Err(Error::Network(format!(
            "cannot write {}: {}",
            prep.remote,
            String::from_utf8_lossy(&stderr).trim()
        )));
    }
    Ok(format!("saved {}", prep.name))
}

/// Stage an empty local temp file for a brand-new remote file.
fn stage_empty_file(remote: &str, name: &str) -> crate::error::Result<EditPrep> {
    let temp = tempfile::tempdir().map_err(|e| Error::Config(format!("io error: {}", e)))?;
    let safe_name = Path::new(name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let local = temp.path().join(safe_name);
    std::fs::write(&local, b"").map_err(|e| Error::Config(format!("io error: {}", e)))?;
    Ok(EditPrep {
        _temp: temp,
        local,
        remote: remote.to_string(),
        name: name.to_string(),
        original: Vec::new(),
    })
}

/// Suspend the TUI, edit a staged remote file in the local editor, restore
/// the TUI, push back if changed, and set the status line.
#[allow(clippy::too_many_arguments)]
async fn editor_session_remote(
    terminal: &mut DefaultTerminal,
    config: &Config,
    project_id: uuid::Uuid,
    app_id: uuid::Uuid,
    container: Option<&str>,
    pod: Option<&str>,
    prep: &EditPrep,
    browser: &mut Browser,
) {
    disable_mouse_capture();
    ratatui::restore();
    let result = spawn_editor(&prep.local);
    *terminal = ratatui::init();
    enable_mouse_capture();
    match result {
        Ok(exit) if exit.success() => {
            match finish_edit(config, project_id, app_id, container, pod, prep).await {
                Ok(message) => browser.set_status(message, false),
                Err(e) => browser.set_status(e.to_string(), true),
            }
        }
        Ok(exit) => browser.set_status(format!("editor exited with {}", exit), false),
        Err(e) => browser.set_status(e.to_string(), true),
    }
}

/// Suspend the TUI, edit a local file in the local editor, restore the TUI.
fn editor_session_local(terminal: &mut DefaultTerminal, path: &Path, browser: &mut Browser) {
    let original = std::fs::read(path).unwrap_or_default();
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    disable_mouse_capture();
    ratatui::restore();
    let result = spawn_editor(path);
    *terminal = ratatui::init();
    enable_mouse_capture();
    match result {
        Ok(exit) if exit.success() => {
            let updated = std::fs::read(path).unwrap_or_default();
            if updated == original {
                browser.set_status(format!("no changes to {}", name), false);
            } else {
                browser.set_status(format!("saved {}", name), false);
            }
        }
        Ok(exit) => browser.set_status(format!("editor exited with {}", exit), false),
        Err(e) => browser.set_status(e.to_string(), true),
    }
}

// ---------------------------------------------------------------------------
// Transfers
// ---------------------------------------------------------------------------

/// Pull a remote entry (file or directory) to a local destination path.
/// If the destination is an existing directory, the entry lands inside it.
#[allow(clippy::too_many_arguments)]
async fn pull_entry(
    config: &Config,
    project_id: uuid::Uuid,
    app_id: uuid::Uuid,
    container: Option<&str>,
    pod: Option<&str>,
    remote: &str,
    name: &str,
    is_dir: bool,
    local_dest: &str,
) -> crate::error::Result<String> {
    let local_dest = expand_tilde(local_dest.trim());
    if local_dest.is_empty() {
        return Err(Error::Config("empty local destination".into()));
    }
    let dest = Path::new(&local_dest);
    let dest = if dest.is_dir() {
        dest.join(name)
    } else {
        dest.to_path_buf()
    };

    if is_dir {
        let parent = parent_path(remote).unwrap_or_else(|| "/".to_string());
        let command = vec![
            "tar".to_string(),
            "-C".to_string(),
            parent,
            "-cf".to_string(),
            "-".to_string(),
            name.to_string(),
        ];
        let (code, stdout, stderr) =
            run_capture_pod(config, project_id, app_id, container, pod, &command, None).await?;
        if code != 0 {
            return Err(Error::Network(format!(
                "remote tar failed: {}",
                String::from_utf8_lossy(&stderr).trim()
            )));
        }
        extract_archive_into(&stdout, &dest)?;
    } else {
        let cat = vec!["cat".to_string(), remote.to_string()];
        let (code, stdout, stderr) =
            run_capture_pod(config, project_id, app_id, container, pod, &cat, None).await?;
        if code != 0 {
            return Err(Error::Network(format!(
                "cannot read {}: {}",
                remote,
                String::from_utf8_lossy(&stderr).trim()
            )));
        }
        if let Some(parent) = dest.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| Error::Config(format!("io error: {}", e)))?;
            }
        }
        std::fs::write(&dest, &stdout).map_err(|e| Error::Config(format!("io error: {}", e)))?;
    }
    Ok(format!("pulled {} -> {}", remote, dest.display()))
}

/// Push a local file or directory into the remote directory `remote_dir`.
#[allow(clippy::too_many_arguments)]
async fn push_local(
    config: &Config,
    project_id: uuid::Uuid,
    app_id: uuid::Uuid,
    container: Option<&str>,
    pod: Option<&str>,
    remote_dir: &str,
    local_src: &str,
) -> crate::error::Result<String> {
    let local_src = expand_tilde(local_src.trim());
    let local_path = PathBuf::from(&local_src);
    if local_src.is_empty() || !local_path.exists() {
        return Err(Error::Config(format!("local path not found: {}", local_src)));
    }
    let name = local_path
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| Error::Config("invalid local path".into()))?
        .to_string();
    let bytes = build_tar(&local_path, &name)?;

    let command = vec![
        "tar".to_string(),
        "-C".to_string(),
        remote_dir.to_string(),
        "-xf".to_string(),
        "-".to_string(),
    ];
    let (code, _stdout, stderr) =
        run_capture_pod(config, project_id, app_id, container, pod, &command, Some(&bytes))
            .await?;
    if code != 0 {
        return Err(Error::Network(format!(
            "remote tar failed: {}",
            String::from_utf8_lossy(&stderr).trim()
        )));
    }
    Ok(format!("pushed {} -> {}/{}", local_src, remote_dir, name))
}

// ---------------------------------------------------------------------------
// Prompts
// ---------------------------------------------------------------------------

/// In-TUI text/confirmation prompt shown on the status row.
enum Prompt {
    NewFile { pane: Pane, buffer: String },
    NewDir { pane: Pane, buffer: String },
    Rename { pane: Pane, old: String, buffer: String },
    ConfirmDelete {
        pane: Pane,
        name: String,
        is_dir: bool,
    },
    /// F5 copy onto an existing destination: ask before overwriting.
    ConfirmOverwrite { name: String, to_remote: bool },
    /// Incremental filter (vim/helix `/`): applied live while typing.
    Filter { buffer: String },
}

/// What a double-click on a row should do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ClickAction {
    None,
    /// Open the directory (or go up via `../`).
    Open,
    /// Edit the file in the local editor.
    Edit,
    /// Copy the selected entry to the other pane (the arrow button).
    Copy,
}



impl Prompt {
    fn push_char(&mut self, c: char) {
        match self {
            Prompt::NewFile { buffer, .. }
            | Prompt::NewDir { buffer, .. }
            | Prompt::Rename { buffer, .. }
            | Prompt::Filter { buffer } => buffer.push(c),
            Prompt::ConfirmDelete { .. } | Prompt::ConfirmOverwrite { .. } => {}
        }
    }

    fn backspace(&mut self) {
        match self {
            Prompt::NewFile { buffer, .. }
            | Prompt::NewDir { buffer, .. }
            | Prompt::Rename { buffer, .. }
            | Prompt::Filter { buffer } => {
                buffer.pop();
            }
            Prompt::ConfirmDelete { .. } | Prompt::ConfirmOverwrite { .. } => {}
        }
    }

    fn display(&self) -> String {
        match self {
            Prompt::NewFile { pane, buffer } => {
                format!("new file ({}): {}_", pane.label(), buffer)
            }
            Prompt::NewDir { pane, buffer } => {
                format!("new directory ({}): {}_", pane.label(), buffer)
            }
            Prompt::Rename { pane, old, buffer } => {
                format!("rename ({}) '{}' to: {}_", pane.label(), old, buffer)
            }
            Prompt::ConfirmDelete { pane, name, is_dir } => {
                if *is_dir {
                    format!(
                        "delete ({}) directory '{}' recursively? [y/N]",
                        pane.label(),
                        name
                    )
                } else {
                    format!("delete ({}) '{}'? [y/N]", pane.label(), name)
                }
            }
            Prompt::ConfirmOverwrite { name, to_remote } => format!(
                "overwrite {} '{}'? [y/N]",
                if *to_remote { "remote" } else { "local" },
                name
            ),
            Prompt::Filter { buffer } => format!("/{}_", buffer),
        }
    }
}

/// Case-insensitive substring match used by the `/` filter.
fn name_matches(name: &str, filter: &str) -> bool {
    filter.is_empty() || name.to_lowercase().contains(&filter.to_lowercase())
}

/// Execute a confirmed prompt action. Returns whether listings should reload.
#[allow(clippy::too_many_arguments)]
async fn handle_prompt_enter(
    prompt: Prompt,
    terminal: &mut DefaultTerminal,
    config: &Config,
    project_id: uuid::Uuid,
    app_id: uuid::Uuid,
    container: Option<&str>,
    pod: Option<&str>,
    browser: &mut Browser,
) -> bool {
    match prompt {
        // Handled live in the event loop; Enter just closes the prompt
        Prompt::Filter { .. } => false,
        Prompt::NewDir { pane, buffer } => {
            let name = buffer.trim().to_string();
            if !valid_new_name(&name) {
                browser.set_status(format!("invalid directory name: {:?}", buffer), true);
                return false;
            }
            match pane {
                Pane::Local => {
                    let path = browser.local_cwd.join(&name);
                    match std::fs::create_dir_all(&path) {
                        Ok(_) => {
                            browser.set_status(format!("created directory '{}'", name), false);
                            true
                        }
                        Err(e) => {
                            browser.set_status(
                                format!("cannot create {}: {}", path.display(), e),
                                true,
                            );
                            true
                        }
                    }
                }
                Pane::Remote => {
                    let remote = join_path(&browser.remote_cwd, &name);
                    let mkdir = vec!["mkdir".to_string(), "-p".to_string(), remote];
                    match run_capture_pod(
                        config, project_id, app_id, container, pod, &mkdir, None,
                    )
                    .await
                    {
                        Ok((0, _, _)) => {
                            browser.set_status(format!("created directory '{}'", name), false);
                            true
                        }
                        Ok((code, _, stderr)) => {
                            browser.set_status(
                                format!(
                                    "cannot create {}: {} (exit {})",
                                    name,
                                    String::from_utf8_lossy(&stderr).trim(),
                                    code
                                ),
                                true,
                            );
                            true
                        }
                        Err(e) => {
                            browser.set_status(e.to_string(), true);
                            false
                        }
                    }
                }
            }
        }
        Prompt::NewFile { pane, buffer } => {
            let name = buffer.trim().to_string();
            if !valid_new_name(&name) {
                browser.set_status(format!("invalid file name: {:?}", buffer), true);
                return false;
            }
            match pane {
                Pane::Local => {
                    let path = browser.local_cwd.join(&name);
                    match std::fs::File::create(&path) {
                        Ok(_) => {
                            editor_session_local(terminal, &path, browser);
                            true
                        }
                        Err(e) => {
                            browser.set_status(
                                format!("cannot create {}: {}", path.display(), e),
                                true,
                            );
                            true
                        }
                    }
                }
                Pane::Remote => {
                    let remote = join_path(&browser.remote_cwd, &name);
                    let touch = vec!["touch".to_string(), remote.clone()];
                    match run_capture_pod(
                        config, project_id, app_id, container, pod, &touch, None,
                    )
                    .await
                    {
                        Ok((0, _, _)) => {}
                        Ok((code, _, stderr)) => {
                            browser.set_status(
                                format!(
                                    "cannot create {}: {} (exit {})",
                                    name,
                                    String::from_utf8_lossy(&stderr).trim(),
                                    code
                                ),
                                true,
                            );
                            return true;
                        }
                        Err(e) => {
                            browser.set_status(e.to_string(), true);
                            return false;
                        }
                    }
                    match stage_empty_file(&remote, &name) {
                        Ok(prep) => {
                            editor_session_remote(
                                terminal, config, project_id, app_id, container, pod, &prep,
                                browser,
                            )
                            .await;
                            true
                        }
                        Err(e) => {
                            browser.set_status(e.to_string(), true);
                            true
                        }
                    }
                }
            }
        }
        Prompt::Rename { pane, old, buffer } => {
            let new = buffer.trim().to_string();
            if !valid_new_name(&new) {
                browser.set_status(format!("invalid file name: {:?}", buffer), true);
                return false;
            }
            if new == old {
                return false;
            }
            match pane {
                Pane::Local => {
                    let from = browser.local_cwd.join(&old);
                    let to = browser.local_cwd.join(&new);
                    match std::fs::rename(&from, &to) {
                        Ok(_) => {
                            browser.set_status(format!("renamed '{}' -> '{}'", old, new), false);
                            true
                        }
                        Err(e) => {
                            browser.set_status(
                                format!("cannot rename '{}': {}", old, e),
                                true,
                            );
                            true
                        }
                    }
                }
                Pane::Remote => {
                    let from = join_path(&browser.remote_cwd, &old);
                    let to = join_path(&browser.remote_cwd, &new);
                    let mv = vec!["mv".to_string(), from, to];
                    match run_capture_pod(
                        config, project_id, app_id, container, pod, &mv, None,
                    )
                    .await
                    {
                        Ok((0, _, _)) => {
                            browser.set_status(format!("renamed '{}' -> '{}'", old, new), false);
                            true
                        }
                        Ok((_, _, stderr)) => {
                            browser.set_status(
                                format!(
                                    "cannot rename '{}': {}",
                                    old,
                                    String::from_utf8_lossy(&stderr).trim()
                                ),
                                true,
                            );
                            true
                        }
                        Err(e) => {
                            browser.set_status(e.to_string(), true);
                            false
                        }
                    }
                }
            }
        }
        Prompt::ConfirmDelete {
            pane,
            name,
            is_dir,
        } => match pane {
            Pane::Local => {
                let path = browser.local_cwd.join(&name);
                let result = if is_dir {
                    std::fs::remove_dir_all(&path)
                } else {
                    std::fs::remove_file(&path)
                };
                match result {
                    Ok(_) => {
                        browser.set_status(format!("deleted '{}'", name), false);
                        true
                    }
                    Err(e) => {
                        browser.set_status(format!("cannot delete '{}': {}", name, e), true);
                        true
                    }
                }
            }
            Pane::Remote => {
                let remote = join_path(&browser.remote_cwd, &name);
                let rm = if is_dir {
                    vec!["rm".to_string(), "-rf".to_string(), remote]
                } else {
                    vec!["rm".to_string(), "-f".to_string(), remote]
                };
                match run_capture_pod(config, project_id, app_id, container, pod, &rm, None).await
                {
                    Ok((0, _, _)) => {
                        browser.set_status(format!("deleted '{}'", name), false);
                        true
                    }
                    Ok((_, _, stderr)) => {
                        browser.set_status(
                            format!(
                                "cannot delete '{}': {}",
                                name,
                                String::from_utf8_lossy(&stderr).trim()
                            ),
                            true,
                        );
                        true
                    }
                    Err(e) => {
                        browser.set_status(e.to_string(), true);
                        false
                    }
                }
            }
        }
        Prompt::ConfirmOverwrite { name, .. } => {
            // Confirmed with y: run the copy (destination exists and the user
            // agreed to overwrite it).
            copy_active_to_other(config, project_id, app_id, container, pod, browser).await;
            browser.set_status(format!("copied '{}' (overwritten)", name), false);
            true
        }
    }
}

// ---------------------------------------------------------------------------
// Browser state
// ---------------------------------------------------------------------------

/// Restores the terminal (raw mode + alternate screen) on drop.
struct TerminalGuard;

/// ratatui's init/restore do not touch mouse capture, so manage it manually:
/// enabled while the TUI runs, disabled whenever the terminal is handed to
/// the editor or restored on exit.
fn enable_mouse_capture() {
    let _ = ratatui::crossterm::execute!(
        std::io::stdout(),
        ratatui::crossterm::event::EnableMouseCapture
    );
}

fn disable_mouse_capture() {
    let _ = ratatui::crossterm::execute!(
        std::io::stdout(),
        ratatui::crossterm::event::DisableMouseCapture
    );
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        disable_mouse_capture();
        ratatui::restore();
    }
}

struct Browser {
    local_cwd: PathBuf,
    local_entries: Vec<LocalEntry>,
    local_selected: usize,
    local_filter: String,
    remote_cwd: String,
    remote_entries: Vec<Entry>,
    remote_selected: usize,
    remote_filter: String,
    /// Set when the remote listing fails (e.g. no default container); shown
    /// in the remote pane instead of an empty listing.
    remote_error: Option<String>,
    active: Pane,
    status: String,
    status_is_error: bool,
    /// Last known mouse position (for hover feedback on the copy button).
    mouse: Option<(u16, u16)>,
}

impl Browser {
    fn new(remote_start: &str) -> crate::error::Result<Self> {
        let local_cwd = std::env::current_dir()
            .map_err(|e| Error::Config(format!("cannot determine local cwd: {}", e)))?;
        Ok(Browser {
            local_cwd,
            local_entries: Vec::new(),
            local_selected: 0,
            local_filter: String::new(),
            remote_cwd: normalize_path(remote_start),
            remote_entries: Vec::new(),
            remote_selected: 0,
            remote_filter: String::new(),
            remote_error: None,
            active: Pane::Remote,
            status: String::new(),
            status_is_error: false,
            mouse: None,
        })
    }

    fn active_filter(&self) -> &str {
        match self.active {
            Pane::Local => &self.local_filter,
            Pane::Remote => &self.remote_filter,
        }
    }

    fn set_active_filter(&mut self, value: String) {
        match self.active {
            Pane::Local => self.local_filter = value,
            Pane::Remote => self.remote_filter = value,
        }
    }

    fn clear_active_filter(&mut self) {
        self.set_active_filter(String::new());
    }

    fn local_visible_len(&self) -> usize {
        self.local_entries
            .iter()
            .filter(|e| name_matches(&e.name, &self.local_filter))
            .count()
    }

    fn remote_visible_len(&self) -> usize {
        self.remote_entries
            .iter()
            .filter(|e| name_matches(&e.name, &self.remote_filter))
            .count()
    }

    /// Entry index for a position in the active pane's filtered list.
    fn entry_at(&self, pos: usize) -> Option<usize> {
        let filter = self.active_filter();
        let entries_len = match self.active {
            Pane::Local => self.local_entries.len(),
            Pane::Remote => self.remote_entries.len(),
        };
        let mut seen = 0;
        for i in 0..entries_len {
            let name = match self.active {
                Pane::Local => &self.local_entries[i].name,
                Pane::Remote => &self.remote_entries[i].name,
            };
            if name_matches(name, filter) {
                if seen == pos {
                    return Some(i);
                }
                seen += 1;
            }
        }
        None
    }

    fn set_status(&mut self, status: String, is_error: bool) {
        self.status = status;
        self.status_is_error = is_error;
    }

    fn selected(&self) -> usize {
        match self.active {
            Pane::Local => self.local_selected,
            Pane::Remote => self.remote_selected,
        }
    }

    fn selected_mut(&mut self) -> &mut usize {
        match self.active {
            Pane::Local => &mut self.local_selected,
            Pane::Remote => &mut self.remote_selected,
        }
    }

    /// Whether the active pane shows a `../` row above the entries.
    fn parent_visible(&self) -> bool {
        match self.active {
            Pane::Local => self.local_cwd.parent().is_some(),
            Pane::Remote => self.remote_cwd != "/",
        }
    }

    /// Number of display rows in the active pane (filtered entries + `../`).
    fn total_rows(&self) -> usize {
        let visible = match self.active {
            Pane::Local => self.local_visible_len(),
            Pane::Remote => self.remote_visible_len(),
        };
        visible + usize::from(self.parent_visible())
    }

    /// Index into the pane's entries for the current selection, or None when
    /// the `../` row itself is selected.
    fn active_entry_index(&self) -> Option<usize> {
        let offset = usize::from(self.parent_visible());
        let selected = self.selected();
        if offset == 1 && selected == 0 {
            None
        } else {
            self.entry_at(selected - offset)
        }
    }

    fn clamp_selection(&mut self) {
        let total = self.total_rows();
        let selected = self.selected_mut();
        if total == 0 {
            *selected = 0;
        } else if *selected >= total {
            *selected = total - 1;
        }
    }

    fn move_selection(&mut self, delta: isize) {
        let total = self.total_rows() as isize;
        if total == 0 {
            return;
        }
        let selected = self.selected_mut();
        *selected = (*selected as isize + delta).clamp(0, total - 1) as usize;
    }

    /// Scroll a specific pane without changing which pane is active.
    fn move_selection_in(&mut self, pane: Pane, delta: isize) {
        let active = self.active;
        self.active = pane;
        self.move_selection(delta);
        self.active = active;
    }

    /// Select a display row (0 = `../` when shown) in a specific pane and
    /// make that pane active.
    fn click_row_in(&mut self, pane: Pane, row: usize) {
        self.active = pane;
        let total = self.total_rows();
        let selected = self.selected_mut();
        *selected = if total == 0 { 0 } else { row.min(total - 1) };
    }



    /// Enter the selected directory in the active pane (or leave via the
    /// `../` row). Returns true if the pane's listing should be reloaded.
    fn enter_selected(&mut self) -> bool {
        if self.active_entry_index().is_none() {
            return self.go_up();
        }
        match self.active {
            Pane::Local => {
                if let Some(e) = self.active_entry_index().and_then(|i| self.local_entries.get(i)).cloned() {
                    if e.is_dir {
                        self.local_cwd = self.local_cwd.join(&e.name);
                        self.local_selected = 0;
                        return true;
                    }
                }
                false
            }
            Pane::Remote => {
                if let Some(e) = self.active_entry_index().and_then(|i| self.remote_entries.get(i)).cloned() {
                    if e.is_dir() {
                        self.remote_cwd = join_path(&self.remote_cwd, &e.name);
                        self.remote_selected = 0;
                        return true;
                    }
                }
                false
            }
        }
    }

    /// Go to the parent directory in the active pane.
    fn go_up(&mut self) -> bool {
        match self.active {
            Pane::Local => match self.local_cwd.parent().map(|p| p.to_path_buf()) {
                Some(parent) if parent != self.local_cwd => {
                    self.local_cwd = parent;
                    self.local_selected = 0;
                    true
                }
                _ => false,
            },
            Pane::Remote => {
                if let Some(parent) = parent_path(&self.remote_cwd) {
                    self.remote_cwd = parent;
                    self.remote_selected = 0;
                    true
                } else {
                    false
                }
            }
        }
    }

    /// The selected entry of the active pane, as (name, is_dir). None when
    /// the `../` row is selected.
    fn active_selection(&self) -> Option<(String, bool)> {
        let index = self.active_entry_index()?;
        match self.active {
            Pane::Local => self
                .local_entries
                .get(index)
                .map(|e| (e.name.clone(), e.is_dir)),
            Pane::Remote => self
                .remote_entries
                .get(index)
                .map(|e| (e.name.clone(), e.is_dir())),
        }
    }
}

/// Copy the selected entry of the active pane into the other pane's directory.
#[allow(clippy::too_many_arguments)]
async fn copy_active_to_other(
    config: &Config,
    project_id: uuid::Uuid,
    app_id: uuid::Uuid,
    container: Option<&str>,
    pod: Option<&str>,
    browser: &mut Browser,
) {
    match browser.active {
        Pane::Remote => {
            if let Some(e) = browser
                .active_entry_index()
                .and_then(|i| browser.remote_entries.get(i))
                .cloned()
            {
                let remote = join_path(&browser.remote_cwd, &e.name);
                let dest = browser.local_cwd.to_string_lossy().to_string();
                match pull_entry(
                    config, project_id, app_id, container, pod, &remote, &e.name, e.is_dir(),
                    &dest,
                )
                .await
                {
                    Ok(message) => browser.set_status(message, false),
                    Err(err) => browser.set_status(err.to_string(), true),
                }
            }
        }
        Pane::Local => {
            if let Some(e) = browser
                .active_entry_index()
                .and_then(|i| browser.local_entries.get(i))
                .cloned()
            {
                let src = browser.local_cwd.join(&e.name).to_string_lossy().to_string();
                match push_local(
                    config,
                    project_id,
                    app_id,
                    container,
                    pod,
                    &browser.remote_cwd.clone(),
                    &src,
                )
                .await
                {
                    Ok(message) => browser.set_status(message, false),
                    Err(err) => browser.set_status(err.to_string(), true),
                }
            }
        }
    }
}

/// True if `path` exists on the remote (via `test -e`).
#[allow(clippy::too_many_arguments)]
async fn remote_path_exists(
    config: &Config,
    project_id: uuid::Uuid,
    app_id: uuid::Uuid,
    container: Option<&str>,
    pod: Option<&str>,
    path: &str,
) -> bool {
    let cmd = vec!["test".to_string(), "-e".to_string(), path.to_string()];
    matches!(
        run_capture_pod(config, project_id, app_id, container, pod, &cmd, None).await,
        Ok((0, _, _))
    )
}

/// F5 / copy-button entry point: copy the selection to the other pane, but if
/// the destination already exists, ask for confirmation first.
#[allow(clippy::too_many_arguments)]
async fn maybe_start_copy(
    config: &Config,
    project_id: uuid::Uuid,
    app_id: uuid::Uuid,
    container: Option<&str>,
    pod: Option<&str>,
    browser: &mut Browser,
    prompt: &mut Option<Prompt>,
) {
    let Some((name, _is_dir)) = browser.active_selection() else {
        return;
    };
    let to_remote = browser.active == Pane::Local;
    let dest = if to_remote {
        join_path(&browser.remote_cwd, &name)
    } else {
        browser.local_cwd.join(&name).to_string_lossy().into_owned()
    };
    let exists = if to_remote {
        remote_path_exists(config, project_id, app_id, container, pod, &dest).await
    } else {
        Path::new(&dest).exists()
    };
    if exists {
        *prompt = Some(Prompt::ConfirmOverwrite { name, to_remote });
    } else {
        copy_active_to_other(config, project_id, app_id, container, pod, browser).await;
    }
}

// ---------------------------------------------------------------------------
// Entry point + event loop
// ---------------------------------------------------------------------------

pub async fn run_browse(
    config: &Config,
    address: String,
    container: Option<String>,
    pod: Option<String>,
    path: Option<String>,
) -> crate::error::Result<()> {
    let client = crate::api::client::Client::new(config)?;
    let addr = Address::parse_app(&address)?;
    let resolved = address::resolve_app(&client, config, &addr).await?;
    let (project_id, app_id) = (resolved.project_id, resolved.id);

    let terminal = ratatui::init();
    enable_mouse_capture();
    let _guard = TerminalGuard;
    event_loop(
        terminal,
        config,
        project_id,
        app_id,
        container.as_deref(),
        pod.as_deref(),
        &resolved.path,
        path.as_deref().unwrap_or("/"),
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn event_loop(
    mut terminal: DefaultTerminal,
    config: &Config,
    project_id: uuid::Uuid,
    app_id: uuid::Uuid,
    container: Option<&str>,
    pod: Option<&str>,
    app_path: &str,
    start: &str,
) -> crate::error::Result<()> {
    let mut browser = Browser::new(start)?;
    let mut prompt: Option<Prompt> = None;
    let mut need_reload = true;
    let mut last_click: Option<(std::time::Instant, Pane, usize)> = None;

    loop {
        if need_reload {
            let local_res = list_local(&browser.local_cwd);
            let remote_res =
                list_dir(config, project_id, app_id, container, pod, &browser.remote_cwd).await;
            match (&local_res, &remote_res) {
                (Ok(le), Ok(re)) => {
                    browser.local_entries = le.clone();
                    browser.remote_entries = re.clone();
                    browser.remote_error = None;
                    browser.set_status(
                        format!(
                            "local: {} items   remote: {} items",
                            le.len(),
                            re.len()
                        ),
                        false,
                    );
                }
                (Err(e), _) | (_, Err(e)) => {
                    browser.set_status(e.to_string(), true);
                }
            }
            if let Ok(le) = local_res {
                browser.local_entries = le;
            }
            match remote_res {
                Ok(re) => {
                    browser.remote_entries = re;
                    browser.remote_error = None;
                }
                Err(e) => {
                    browser.remote_entries.clear();
                    let msg = e.to_string();
                    browser.remote_error = Some(if msg.contains("container not found") {
                        "container not found — use --container to specify the container you wish to browse".to_string()
                    } else {
                        msg
                    });
                }
            }
            let local_total =
                browser.local_visible_len() + usize::from(browser.local_cwd.parent().is_some());
            let remote_total =
                browser.remote_visible_len() + usize::from(browser.remote_cwd != "/");
            browser.local_selected = browser.local_selected.min(local_total.saturating_sub(1));
            browser.remote_selected = browser.remote_selected.min(remote_total.saturating_sub(1));
            need_reload = false;
        }

        terminal
            .draw(|frame| render(frame, &browser, &prompt, app_path))
            .map_err(|e| Error::Config(format!("draw failed: {}", e)))?;

        match read().map_err(|e| Error::Config(format!("failed to read input: {}", e)))? {
            Event::Key(KeyEvent {
                code,
                modifiers,
                kind,
                ..
            }) if kind != KeyEventKind::Release => {
                if matches!(prompt, Some(Prompt::Filter { .. })) {
                    // Incremental filter: apply live on every keystroke,
                    // Enter keeps it, Esc clears it
                    match (code, modifiers) {
                        (KeyCode::Esc, _) => {
                            prompt = None;
                            browser.clear_active_filter();
                            browser.clamp_selection();
                        }
                        (KeyCode::Enter, _) => {
                            prompt = None;
                            browser.clamp_selection();
                        }
                        (KeyCode::Backspace, _) => {
                            if let Some(Prompt::Filter { buffer }) = prompt.as_mut() {
                                buffer.pop();
                                let value = buffer.clone();
                                browser.set_active_filter(value);
                                browser.clamp_selection();
                            }
                        }
                        (KeyCode::Char(c), KeyModifiers::NONE) => {
                            if let Some(Prompt::Filter { buffer }) = prompt.as_mut() {
                                buffer.push(c);
                                let value = buffer.clone();
                                browser.set_active_filter(value);
                                browser.clamp_selection();
                            }
                        }
                        _ => {}
                    }
                } else if prompt.is_some() {
                    let is_confirm = matches!(
                        prompt,
                        Some(Prompt::ConfirmDelete { .. } | Prompt::ConfirmOverwrite { .. })
                    );
                    match (code, modifiers) {
                        (KeyCode::Esc, _) => prompt = None,
                        (KeyCode::Char('y'), _) | (KeyCode::Char('Y'), _) if is_confirm => {
                            let p = prompt.take().unwrap();
                            need_reload = handle_prompt_enter(
                                p, &mut terminal, config, project_id, app_id, container, pod,
                                &mut browser,
                            )
                            .await;
                        }
                        (KeyCode::Char('n'), _) | (KeyCode::Char('N'), _) if is_confirm => {
                            prompt = None;
                        }
                        (KeyCode::Enter, _) if !is_confirm => {
                            let p = prompt.take().unwrap();
                            need_reload = handle_prompt_enter(
                                p, &mut terminal, config, project_id, app_id, container, pod,
                                &mut browser,
                            )
                            .await;
                        }
                        (KeyCode::Backspace, _) if !is_confirm => {
                            if let Some(p) = prompt.as_mut() {
                                p.backspace();
                            }
                        }
                        (KeyCode::Char(c), KeyModifiers::NONE) if !is_confirm => {
                            if let Some(p) = prompt.as_mut() {
                                p.push_char(c);
                            }
                        }
                        _ => {}
                    }
                } else {
                    match (code, modifiers) {
                        (KeyCode::Char('c'), KeyModifiers::CONTROL) | (KeyCode::Char('q'), _) => {
                            break
                        }
                        (KeyCode::Tab, _) => {
                            browser.active = browser.active.other();
                            browser.clamp_selection();
                        }
                        (KeyCode::Up, _) | (KeyCode::Char('k'), _) => browser.move_selection(-1),
                        (KeyCode::Down, _) | (KeyCode::Char('j'), _) => browser.move_selection(1),
                        (KeyCode::Char('g'), _) => match browser.active {
                            Pane::Local => browser.local_selected = 0,
                            Pane::Remote => browser.remote_selected = 0,
                        },
                        (KeyCode::Char('G'), _) => {
                            let total = browser.total_rows();
                            if total > 0 {
                                let last = total - 1;
                                match browser.active {
                                    Pane::Local => browser.local_selected = last,
                                    Pane::Remote => browser.remote_selected = last,
                                }
                            }
                        }
                        (KeyCode::Enter, _) | (KeyCode::Char('l'), _) | (KeyCode::Right, _) => {
                            need_reload = browser.enter_selected();
                        }
                        (KeyCode::Backspace, _) | (KeyCode::Char('h'), _) | (KeyCode::Left, _) => {
                            need_reload = browser.go_up();
                        }
                        (KeyCode::Char('r'), _) => need_reload = true,
                        (KeyCode::Char('/'), _) => {
                            prompt = Some(Prompt::Filter {
                                buffer: browser.active_filter().to_string(),
                            });
                        }
                        (KeyCode::F(5), _) => {
                            maybe_start_copy(
                                config, project_id, app_id, container, pod, &mut browser, &mut prompt,
                            )
                            .await;
                            need_reload = true;
                        }
                        (KeyCode::Char('n'), _) => {
                            prompt = Some(Prompt::NewFile {
                                pane: browser.active,
                                buffer: String::new(),
                            });
                        }
                        (KeyCode::Char('m'), _) => {
                            prompt = Some(Prompt::NewDir {
                                pane: browser.active,
                                buffer: String::new(),
                            });
                        }
                        (KeyCode::Char('c'), _) => {
                            if let Some((name, _)) = browser.active_selection() {
                                prompt = Some(Prompt::Rename {
                                    pane: browser.active,
                                    old: name.clone(),
                                    buffer: name,
                                });
                            }
                        }
                        (KeyCode::Delete, _) => {
                            if let Some((name, is_dir)) = browser.active_selection() {
                                prompt = Some(Prompt::ConfirmDelete {
                                    pane: browser.active,
                                    name,
                                    is_dir,
                                });
                            }
                        }
                        (KeyCode::Char('e'), _) => {
                            need_reload = edit_selected(
                                &mut terminal, config, project_id, app_id, container, pod,
                                &mut browser, &prompt, app_path,
                            )
                            .await;
                        }
                        _ => {}
                    }
                }
            }
            Event::Mouse(me) if prompt.is_none() => {
                let action = handle_mouse(&mut browser, &mut terminal, me, &mut last_click);
                match action {
                    ClickAction::None => {}
                    ClickAction::Open => need_reload = browser.enter_selected(),
                    ClickAction::Edit => {
                        need_reload = edit_selected(
                            &mut terminal, config, project_id, app_id, container, pod,
                            &mut browser, &prompt, app_path,
                        )
                        .await;
                    }
                    ClickAction::Copy => {
                        maybe_start_copy(
                            config, project_id, app_id, container, pod, &mut browser, &mut prompt,
                        )
                        .await;
                        need_reload = true;
                    }
                }
            }
            _ => {}
        }
    }

    Ok(())
}

/// Edit the selected file (local or staged remote) in the local editor.
/// Returns true if the pane listing should be reloaded afterwards.
#[allow(clippy::too_many_arguments)]
async fn edit_selected(
    terminal: &mut DefaultTerminal,
    config: &Config,
    project_id: uuid::Uuid,
    app_id: uuid::Uuid,
    container: Option<&str>,
    pod: Option<&str>,
    browser: &mut Browser,
    prompt: &Option<Prompt>,
    app_path: &str,
) -> bool {
    match browser.active {
        Pane::Local => {
            if let Some((name, is_dir)) = browser.active_selection() {
                if !is_dir {
                    let path = browser.local_cwd.join(&name);
                    editor_session_local(terminal, &path, browser);
                    return true;
                }
            }
            false
        }
        Pane::Remote => {
            if let Some(e) = browser
                .active_entry_index()
                .and_then(|i| browser.remote_entries.get(i))
                .cloned()
            {
                if !e.is_dir() {
                    let remote = join_path(&browser.remote_cwd, &e.name);
                    let name = e.name.clone();
                    browser.set_status(format!("downloading {}...", name), false);
                    let _ = terminal.draw(|frame| render(frame, browser, prompt, app_path));
                    match prepare_edit(config, project_id, app_id, container, pod, &remote, &name)
                        .await
                    {
                        Ok(prep) => {
                            editor_session_remote(
                                terminal, config, project_id, app_id, container, pod, &prep,
                                browser,
                            )
                            .await;
                            return true;
                        }
                        Err(err) => browser.set_status(err.to_string(), true),
                    }
                }
            }
            false
        }
    }
}

/// Map a mouse event to pane actions. A single left-click selects the row and
/// focuses the pane; a double-click (second click on the same row within
/// 400 ms — crossterm has no double-click event) instead returns Open for
/// directories/`../` or Edit for files. Clicking the copy button at the right
/// edge of the selected row returns Copy. The wheel scrolls the pane under
/// the cursor without stealing focus, and motion events just update the
/// tracked mouse position for hover feedback.
fn handle_mouse(
    browser: &mut Browser,
    terminal: &mut DefaultTerminal,
    me: MouseEvent,
    last_click: &mut Option<(std::time::Instant, Pane, usize)>,
) -> ClickAction {
    let area = terminal.get_frame().area();
    let (local_inner, remote_inner) = pane_inners(area);
    let in_rect = |r: ratatui::layout::Rect| {
        me.column >= r.x
            && me.column < r.x + r.width
            && me.row >= r.y
            && me.row < r.y + r.height
    };
    // Track the mouse for hover feedback (any-motion tracking is on via
    // EnableMouseCapture, so Moved events arrive without a button pressed).
    browser.mouse = Some((me.column, me.row));
    if matches!(me.kind, MouseEventKind::Moved) {
        return ClickAction::None;
    }
    let (pane, inner) = if in_rect(local_inner) {
        (Pane::Local, local_inner)
    } else if in_rect(remote_inner) {
        (Pane::Remote, remote_inner)
    } else {
        return ClickAction::None;
    };
    match me.kind {
        MouseEventKind::Down(MouseButton::Left) => {
            let row = me.row.saturating_sub(inner.y) as usize;
            browser.click_row_in(pane, row);
            // The copy button is right-aligned at the end of the selected row.
            if row == browser.selected() {
                let btn_x = inner.x + inner.width.saturating_sub(COPY_BTN_WIDTH as u16);
                if me.column >= btn_x && me.column < inner.x + inner.width {
                    *last_click = None;
                    return ClickAction::Copy;
                }
            }
            let now = std::time::Instant::now();
            let is_double = matches!(*last_click, Some((t, p, r)) if now.duration_since(t) < std::time::Duration::from_millis(400) && p == pane && r == row);
            *last_click = Some((now, pane, row));
            if is_double {
                *last_click = None;
                return match browser.active_selection() {
                    None => ClickAction::Open, // `../` row
                    Some((_, is_dir)) if is_dir => ClickAction::Open,
                    Some(_) => ClickAction::Edit,
                };
            }
            ClickAction::None
        }
        MouseEventKind::ScrollUp => {
            browser.move_selection_in(pane, -3);
            ClickAction::None
        }
        MouseEventKind::ScrollDown => {
            browser.move_selection_in(pane, 3);
            ClickAction::None
        }
        _ => ClickAction::None,
    }
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

fn entry_line(
    size: Option<u64>,
    mtime: i64,
    name: &str,
    is_dir: bool,
    is_symlink: bool,
) -> Line<'static> {
    let name_style = if is_dir {
        // Light blue (not the dark ANSI blue, which is hard to read on
        // macOS Terminal's default palette).
        Style::default()
            .fg(Color::Rgb(135, 175, 250))
            .add_modifier(Modifier::BOLD)
    } else if is_symlink {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default()
    };
    let name = if is_dir {
        format!("{}/", name)
    } else {
        name.to_string()
    };
    let meta = Style::default().fg(Color::DarkGray);
    Line::from(vec![
        Span::styled(
            format!(
                "{:>10}",
                size.map(human_size).unwrap_or_else(|| "-".to_string())
            ),
            meta,
        ),
        Span::raw("  "),
        Span::styled(format_mtime(mtime), meta),
        Span::raw("  "),
        Span::styled(name, name_style),
    ])
}

/// Style of the copy button drawn at the right edge of the selected row.
/// `copy_arrow` is the arrow pointing toward the pane the copy goes to (`→`
/// from local, `←` from remote); None when the pane is not active.
const COPY_BTN_STYLE: Style = Style::new().fg(Color::Green).add_modifier(Modifier::BOLD);
/// Columns occupied by the `[→]` button span (right-aligned in the pane).
const COPY_BTN_WIDTH: usize = 3;

/// Style of the copy button when hovered: solid background instead of just
/// reversed video.
const COPY_BTN_HOVER_STYLE: Style = Style::new()
    .fg(Color::Black)
    .bg(Color::Green)
    .add_modifier(Modifier::BOLD);

/// Append the right-aligned copy button to a selected row's line, padding the
/// gap so the button hugs the pane's right edge. `hovered` fills the button's
/// background.
fn push_copy_btn(line: &mut Line<'static>, inner_width: u16, arrow: &str, hovered: bool) {
    let pad = (inner_width as usize).saturating_sub(line.width() + COPY_BTN_WIDTH);
    line.spans.push(Span::raw(" ".repeat(pad)));
    let style = if hovered {
        COPY_BTN_HOVER_STYLE
    } else {
        COPY_BTN_STYLE
    };
    line.spans.push(Span::styled(format!("[{}]", arrow), style));
}

#[allow(clippy::too_many_arguments)]
fn render_pane(
    frame: &mut Frame,
    area: ratatui::layout::Rect,
    title: &str,
    items: Vec<Line<'static>>,
    selected: Option<usize>,
    show_parent: bool,
    active: bool,
    copy_arrow: Option<&'static str>,
    mouse: Option<(u16, u16)>,
) {
    let border_style = if active {
        Style::default().fg(Color::Yellow)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    let block = Block::bordered()
        .title(format!(" {} ", title))
        .border_style(border_style);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    // Is the mouse hovering over the copy button of display row `row`?
    let hover_btn = |row: usize| -> bool {
        active
            && mouse.is_some_and(|(cx, cy)| {
                let btn_x = inner.x + inner.width.saturating_sub(COPY_BTN_WIDTH as u16);
                cy == inner.y + row as u16 && cx >= btn_x && cx < inner.x + inner.width
            })
    };

    let mut all_items: Vec<ListItem<'static>> = Vec::with_capacity(items.len() + 1);
    if show_parent {
        // Align `../` with the name column: blank size and mtime columns first
        let meta = Style::default().fg(Color::DarkGray);
        let mut line = Line::from(vec![
            Span::styled(format!("{:>10}", ""), meta),
            Span::raw("  "),
            Span::styled(format!("{:<16}", ""), meta),
            Span::raw("  "),
            Span::styled(
                "../",
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
        ]);
        if let (Some(arrow), Some(0)) = (copy_arrow, selected) {
            push_copy_btn(&mut line, inner.width, arrow, hover_btn(0));
        }
        all_items.push(ListItem::new(line));
    }
    for (i, mut line) in items.into_iter().enumerate() {
        let row = i + usize::from(show_parent);
        if let (Some(arrow), Some(sel)) = (copy_arrow, selected) {
            if sel == row {
                push_copy_btn(&mut line, inner.width, arrow, hover_btn(row));
            }
        }
        all_items.push(ListItem::new(line));
    }

    let list = List::new(all_items)
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED))
        .highlight_symbol("");
    let mut state =
        ListState::default().with_selected(selected.filter(|_| active));
    frame.render_stateful_widget(list, inner, &mut state);
}

/// The two pane areas (borders included) for a terminal of the given size.
/// Shared by the renderer and the mouse handler so clicks map to the same
/// rows that are drawn.
fn split_panes(area: ratatui::layout::Rect) -> (ratatui::layout::Rect, ratatui::layout::Rect) {
    let chunks = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .split(area);
    let panes = Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(chunks[0]);
    (panes[0], panes[1])
}

/// Inner (list) areas of the two panes, i.e. inside the borders.
fn pane_inners(area: ratatui::layout::Rect) -> (ratatui::layout::Rect, ratatui::layout::Rect) {
    let (l, r) = split_panes(area);
    let block = Block::bordered();
    (block.inner(l), block.inner(r))
}

fn render(frame: &mut Frame, browser: &Browser, prompt: &Option<Prompt>, app_path: &str) {
    let chunks = Layout::vertical([
        Constraint::Min(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .split(frame.area());
    let panes = split_panes(frame.area());

    // Left pane: local (filtered)
    let local_items: Vec<Line<'static>> = browser
        .local_entries
        .iter()
        .filter(|e| name_matches(&e.name, &browser.local_filter))
        .map(|e| {
            entry_line(
                if e.is_dir { None } else { Some(e.size) },
                e.mtime,
                &e.name,
                e.is_dir,
                e.is_symlink,
            )
        })
        .collect();
    let local_has_parent = browser.local_cwd.parent().is_some();
    let local_title = if browser.local_filter.is_empty() {
        format!("LOCAL {}", browser.local_cwd.display())
    } else {
        format!("LOCAL {}  /{}", browser.local_cwd.display(), browser.local_filter)
    };
    render_pane(
        frame,
        panes.0,
        &local_title,
        local_items,
        Some(browser.local_selected),
        local_has_parent,
        browser.active == Pane::Local,
        (browser.active == Pane::Local).then_some("→"),
        browser.mouse,
    );

    // Right pane: remote (filtered)
    let remote_items: Vec<Line<'static>> = browser
        .remote_entries
        .iter()
        .filter(|e| name_matches(&e.name, &browser.remote_filter))
        .map(|e| {
            entry_line(
                if e.is_dir() { None } else { Some(e.size) },
                e.mtime,
                &e.name,
                e.is_dir(),
                e.is_symlink(),
            )
        })
        .collect();
    let remote_has_parent = browser.remote_cwd != "/";
    let remote_title = if browser.remote_filter.is_empty() {
        format!("REMOTE {}:{}", app_path, browser.remote_cwd)
    } else {
        format!(
            "REMOTE {}:{}  /{}",
            app_path, browser.remote_cwd, browser.remote_filter
        )
    };
    if let Some(err) = &browser.remote_error {
        // The remote listing failed (e.g. no default container): show the
        // error in the pane instead of an empty listing.
        let border_style = if browser.active == Pane::Remote {
            Style::default().fg(Color::Yellow)
        } else {
            Style::default().fg(Color::DarkGray)
        };
        let block = Block::bordered()
            .title(format!(" {} ", remote_title))
            .border_style(border_style);
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                err.clone(),
                Style::default().fg(Color::Yellow),
            )))
            .block(block)
            .wrap(ratatui::widgets::Wrap { trim: false }),
            panes.1,
        );
    } else {
        render_pane(
            frame,
            panes.1,
            &remote_title,
            remote_items,
            Some(browser.remote_selected),
            remote_has_parent,
            browser.active == Pane::Remote,
            (browser.active == Pane::Remote).then_some("←"),
            browser.mouse,
        );
    }

    // Status line, or the active prompt
    match prompt {
        Some(p) => frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                p.display(),
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ))),
            chunks[1],
        ),
        None => {
            let status_style = if browser.status_is_error {
                Style::default().fg(Color::Red)
            } else {
                Style::default().fg(Color::DarkGray)
            };
            frame.render_widget(
                Paragraph::new(Line::from(Span::styled(browser.status.clone(), status_style))),
                chunks[1],
            );
        }
    }

    // Footer key hints
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(
            " Tab pane  ↑/↓ move  Enter open  ⌫ up  / filter  e edit  n file  m dir  c rename  Del del  F5 copy  r reload  q quit",
            Style::default().fg(Color::Green),
        ))),
        chunks[2],
    );
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gui_editors_get_wait_flag() {
        assert_eq!(editor_command("zed"), "zed --wait");
        assert_eq!(editor_command("/usr/bin/zed"), "zed --wait");
        assert_eq!(editor_command("code --new-window"), "code --new-window --wait");
        assert_eq!(editor_command("subl"), "subl --wait");
        assert_eq!(editor_command("xed"), "xed --wait");
        assert_eq!(editor_command("/opt/idea/bin/idea"), "/opt/idea/bin/idea --wait");
        assert_eq!(editor_command("webstorm"), "webstorm --wait");
        assert_eq!(editor_command("phpstorm"), "phpstorm --wait");
        assert_eq!(editor_command("helix"), "helix");
        assert_eq!(editor_command("vim"), "vim");
    }

    #[test]
    fn parse_regular_entry() {
        let entry =
            parse_entry_line("regular file|4096|1700000000|644|root|root|app.log").unwrap();
        assert_eq!(entry.name, "app.log");
        assert_eq!(entry.kind, "regular file");
        assert_eq!(entry.size, 4096);
        assert_eq!(entry.mtime, 1700000000);
        assert!(!entry.is_dir());
    }

    #[test]
    fn parse_directory_entry() {
        let entry =
            parse_entry_line("directory|4096|1700000000|755|www-data|www-data|./uploads").unwrap();
        assert_eq!(entry.name, "uploads");
        assert!(entry.is_dir());
    }

    #[test]
    fn parse_name_containing_pipe() {
        let entry =
            parse_entry_line("regular file|5|1700000000|644|root|root|weird|name").unwrap();
        assert_eq!(entry.name, "weird|name");
    }

    #[test]
    fn parse_rejects_short_lines() {
        assert!(parse_entry_line("regular file|4096").is_none());
        assert!(parse_entry_line("").is_none());
    }

    #[test]
    fn normalize_paths() {
        assert_eq!(normalize_path(""), "/");
        assert_eq!(normalize_path("."), "/");
        assert_eq!(normalize_path("/var/log/"), "/var/log");
        assert_eq!(normalize_path("var/log"), "/var/log");
        assert_eq!(normalize_path("/a//b/./c/../d"), "/a/b/d");
        assert_eq!(normalize_path("/.."), "/");
    }

    #[test]
    fn join_and_parent() {
        assert_eq!(join_path("/", "etc"), "/etc");
        assert_eq!(join_path("/etc", "nginx"), "/etc/nginx");
        assert_eq!(parent_path("/"), None);
        assert_eq!(parent_path("/etc"), Some("/".to_string()));
        assert_eq!(parent_path("/etc/nginx"), Some("/etc".to_string()));
    }

    #[test]
    fn human_sizes() {
        assert_eq!(human_size(0), "0 B");
        assert_eq!(human_size(512), "512 B");
        assert_eq!(human_size(2048), "2.0 KiB");
        assert_eq!(human_size(5 * 1024 * 1024), "5.0 MiB");
        assert_eq!(human_size(3 * 1024u64.pow(3)), "3.0 GiB");
    }

    #[test]
    fn tilde_expansion() {
        let home = Some("/home/alice".to_string());
        assert_eq!(expand_tilde_with("~", home.clone()), "/home/alice");
        assert_eq!(
            expand_tilde_with("~/docs/f.txt", home.clone()),
            "/home/alice/docs/f.txt"
        );
        assert_eq!(expand_tilde_with("/tmp/f.txt", home.clone()), "/tmp/f.txt");
        assert_eq!(expand_tilde_with("rel/f.txt", home.clone()), "rel/f.txt");
        assert_eq!(expand_tilde_with("~", None), "~");
        assert_eq!(expand_tilde_with("~/x", None), "~/x");
    }

    #[test]
    fn filter_matching() {
        assert!(name_matches("WordPress", ""));
        assert!(name_matches("WordPress", "word"));
        assert!(name_matches("WordPress", "PRESS"));
        assert!(!name_matches("uploads", "word"));
    }

    #[test]
    fn valid_names() {
        assert!(valid_new_name("notes.txt"));
        assert!(valid_new_name("a b.txt"));
        assert!(!valid_new_name(""));
        assert!(!valid_new_name("."));
        assert!(!valid_new_name(".."));
        assert!(!valid_new_name("a/b"));
        assert!(!valid_new_name("a\nb"));
    }

    #[test]
    fn editor_prefers_visual_then_editor() {
        assert_eq!(
            pick_editor(Some("code --wait".into()), Some("nano".into())),
            "code --wait"
        );
        assert_eq!(pick_editor(None, Some("nano".into())), "nano");
        assert_eq!(pick_editor(Some("  ".into()), Some("nano".into())), "nano");
        assert_eq!(pick_editor(None, None), "vi");
    }

    #[test]
    fn entries_sort_dirs_first() {
        let mut entries = vec![
            parse_entry_line("regular file|1|1700000000|644|a|b|zeta").unwrap(),
            parse_entry_line("directory|4096|1700000000|755|a|b|Beta").unwrap(),
            parse_entry_line("regular file|1|1700000000|644|a|b|alpha").unwrap(),
            parse_entry_line("directory|4096|1700000000|755|a|b|alpha").unwrap(),
        ];
        sort_dirs_first_remote(&mut entries);
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["alpha", "Beta", "alpha", "zeta"]);
    }

    #[test]
    fn local_listing_sorts_dirs_first() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::create_dir(temp.path().join("zdir")).unwrap();
        std::fs::write(temp.path().join("afile.txt"), b"hello").unwrap();
        std::fs::create_dir(temp.path().join("bdir")).unwrap();

        let entries = list_local(temp.path()).unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["bdir", "zdir", "afile.txt"]);
        let file = entries.iter().find(|e| e.name == "afile.txt").unwrap();
        assert!(!file.is_dir);
        assert_eq!(file.size, 5);
    }
}
