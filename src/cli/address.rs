use std::collections::HashMap;

use uuid::Uuid;

use crate::api::client::Client;
use crate::config::Config;
use crate::error::Error;
use crate::models::{ProjectResponse, WorkspaceResponse};

/// A resource address: `[workspace/] [project/] app`, addressed by name.
/// Each segment may also be a unique name prefix or a UUID prefix.
/// A workspace segment may be `owner/name`.
#[derive(Debug, Clone)]
pub struct Address {
    pub workspace: Option<String>,
    pub project: Option<String>,
    pub app: Option<String>,
    pub raw: String,
}

/// Split an address on unescaped `/`. `\/`, `\\` and `\:` are unescaped to
/// the literal character, so names containing `/`, `\` or `:` remain
/// addressable (e.g. `a\/b/proj` addresses workspace `a/b`).
fn split_segments(raw: &str) -> Vec<String> {
    let mut segs = Vec::new();
    let mut cur = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.peek() {
                Some('/') | Some('\\') | Some(':') => {
                    cur.push(chars.next().unwrap());
                }
                _ => cur.push('\\'),
            },
            '/' => segs.push(std::mem::take(&mut cur)),
            _ => cur.push(c),
        }
    }
    segs.push(cur);
    segs
}

/// Escape a single name segment so it can be embedded in an address.
pub(crate) fn escape_segment(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '/' => out.push_str("\\/"),
            ':' => out.push_str("\\:"),
            _ => out.push(c),
        }
    }
    out
}

impl Address {
    /// Parse an address for a command whose target is an app.
    /// 1 segment: app; 2: project/app; 3: workspace/project/app;
    /// 4: owner/name/project/app.
    pub fn parse_app(raw: &str) -> Result<Address, Error> {
        let segs = split_segments(raw);
        let invalid = || {
            Error::Config(format!(
                "invalid address \"{}\": expected [workspace/] [project/] app",
                raw
            ))
        };
        if segs.iter().any(|s| s.is_empty()) {
            return Err(invalid());
        }
        let (workspace, project, app) = match segs.len() {
            1 => (None, None, segs[0].clone()),
            2 => (None, Some(segs[0].clone()), segs[1].clone()),
            3 => (Some(segs[0].clone()), Some(segs[1].clone()), segs[2].clone()),
            4 => {
                return Ok(Address {
                    workspace: Some(format!("{}/{}", segs[0], segs[1])),
                    project: Some(segs[2].clone()),
                    app: Some(segs[3].clone()),
                    raw: raw.to_string(),
                })
            }
            _ => return Err(invalid()),
        };
        Ok(Address {
            workspace,
            project,
            app: Some(app),
            raw: raw.to_string(),
        })
    }

    /// Parse a database address: `[workspace/] project/database` — the same
    /// segment shape as an app address.
    pub fn parse_database(raw: &str) -> Result<Address, Error> {
        Address::parse_app(raw)
    }

    /// Parse an address for a command whose target is a project.
    /// 1 segment: project; 2: workspace/project; 3: owner/name/project.
    pub fn parse_project(raw: &str) -> Result<Address, Error> {
        let segs = split_segments(raw);
        let invalid = || {
            Error::Config(format!(
                "invalid address \"{}\": expected [workspace/] project",
                raw
            ))
        };
        if segs.iter().any(|s| s.is_empty()) {
            return Err(invalid());
        }
        let (workspace, project) = match segs.len() {
            1 => (None, segs[0].clone()),
            2 => (Some(segs[0].clone()), segs[1].clone()),
            3 => {
                return Ok(Address {
                    workspace: Some(format!("{}/{}", segs[0], segs[1])),
                    project: Some(segs[2].clone()),
                    app: None,
                    raw: raw.to_string(),
                })
            }
            _ => return Err(invalid()),
        };
        Ok(Address {
            workspace,
            project: Some(project),
            app: None,
            raw: raw.to_string(),
        })
    }

