//! Minimal interactive prompt helpers shared by the create forms.

use std::io::{self, Write};

use crate::error::{Error, Result};

fn read_line() -> Result<String> {
    let mut input = String::new();
    io::stdin().read_line(&mut input)?;
    Ok(input.trim().to_string())
}

/// `label [default]: ` — returns the default when the input is empty.
pub fn prompt(label: &str, default: Option<&str>) -> Result<String> {
    match default {
        Some(d) => {
            print!("{} [{}]: ", label, d);
        }
        None => print!("{}: ", label),
    }
    io::stdout().flush().ok();
    let input = read_line()?;
    Ok(if input.is_empty() {
        default.unwrap_or_default().to_string()
    } else {
        input
    })
}

/// `label: ` — empty input is rejected and re-asked.
pub fn prompt_required(label: &str) -> Result<String> {
    loop {
        let input = prompt(label, None)?;
        if !input.is_empty() {
            return Ok(input);
        }
        println!("  a value is required");
    }
}

/// Numbered choice: prints options, returns the selected index.
/// Empty input selects `default`.
pub fn choose(label: &str, options: &[&str], default: usize) -> Result<usize> {
    for (i, opt) in options.iter().enumerate() {
        let marker = if i == default { "*" } else { " " };
        println!("  {} [{}] {}", marker, i + 1, opt);
    }
    loop {
        let input = prompt(label, Some(&(default + 1).to_string()))?;
        if input.is_empty() {
            return Ok(default);
        }
        if let Ok(n) = input.parse::<usize>() {
            if (1..=options.len()).contains(&n) {
                return Ok(n - 1);
            }
        }
        println!("  pick a number between 1 and {}", options.len());
    }
}

/// `label [y/N]: ` — true only on y/yes.
pub fn confirm(label: &str) -> Result<bool> {
    print!("{} [y/N]: ", label);
    io::stdout().flush().ok();
    Ok(matches!(read_line()?.to_lowercase().as_str(), "y" | "yes"))
}

/// Yellow warning line, matching the lifecycle/volume confirmation style.
pub fn warn(message: &str) {
    println!("\x1b[33m{}\x1b[0m", message);
}

pub fn fail(msg: &str) -> Error {
    Error::Config(msg.to_string())
}
