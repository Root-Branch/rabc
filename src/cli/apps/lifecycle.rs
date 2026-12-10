use std::io::{self, Write};

use crate::api::apps;
use crate::api::client::Client;
use crate::cli::address::{Address, resolve_app};
use crate::config::Config;

fn confirm(prompt: &str) -> crate::error::Result<bool> {
    print!("{}", prompt);
    io::stdout().flush().ok();
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    Ok(matches!(
        input.trim().to_lowercase().as_str(),
        "y" | "yes"
    ))
}

pub async fn start(config: &Config, address: &str) -> crate::error::Result<()> {
    let client = Client::new(config)?;
    let addr = Address::parse_app(address)?;
    let resolved = resolve_app(&client, config, &addr).await?;

    let message = apps::start(&client, &resolved.project_id, &resolved.id).await?;
    println!("{}: {}", resolved.path, message);
    Ok(())
}

pub async fn redeploy(config: &Config, address: &str) -> crate::error::Result<()> {
    let client = Client::new(config)?;
    let addr = Address::parse_app(address)?;
    let resolved = resolve_app(&client, config, &addr).await?;

    let message = apps::redeploy(&client, &resolved.project_id, &resolved.id).await?;
    println!("{}: {}", resolved.path, message);
    Ok(())
}

/// Delete an app, with the same two-step confirmation as `workspace delete`:
/// a yellow warning listing what the app contains, then a red final confirm.
pub async fn delete(config: &Config, address: &str) -> crate::error::Result<()> {
    let client = Client::new(config)?;
    let addr = Address::parse_app(address)?;
    let resolved = resolve_app(&client, config, &addr).await?;
    let app = apps::get(&client, &resolved.project_id, &resolved.id).await?;
    let deployments =
        apps::list_deployments(&client, &resolved.project_id, &resolved.id).await?;

    // Warn about what will be lost.
    println!(
        "\x1b[33mWarning: deleting {} ({}) — status {}, {} replica(s), domain {}\x1b[0m",
        resolved.path, app.id, app.status, app.replicas, app.domain
    );
    if !deployments.is_empty() {
        println!(
            "\x1b[33m  it has {} deployment(s):\x1b[0m",
            deployments.len()
        );
        for d in &deployments {
            println!(
                "\x1b[33m    - {} ({}, {})\x1b[0m",
                d.id, d.trigger_type, d.deploy_status
            );
        }
    }
    if app.persistence_enabled {
        println!(
            "\x1b[33m  it has a {} volume attached — stored data will be lost\x1b[0m",
            app.persistence_access_mode
        );
    }
    if !confirm("Continue with deletion? [y/N]: ")? {
        println!("Cancelled.");
        return Ok(());
    }

    if !confirm(&format!(
        "\x1b[31mDelete {}? This cannot be undone. [y/N]: \x1b[0m",
        resolved.path
    ))? {
        println!("Cancelled.");
        return Ok(());
    }

    let message = apps::delete(&client, &resolved.project_id, &resolved.id).await?;
    println!("{}: {}", resolved.path, message);
    Ok(())
}

/// The stop warning + two-step confirmation. Returns Ok(true) if the user
/// wants to proceed.
async fn confirm_stop(
    client: &Client,
    resolved: &crate::cli::address::ResolvedApp,
    yes: bool,
) -> crate::error::Result<bool> {
    if yes {
        return Ok(true);
    }
    let app = apps::get(client, &resolved.project_id, &resolved.id).await?;
    println!(
        "\x1b[33mWarning: stopping {} will scale it to 0 replicas — it will be unavailable until started again.\x1b[0m",
        resolved.path
    );
    println!(
        "\x1b[33m  status: {}, replicas: {}/{}, domain: {}\x1b[0m",
        app.status, app.replicas_ready, app.replicas, app.domain
    );
    if !confirm("Continue with stopping the app? [y/N]: ")? {
        return Ok(false);
    }
    confirm(&format!(
        "\x1b[31mStop {} now? [y/N]: \x1b[0m",
        resolved.path
    ))
}

