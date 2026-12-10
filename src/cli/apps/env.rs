//! `rabc app <address> env` — open the app's env vars in the local editor
//! (`$VISUAL`/`$EDITOR`, `vi` fallback). On save, if anything changed the vars
//! are PUT to the backend; if nothing changed, nothing happens.

use std::collections::BTreeMap;

use crate::cli::address::{resolve_app, Address};
use crate::config::Config;
use crate::error::Error;
use crate::models::EnvVar;

pub async fn run(
    config: &Config,
    address: &str,
    sets: &[String],
    dels: &[String],
) -> crate::error::Result<()> {
    let client = crate::api::client::Client::new(config)?;
    let addr = Address::parse_app(address)?;
    let resolved = resolve_app(&client, config, &addr).await?;
    let current = crate::api::apps::get_env(&client, &resolved.project_id, &resolved.id).await?;

    // `--set KEY=VALUE` / `--del KEY` (both repeatable): apply directly,
    // without opening the editor. Deletions first; a `--set` of the same key
    // wins over a `--del`.
    if !sets.is_empty() || !dels.is_empty() {
        let mut map = normalize(&current);
        for key in dels {
            if key.is_empty() {
                return Err(Error::Config("--del has an empty key".to_string()));
            }
            map.remove(key);
        }
        for set in sets {
            let (key, value) = set.split_once('=').ok_or_else(|| {
                Error::Config(format!("--set expects KEY=VALUE, got `{}`", set))
            })?;
            if key.is_empty() {
                return Err(Error::Config(format!("--set has an empty key: `{}`", set)));
            }
            map.insert(key.to_string(), value.to_string());
        }
        let updated: Vec<EnvVar> = map
            .into_iter()
            .map(|(key, value)| EnvVar { key, value })
            .collect();
        if normalize(&updated) == normalize(&current) {
            println!("no changes");
            return Ok(());
        }
        let saved = crate::api::apps::update_env(&client, &resolved.project_id, &resolved.id, &updated).await?;
        println!("updated {} env var(s) for {}", saved.len(), resolved.path);
        return Ok(());
    }

    let updated = edit_env_vars(&current)?;

    if normalize(&updated) == normalize(&current) {
        println!("no changes");
        return Ok(());
    }

    let saved = crate::api::apps::update_env(&client, &resolved.project_id, &resolved.id, &updated).await?;
    println!("updated {} env var(s) for {}", saved.len(), resolved.path);
    Ok(())
}

/// Open `initial` env vars in the local editor and return the edited set.
/// Shared by `app <address> env` and the `app create` form.
pub(crate) fn edit_env_vars(initial: &[EnvVar]) -> crate::error::Result<Vec<EnvVar>> {
    let temp = tempfile::tempdir().map_err(|e| Error::Config(format!("io error: {}", e)))?;
    let file = temp.path().join("env");
    std::fs::write(&file, render(initial)).map_err(|e| Error::Config(format!("io error: {}", e)))?;

    let status = super::browse::spawn_editor(&file)?;
    if !status.success() {
        return Err(Error::Config("editor exited with an error".to_string()));
    }
    let text =
        std::fs::read_to_string(&file).map_err(|e| Error::Config(format!("io error: {}", e)))?;
    parse(&text)
}

/// Render env vars as `KEY=value` lines (sorted), with a comment header.
pub(crate) fn render(vars: &[EnvVar]) -> String {
    let map = normalize(vars);
    let mut out = String::from("# env vars — edit, save and quit to apply; one KEY=value per line\n");
    for (k, v) in &map {
        out.push_str(&format!("{}={}\n", k, v));
    }
    out
}

/// Parse `KEY=value` lines; blank lines and `#` comments are ignored.
pub(crate) fn parse(text: &str) -> crate::error::Result<Vec<EnvVar>> {
    let mut vars = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line.split_once('=').ok_or_else(|| {
            Error::Config(format!("line {}: expected KEY=value, got `{}`", i + 1, line))
        })?;
        if key.is_empty() {
            return Err(Error::Config(format!("line {}: empty key", i + 1)));
        }
        vars.push(EnvVar {
            key: key.to_string(),
            value: value.to_string(),
        });
    }
    Ok(vars)
}

fn normalize(vars: &[EnvVar]) -> BTreeMap<String, String> {
    vars.iter().map(|v| (v.key.clone(), v.value.clone())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_parse_roundtrip() {
        let vars = vec![
            EnvVar { key: "B".into(), value: "2".into() },
            EnvVar { key: "A".into(), value: "x=y".into() },
        ];
        let text = render(&vars);
        assert!(text.contains("A=x=y"));
        assert_eq!(normalize(&parse(&text).unwrap()), normalize(&vars));
    }

    #[test]
    fn parse_skips_comments_and_blanks() {
        let vars = parse("# comment\n\nFOO=bar\n").unwrap();
        assert_eq!(vars.len(), 1);
        assert_eq!(vars[0].key, "FOO");
        assert_eq!(vars[0].value, "bar");
    }

    #[test]
    fn parse_rejects_malformed() {
        assert!(parse("NOEQUALS\n").is_err());
        assert!(parse("=value\n").is_err());
    }
}
