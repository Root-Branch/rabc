use std::ffi::OsStr;

use clap_complete::engine::CompletionCandidate;

use crate::cli::address::{escape_segment, fuzzy_subsequence, ws_path};
use crate::config::Config;

/// Which kind of resource an `address` argument refers to, so completion
/// only offers relevant candidates (e.g. `workspace` commands complete
/// workspaces only, not projects/apps).
#[derive(Clone, Copy)]
enum Kind {
    Workspace,
    Project,
    App,
    Bucket,
    Database,
}

/// Dynamic completer for resource addresses (`[workspace/] [project/] app`).
/// Fetches the relevant resources from the API and offers the full addresses
/// that match what is being typed. Attached to `address` arguments via
/// `ArgValueCompleter`; enabled in `main` via `CompleteEnv`.
///
/// Completion runs synchronously (the trait is sync), so the API calls are
/// driven on a throwaway current-thread runtime. Any failure (not logged in,
/// network down) yields no candidates rather than breaking the shell.
fn run(kind: Kind, current: &OsStr) -> Vec<CompletionCandidate> {
    let current = current.to_string_lossy().into_owned();
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return Vec::new();
    };
    rt.block_on(collect_candidates(kind, &current))
}

pub fn complete_workspace_address(current: &OsStr) -> Vec<CompletionCandidate> {
    run(Kind::Workspace, current)
}

pub fn complete_project_address(current: &OsStr) -> Vec<CompletionCandidate> {
    run(Kind::Project, current)
}

pub fn complete_app_address(current: &OsStr) -> Vec<CompletionCandidate> {
    run(Kind::App, current)
}



pub fn complete_bucket_address(current: &OsStr) -> Vec<CompletionCandidate> {
    run(Kind::Bucket, current)
}

pub fn complete_database_address(current: &OsStr) -> Vec<CompletionCandidate> {
    run(Kind::Database, current)
}

/// App or database addresses, for `rabc volumes <target>`.
pub fn complete_app_or_db_address(current: &OsStr) -> Vec<CompletionCandidate> {
    let mut out = complete_app_address(current);
    out.extend(complete_database_address(current));
    out
}

/// Dynamic completer for the `volume` target: `<app-address>` or
/// `<app-address>:<pvc-name>`. Without a colon it completes app addresses;
/// after a colon it completes the PVC names of the resolved app, returning
/// full `<address>:<pvc>` candidates.
pub fn complete_volume_target(current: &OsStr) -> Vec<CompletionCandidate> {
    let cur = current.to_string_lossy().into_owned();
    if !cur.contains(':') {
        return complete_app_address(current);
    }
    let (addr, pvc_pat) = cur.split_once(':').unwrap_or((cur.as_str(), ""));
    let addr = addr.to_string();
    let pvc_pat = pvc_pat.to_lowercase();
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return Vec::new();
    };
    rt.block_on(async {
        let config = Config::load().ok()?;
        let client = crate::api::client::Client::new(&config).ok()?;
        let parsed = crate::cli::address::Address::parse_app(&addr).ok()?;
        let resolved = crate::cli::address::resolve_app(&client, &config, &parsed)
            .await
            .ok()?;
        let pvcs = crate::api::apps::list_pvcs(&client, &resolved.project_id, &resolved.id)
            .await
            .ok()?;
        let mut out: Vec<CompletionCandidate> = pvcs
            .iter()
            .filter(|p| pvc_pat.is_empty() || fuzzy_subsequence(&p.name.to_lowercase(), &pvc_pat))
            .map(|p| CompletionCandidate::new(format!("{}:{}", resolved.path, p.name)))
            .collect();
        out.sort_by_key(|c| c.get_value().to_string_lossy().into_owned());
        Some(out)
    })
    .unwrap_or_default()
}

