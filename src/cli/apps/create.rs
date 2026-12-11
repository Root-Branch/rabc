//! `rabc app create` — two modes:
//!
//! * human (default): an interactive form (`rabc app create [address]`)
//! * agent: `--json '<blob>'` / `--json @file` / `--json -` (stdin), fully
//!   non-interactive. The blob is the backend `CreateAppRequest` (kebab-case)
//!   plus an `address` field (`[workspace/]project/app-name`); the app name
//!   is taken from the address.

use clap::Args;
use uuid::Uuid;

use crate::api::client::Client;
use crate::cli::address::{resolve_project, resolve_workspace, Address};
use crate::cli::apps::lifecycle::ResourceTier;
use crate::cli::prompt::{choose, confirm, fail, prompt, prompt_required, warn};
use crate::config::Config;
use crate::error::Result;
use crate::models::{
    CreateAppRequest, GitSourceInput, PersistenceConfig, RegistryCredentials,
    ServiceType, WordPressStarter, WordPressVariant,
};

#[derive(Debug, Args)]
pub struct CreateArgs {
    /// `[workspace/]project` the new app is created in
    #[arg(add = clap_complete::engine::ArgValueCompleter::new(crate::cli::complete::complete_project_address))]
    pub project_address: Option<String>,
    /// Name of the new app
    pub name: Option<String>,
    /// JSON spec: inline, `@file`, or `-` for stdin (agent mode)
    #[arg(long)]
    pub json: Option<String>,
}

/// Agent-mode input: `project` + `name` plus the flattened backend request
/// body (the body's own `name` is ignored in favour of the top-level one).
#[derive(Debug, serde::Deserialize)]
struct JsonSpec {
    project: String,
    name: String,
    #[serde(flatten)]
    body: CreateAppRequest,
}

pub async fn run(args: CreateArgs, config: &Config) -> Result<()> {
    let client = Client::new(config)?;
    match &args.json {
        Some(src) => {
            let text = read_json_source(src)?;
            let spec: JsonSpec = serde_json::from_str(&text)
                .map_err(|e| fail(&format!("invalid --json spec: {}", e)))?;
            // validate locally before any network calls
            let mut body = spec.body;
            body.name = spec.name.clone();
            validate(&body)?;
            let (project_id, project_path) =
                resolve_target(&client, config, &spec.project, false).await?;
            create_and_print(&client, project_id, project_path, body).await
        }
        None => interactive(args.project_address, args.name, config, &client).await,
    }
}

fn read_json_source(src: &str) -> Result<String> {
    if src == "-" {
        use std::io::Read;
        let mut buf = String::new();
        std::io::stdin().read_to_string(&mut buf)?;
        Ok(buf)
    } else if let Some(path) = src.strip_prefix('@') {
        std::fs::read_to_string(path).map_err(|e| fail(&format!("cannot read {}: {}", path, e)))
    } else {
        Ok(src.to_string())
    }
}

