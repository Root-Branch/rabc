use futures::StreamExt;
use uuid::Uuid;

use crate::api::client::Client;
use crate::config::Config;

/// Which log stream: build logs or runtime (live pod) logs.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LogKind {
    Build,
    Runtime,
}

impl LogKind {
    fn path(&self) -> &'static str {
        match self {
            LogKind::Build => "build",
            // runtime logs are served by the deploy log stream of the active deployment
            LogKind::Runtime => "deploy",
        }
    }

    fn name(&self) -> &'static str {
        match self {
            LogKind::Build => "build",
            LogKind::Runtime => "runtime",
        }
    }
}

pub struct LogsOptions {
    pub tail: i64,
    pub head: Option<i64>,
    pub since: Option<String>,
    pub watch: bool,
    pub pod: Option<String>,
    /// Emit NDJSON ({"pod","line"} per line) instead of pretty log lines
    pub json: bool,
    /// With --watch, stop after this long (e.g. 10s, 5m) instead of following forever
    pub duration: Option<String>,
    /// Filled in by run_logs from the log spec
    pub kind: LogKind,
}

/// Parse a logs spec: `[run|build][~N]` — e.g. `run~2` = runtime logs of the
/// 3rd-newest deployment, `build` = build logs of the latest. No spec =
/// runtime logs of the active deployment.
pub fn parse_log_spec(spec: Option<&str>) -> crate::error::Result<(LogKind, Option<String>)> {
    let Some(spec) = spec else {
        return Ok((LogKind::Runtime, None));
    };
    let (kind_part, recency) = match spec.split_once('~') {
        Some((k, r)) => (k, Some(r)),
        None => (spec, None),
    };
    let kind = match kind_part {
        "" | "run" | "runtime" => LogKind::Runtime,
        "build" => LogKind::Build,
        other => {
            return Err(crate::error::Error::Config(format!(
                "invalid log spec \"{}\" (expected run[~N] or build[~N])",
                other
            )))
        }
    };
    if let Some(r) = recency {
        if r.is_empty() || !r.chars().all(|c| c.is_ascii_digit()) {
            return Err(crate::error::Error::Config(format!(
                "invalid log spec \"{}\": expected a number after '~'",
                spec
            )));
        }
    }
    Ok((kind, recency.map(|r| r.to_string())))
}

/// Resolve a deployment spec against the app's deployments: `N` (recency,
/// newest first, `0` = latest) or a full UUID / unique id prefix.
pub fn resolve_deployment_spec<'a>(
    deployments: &'a [crate::models::DeploymentResponse],
    spec: &str,
    app_path: &str,
) -> crate::error::Result<&'a crate::models::DeploymentResponse> {
    let mut rows: Vec<_> = deployments.iter().collect();
    rows.sort_by_key(|d| d.started_at);
    rows.reverse(); // newest first

    // A numeric spec is always a recency index.
    if let Ok(idx) = spec.parse::<usize>() {
        return rows.get(idx).copied().ok_or_else(|| {
            crate::error::Error::Config(format!(
                "app \"{}\" only has {} deployment(s); \"~{}\" is out of range",
                app_path,
                rows.len(),
                idx
            ))
        });
    }
    let matches: Vec<_> = rows
        .iter()
        .filter(|d| d.id.to_string().starts_with(spec))
        .collect();
    match matches.len() {
        1 => Ok(matches[0]),
        0 => Err(crate::error::Error::Config(format!(
            "deployment \"{}\" not found for app \"{}\"",
            spec, app_path
        ))),
        _ => Err(crate::error::Error::Config(format!(
            "ambiguous deployment id \"{}\"",
            spec
        ))),
    }
}