/// Fetched resource lists, cached briefly so per-keystroke completion is fast.
#[derive(serde::Serialize, serde::Deserialize)]
struct Lists {
    ts: u64, // unix seconds when fetched
    workspaces: Vec<crate::models::WorkspaceResponse>,
    projects: Vec<crate::models::ProjectResponse>,
    /// Global app summary (newer backends); None if unsupported.
    apps: Option<Vec<crate::models::AppSummaryResponse>>,
    /// Fallback per-project app names (older backends).
    per_project_apps: std::collections::HashMap<String, Vec<String>>,
    buckets: std::collections::HashMap<String, Vec<String>>,
    databases: std::collections::HashMap<String, Vec<String>>,
}

const CACHE_TTL_SECS: u64 = 30;

fn cache_path() -> std::path::PathBuf {
    std::env::temp_dir().join("rabc-complete-cache.json")
}

fn load_cached() -> Option<Lists> {
    let text = std::fs::read_to_string(cache_path()).ok()?;
    let lists: Lists = serde_json::from_str(&text).ok()?;
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    if now.saturating_sub(lists.ts) <= CACHE_TTL_SECS {
        Some(lists)
    } else {
        None
    }
}

fn save_cached(lists: &Lists) {
    if let Ok(text) = serde_json::to_string(lists) {
        let tmp = cache_path().with_extension("tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, cache_path());
        }
    }
}

