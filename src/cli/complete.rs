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

async fn collect_candidates(kind: Kind, current: &str) -> Vec<CompletionCandidate> {
    let config = match Config::load() {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };
    let client = match crate::api::client::Client::new(&config) {
        Ok(c) => c,
        Err(_) => return Vec::new(), // not logged in
    };
    let workspaces = match crate::api::workspaces::list(&client).await {
        Ok(w) => w,
        Err(_) => return Vec::new(),
    };

    let mut paths: Vec<String> = Vec::new();
    let ws_by_id: std::collections::HashMap<uuid::Uuid, String> =
        workspaces.iter().map(|ws| (ws.id, ws_path(ws))).collect();
    paths.extend(ws_by_id.values().cloned());

    if matches!(kind, Kind::Workspace) {
        return finish(paths, current);
    }

    let projects = match crate::api::projects::list(&client).await {
        Ok(p) => p,
        Err(_) => return Vec::new(),
    };
    let project_path = |p: &crate::models::ProjectResponse| -> String {
        match p.workspace_id.and_then(|id| ws_by_id.get(&id)) {
            Some(ws) => format!("{}/{}", ws, escape_segment(&p.name)),
            None => escape_segment(&p.name),
        }
    };
    paths.extend(projects.iter().map(project_path).collect::<Vec<_>>());

    if matches!(kind, Kind::Project) {
        return finish(paths, current);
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
            // One global summary request on newer backends, otherwise
            // per-project app lists.
            if let Ok(apps) = crate::api::apps::list_all(&client).await {
                for a in &apps {
                    if let Some(p_path) = path_by_project.get(&a.project_id) {
                        push_child(&mut paths, p_path, &a.name);
                    }
                }
            } else {
                let client = &client;
                let per_project = futures::future::join_all(projects.iter().map(|p| async move {
                    let p_path = project_path(p);
                    match crate::api::apps::list(client, &p.id).await {
                        Ok(apps) => apps.iter().map(|a| (p_path.clone(), a.name.clone())).collect::<Vec<_>>(),
                        Err(_) => Vec::new(),
                    }
                }))
                .await;
                for child_paths in per_project {
                    for (p_path, name) in child_paths {
                        push_child(&mut paths, &p_path, &name);
                    }
                }
            }
        }
        Kind::Bucket | Kind::Database => {
            let client = &client;
            let per_project = futures::future::join_all(projects.iter().map(|p| async move {
                let p_path = project_path(p);
                let names: Vec<String> = match kind {
                    Kind::Bucket => crate::api::buckets::list(client, &p.id).await.ok()
                        .map(|bs| bs.iter().map(|b| b.name.clone()).collect())
                        .unwrap_or_default(),
                    Kind::Database => crate::api::databases::list(client, &p.id).await.ok()
                        .map(|ds| ds.iter().map(|d| d.name.clone()).collect())
                        .unwrap_or_default(),
                    _ => Vec::new(),
                };
                names.into_iter().map(|n| (p_path.clone(), n)).collect::<Vec<_>>()
            }))
            .await;
            for child_paths in per_project {
                for (p_path, name) in child_paths {
                    push_child(&mut paths, &p_path, &name);
                }
            }
        }
        Kind::Workspace | Kind::Project => unreachable!(),
    }

    finish(paths, current)
}

fn finish(paths: Vec<String>, current: &str) -> Vec<CompletionCandidate> {
    let mut paths = paths;
    paths.sort();
    paths.dedup();
    paths
        .into_iter()
        .filter(|p| address_matches(p, current))
        .map(CompletionCandidate::new)
        .collect()
}

/// Does `path` match what the user has typed so far? A path matches if it
/// starts with the whole input (covers completing deeper segments, e.g.
/// `oli/per` -> `oli/personal/...`). With a bare single segment we also
/// match on the final segment alone, prefix first then fuzzy subsequence,
/// so `wp` finds `ws/proj/wordpress`.
fn address_matches(path: &str, current: &str) -> bool {
    if current.is_empty() {
        return true;
    }
    if path.starts_with(current) {
        return true;
    }
    if !current.contains('/') {
        let last = path.rsplit('/').next().unwrap_or(path);
        let (l, c) = (last.to_lowercase(), current.to_lowercase());
        return l.starts_with(&c) || fuzzy_subsequence(&l, &c);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_match_whole_path() {
        assert!(address_matches("oli/personal/proj/app", "oli/per"));
        assert!(address_matches("oli/personal", "oli/personal"));
        assert!(!address_matches("oli/personal", "oli/staging"));
    }

    #[test]
    fn bare_segment_matches_last_segment() {
        assert!(address_matches("ws/proj/wordpress", "wp"));
        assert!(address_matches("ws/proj/wordpress", "wordpress"));
        // fuzzy subsequence on a bare segment
        assert!(address_matches("ws/proj/wordpress", "wrdprs"));
        assert!(!address_matches("ws/proj/wordpress", "px"));
    }

    #[test]
    fn empty_current_matches_everything() {
        assert!(address_matches("anything/at/all", ""));
    }
}