/// Resolve a `[workspace/]project` address to (project_id, project_path),
/// creating missing workspace/project when `interactive`.
async fn resolve_target(
    client: &Client,
    config: &Config,
    address: &str,
    interactive: bool,
) -> Result<(Uuid, String)> {
    let addr = Address::parse_project(address)?;
    let project_name = addr.project.clone().ok_or_else(|| {
        fail(&format!(
            "invalid address \"{}\": expected [workspace/]project",
            address
        ))
    })?;

    let workspace_id = match &addr.workspace {
        Some(w) => match resolve_workspace(client, config, w).await {
            Ok(r) => r.id,
            Err(e) if e.to_string().contains("not found") => {
                if !interactive {
                    return Err(e);
                }
                if !confirm(&format!("Workspace \"{}\" does not exist. Create it?", w))? {
                    println!("cancelled");
                    return Err(fail("aborted"));
                }
                let short = w.rsplit('/').next().unwrap_or(w);
                crate::api::workspaces::create(client, short).await?.id
            }
            Err(e) => return Err(e),
        },
        None => {
            let cfg = config.workspace_id.clone().ok_or_else(|| {
                fail("no workspace given and none configured (use `rabc config set-workspace`)")
            })?;
            resolve_workspace(client, config, &cfg).await?.id
        }
    };

    match resolve_project(client, config, &addr).await {
        Ok(r) => Ok((r.id, r.path)),
        Err(e) if e.to_string().contains("not found") => {
            if !interactive {
                return Err(e);
            }
            if !confirm(&format!(
                "Project \"{}\" does not exist. Create it?",
                project_name
            ))? {
                println!("cancelled");
                return Err(fail("aborted"));
            }
            let p = crate::api::projects::create(client, &project_name, workspace_id).await?;
            let path = match &addr.workspace {
                Some(w) => format!("{}/{}", w, project_name),
                None => project_name.clone(),
            };
            Ok((p.id, path))
        }
        Err(e) => Err(e),
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

fn validate(body: &CreateAppRequest) -> Result<()> {
    if !valid_name(&body.name) {
        return Err(fail(
            "app name can only contain lowercase letters, numbers, and hyphens (max 100)",
        ));
    }
    if body.image.is_some() && body.git_source.is_some() {
        return Err(fail("provide either image or git-source, not both"));
    }
    match body.service_type {
        ServiceType::GenericApp => {
            if body.wordpress_variant.is_some()
                || body.wordpress_starter.is_some()
                || body.mysql_storage.is_some()
                || body.mysql_cpu_limit.is_some()
                || body.mysql_memory_limit.is_some()
                || body.wordpress_version.is_some()
                || body.wordpress_admin_user.is_some()
                || body.wordpress_admin_password.is_some()
            {
                return Err(fail(
                    "wordpress fields require service-type \"wordpress\"",
                ));
            }
            if body.image.is_none() && body.git_source.is_none() {
                return Err(fail("either image or git-source is required"));
            }
        }
        ServiceType::Wordpress => {
            let variant = body.wordpress_variant.as_ref().ok_or_else(|| {
                fail("wordpress-variant is required for wordpress apps (single|multi)")
            })?;
            if body.domain.trim().is_empty() {
                return Err(fail("wordpress apps require a domain"));
            }
            if body.runtime.is_present() {
                return Err(fail("custom runtime settings are not available for wordpress"));
            }
            let starter = body.wordpress_starter.is_some();
            if starter
                && (body.image.is_some()
                    || body.git_source.is_some()
                    || body.registry_credentials.is_some())
            {
                return Err(fail(
                    "wordpress-starter is a standalone source: do not set image, git-source or registry-credentials",
                ));
            }
            if matches!(variant, WordPressVariant::Multi) && starter {
                return Err(fail("wordpress-starter is not available for multi (MySQL only)"));
            }
            if body.image.is_none() && body.git_source.is_none() && !starter {
                return Err(fail(
                    "wordpress apps need a source: wordpress-starter, git-source or image",
                ));
            }
        }
    }
    Ok(())
}

async fn create_and_print(
    client: &Client,
    project_id: Uuid,
    project_path: String,
    body: CreateAppRequest,
) -> Result<()> {
    let app = crate::api::apps::create(client, &project_id, &body).await?;
    println!(
        "App \"{}\" created in {} ({}) — status: {}",
        app.name, project_path, app.id, app.status
    );
    if !app.domain.is_empty() {
        println!("domain: https://{}", app.domain);
    }
    Ok(())
}

fn empty_body(name: String, service_type: ServiceType) -> CreateAppRequest {
    CreateAppRequest {
        name,
        domain: String::new(),
        custom_domains: Vec::new(),
        port: 80,
        runtime: Default::default(),
        image: None,
        service_type,
        cpu_limit: "1".into(),
        memory_limit: "1Gi".into(),
        env_vars: Vec::new(),
        registry_credentials: None,
        persistence: None,
        git_source: None,
        wordpress_variant: None,
        wordpress_starter: None,
        mysql_storage: None,
        mysql_cpu_limit: None,
        mysql_memory_limit: None,
        wordpress_version: None,
        wordpress_admin_user: None,
        wordpress_admin_password: None,
        chart_version: "1.0.0".into(),
    }
}

async fn prompt_git_source() -> Result<GitSourceInput> {
    let repo_url = prompt_required("repo url")?;
    let branch = prompt("branch", Some("main"))?;
    let root = prompt("root directory", Some("/"))?;
    let auto_deploy = confirm("auto-deploy on push?")?;
    let mut build_vars = Vec::new();
    if confirm("set build vars (opens editor)?")? {
        build_vars = super::env::edit_env_vars(&[])?;
    }
    Ok(GitSourceInput {
        repo_url,
        branch: Some(branch).filter(|b| !b.is_empty()),
        root_directory: Some(root).filter(|r| !r.is_empty()),
        build_vars,
        installation_id: None,
        gitlab_connection_id: None,
        gitlab_project_id: None,
        bitbucket_connection_id: None,
        auto_deploy,
    })
}

async fn prompt_image_source(body: &mut CreateAppRequest) -> Result<()> {
    body.image = Some(prompt_required("image (e.g. nginx:latest)")?);
    if confirm("private registry credentials?")? {
        body.registry_credentials = Some(RegistryCredentials {
            server: prompt_required("registry server")?,
            username: prompt_required("username")?,
            password: prompt_required("password")?,
        });
    }
    Ok(())
}

async fn prompt_wordpress(body: &mut CreateAppRequest) -> Result<()> {
    let variant = choose("wordpress variant", &["single", "multi"], 0)?;
    let single = variant == 0;
    body.wordpress_variant = Some(if single {
        WordPressVariant::Single
    } else {
        WordPressVariant::Multi
    });

    let sources: &[&str] = if single {
        &["starter", "git repository", "docker image"]
    } else {
        &["git repository", "docker image"]
    };
    let source = sources[choose("source", sources, 0)?];

    let mut uses_mysql = true;
    match source {
        "starter" => {
            // single only (validated later); sqlite ⇔ starter.sqlite_plugin
            let db = choose("database", &["sqlite", "mysql"], 0)?;
            uses_mysql = db == 1;
            let mut starter = WordPressStarter {
                wordpress: prompt("wordpress version", Some("7.0"))?,
                php: prompt("php version", Some("8.3"))?,
                frankenphp: prompt("frankenphp version", Some("1.9"))?,
                wp_cli: prompt("wp-cli version", Some("2.12.0"))?,
                sqlite_plugin: None,
                php_extensions: Vec::new(),
                build_vars: Vec::new(),
            };
            if !uses_mysql {
                starter.sqlite_plugin = Some(prompt("sqlite plugin version", Some("3.1.3"))?);
            }
            let exts = prompt("php extensions (comma-separated, optional)", None)?;
            starter.php_extensions = exts
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            if confirm("starter build vars (opens editor)?")? {
                starter.build_vars = super::env::edit_env_vars(&[])?;
            }
            body.wordpress_starter = Some(starter);
        }
        "git repository" => {
            body.git_source = Some(prompt_git_source().await?);
        }
        _ => {
            prompt_image_source(body).await?;
        }
    }

    body.domain = prompt_required("domain (e.g. example.com)")?;
    body.port = prompt("port", Some("80"))?
        .parse()
        .map_err(|_| fail("invalid port"))?;
    body.wordpress_version = Some(prompt("wordpress version", Some("7.0"))?);
    body.wordpress_admin_user = Some(prompt("admin username", Some("admin"))?);
    let pw = prompt("admin password (blank = generated)", None)?;
    body.wordpress_admin_password = if pw.is_empty() { None } else { Some(pw) };

    if uses_mysql {
        body.mysql_storage = Some(prompt("mysql storage", Some("10Gi"))?);
    }
    Ok(())
}

async fn interactive(
    project: Option<String>,
    name: Option<String>,
    config: &Config,
    client: &Client,
) -> Result<()> {
    let project_addr = match project {
        Some(p) => p,
        None => prompt_required("project address ([workspace/]project)")?,
    };
    let name = match name {
        Some(n) => n,
        None => prompt_required("new app name")?,
    };
    let (project_id, project_path) = resolve_target(client, config, &project_addr, true).await?;

    let st = choose("service type", &["generic-app", "wordpress"], 0)?;
    let service_type = if st == 0 {
        ServiceType::GenericApp
    } else {
        ServiceType::Wordpress
    };
    let is_wp = matches!(service_type, ServiceType::Wordpress);
    let mut body = empty_body(name, service_type);

    match body.service_type {
        ServiceType::GenericApp => {
            let src = choose("source", &["docker image", "git repository"], 0)?;
            if src == 0 {
                prompt_image_source(&mut body).await?;
            } else {
                body.git_source = Some(prompt_git_source().await?);
            }
            body.domain = prompt("domain (optional)", None)?;
            body.port = prompt("port", Some("8080"))?
                .parse()
                .map_err(|_| fail("invalid port"))?;
        }
        ServiceType::Wordpress => {
            prompt_wordpress(&mut body).await?;
        }
    }

    if confirm("add persistent storage?")? {
        let default_mount = if is_wp {
            "/var/www/html/wp-content"
        } else {
            "/data"
        };
        let access = choose("access mode", &["ReadWriteOnce", "ReadWriteMany"], 0)?;
        body.persistence = Some(PersistenceConfig {
            size: prompt("size", Some("1Gi"))?,
            mount_path: prompt("mount path", Some(default_mount))?,
            access_mode: if access == 0 {
                "ReadWriteOnce".into()
            } else {
                "ReadWriteMany".into()
            },
        });
    }

    let tier = choose(
        "resource tier",
        &["micro (500m/512Mi)", "small (1/1Gi)", "medium (2/2Gi)", "large (4/4Gi)", "x-large (8/8Gi)"],
        1,
    )?;
    let tiers = [
        ResourceTier::Micro,
        ResourceTier::Small,
        ResourceTier::Medium,
        ResourceTier::Large,
        ResourceTier::XLarge,
    ];
    let (cpu, mem) = tiers[tier].cpu_memory();
    body.cpu_limit = cpu.into();
    body.memory_limit = mem.into();

    if confirm("edit env vars (opens editor)?")? {
        body.env_vars = super::env::edit_env_vars(&[])?;
    }

    validate(&body)?;

    println!("\nSummary:");
    println!("  app:        {}", body.name);
    println!("  project:    {}", project_path);
    println!("  type:       {:?}", body.service_type);
    if let Some(v) = &body.wordpress_variant {
        println!("  variant:    {:?}", v);
    }
    if let Some(i) = &body.image {
        println!("  image:      {}", i);
    }
    if let Some(g) = &body.git_source {
        println!("  git:        {} ({})", g.repo_url, g.branch.as_deref().unwrap_or("main"));
    }
    if body.wordpress_starter.is_some() {
        println!("  starter:    yes");
    }
    println!("  domain:     {}", if body.domain.is_empty() { "-" } else { &body.domain });
    println!("  port:       {}", body.port);
    if let Some(p) = &body.persistence {
        println!("  storage:    {} at {} ({})", p.size, p.mount_path, p.access_mode);
    }
    println!("  tier:       {}/{}  ({} env vars)", body.cpu_limit, body.memory_limit, body.env_vars.len());

    warn(&format!(
        "Create app \"{}\" in project \"{}\"? This will incur charges.",
        body.name, project_path
    ));
    if !confirm("Continue")? {
        println!("cancelled");
        return Ok(());
    }

    create_and_print(client, project_id, project_path, body).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::RuntimePatch;

    fn body(service_type: ServiceType) -> CreateAppRequest {
        empty_body("my-app".into(), service_type)
    }

    #[test]
    fn name_validation() {
        assert!(valid_name("my-app"));
        assert!(valid_name("a1-"));
        assert!(!valid_name("MyApp"));
        assert!(!valid_name("my_app"));
        assert!(!valid_name(""));
    }

    #[test]
    fn generic_requires_image_or_git() {
        let mut b = body(ServiceType::GenericApp);
        assert!(validate(&b).is_err());
        b.image = Some("nginx:latest".into());
        assert!(validate(&b).is_ok());
        b.git_source = Some(GitSourceInput {
            repo_url: "https://example.com/r.git".into(),
            branch: None,
            root_directory: None,
            build_vars: vec![],
            installation_id: None,
            gitlab_connection_id: None,
            gitlab_project_id: None,
            bitbucket_connection_id: None,
            auto_deploy: false,
        });
        assert!(validate(&b).is_err()); // both
    }

    #[test]
    fn wordpress_needs_variant_and_domain() {
        let mut b = body(ServiceType::Wordpress);
        b.image = Some("x".into());
        assert!(validate(&b).is_err()); // no variant
        b.wordpress_variant = Some(WordPressVariant::Single);
        assert!(validate(&b).is_err()); // no domain
        b.domain = "example.com".into();
        assert!(validate(&b).is_ok());
        b.runtime = RuntimePatch { command: Some(vec!["x".into()]), ..Default::default() };
        assert!(validate(&b).is_err()); // runtime not allowed
    }

    #[test]
    fn wordpress_starter_is_standalone_and_single_only() {
        let mut b = body(ServiceType::Wordpress);
        b.domain = "example.com".into();
        b.wordpress_variant = Some(WordPressVariant::Multi);
        b.wordpress_starter = Some(WordPressStarter {
            wordpress: "7.0".into(),
            php: "8.3".into(),
            frankenphp: "1.9".into(),
            wp_cli: "2.12.0".into(),
            sqlite_plugin: Some("3.1.3".into()),
            php_extensions: vec![],
            build_vars: vec![],
        });
        assert!(validate(&b).is_err()); // starter with multi
        b.wordpress_variant = Some(WordPressVariant::Single);
        assert!(validate(&b).is_ok());
        b.image = Some("x".into());
        assert!(validate(&b).is_err()); // starter + image
    }

    #[test]
    fn wordpress_fields_rejected_for_generic() {
        let mut b = body(ServiceType::GenericApp);
        b.image = Some("nginx".into());
        b.wordpress_variant = Some(WordPressVariant::Single);
        assert!(validate(&b).is_err());
    }

    #[test]
    fn json_spec_parses_with_address() {
        let text = r#"{
            "project": "rab/wagtail",
            "name": "myapp",
            "service_type": "generic-app",
            "image": "nginx:latest",
            "cpu_limit": "1",
            "memory_limit": "1Gi",
            "env_vars": [{"key": "FOO", "value": "bar"}]
        }"#;
        let spec: JsonSpec = serde_json::from_str(text).unwrap();
        assert_eq!(spec.project, "rab/wagtail");
        assert_eq!(spec.name, "myapp");
        assert_eq!(spec.body.image.as_deref(), Some("nginx:latest"));
        assert_eq!(spec.body.env_vars[0].key, "FOO");
    }
}