    /// Parse an address for a command whose target is a workspace.
    /// 1 segment: workspace name; 2: owner/name.
    pub fn parse_workspace(raw: &str) -> Result<Address, Error> {
        let segs = split_segments(raw);
        let workspace = match segs.len() {
            1 if !segs[0].is_empty() => segs[0].clone(),
            2 if !segs[0].is_empty() && !segs[1].is_empty() => format!("{}/{}", segs[0], segs[1]),
            _ => {
                return Err(Error::Config(format!(
                    "invalid address \"{}\": expected workspace or owner/name",
                    raw
                )))
            }
        };
        Ok(Address {
            workspace: Some(workspace),
            project: None,
            app: None,
            raw: raw.to_string(),
        })
    }
}

pub struct ResolvedWorkspace {
    pub id: Uuid,
    pub path: String,
}

pub struct ResolvedProject {
    pub id: Uuid,
    pub path: String,
}

pub struct ResolvedApp {
    pub id: Uuid,
    pub project_id: Uuid,
    pub path: String,
}

/// Fuzzy subsequence match (helix/vim style): every char of `pat` appears
/// in `name`, in order. Both inputs must already be lowercased.
pub(crate) fn fuzzy_subsequence(name: &str, pat: &str) -> bool {
    let mut chars = name.chars();
    pat.chars().all(|p| chars.any(|c| c == p))
}

/// Rank how well `ident` matches a resource: 0 = exact name or UUID prefix,
/// 1 = name prefix, 2 = fuzzy subsequence. None = no match.
fn match_rank(name: &str, id: Uuid, ident: &str) -> Option<u8> {
    if ident.is_empty() {
        return None;
    }
    if ident.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return id.to_string().starts_with(ident).then_some(0);
    }
    let lname = name.to_lowercase();
    let lident = ident.to_lowercase();
    if lname == lident {
        Some(0)
    } else if lname.starts_with(&lident) {
        Some(1)
    } else if fuzzy_subsequence(&lname, &lident) {
        Some(2)
    } else {
        None
    }
}

/// Keep only the items with the best match rank for `ident` (exact/prefix
/// beat fuzzy), so a single strong match wins over many weak ones.
fn best_matches<'a, T>(
    ident: &str,
    items: &'a [T],
    name_of: impl Fn(&T) -> &str,
    id_of: impl Fn(&T) -> Uuid,
) -> Vec<&'a T> {
    let mut best: Option<u8> = None;
    let mut out: Vec<&T> = Vec::new();
    for item in items {
        if let Some(rank) = match_rank(name_of(item), id_of(item), ident) {
            match best {
                None => {
                    best = Some(rank);
                    out.push(item);
                }
                Some(b) if rank < b => {
                    best = Some(rank);
                    out.clear();
                    out.push(item);
                }
                Some(b) if rank == b => out.push(item),
                _ => {}
            }
        }
    }
    out
}

/// Build an ambiguity error that reprints the user's command line with each
/// candidate substituted in, so the suggestion is copy-pasteable.
fn ambiguous_error(original: &str, resource: &str, candidate_args: Vec<String>) -> Error {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let lines: Vec<String> = candidate_args
        .iter()
        .map(|cand| {
            let mut cmd = args.clone();
            match cmd.iter().position(|a| a == original) {
                Some(i) => cmd[i] = cand.clone(),
                None => cmd.push(cand.clone()),
            }
            let rendered = cmd
                .iter()
                .map(|a| {
                    if a.chars().any(char::is_whitespace) {
                        format!("'{}'", a)
                    } else {
                        a.clone()
                    }
                })
                .collect::<Vec<_>>()
                .join(" ");
            format!("  rabc {}", rendered)
        })
        .collect();
    Error::Config(format!(
        "ambiguous address \"{}\" matches {} {}:\n{}\nre-run with one of the full addresses above",
        original,
        candidate_args.len(),
        resource,
        lines.join("\n")
    ))
}

pub(crate) fn ws_path(ws: &WorkspaceResponse) -> String {
    format!("{}/{}", escape_segment(&ws.owner_username), escape_segment(&ws.name))
}

