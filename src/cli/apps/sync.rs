use std::collections::{BTreeMap, BTreeSet};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use crate::cli::address::{self, Address};
use crate::cli::apps::shell::{copy_path, run_capture};
use crate::config::Config;
use crate::error::Error;

#[derive(Default, Serialize, Deserialize)]
struct Baseline {
    files: BTreeMap<String, Entry>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    local: String,
    remote: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ConflictPolicy {
    KeepBoth,
    Local,
    Remote,
    Abort,
}

impl ConflictPolicy {
    fn parse(value: &str) -> crate::error::Result<Self> {
        match value {
            "keep-both" | "keep_both" => Ok(ConflictPolicy::KeepBoth),
            "local" => Ok(ConflictPolicy::Local),
            "remote" => Ok(ConflictPolicy::Remote),
            "abort" => Ok(ConflictPolicy::Abort),
            other => Err(Error::Config(format!(
                "unknown --on-conflict value '{}' (use keep-both, local, remote, or abort)",
                other
            ))),
        }
    }
}

#[derive(Default)]
struct Stats {
    pushed: usize,
    pulled: usize,
    deleted_local: usize,
    deleted_remote: usize,
    conflicts: usize,
}

fn io_err(error: std::io::Error) -> Error {
    Error::Config(format!("io error: {}", error))
}

fn cmd(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|part| part.to_string()).collect()
}

fn join_remote(dir: &str, rel: &str) -> String {
    let dir = dir.trim_end_matches('/');
    if dir.is_empty() || dir == "." {
        rel.to_string()
    } else {
        format!("{}/{}", dir, rel)
    }
}

