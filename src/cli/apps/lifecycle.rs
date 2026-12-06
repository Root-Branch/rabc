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