fn resolve_workspace_ident_from(
    workspaces: &[WorkspaceResponse],
    ident: &str,
    original: &str,
) -> Result<ResolvedWorkspace, Error> {
    if let Some((owner, name)) = ident.split_once('/') {
        return match workspaces
            .iter()
            .find(|ws| ws.owner_username == owner && ws.name == name)
        {
            Some(ws) => Ok(ResolvedWorkspace {
                id: ws.id,
                path: ws_path(ws),
            }),
            None => Err(Error::Config(format!("workspace \"{}\" not found", ident))),
        };
    }
    let pool = best_matches(ident, workspaces, |ws| ws.name.as_str(), |ws| ws.id);
    match pool.len() {
        1 => Ok(ResolvedWorkspace {
            id: pool[0].id,
            path: ws_path(pool[0]),
        }),
        0 => Err(Error::Config(format!("workspace \"{}\" not found", ident))),
        _ => Err(ambiguous_error(
            original,
            "workspaces",
            pool.iter().map(|ws| ws_path(ws)).collect(),
        )),
    }
}

async fn resolve_workspace_ident(
    client: &Client,
    ident: &str,
    original: &str,
) -> Result<ResolvedWorkspace, Error> {
    let workspaces = crate::api::workspaces::list(client).await?;
    resolve_workspace_ident_from(&workspaces, ident, original)
}

/// Resolve a workspace address (target = workspace).
pub async fn resolve_workspace(
    client: &Client,
    config: &Config,
    raw: &str,
) -> Result<ResolvedWorkspace, Error> {
    let _ = config;
    let addr = Address::parse_workspace(raw)?;
    let ident = addr.workspace.clone().unwrap_or_default();
    resolve_workspace_ident(client, &ident, raw).await
}

/// The set of workspaces an address is scoped to. `None` means all workspaces.
/// An omitted workspace segment falls back to `config.workspace_id`.
/// Takes an already-fetched workspace list to avoid duplicate API calls.
fn workspace_scope_from(
    workspaces: &[WorkspaceResponse],
    config: &Config,
    ws_ident: Option<&str>,
) -> Result<Option<Vec<ResolvedWorkspace>>, Error> {
    match ws_ident {
        Some(ident) => Ok(Some(vec![resolve_workspace_ident_from(
            workspaces, ident, ident,
        )?])),
        None => match &config.workspace_id {
            Some(cfg) => Ok(Some(vec![resolve_workspace_ident_from(
                workspaces, cfg, cfg,
            )?])),
            None => Ok(None),
        },
    }
}

fn project_in_scope(p: &ProjectResponse, scope: &Option<Vec<ResolvedWorkspace>>) -> bool {
    match scope {
        None => true,
        Some(wss) => p
            .workspace_id
            .map(|id| wss.iter().any(|ws| ws.id == id))
            .unwrap_or(false),
    }
}

fn project_path(p: &ProjectResponse, ws_by_id: &HashMap<Uuid, String>) -> String {
    match p.workspace_id.and_then(|id| ws_by_id.get(&id)) {
        Some(ws) => format!("{}/{}", ws, escape_segment(&p.name)),
        None => escape_segment(&p.name),
    }
}

fn ws_display_map(workspaces: &[WorkspaceResponse]) -> HashMap<Uuid, String> {
    workspaces.iter().map(|ws| (ws.id, ws_path(ws))).collect()
}

/// Resolve a project address (target = project).
pub async fn resolve_project(
    client: &Client,
    config: &Config,
    addr: &Address,
) -> Result<ResolvedProject, Error> {
    let ident = addr
        .project
        .clone()
        .ok_or_else(|| Error::Config(format!("address \"{}\" has no project", addr.raw)))?;
    let workspaces = crate::api::workspaces::list(client).await?;
    let scope = workspace_scope_from(&workspaces, config, addr.workspace.as_deref())?;
    let ws_by_id = ws_display_map(&workspaces);
    let projects = crate::api::projects::list(client).await?;
    let in_scope: Vec<&ProjectResponse> = projects
        .iter()
        .filter(|p| project_in_scope(p, &scope))
        .collect();
    let pool = best_matches(&ident, &in_scope, |p| p.name.as_str(), |p| p.id);
    match pool.len() {
        1 => {
            let p = pool[0];
            Ok(ResolvedProject {
                id: p.id,
                path: project_path(p, &ws_by_id),
            })
        }
        0 => Err(Error::Config(format!(
            "project \"{}\" not found (address \"{}\")",
            ident, addr.raw
        ))),
        _ => Err(ambiguous_error(
            &addr.raw,
            "projects",
            pool.iter().map(|p| project_path(p, &ws_by_id)).collect(),
        )),
    }
}

