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

    // `all` holds every path level so a typed prefix can walk down the
    // hierarchy (ws -> project -> app); `leaf` holds only the paths of the
    // kind this command resolves, used for bare-segment completion.
    let mut all: Vec<String> = Vec::new();
    let mut leaf: Vec<String> = Vec::new();
    let ws_by_id: std::collections::HashMap<uuid::Uuid, String> =
        workspaces.iter().map(|ws| (ws.id, ws_path(ws))).collect();
    all.extend(ws_by_id.values().cloned());
    if matches!(kind, Kind::Workspace) {
        leaf = all.clone();
        return finish(&all, &leaf, current);
    }

    let project_path = |p: &crate::models::ProjectResponse| -> String {
        match p.workspace_id.and_then(|id| ws_by_id.get(&id)) {
            Some(ws) => format!("{}/{}", ws, escape_segment(&p.name)),
            None => escape_segment(&p.name),
        }
    };
    let project_paths: Vec<String> = projects.iter().map(project_path).collect();
    all.extend(project_paths.iter().cloned());
    if matches!(kind, Kind::Project) {
        leaf = project_paths;
        return finish(&all, &leaf, current);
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
                        push_child(&mut all, p_path, &a.name);
                        push_child(&mut leaf, p_path, &a.name);
                    }
                }
            } else {
                for p in projects {
                    let p_path = project_path(p);
                    for name in lists.per_project_apps.get(&p.id.to_string()).cloned().unwrap_or_default() {
                        push_child(&mut all, &p_path, &name);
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
                    push_child(&mut all, &p_path, &name);
                    push_child(&mut leaf, &p_path, &name);
                }
            }
        }
        Kind::Workspace | Kind::Project => unreachable!(),
    }

    finish(&all, &leaf, current)
}

fn finish(all: &[String], leaf: &[String], current: &str) -> Vec<CompletionCandidate> {
    candidates(all, leaf, current)
        .into_iter()
        .map(CompletionCandidate::new)
        .collect()
}

/// Segment-wise completion. If the input contains a `/` we complete the next
/// path segment under the typed directory (e.g. `rab/wag` -> `rab/wagtail`).
/// A bare input completes against the final segment of the resolved kind's
/// own paths only — apps for app commands, projects for project commands —
/// prefix first, then fuzzy subsequence, so `wag` finds `wagtail` and `wp`
/// finds `wordpress`.
fn candidates(all: &[String], leaf: &[String], current: &str) -> Vec<String> {
    fn seg_matches(seg: &str, pat: &str) -> bool {
        if pat.is_empty() {
            return true;
        }
        let (s, p) = (seg.to_lowercase(), pat.to_lowercase());
        s.starts_with(&p) || fuzzy_subsequence(&s, &p)
    }

    let mut out: Vec<String> = Vec::new();
    let mut push = |cand: String| {
        if !out.contains(&cand) {
            out.push(cand);
        }
    };

    match current.rfind('/') {
        // Walking down a path: offer the next segment of everything under dir.
        Some(pos) => {
            let dir = &current[..=pos];
            let partial = &current[pos + 1..];
            for p in all {
                if let Some(rest) = p.strip_prefix(dir) {
                    let next = rest.split('/').next().unwrap_or("");
                    if next.is_empty() {
                        continue;
                    }
                    if seg_matches(next, partial) {
                        push(format!("{}{}", dir, next));
                    }
                }
            }
        }
        // Bare segment: complete on the object being resolved (leaf paths).
        None => {
            for p in leaf {
                let last = p.rsplit('/').next().unwrap_or(p);
                if seg_matches(last, current) {
                    push(last.to_string());
                }
            }
            // Also offer first segments that match, so a path can be started
            // from scratch (e.g. `ra` -> `rab`).
            for p in all {
                let first = p.split('/').next().unwrap_or(p);
                if seg_matches(first, current) {
                    push(first.to_string());
                }
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths() -> (Vec<String>, Vec<String>) {
        let all = vec![
            "rab".to_string(),
            "oli".to_string(),
            "rab/wagtail".to_string(),
            "oli/personal".to_string(),
            "rab/wagtail/wagtail".to_string(),
            "oli/personal/wordpress".to_string(),
        ];
        let leaf = vec![
            "rab/wagtail/wagtail".to_string(),
            "oli/personal/wordpress".to_string(),
        ];
        (all, leaf)
    }

    #[test]
    fn bare_segment_completes_on_leaf_object() {
        let (all, leaf) = paths();
        // `wag` completes to the app name, not a full path
        assert_eq!(candidates(&all, &leaf, "wag"), vec!["wagtail".to_string()]);
        // fuzzy: `wp` finds wordpress
        assert_eq!(candidates(&all, &leaf, "wp"), vec!["wordpress".to_string()]);
        // first-segment start: `ra` offers the workspace `rab`
        assert!(candidates(&all, &leaf, "ra").contains(&"rab".to_string()));
        // nothing matches
        assert!(candidates(&all, &leaf, "zzz").is_empty());
    }

    #[test]
    fn path_input_walks_segments() {
        let (all, leaf) = paths();
        assert_eq!(candidates(&all, &leaf, "rab/"), vec!["rab/wagtail".to_string()]);
        assert_eq!(candidates(&all, &leaf, "rab/wag"), vec!["rab/wagtail".to_string()]);
        assert_eq!(
            candidates(&all, &leaf, "rab/wagtail/"),
            vec!["rab/wagtail/wagtail".to_string()]
        );
        assert_eq!(
            candidates(&all, &leaf, "oli/p"),
            vec!["oli/personal".to_string()]
        );
        assert!(candidates(&all, &leaf, "oli/staging").is_empty());
    }

    #[test]
    fn empty_current_offers_first_segments() {
        let (all, leaf) = paths();
        let c = candidates(&all, &leaf, "");
        assert!(c.contains(&"rab".to_string()));
        assert!(c.contains(&"oli".to_string()));
        // and all leaf names
        assert!(c.contains(&"wagtail".to_string()));
        assert!(c.contains(&"wordpress".to_string()));
    }
}