/// Parse a duration like "30s", "5m", "1h", "2d" into seconds.
fn parse_since(s: &str) -> crate::error::Result<i64> {
    let (num, unit) = s
        .find(|c: char| !c.is_ascii_digit())
        .map(|i| (&s[..i], &s[i..]))
        .unwrap_or((s, ""));
    let n: i64 = num
        .parse()
        .map_err(|_| crate::error::Error::Config(format!("invalid --since \"{}\"", s)))?;
    let mult = match unit {
        "s" | "" => 1,
        "m" => 60,
        "h" => 3600,
        "d" => 86400,
        _ => return Err(crate::error::Error::Config(format!("invalid --since unit in \"{}\"", s))),
    };
    Ok(n * mult)
}

/// Extract the RFC3339 timestamp prefix from a log line (backend enables
/// timestamps), if present.
fn line_ts(line: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    line.split_whitespace()
        .next()
        .and_then(|s| s.parse::<chrono::DateTime<chrono::Utc>>().ok())
}

fn print_line(json: bool, pod: &str, line: &str) {
    if json {
        println!(
            "{}",
            serde_json::json!({ "pod": pod, "line": line })
        );
    } else {
        // Pretty: the line itself already carries the RFC3339 timestamp.
        println!("{}", line);
    }
}

pub async fn run_logs(
    config: &Config,
    address: &str,
    spec: Option<String>,
    mut opts: LogsOptions,
) -> crate::error::Result<()> {
    let client = Client::new(config)?;
    let addr = crate::cli::address::Address::parse_app(address)?;
    let resolved = crate::cli::address::resolve_app(&client, config, &addr).await?;

    let (kind, recency) = parse_log_spec(spec.as_deref())?;
    opts.kind = kind;

    let deployments =
        crate::api::apps::list_deployments(&client, &resolved.project_id, &resolved.id).await?;
    let deployment = match &recency {
        Some(spec) => resolve_deployment_spec(&deployments, spec, &resolved.path)?,
        None => deployments
            .iter()
            .find(|d| d.deploy_status == "active")
            .or_else(|| deployments.iter().max_by_key(|d| d.started_at))
            .ok_or_else(|| {
                crate::error::Error::Config(format!("app {} has no deployments", resolved.path))
            })?,
    };
    let deployment_id = deployment.id;

    if opts.watch {
        watch_logs(&client, &resolved, deployment_id, &opts).await
    } else {
        snapshot_logs(&client, &resolved, deployment_id, &opts).await
    }
}

async fn snapshot_logs(
    client: &Client,
    resolved: &crate::cli::address::ResolvedApp,
    deployment_id: Uuid,
    opts: &LogsOptions,
) -> crate::error::Result<()> {
    let body = crate::api::apps::deployment_logs(client, &resolved.project_id, &resolved.id, &deployment_id, opts.kind.path()).await?;
    let since_ts = opts
        .since
        .as_deref()
        .map(parse_since)
        .transpose()?
        .map(|secs| chrono::Utc::now() - chrono::Duration::seconds(secs));

    let mut lines: Vec<(String, String)> = Vec::new();
    if let Some(map) = body.as_object() {
        for (pod, text) in map {
            if let Some(p) = &opts.pod {
                if pod != p {
                    continue;
                }
            }
            for line in text.as_str().unwrap_or_default().lines() {
                if let Some(since) = since_ts {
                    if let Some(ts) = line_ts(line) {
                        if ts < since {
                            continue;
                        }
                    }
                }
                lines.push((pod.clone(), line.to_string()));
            }
        }
    }
    // Timestamps sort chronologically.
    lines.sort_by(|a, b| a.1.cmp(&b.1));

    let tail = opts.tail.max(0) as usize;
    let start = if opts.head.is_some() {
        0
    } else {
        lines.len().saturating_sub(tail)
    };
    let mut selected: Vec<&(String, String)> = lines[start..].iter().collect();
    if let Some(head) = opts.head {
        selected.truncate(head.max(0) as usize);
    }
    let empty = selected.is_empty();
    for (pod, line) in selected {
        print_line(opts.json, pod, line);
    }
    if empty {
        eprintln!(
            "no {} logs for deployment {} of {} (it may have been skipped, or the logs were cleaned up)",
            opts.kind.name(),
            &deployment_id.to_string()[..8],
            resolved.path
        );
    }
    Ok(())
}