async fn fetch_lists(client: &crate::api::client::Client, need_children: bool) -> Option<Lists> {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    let workspaces = crate::api::workspaces::list(client).await.ok()?;
    let projects = crate::api::projects::list(client).await.ok()?;

    let apps = crate::api::apps::list_all(client).await.ok();
    let mut per_project_apps = std::collections::HashMap::new();
    let mut buckets = std::collections::HashMap::new();
    let mut databases = std::collections::HashMap::new();
    if apps.is_none() || need_children {
        let per_project = futures::future::join_all(projects.iter().map(|p| async {
            let apps = if apps.is_none() {
                crate::api::apps::list(client, &p.id).await.ok()
                    .map(|as_| as_.iter().map(|a| a.name.clone()).collect())
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            let bs = if need_children {
                crate::api::buckets::list(client, &p.id).await.ok()
                    .map(|bs| bs.iter().map(|b| b.name.clone()).collect())
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            let ds = if need_children {
                crate::api::databases::list(client, &p.id).await.ok()
                    .map(|ds| ds.iter().map(|d| d.name.clone()).collect())
                    .unwrap_or_default()
            } else {
                Vec::new()
            };
            (p.id.to_string(), apps, bs, ds)
        }))
        .await;
        for (pid, apps, bs, ds) in per_project {
            per_project_apps.insert(pid.clone(), apps);
            buckets.insert(pid.clone(), bs);
            databases.insert(pid, ds);
        }
    }

    Some(Lists {
        ts,
        workspaces,
        projects,
        apps,
        per_project_apps,
        buckets,
        databases,
    })
}

async fn collect_candidates(kind: Kind, current: &str) -> Vec<CompletionCandidate> {
    let config = match Config::load() {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    let client = match crate::api::client::Client::new(&config) {
        Ok(c) => c,
        Err(_) => return Vec::new(), // not logged in
    };

    let need_children = !matches!(kind, Kind::Workspace | Kind::Project | Kind::App);
    let lists = match load_cached() {
        Some(l) => l,
        None => match fetch_lists(&client, need_children).await {
            Some(l) => {
                save_cached(&l);
                l
            }
            None => return Vec::new(),
        },
    };
    let workspaces = &lists.workspaces;
    let projects = &lists.projects;

    // `leaf` holds only the full paths of the kind this command resolves:
    // workspaces for `workspace`, projects for `project`, apps for `app`.
    let mut leaf: Vec<String> = Vec::new();
    let ws_by_id: std::collections::HashMap<uuid::Uuid, String> =
        workspaces.iter().map(|ws| (ws.id, ws_path(ws))).collect();
    if matches!(kind, Kind::Workspace) {
        leaf = ws_by_id.values().cloned().collect();
        return finish(&leaf, current);
    }

    let project_path = |p: &crate::models::ProjectResponse| -> String {
        match p.workspace_id.and_then(|id| ws_by_id.get(&id)) {
            Some(ws) => format!("{}/{}", ws, escape_segment(&p.name)),
            None => escape_segment(&p.name),
        }
    };
    if matches!(kind, Kind::Project) {
        leaf = projects.iter().map(project_path).collect();
        return finish(&leaf, current);
    }

    let path_by_project: std::collections::HashMap<uuid::Uuid, String> = projects
        .iter()
        .map(|p| (p.id, project_path(p)))
        .collect();
    let push_child = |paths: &mut Vec<String>, p_path: &str, name: &str| {
        paths.push(format!("{}/{}", p_path, escape_segment(name)));
    };

    match kind {
        Kind::App => {
            if let Some(apps) = &lists.apps {
                for a in apps {
                    if let Some(p_path) = path_by_project.get(&a.project_id) {
                        push_child(&mut leaf, p_path, &a.name);
                    }
                }
            } else {
                for p in projects {
                    let p_path = project_path(p);
                    for name in lists.per_project_apps.get(&p.id.to_string()).cloned().unwrap_or_default() {
                        push_child(&mut leaf, &p_path, &name);
                    }
                }
            }
        }
        Kind::Bucket | Kind::Database => {
            for p in projects {
                let p_path = project_path(p);
                let names = match kind {
                    Kind::Bucket => lists.buckets.get(&p.id.to_string()),
                    Kind::Database => lists.databases.get(&p.id.to_string()),
                    _ => None,
                };
                for name in names.cloned().unwrap_or_default() {
                    push_child(&mut leaf, &p_path, &name);
                }
            }
        }
        Kind::Workspace | Kind::Project => unreachable!(),
    }

    finish(&leaf, current)
}

fn finish(leaf: &[String], current: &str) -> Vec<CompletionCandidate> {
    candidates(leaf, current)
        .into_iter()
        .map(CompletionCandidate::new)
        .collect()
}

/// Completion candidates: always the FULL address of the resolved kind
/// (e.g. `rab/wagtail/wagtail/wagtail`), filtered by fuzzy subsequence match
/// of the input against the full address (so `wp` finds
/// `rab/some-project/wordpress`, and `rab/wag` narrows the path).
fn candidates(leaf: &[String], current: &str) -> Vec<String> {
    let pat = current.to_lowercase();
    let mut out: Vec<String> = leaf
        .iter()
        .filter(|p| pat.is_empty() || fuzzy_subsequence(&p.to_lowercase(), &pat))
        .cloned()
        .collect();
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn leaf() -> Vec<String> {
        vec![
            "rab/wagtail/wagtail".to_string(),
            "oli/personal/wordpress".to_string(),
            "femurmac/personal".to_string(),
            "nicklewis/personal".to_string(),
        ]
    }

    #[test]
    fn full_address_always_returned_and_fuzzy_filtered() {
        let leaf = leaf();
        // fuzzy on the FULL address: `wag` finds the full app path
        assert_eq!(candidates(&leaf, "wag"), vec!["rab/wagtail/wagtail".to_string()]);
        // `wp` is not a prefix of wordpress but fuzzy-matches the full path
        // (it also matches any other path containing w…p in order)
        let c = candidates(&leaf, "wp");
        assert!(c.contains(&"oli/personal/wordpress".to_string()));
        // path-style input fuzzy-matches the full address too
        assert_eq!(candidates(&leaf, "oli/p"), vec!["oli/personal/wordpress".to_string()]);
        let c = candidates(&leaf, "personal");
        assert!(c.contains(&"femurmac/personal".to_string()));
        assert!(c.contains(&"nicklewis/personal".to_string()));
        // nothing matches
        assert!(candidates(&leaf, "zzz").is_empty());
    }

    #[test]
    fn empty_current_offers_all_full_addresses() {
        let leaf = leaf();
        let c = candidates(&leaf, "");
        assert_eq!(c.len(), 4);
        assert!(c.iter().all(|p| p.contains('/')));
    }
}