/// Resolve an app address (target = app). `original` is the argv element to
/// substitute in ambiguity suggestions; `map` turns a full path into the
/// candidate argv element (used by cp, where the address is embedded in
/// `address:/path`).
pub async fn resolve_app(
    client: &Client,
    config: &Config,
    addr: &Address,
) -> Result<ResolvedApp, Error> {
    let original = addr.raw.clone();
    resolve_app_mapped(client, config, addr, &original, |full| full).await
}

/// Resolve an app address embedded in a larger argument such as
/// `mf-stg:/web/uploads` — ambiguity suggestions keep the `:/path` suffix.
pub async fn resolve_app_in_arg(
    client: &Client,
    config: &Config,
    raw: &str,
    arg: &str,
) -> Result<ResolvedApp, Error> {
    let addr = Address::parse_app(raw)?;
    let suffix = &arg[raw.len()..];
    resolve_app_mapped(client, config, &addr, arg, |full| {
        format!("{}{}", full, suffix)
    })
    .await
}

/// Resolve the candidate projects for an address: the project segment if
/// present, else the configured project, else all projects in workspace scope.
/// Returns (project_id, full project path) pairs.
async fn select_projects(
    client: &Client,
    config: &Config,
    addr: &Address,
    original: &str,
    map: &dyn Fn(String) -> String,
) -> Result<Vec<(Uuid, String)>, Error> {
    let workspaces = crate::api::workspaces::list(client).await?;
    let scope = workspace_scope_from(&workspaces, config, addr.workspace.as_deref())?;
    let ws_by_id = ws_display_map(&workspaces);
    let projects = crate::api::projects::list(client).await?;

    let pick = |ident: &str| -> Result<Vec<(Uuid, String)>, Error> {
        let in_scope: Vec<&ProjectResponse> = projects
            .iter()
            .filter(|p| project_in_scope(p, &scope))
            .collect();
        let pool = best_matches(ident, &in_scope, |p| p.name.as_str(), |p| p.id);
        match pool.len() {
            1 => Ok(vec![(pool[0].id, project_path(pool[0], &ws_by_id))]),
            0 => Err(Error::Config(format!(
                "project \"{}\" not found (address \"{}\")",
                ident, addr.raw
            ))),
            _ => Err(ambiguous_error(
                original,
                "projects",
                pool.iter()
                    .map(|p| map(project_path(p, &ws_by_id)))
                    .collect(),
            )),
        }
    };

    match &addr.project {
        Some(p_ident) => pick(p_ident),
        None => match &config.project_id {
            Some(cfg) => {
                let in_scope: Vec<&ProjectResponse> = projects
                    .iter()
                    .filter(|p| project_in_scope(p, &scope))
                    .collect();
                let pool = best_matches(cfg, &in_scope, |p| p.name.as_str(), |p| p.id);
                match pool.len() {
                    1 => Ok(vec![(pool[0].id, project_path(pool[0], &ws_by_id))]),
                    0 => Err(Error::Config(format!(
                        "configured project \"{}\" not found",
                        cfg
                    ))),
                    _ => Err(ambiguous_error(
                        original,
                        "projects",
                        pool.iter()
                            .map(|p| map(project_path(p, &ws_by_id)))
                            .collect(),
                    )),
                }
            }
            None => Ok(projects
                .iter()
                .filter(|p| project_in_scope(p, &scope))
                .map(|p| (p.id, project_path(p, &ws_by_id)))
                .collect()),
        },
    }
}

