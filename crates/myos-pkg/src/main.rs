use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use std::process::{Command, ExitCode};

#[derive(Parser)]
#[command(name = "myos-pkg", version, about = "Rust frontend for pacman")]
struct Cli {
    #[command(subcommand)]
    command: Action,
}
#[derive(Subcommand)]
enum Action {
    Install { packages: Vec<String> },
    Remove { packages: Vec<String> },
    Search { query: String },
    Info { package: String },
    Update,
    Upgrade,
    Sync,
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => { eprintln!("myos-pkg: {error:#}"); ExitCode::FAILURE }
    }
}
fn run() -> Result<ExitCode> {
    let cli = Cli::parse();
    let (args, needs_packages): (Vec<String>, bool) = match cli.command {
        Action::Install { packages } => (with_packages("-S", packages)?, true),
        Action::Remove { packages } => (with_packages("-R", packages)?, true),
        Action::Search { query } => (vec!["-Ss".into(), query], false),
        Action::Info { package } => (vec!["-Si".into(), package], false),
        Action::Update => (vec!["-Sy".into()], false),
        Action::Upgrade => (vec!["-Syu".into()], false),
        Action::Sync => (vec!["-Syy".into()], false),
    };
    if needs_packages && args.len() < 2 { bail!("at least one package is required"); }
    let status = Command::new("pacman").args(&args).status().context("pacman not found")?;
    Ok(ExitCode::from(status.code().unwrap_or(1).clamp(0, 255) as u8))
}
fn with_packages(flag: &str, packages: Vec<String>) -> Result<Vec<String>> {
    if packages.is_empty() { bail!("at least one package is required"); }
    Ok(std::iter::once(flag.to_string()).chain(packages).collect())
}