pub async fn stop(config: &Config, address: &str, yes: bool) -> crate::error::Result<()> {
    let client = Client::new(config)?;
    let addr = Address::parse_app(address)?;
    let resolved = resolve_app(&client, config, &addr).await?;

    if !confirm_stop(&client, &resolved, yes).await? {
        println!("Cancelled.");
        return Ok(());
    }
    let message = apps::stop(&client, &resolved.project_id, &resolved.id).await?;
    println!("{}: {}", resolved.path, message);
    Ok(())
}

/// Resource tiers, mirroring the backend's billing SKUs (app.micro … app.xlarge).
#[derive(Debug, Clone, Copy, clap::ValueEnum)]
pub enum ResourceTier {
    Micro,
    Small,
    Medium,
    Large,
    #[value(name = "x-large")]
    XLarge,
}

impl ResourceTier {
    pub fn cpu_memory(self) -> (&'static str, &'static str) {
        (self.cpu(), self.memory())
    }

    fn cpu(self) -> &'static str {
        match self {
            ResourceTier::Micro => "500m",
            ResourceTier::Small => "1",
            ResourceTier::Medium => "2",
            ResourceTier::Large => "4",
            ResourceTier::XLarge => "8",
        }
    }

    fn memory(self) -> &'static str {
        match self {
            ResourceTier::Micro => "512Mi",
            ResourceTier::Small => "1Gi",
            ResourceTier::Medium => "2Gi",
            ResourceTier::Large => "4Gi",
            ResourceTier::XLarge => "8Gi",
        }
    }

    fn label(self) -> &'static str {
        match self {
            ResourceTier::Micro => "micro",
            ResourceTier::Small => "small",
            ResourceTier::Medium => "medium",
            ResourceTier::Large => "large",
            ResourceTier::XLarge => "x-large",
        }
    }
}

pub async fn resize(config: &Config, address: &str, tier: ResourceTier, yes: bool) -> crate::error::Result<()> {
    let client = Client::new(config)?;
    let addr = Address::parse_app(address)?;
    let resolved = resolve_app(&client, config, &addr).await?;
    let app = apps::get(&client, &resolved.project_id, &resolved.id).await?;

    if !yes {
        println!(
            "\x1b[33mWarning: resizing {} from {} CPU / {} memory to tier '{}' ({} CPU / {} memory) changes resource usage and will incur extra costs.\x1b[0m",
            resolved.path,
            app.cpu_limit,
            app.memory_limit,
            tier.label(),
            tier.cpu(),
            tier.memory()
        );
        if app.persistence_enabled
            && app.persistence_access_mode.eq_ignore_ascii_case("ReadWriteOnce")
        {
            println!(
                "\x1b[33m  {} has a RWO volume attached: the resize redeploys the app, causing brief downtime.\x1b[0m",
                resolved.path
            );
        }
        if !confirm(&format!(
            "Resize {} to tier '{}'? [y/N]: ",
            resolved.path,
            tier.label()
        ))? {
            println!("Cancelled.");
            return Ok(());
        }
    }

    apps::update_resources(&client, &resolved.project_id, &resolved.id, tier.cpu(), tier.memory()).await?;
    println!(
        "{}: resized to tier '{}' ({} CPU / {} memory)",
        resolved.path,
        tier.label(),
        tier.cpu(),
        tier.memory()
    );
    Ok(())
}

pub async fn scale(config: &Config, address: &str, replicas: u8, yes: bool) -> crate::error::Result<()> {
    let client = Client::new(config)?;
    let addr = Address::parse_app(address)?;
    let resolved = resolve_app(&client, config, &addr).await?;

    if replicas == 0 {
        // Scaling to 0 is stopping the app.
        if !confirm_stop(&client, &resolved, yes).await? {
            println!("Cancelled.");
            return Ok(());
        }
    } else if replicas > 3 && !yes {
        println!(
            "\x1b[33mWarning: scaling {} to {} replicas increases resource usage and cost.\x1b[0m",
            resolved.path, replicas
        );
        if !confirm(&format!(
            "Scale {} to {} replicas? [y/N]: ",
            resolved.path, replicas
        ))? {
            println!("Cancelled.");
            return Ok(());
        }
    }

    let message = apps::scale(&client, &resolved.project_id, &resolved.id, replicas as i32).await?;
    println!("{}: {} ({} replicas)", resolved.path, message, replicas);
    Ok(())
}