async fn watch_logs(
    client: &Client,
    resolved: &crate::cli::address::ResolvedApp,
    deployment_id: Uuid,
    opts: &LogsOptions,
) -> crate::error::Result<()> {
    // Print the snapshot tail first (respecting --tail/--since/--head), then
    // stream and skip any line at or before the newest printed timestamp so
    // nothing is shown twice.
    let mut last_ts: Option<chrono::DateTime<chrono::Utc>> = None;
    let body = crate::api::apps::deployment_logs(client, &resolved.project_id, &resolved.id, &deployment_id, opts.kind.path()).await?;
    let since_ts = opts
        .since
        .as_deref()
        .map(parse_since)
        .transpose()?
        .map(|secs| chrono::Utc::now() - chrono::Duration::seconds(secs));
    let mut lines: Vec<(String, String)> = Vec::new();
    if let Some(map) = body.as_object() {
        for (pod, text) in map {
            if let Some(p) = &opts.pod {
                if pod != p {
                    continue;
                }
            }
            for line in text.as_str().unwrap_or_default().lines() {
                if let Some(since) = since_ts {
                    if let Some(ts) = line_ts(line) {
                        if ts < since {
                            continue;
                        }
                    }
                }
                lines.push((pod.clone(), line.to_string()));
            }
        }
    }
    lines.sort_by(|a, b| a.1.cmp(&b.1));
    let tail = opts.tail.max(0) as usize;
    let start = if opts.head.is_some() { 0 } else { lines.len().saturating_sub(tail) };
    let mut selected: Vec<&(String, String)> = lines[start..].iter().collect();
    if let Some(head) = opts.head {
        selected.truncate(head.max(0) as usize);
    }
    for (pod, line) in &selected {
        print_line(opts.json, pod, line);
        if let Some(ts) = line_ts(line) {
            if last_ts.is_none_or(|t| ts > t) {
                last_ts = Some(ts);
            }
        }
    }

    let path = format!(
        "/api/projects/{}/apps/{}/deployments/{}/logs/{}/stream",
        resolved.project_id, resolved.id, deployment_id, opts.kind.path()
    );
    let mut stream = client.sse_stream(&path).await?;

    let deadline = opts
        .duration
        .as_deref()
        .map(parse_since)
        .transpose()?
        .map(|secs| std::time::Instant::now() + std::time::Duration::from_secs(secs.max(0) as u64));

    let mut buf = String::new();
    let mut current_event = String::new();
    loop {
        if let Some(dl) = deadline {
            if std::time::Instant::now() >= dl {
                return Ok(());
            }
        }
        let next = match deadline {
            Some(dl) => match tokio::time::timeout_at(
                tokio::time::Instant::from_std(dl),
                stream.next(),
            )
            .await
            {
                Ok(v) => v,
                Err(_) => return Ok(()), // duration elapsed
            },
            None => stream.next().await,
        };
        let Some(chunk) = next else { break };
        buf.push_str(&chunk?);
        // SSE events are separated by a blank line.
        while let Some(pos) = buf.find("\n\n") {
            let raw = buf[..pos].to_string();
            buf.drain(..pos + 2);
            let mut data = String::new();
            for line in raw.lines() {
                if let Some(ev) = line.strip_prefix("event:") {
                    current_event = ev.trim().to_string();
                } else if let Some(d) = line.strip_prefix("data:") {
                    data.push_str(d.trim_start());
                }
            }
            if data.is_empty() {
                current_event.clear();
                continue;
            }
            match current_event.as_str() {
                "log" | "" => {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&data) {
                        let pod = v["pod"].as_str().unwrap_or("");
                        let line = v["line"].as_str().unwrap_or("");
                        if let Some(p) = &opts.pod {
                            if pod != p {
                                continue;
                            }
                        }
                        // Skip lines already covered by the snapshot.
                        if let (Some(last), Some(ts)) = (last_ts, line_ts(line)) {
                            if ts <= last {
                                continue;
                            }
                        }
                        print_line(opts.json, pod, line);
                    } else {
                        print_line(opts.json, "", &data);
                    }
                }
                "log_error" => {
                    eprintln!("log_error: {}", data);
                }
                "done" => return Ok(()),
                _ => {}
            }
            current_event.clear();
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn since_parsing() {
        assert_eq!(parse_since("30s").unwrap(), 30);
        assert_eq!(parse_since("5m").unwrap(), 300);
        assert_eq!(parse_since("1h").unwrap(), 3600);
        assert_eq!(parse_since("2d").unwrap(), 172800);
        assert_eq!(parse_since("90").unwrap(), 90);
        assert!(parse_since("5w").is_err());
        assert!(parse_since("abc").is_err());
    }

    #[test]
    fn line_timestamp_extraction() {
        let line = "2026-12-03T16:40:29.005525Z INFO hello";
        assert!(line_ts(line).is_some());
        assert!(line_ts("no timestamp here").is_none());
    }

    fn dep(id: &str, started: Option<&str>) -> crate::models::DeploymentResponse {
        crate::models::DeploymentResponse {
            id: uuid::Uuid::parse_str(id).unwrap(),
            component_id: uuid::Uuid::nil(),
            trigger_type: "git_push".into(),
            build_job_name: None,
            build_status: "succeeded".into(),
            image: "img".into(),
            deploy_status: "succeeded".into(),
            commit_sha: None,
            branch: None,
            started_at: started
                .map(|s| chrono::DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&chrono::Utc)),
            build_finished_at: None,
            deploy_finished_at: None,
        }
    }

    #[test]
    fn deployment_recency_refs() {
        let ds = vec![
            dep("11111111-1111-1111-1111-111111111111", Some("2026-12-01T10:00:00Z")),
            dep("22222222-2222-2222-2222-222222222222", Some("2026-12-03T10:00:00Z")),
            dep("33333333-3333-3333-3333-333333333333", Some("2026-12-02T10:00:00Z")),
        ];
        // "0" = newest; "1" = second newest, etc.
        assert_eq!(resolve_deployment_spec(&ds, "0", "app").unwrap().id.to_string(), "22222222-2222-2222-2222-222222222222");
        assert_eq!(resolve_deployment_spec(&ds, "1", "app").unwrap().id.to_string(), "33333333-3333-3333-3333-333333333333");
        assert_eq!(resolve_deployment_spec(&ds, "2", "app").unwrap().id.to_string(), "11111111-1111-1111-1111-111111111111");
        let err = resolve_deployment_spec(&ds, "3", "myapp").unwrap_err().to_string();
        assert!(err.contains("only has 3 deployment"), "unexpected error: {}", err);
        // Non-numeric specs match deployment id prefixes
        assert_eq!(resolve_deployment_spec(&ds, "33333333-3", "app").unwrap().id.to_string(), "33333333-3333-3333-3333-333333333333");
        assert!(resolve_deployment_spec(&ds, "9999-", "app").is_err());
    }

    #[test]
    fn log_spec_parsing() {
        assert_eq!(parse_log_spec(None).unwrap(), (LogKind::Runtime, None));
        assert_eq!(parse_log_spec(Some("run")).unwrap(), (LogKind::Runtime, None));
        assert_eq!(parse_log_spec(Some("run~2")).unwrap(), (LogKind::Runtime, Some("2".to_string())));
        assert_eq!(parse_log_spec(Some("~1")).unwrap(), (LogKind::Runtime, Some("1".to_string())));
        assert_eq!(parse_log_spec(Some("build")).unwrap(), (LogKind::Build, None));
        assert_eq!(parse_log_spec(Some("build~1")).unwrap(), (LogKind::Build, Some("1".to_string())));
        assert!(parse_log_spec(Some("deploy")).is_err());
        assert!(parse_log_spec(Some("build~")).is_err());
        assert!(parse_log_spec(Some("build~x")).is_err());
    }
}
