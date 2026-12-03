use futures::StreamExt;
use uuid::Uuid;

use crate::api::client::Client;
use crate::config::Config;

pub struct LogsOptions {
    pub tail: i64,
    pub head: Option<i64>,
    pub since: Option<String>,
    pub watch: bool,
    pub pod: Option<String>,
    pub deployment: Option<String>,
    /// Emit NDJSON ({"pod","line"} per line) instead of pretty log lines
    pub json: bool,
    /// With --watch, stop after this long (e.g. 10s, 5m) instead of following forever
    pub duration: Option<String>,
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
    opts: LogsOptions,
) -> crate::error::Result<()> {
    let client = Client::new(config)?;
    let addr = crate::cli::address::Address::parse_app(address)?;
    let resolved = crate::cli::address::resolve_app(&client, config, &addr).await?;

    let deployments =
        crate::api::apps::list_deployments(&client, &resolved.project_id, &resolved.id).await?;
    let deployment = match &opts.deployment {
        Some(id) => {
            let id = Uuid::parse_str(id)
                .map_err(|_| crate::error::Error::Config(format!("invalid --deployment id \"{}\"", id)))?;
            deployments
                .iter()
                .find(|d| d.id == id)
                .ok_or_else(|| crate::error::Error::Config(format!("deployment {} not found", id)))?
        }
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
    let body = crate::api::apps::deploy_logs(client, &resolved.project_id, &resolved.id, &deployment_id).await?;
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
    for (pod, line) in selected {
        print_line(opts.json, pod, line);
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
    let body = crate::api::apps::deploy_logs(client, &resolved.project_id, &resolved.id, &deployment_id).await?;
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
        "/api/projects/{}/apps/{}/deployments/{}/logs/deploy/stream",
        resolved.project_id, resolved.id, deployment_id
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
}
