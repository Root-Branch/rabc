use futures::StreamExt;

use crate::api::client::Client;

/// Stream metrics from an SSE endpoint (`/metrics` on apps and databases).
/// Without `watch`, prints a single sample and exits; with `watch`, keeps
/// printing a row every time the backend emits one (every ~10s).
pub async fn run(
    client: &Client,
    path: &str,
    label: &str,
    watch: bool,
) -> crate::error::Result<()> {
    let mut stream = client.sse_stream(path).await?;

    println!("{}", label);
    println!("{:<20} {:>16} {:>18} {:>24}", "TIME", "CPU", "MEMORY", "STORAGE");

    let mut buf = String::new();
    while let Some(chunk) = stream.next().await {
        buf.push_str(&chunk?);
        // SSE events are separated by a blank line.
        while let Some(pos) = buf.find("\n\n") {
            let raw = buf[..pos].to_string();
            buf.drain(..pos + 2);
            let mut data = String::new();
            for line in raw.lines() {
                if let Some(d) = line.strip_prefix("data:") {
                    data.push_str(d.trim_start());
                }
            }
            if data.is_empty() {
                continue;
            }
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&data) {
                print_sample(&v);
            } else {
                eprintln!("metrics: unparseable event: {}", data);
            }
            if !watch {
                return Ok(());
            }
        }
    }
    Ok(())
}

fn print_sample(v: &serde_json::Value) {
    let now = chrono::Utc::now().format("%H:%M:%S").to_string();
    let cpu_mc = v["cpu_millicores"].as_f64().unwrap_or(0.0);
    let cpu_pct = v["cpu_usage"].as_f64().unwrap_or(0.0);
    let mem = v["memory_bytes"].as_i64().unwrap_or(0);
    let mem_pct = v["memory_usage"].as_f64().unwrap_or(0.0);
    let storage = match (
        v["storage_used_bytes"].as_i64(),
        v["storage_capacity_bytes"].as_i64(),
    ) {
        (Some(used), Some(cap)) if cap > 0 => format!(
            "{} / {} ({:.1}%)",
            fmt_bytes(used),
            fmt_bytes(cap),
            v["storage_usage"].as_f64().unwrap_or(0.0)
        ),
        _ => "-".to_string(),
    };
    println!(
        "{:<20} {:>16} {:>18} {:>24}",
        now,
        format!("{:.0}m ({:.1}%)", cpu_mc, cpu_pct),
        format!("{} ({:.1}%)", fmt_bytes(mem), mem_pct),
        storage
    );
}

fn fmt_bytes(b: i64) -> String {
    const UNITS: [&str; 6] = ["B", "Ki", "Mi", "Gi", "Ti", "Pi"];
    let mut v = b as f64;
    let mut u = 0;
    while v >= 1024.0 && u < UNITS.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{}B", b)
    } else {
        format!("{:.1}{}", v, UNITS[u])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_formatting() {
        assert_eq!(fmt_bytes(512), "512B");
        assert_eq!(fmt_bytes(2048), "2.0Ki");
        assert_eq!(fmt_bytes(5 * 1024 * 1024), "5.0Mi");
        assert_eq!(fmt_bytes(10 * 1024 * 1024 * 1024), "10.0Gi");
    }
}