fn normalize_remote(remote: &str) -> String {
    let trimmed = remote.trim_end_matches('/');
    if trimmed.is_empty() {
        ".".to_string()
    } else {
        trimmed.to_string()
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn run_sync(
    config: &Config,
    address: String,
    local: String,
    remote: String,
    container: Option<String>,
    on_conflict: String,
    no_delete: bool,
    watch: bool,
    poll: u64,
    state: Option<String>,
    reset_state: bool,
) -> crate::error::Result<()> {
    let policy = ConflictPolicy::parse(&on_conflict)?;

    let (project_id, app_id) = {
        let client = crate::api::client::Client::new(config)?;
        let addr = Address::parse_app(&address)?;
        let r = address::resolve_app(&client, config, &addr).await?;
        (r.project_id, r.id)
    };

    let local_dir = PathBuf::from(&local);
    if !local_dir.exists() {
        std::fs::create_dir_all(&local_dir).map_err(io_err)?;
    }
    let remote_dir = normalize_remote(&remote);

    let state_path = state.map(PathBuf::from).unwrap_or_else(|| {
        default_state_path(
            app_id,
            container.as_deref().unwrap_or("default"),
            &remote_dir,
        )
    });

    if reset_state {
        let _ = std::fs::remove_file(&state_path);
    }

    loop {
        match sync_once(
            config,
            project_id,
            app_id,
            container.as_deref(),
            &local_dir,
            &remote_dir,
            policy,
            !no_delete,
            &state_path,
        )
        .await
        {
            Ok(stats) => {
                println!(
                    "synced {} -> {}:{} (pushed {}, pulled {}, conflicts {}, deleted local {}, deleted remote {})",
                    local_dir.display(),
                    address,
                    remote_dir,
                    stats.pushed,
                    stats.pulled,
                    stats.conflicts,
                    stats.deleted_local,
                    stats.deleted_remote,
                );
            }
            Err(error) => {
                if !watch {
                    return Err(error);
                }
                eprintln!("sync error: {}", error);
            }
        }

        if !watch {
            break;
        }
        tokio::time::sleep(Duration::from_secs(poll.max(1))).await;
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn sync_once(
    config: &Config,
    project_id: uuid::Uuid,
    app_id: uuid::Uuid,
    container: Option<&str>,
    local_dir: &Path,
    remote_dir: &str,
    policy: ConflictPolicy,
    delete_enabled: bool,
    state_path: &Path,
) -> crate::error::Result<Stats> {
    let mkdir = cmd(&["mkdir", "-p", remote_dir]);
    run_capture(config, project_id, app_id, container, &mkdir, None).await?;

    let remote = remote_manifest(config, project_id, app_id, container, remote_dir).await?;
    let local = local_manifest(local_dir)?;
    let baseline = load_baseline(state_path);

    let mut plan = Plan::default();
    let mut paths: BTreeSet<String> = BTreeSet::new();
    paths.extend(local.keys().cloned());
    paths.extend(remote.keys().cloned());
    paths.extend(baseline.files.keys().cloned());

    for path in paths {
        let current_local = local.get(&path);
        let current_remote = remote.get(&path);
        let base = baseline.files.get(&path);
        let local_changed = current_local != base.map(|entry| &entry.local);
        let remote_changed = current_remote != base.map(|entry| &entry.remote);

        match (current_local, current_remote) {
            (Some(local_hash), Some(remote_hash)) if local_hash == remote_hash => {
                plan.baseline.files.insert(
                    path,
                    Entry {
                        local: local_hash.clone(),
                        remote: remote_hash.clone(),
                    },
                );
            }
            (Some(local_hash), Some(remote_hash)) => {
                if local_changed && !remote_changed {
                    plan.push.push(path.clone());
                    plan.baseline.files.insert(
                        path,
                        Entry {
                            local: local_hash.clone(),
                            remote: local_hash.clone(),
                        },
                    );
                } else if !local_changed && remote_changed {
                    plan.pull.push(path.clone());
                    plan.baseline.files.insert(
                        path,
                        Entry {
                            local: remote_hash.clone(),
                            remote: remote_hash.clone(),
                        },
                    );
                } else {
                    plan.conflicts.push(path.clone());
                    match policy {
                        ConflictPolicy::Abort => {
                            return Err(Error::Config(format!(
                                "conflict on '{}' (--on-conflict abort)",
                                path
                            )));
                        }
                        ConflictPolicy::Local => {
                            plan.push.push(path.clone());
                            plan.baseline.files.insert(
                                path,
                                Entry {
                                    local: local_hash.clone(),
                                    remote: local_hash.clone(),
                                },
                            );
                        }
                        ConflictPolicy::Remote => {
                            plan.pull.push(path.clone());
                            plan.baseline.files.insert(
                                path,
                                Entry {
                                    local: remote_hash.clone(),
                                    remote: remote_hash.clone(),
                                },
                            );
                        }
                        ConflictPolicy::KeepBoth => {
                            plan.baseline.files.insert(
                                path,
                                Entry {
                                    local: local_hash.clone(),
                                    remote: local_hash.clone(),
                                },
                            );
                        }
                    }
                }
            }
            (Some(local_hash), None) => {
                if delete_enabled && base.is_some() && !local_changed {
                    plan.delete_local.push(path.clone());
                } else {
                    plan.push.push(path.clone());
                    plan.baseline.files.insert(
                        path,
                        Entry {
                            local: local_hash.clone(),
                            remote: local_hash.clone(),
                        },
                    );
                }
            }
            (None, Some(remote_hash)) => {
                if delete_enabled && base.is_some() && !remote_changed {
                    plan.delete_remote.push(path.clone());
                } else {
                    plan.pull.push(path.clone());
                    plan.baseline.files.insert(
                        path,
                        Entry {
                            local: remote_hash.clone(),
                            remote: remote_hash.clone(),
                        },
                    );
                }
            }
            (None, None) => {}
        }
    }

    let stats = execute(
        config, project_id, app_id, container, local_dir, remote_dir, policy, &mut plan,
    )
    .await?;

    if let Some(parent) = state_path.parent() {
        std::fs::create_dir_all(parent).map_err(io_err)?;
    }
    let json = serde_json::to_string_pretty(&plan.baseline)
        .map_err(|error| Error::Parse(error.to_string()))?;
    std::fs::write(state_path, json).map_err(io_err)?;

    Ok(stats)
}

#[derive(Default)]
struct Plan {
    push: Vec<String>,
    pull: Vec<String>,
    delete_local: Vec<String>,
    delete_remote: Vec<String>,
    conflicts: Vec<String>,
    baseline: Baseline,
}

#[allow(clippy::too_many_arguments)]
async fn execute(
    config: &Config,
    project_id: uuid::Uuid,
    app_id: uuid::Uuid,
    container: Option<&str>,
    local_dir: &Path,
    remote_dir: &str,
    policy: ConflictPolicy,
    plan: &mut Plan,
) -> crate::error::Result<Stats> {
    let mut stats = Stats::default();

    if policy == ConflictPolicy::KeepBoth && !plan.conflicts.is_empty() {
        let timestamp = chrono::Utc::now().format("%Y%m%dT%H%M%S").to_string();
        for path in plan.conflicts.clone() {
            let command = cmd(&["tar", "-C", remote_dir, "-cf", "-", &path]);
            let (code, bytes, stderr) =
                run_capture(config, project_id, app_id, container, &command, None).await?;
            if code != 0 {
                return Err(Error::Network(format!(
                    "remote tar failed for {}: {}",
                    path,
                    String::from_utf8_lossy(&stderr).trim()
                )));
            }
            let conflict_path = local_dir.join(format!("{}.conflict-remote-{}", path, timestamp));
            extract_single(&bytes, &conflict_path)?;
            plan.push.push(path);
        }
        stats.conflicts = plan.conflicts.len();
    }

    if !plan.pull.is_empty() {
        stats.pulled = plan.pull.len();
        pull_paths(
            config, project_id, app_id, container, local_dir, remote_dir, &plan.pull,
        )
        .await?;
    }

    if !plan.push.is_empty() {
        stats.pushed = plan.push.len();
        push_paths(
            config, project_id, app_id, container, local_dir, remote_dir, &plan.push,
        )
        .await?;
    }

    if !plan.delete_remote.is_empty() {
        stats.deleted_remote = plan.delete_remote.len();
        let mut command = cmd(&["rm", "-f"]);
        command.extend(
            plan.delete_remote
                .iter()
                .map(|path| join_remote(remote_dir, path)),
        );
        run_capture(config, project_id, app_id, container, &command, None).await?;
    }

    if !plan.delete_local.is_empty() {
        stats.deleted_local = plan.delete_local.len();
        for path in &plan.delete_local {
            let target = local_dir.join(path);
            if target.exists() {
                std::fs::remove_file(&target).map_err(io_err)?;
            }
        }
    }

    Ok(stats)
}

async fn remote_manifest(
    config: &Config,
    project_id: uuid::Uuid,
    app_id: uuid::Uuid,
    container: Option<&str>,
    remote_dir: &str,
) -> crate::error::Result<BTreeMap<String, String>> {
    let command = cmd(&[
        "find",
        remote_dir,
        "-type",
        "f",
        "-exec",
        "sha256sum",
        "{}",
        "+",
    ]);
    let (code, stdout, stderr) =
        run_capture(config, project_id, app_id, container, &command, None).await?;
    if code != 0 {
        return Err(Error::Network(format!(
            "remote find failed: {}",
            String::from_utf8_lossy(&stderr).trim()
        )));
    }

    let prefix = format!("{}/", remote_dir.trim_end_matches('/'));
    let mut files = BTreeMap::new();
    for line in String::from_utf8_lossy(&stdout).lines() {
        let line = line.trim_end();
        if line.is_empty() {
            continue;
        }
        let (hash, path) = match line.split_once(' ') {
            Some(parts) => parts,
            None => continue,
        };
        let path = path.trim_start();
        let rel = path.strip_prefix(&prefix).unwrap_or(path);
        if rel.is_empty() || rel.contains(".conflict-") {
            continue;
        }
        files.insert(rel.to_string(), hash.to_string());
    }
    Ok(files)
}

fn local_manifest(local_dir: &Path) -> crate::error::Result<BTreeMap<String, String>> {
    let mut files = BTreeMap::new();
    for entry in WalkDir::new(local_dir)
        .into_iter()
        .filter_map(|entry| entry.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let rel = entry
            .path()
            .strip_prefix(local_dir)
            .map_err(|error| Error::Config(error.to_string()))?
            .to_string_lossy()
            .replace('\\', "/");
        if rel.contains(".conflict-") {
            continue;
        }
        files.insert(rel, sha256_file(entry.path())?);
    }
    Ok(files)
}

fn sha256_file(path: &Path) -> crate::error::Result<String> {
    let mut file = std::fs::File::open(path).map_err(io_err)?;
    let mut hasher = Sha256::new();
    std::io::copy(&mut file, &mut hasher).map_err(io_err)?;
    Ok(hex::encode(hasher.finalize()))
}

async fn push_paths(
    config: &Config,
    project_id: uuid::Uuid,
    app_id: uuid::Uuid,
    container: Option<&str>,
    local_dir: &Path,
    remote_dir: &str,
    paths: &[String],
) -> crate::error::Result<()> {
    let bytes = build_batch_tar(local_dir, paths)?;
    let mkdir = cmd(&["mkdir", "-p", remote_dir]);
    run_capture(config, project_id, app_id, container, &mkdir, None).await?;
    let command = cmd(&["tar", "-C", remote_dir, "-xf", "-"]);
    let (code, _stdout, stderr) = run_capture(
        config,
        project_id,
        app_id,
        container,
        &command,
        Some(&bytes),
    )
    .await?;
    if code != 0 {
        return Err(Error::Network(format!(
            "remote tar failed: {}",
            String::from_utf8_lossy(&stderr).trim()
        )));
    }
    Ok(())
}

async fn pull_paths(
    config: &Config,
    project_id: uuid::Uuid,
    app_id: uuid::Uuid,
    container: Option<&str>,
    local_dir: &Path,
    remote_dir: &str,
    paths: &[String],
) -> crate::error::Result<()> {
    let mut command = cmd(&["tar", "-C", remote_dir, "-cf", "-"]);
    command.extend(paths.iter().cloned());
    let (code, bytes, stderr) =
        run_capture(config, project_id, app_id, container, &command, None).await?;
    if code != 0 {
        return Err(Error::Network(format!(
            "remote tar failed: {}",
            String::from_utf8_lossy(&stderr).trim()
        )));
    }
    let mut archive = tar::Archive::new(Cursor::new(bytes));
    archive
        .unpack(local_dir)
        .map_err(|error| Error::Config(format!("failed to unpack archive: {}", error)))?;
    Ok(())
}

fn build_batch_tar(base: &Path, paths: &[String]) -> crate::error::Result<Vec<u8>> {
    let mut builder = tar::Builder::new(Vec::new());
    builder.follow_symlinks(false);
    let mut dirs_done: BTreeSet<String> = BTreeSet::new();

    for rel in paths {
        let parts: Vec<&str> = rel.split('/').collect();
        if parts.len() > 1 {
            let mut acc = String::new();
            for part in &parts[..parts.len() - 1] {
                if !acc.is_empty() {
                    acc.push('/');
                }
                acc.push_str(part);
                if dirs_done.insert(acc.clone()) {
                    let source = base.join(&acc);
                    if source.is_dir() {
                        builder.append_dir(&acc, &source).map_err(|error| {
                            Error::Config(format!("failed to build archive: {}", error))
                        })?;
                    }
                }
            }
        }
        builder
            .append_path_with_name(base.join(rel), rel)
            .map_err(|error| Error::Config(format!("failed to build archive: {}", error)))?;
    }

    builder
        .into_inner()
        .map_err(|error| Error::Config(format!("failed to build archive: {}", error)))
}

fn extract_single(bytes: &[u8], target: &Path) -> crate::error::Result<()> {
    let temp = tempfile::tempdir().map_err(io_err)?;
    let mut archive = tar::Archive::new(Cursor::new(bytes));
    archive
        .unpack(temp.path())
        .map_err(|error| Error::Config(format!("failed to unpack archive: {}", error)))?;

    let mut roots: Vec<PathBuf> = std::fs::read_dir(temp.path())
        .map_err(io_err)?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .collect();
    if roots.len() != 1 {
        return Err(Error::Config("unexpected archive contents".into()));
    }
    let extracted = roots.remove(0);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(io_err)?;
    }
    copy_path(&extracted, target)
}

fn load_baseline(path: &Path) -> Baseline {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|contents| serde_json::from_str(&contents).ok())
        .unwrap_or_default()
}

fn default_state_path(app_id: uuid::Uuid, container: &str, remote_dir: &str) -> PathBuf {
    let base = Path::new(&Config::config_path())
        .parent()
        .map(|parent| parent.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let key = format!("{}-{}-{}", app_id, container, remote_dir);
    let mut hasher = Sha256::new();
    hasher.update(key.as_bytes());
    let digest = hex::encode(hasher.finalize());
    base.join("sync").join(format!("{}.json", &digest[..16]))
}