async fn resolve_app_mapped(
    client: &Client,
    config: &Config,
    addr: &Address,
    original: &str,
    map: impl Fn(String) -> String,
) -> Result<ResolvedApp, Error> {
    let app_ident = addr
        .app
        .clone()
        .ok_or_else(|| Error::Config(format!("address \"{}\" has no app", addr.raw)))?;
    let project_pool = select_projects(client, config, addr, original, &map).await?;

    let matches = collect_app_matches(client, &project_pool).await?;
    let pool = best_matches(
        &app_ident,
        &matches,
        |(_, _, _, name)| name.as_str(),
        |(_, _, id, _)| *id,
    );
    let pool: Vec<(Uuid, String, Uuid, String)> = pool.into_iter().cloned().collect();
    match pool.len() {
        1 => {
            let (p_id, p_path, app_id, name) = &pool[0];
            Ok(ResolvedApp {
                id: *app_id,
                project_id: *p_id,
                path: format!("{}/{}", p_path, escape_segment(name)),
            })
        }
        0 => Err(Error::Config(format!(
            "app \"{}\" not found (address \"{}\")",
            app_ident, addr.raw
        ))),
        _ => Err(ambiguous_error(
            original,
            "apps",
            pool.iter()
                .map(|(_, p_path, _, name)| map(format!("{}/{}", p_path, escape_segment(name))))
                .collect(),
        )),
    }
}

/// Gather (project_id, project_path, app_id, app_name) for every app in the
/// candidate projects. Fast path: one global summary request (newer
/// backends). Fallback for older backends: per-project summary, then the
/// full app list.
async fn collect_app_matches(
    client: &Client,
    project_pool: &[(Uuid, String)],
) -> Result<Vec<(Uuid, String, Uuid, String)>, Error> {
    if let Ok(all_apps) = crate::api::apps::list_all(client).await {
        let path_by_project: HashMap<Uuid, String> = project_pool.iter().cloned().collect();
        return Ok(all_apps
            .iter()
            .filter_map(|a| {
                path_by_project
                    .get(&a.project_id)
                    .map(|p_path| (a.project_id, p_path.clone(), a.id, a.name.clone()))
            })
            .collect());
    }
    let client = &client;
    let per_project = futures::future::join_all(project_pool.iter().map(|(p_id, p_path)| {
        let p_path = p_path.clone();
        async move {
            let names: Vec<(Uuid, String)> =
                match crate::api::apps::list(client, p_id).await {
                    Ok(apps) => apps.iter().map(|a| (a.id, a.name.clone())).collect(),
                    Err(_) => {
                        let full = crate::api::apps::list(client, p_id).await?;
                        full.iter().map(|a| (a.id, a.name.clone())).collect()
                    }
                };
            Ok::<Vec<(Uuid, String, Uuid, String)>, Error>(
                names
                    .into_iter()
                    .map(|(id, name)| (*p_id, p_path.clone(), id, name))
                    .collect(),
            )
        }
    }))
    .await;
    let mut matches = Vec::new();
    for result in per_project {
        matches.extend(result?);
    }
    Ok(matches)
}

pub struct ResolvedBucket {
    pub id: Uuid,
    pub project_id: Uuid,
    pub path: String,
}

/// Resolve a bucket address (target = bucket): `[workspace/] project/bucket`.
pub async fn resolve_bucket(
    client: &Client,
    config: &Config,
    addr: &Address,
) -> Result<ResolvedBucket, Error> {
    let original = addr.raw.clone();
    let bucket_ident = addr
        .app
        .clone()
        .ok_or_else(|| Error::Config(format!("address \"{}\" has no bucket", addr.raw)))?;
    let project_pool = select_projects(client, config, addr, &original, &|full| full).await?;

    let per_project = futures::future::join_all(
        project_pool
            .iter()
            .map(|(p_id, p_path)| async move {
                let buckets = crate::api::buckets::list(client, p_id).await?;
                Ok::<Vec<(Uuid, String, Uuid, String)>, Error>(
                    buckets
                        .iter()
                        .map(|b| (*p_id, p_path.clone(), b.id, b.name.clone()))
                        .collect(),
                )
            }),
    )
    .await;
    let mut matches: Vec<(Uuid, String, Uuid, String)> = Vec::new();
    for result in per_project {
        matches.extend(result?);
    }
    let pool = best_matches(
        &bucket_ident,
        &matches,
        |(_, _, _, name)| name.as_str(),
        |(_, _, id, _)| *id,
    );
    let pool: Vec<(Uuid, String, Uuid, String)> = pool.into_iter().cloned().collect();
    match pool.len() {
        1 => {
            let (p_id, p_path, bucket_id, name) = &pool[0];
            Ok(ResolvedBucket {
                id: *bucket_id,
                project_id: *p_id,
                path: format!("{}/{}", p_path, escape_segment(name)),
            })
        }
        0 => Err(Error::Config(format!(
            "bucket \"{}\" not found (address \"{}\")",
            bucket_ident, addr.raw
        ))),
        _ => Err(ambiguous_error(
            &original,
            "buckets",
            pool.iter()
                .map(|(_, p_path, _, name)| format!("{}/{}", p_path, escape_segment(name)))
                .collect(),
        )),
    }
}

