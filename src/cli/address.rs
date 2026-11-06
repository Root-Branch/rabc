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
fn escape_segment(name: &str) -> String {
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

fn ident_matches(name: &str, id: Uuid, ident: &str) -> bool {
    if !ident.is_empty() && ident.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        id.to_string().starts_with(ident)
    } else {
        name == ident || name.starts_with(ident)
    }
}

/// Prefer an exact name match; otherwise a single prefix match wins.
fn choose<'a, T>(ident: &str, matches: Vec<&'a T>, name_of: impl Fn(&T) -> &str) -> Vec<&'a T> {
    let exact: Vec<&T> = matches
        .iter()
        .copied()
        .filter(|m| name_of(m) == ident)
        .collect();
    if exact.len() == 1 {
        exact
    } else {
        matches
    }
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

fn ws_path(ws: &WorkspaceResponse) -> String {
    format!("{}/{}", escape_segment(&ws.owner_username), escape_segment(&ws.name))
}

async fn resolve_workspace_ident(
    client: &Client,
    ident: &str,
    original: &str,
) -> Result<ResolvedWorkspace, Error> {
    let workspaces = crate::api::workspaces::list(client).await?;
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
    let matches: Vec<&WorkspaceResponse> = workspaces
        .iter()
        .filter(|ws| ident_matches(&ws.name, ws.id, ident))
        .collect();
    let pool = choose(ident, matches, |ws| ws.name.as_str());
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
async fn workspace_scope(
    client: &Client,
    config: &Config,
    ws_ident: Option<&str>,
) -> Result<Option<Vec<ResolvedWorkspace>>, Error> {
    match ws_ident {
        Some(ident) => Ok(Some(vec![resolve_workspace_ident(client, ident, ident).await?])),
        None => match &config.workspace_id {
            Some(cfg) => Ok(Some(vec![resolve_workspace_ident(client, cfg, cfg).await?])),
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

async fn ws_display_map(client: &Client) -> Result<HashMap<Uuid, String>, Error> {
    let workspaces = crate::api::workspaces::list(client).await?;
    Ok(workspaces
        .iter()
        .map(|ws| (ws.id, ws_path(ws)))
        .collect())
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
    let scope = workspace_scope(client, config, addr.workspace.as_deref()).await?;
    let ws_by_id = ws_display_map(client).await?;
    let projects = crate::api::projects::list(client).await?;
    let matches: Vec<&ProjectResponse> = projects
        .iter()
        .filter(|p| project_in_scope(p, &scope))
        .filter(|p| ident_matches(&p.name, p.id, &ident))
        .collect();
    let pool = choose(&ident, matches, |p| p.name.as_str());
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
    let scope = workspace_scope(client, config, addr.workspace.as_deref()).await?;
    let ws_by_id = ws_display_map(client).await?;
    let projects = crate::api::projects::list(client).await?;

    let pick = |ident: &str| -> Result<Vec<(Uuid, String)>, Error> {
        let matches: Vec<&ProjectResponse> = projects
            .iter()
            .filter(|p| project_in_scope(p, &scope))
            .filter(|p| ident_matches(&p.name, p.id, ident))
            .collect();
        let pool = choose(ident, matches, |p| p.name.as_str());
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
                let matches: Vec<&ProjectResponse> = projects
                    .iter()
                    .filter(|p| project_in_scope(p, &scope))
                    .filter(|p| ident_matches(&p.name, p.id, cfg))
                    .collect();
                let pool = choose(cfg, matches, |p| p.name.as_str());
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

    let mut matches: Vec<(Uuid, String, Uuid, String)> = Vec::new();
    for (p_id, p_path) in &project_pool {
        let apps = crate::api::apps::list(client, p_id).await?;
        for a in apps
            .iter()
            .filter(|a| ident_matches(&a.name, a.id, &app_ident))
        {
            matches.push((*p_id, p_path.clone(), a.id, a.name.clone()));
        }
    }
    let refs: Vec<&(Uuid, String, Uuid, String)> = matches.iter().collect();
    let pool = choose(&app_ident, refs, |(_, _, _, name)| name.as_str());
    let pool: Vec<(Uuid, String, Uuid, String)> = pool.into_iter().map(|t| t.clone()).collect();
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

    let mut matches: Vec<(Uuid, String, Uuid, String)> = Vec::new();
    for (p_id, p_path) in &project_pool {
        let buckets = crate::api::buckets::list(client, p_id).await?;
        for b in buckets
            .iter()
            .filter(|b| ident_matches(&b.name, b.id, &bucket_ident))
        {
            matches.push((*p_id, p_path.clone(), b.id, b.name.clone()));
        }
    }
    let refs: Vec<&(Uuid, String, Uuid, String)> = matches.iter().collect();
    let pool = choose(&bucket_ident, refs, |(_, _, _, name)| name.as_str());
    let pool: Vec<(Uuid, String, Uuid, String)> = pool.into_iter().map(|t| t.clone()).collect();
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
        assert!(ident_matches("immutable-mf", id, "immutable-mf"));
        assert!(ident_matches("immutable-mf", id, "immut"));
        assert!(ident_matches("immutable-mf", id, "cbb7aefd"));
        assert!(!ident_matches("immutable-mf", id, "other"));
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