pub struct ResolvedDatabase {
    pub id: Uuid,
    pub project_id: Uuid,
    pub path: String,
}

/// Resolve a database address (target = database): `[workspace/] project/database`.
pub async fn resolve_database(
    client: &Client,
    config: &Config,
    addr: &Address,
) -> Result<ResolvedDatabase, Error> {
    let original = addr.raw.clone();
    let db_ident = addr
        .app
        .clone()
        .ok_or_else(|| Error::Config(format!("address \"{}\" has no database", addr.raw)))?;
    let project_pool = select_projects(client, config, addr, &original, &|full| full).await?;

    let per_project = futures::future::join_all(
        project_pool
            .iter()
            .map(|(p_id, p_path)| async move {
                let dbs = crate::api::databases::list(client, p_id).await?;
                Ok::<Vec<(Uuid, String, Uuid, String)>, Error>(
                    dbs.iter()
                        .map(|d| (*p_id, p_path.clone(), d.id, d.name.clone()))
                        .collect(),
                )
            }),
    )
    .await;
    let mut matches: Vec<(Uuid, String, Uuid, String)> = Vec::new();
    for result in per_project {
        matches.extend(result?);
    }
    let pool = best_matches(
        &db_ident,
        &matches,
        |(_, _, _, name)| name.as_str(),
        |(_, _, id, _)| *id,
    );
    let pool: Vec<(Uuid, String, Uuid, String)> = pool.into_iter().cloned().collect();
    match pool.len() {
        1 => {
            let (p_id, p_path, db_id, name) = &pool[0];
            Ok(ResolvedDatabase {
                id: *db_id,
                project_id: *p_id,
                path: format!("{}/{}", p_path, escape_segment(name)),
            })
        }
        0 => Err(Error::Config(format!(
            "database \"{}\" not found (address \"{}\")",
            db_ident, addr.raw
        ))),
        _ => Err(ambiguous_error(
            &original,
            "databases",
            pool.iter()
                .map(|(_, p_path, _, name)| format!("{}/{}", p_path, escape_segment(name)))
                .collect(),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_app_segments() {
        let a = Address::parse_app("mf-stg").unwrap();
        assert_eq!(a.app.as_deref(), Some("mf-stg"));
        assert!(a.project.is_none() && a.workspace.is_none());

        let a = Address::parse_app("immutable-mf/mf-stg").unwrap();
        assert_eq!(a.project.as_deref(), Some("immutable-mf"));
        assert_eq!(a.app.as_deref(), Some("mf-stg"));
        assert!(a.workspace.is_none());

        let a = Address::parse_app("personal/immutable-mf/mf-stg").unwrap();
        assert_eq!(a.workspace.as_deref(), Some("personal"));
        assert_eq!(a.project.as_deref(), Some("immutable-mf"));

        let a = Address::parse_app("oli/personal/immutable-mf/mf-stg").unwrap();
        assert_eq!(a.workspace.as_deref(), Some("oli/personal"));
        assert_eq!(a.app.as_deref(), Some("mf-stg"));

        assert!(Address::parse_app("a/b/c/d/e").is_err());
        assert!(Address::parse_app("").is_err());
    }

    #[test]
    fn parse_database_segments() {
        let a = Address::parse_database("mydb").unwrap();
        assert_eq!(a.app.as_deref(), Some("mydb"));
        assert!(a.project.is_none() && a.workspace.is_none());

        let a = Address::parse_database("wagtail/mydb").unwrap();
        assert_eq!(a.project.as_deref(), Some("wagtail"));
        assert_eq!(a.app.as_deref(), Some("mydb"));

        let a = Address::parse_database("rab/wagtail/wagtail/mydb").unwrap();
        assert_eq!(a.workspace.as_deref(), Some("rab/wagtail"));
        assert_eq!(a.project.as_deref(), Some("wagtail"));
        assert_eq!(a.app.as_deref(), Some("mydb"));

        assert!(Address::parse_database("a/b/c/d/e").is_err());
    }

    #[test]
    fn parse_project_segments() {
        let a = Address::parse_project("immutable-mf").unwrap();
        assert_eq!(a.project.as_deref(), Some("immutable-mf"));
        assert!(a.workspace.is_none());

        let a = Address::parse_project("personal/immutable-mf").unwrap();
        assert_eq!(a.workspace.as_deref(), Some("personal"));

        let a = Address::parse_project("oli/personal/immutable-mf").unwrap();
        assert_eq!(a.workspace.as_deref(), Some("oli/personal"));

        assert!(Address::parse_project("a/b/c/d").is_err());
    }

    #[test]
    fn parse_workspace_segments() {
        let a = Address::parse_workspace("personal").unwrap();
        assert_eq!(a.workspace.as_deref(), Some("personal"));
        let a = Address::parse_workspace("oli/personal").unwrap();
        assert_eq!(a.workspace.as_deref(), Some("oli/personal"));
        assert!(Address::parse_workspace("a/b/c").is_err());
    }

    #[test]
    fn ident_matching_rules() {
        let id = Uuid::parse_str("cbb7aefd-ec23-422c-8259-01be35dbce41").unwrap();
        assert_eq!(match_rank("immutable-mf", id, "immutable-mf"), Some(0));
        assert_eq!(match_rank("immutable-mf", id, "immut"), Some(1));
        assert_eq!(match_rank("immutable-mf", id, "cbb7aefd"), Some(0));
        assert_eq!(match_rank("immutable-mf", id, "other"), None);
        // fuzzy subsequence, like helix/vim
        assert_eq!(match_rank("wordpress", id, "wp"), Some(2));
        assert_eq!(match_rank("wordpress", id, "wrdprs"), Some(2));
        assert_eq!(match_rank("wordpress", id, "px"), None);
        // empty ident never matches
        assert_eq!(match_rank("wordpress", id, ""), None);
    }

    #[test]
    fn best_matches_prefers_stronger_rank() {
        let id = Uuid::parse_str("cbb7aefd-ec23-422c-8259-01be35dbce41").unwrap();
        let names = ["wordpress", "wp-config", "my-wp-blog"];
        // "wp" is a prefix of two names but fuzzy-only for none... all rank 1 or 2:
        let pool = best_matches("wp", &names, |n| n, |_| id);
        assert_eq!(pool, vec![&"wp-config"]);
        // exact beats everything
        let pool = best_matches("wordpress", &names, |n| n, |_| id);
        assert_eq!(pool, vec![&"wordpress"]);
        // fuzzy finds it when no prefix match exists
        let pool = best_matches("dprs", &names, |n| n, |_| id);
        assert_eq!(pool, vec![&"wordpress"]);
    }

    #[test]
    fn ambiguous_error_lists_full_addresses() {
        let err = ambiguous_error(
            "mf-stg",
            "apps",
            vec![
                "personal/immutable-mf/mf-stg".to_string(),
                "staging/immutable-mf/mf-stg".to_string(),
            ],
        );
        let msg = err.to_string();
        assert!(msg.contains("ambiguous address \"mf-stg\" matches 2 apps"));
        assert!(msg.contains("personal/immutable-mf/mf-stg"));
        assert!(msg.contains("staging/immutable-mf/mf-stg"));
    }
}
