mod config;
mod files;
mod instance;
mod notifications;
mod steam;

use std::io::{self, IsTerminal};
use std::path::PathBuf;

use clap::builder::{Styles, styling::AnsiColor};
use clap::{Parser, Subcommand};
use color_eyre::eyre::{self, Context, OptionExt};
use tracing_subscriber::{EnvFilter, layer::SubscriberExt, util::SubscriberInitExt};

use config::Config;
use instance::{Instance, installed::Installed};
use notifications::Notifications;
use steam::wine_path::WinePath;

#[derive(Subcommand)]
enum Command {
    /// Syncs an instance and starts it in its game's Proton prefix, starting Steam first if needed.
    Launch { slug: String },
    /// Installs every instance and tears down the ones removed from the config.
    Sync {
        /// Reinstall instances that are already in sync.
        #[arg(long)]
        force: bool,
    },
    /// Checks the config file without changing anything.
    Check,
    /// Opens a path from a Proton prefix with the host's default program.
    #[command(hide = true)]
    Open { path: WinePath },
}

/// Launches Mod Organizer 2 instances under Proton.
#[derive(Parser)]
#[command(styles = Self::STYLES)]
struct Cli {
    /// Read this config file instead of `$XDG_CONFIG_HOME/mo2rs/config.toml`.
    #[arg(long)]
    config: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

impl Cli {
    /// The colors `mo2 --help` and clap's errors use.
    const STYLES: Styles = Styles::styled()
        .header(AnsiColor::Green.on_default().bold())
        .usage(AnsiColor::Green.on_default().bold())
        .literal(AnsiColor::Cyan.on_default().bold())
        .placeholder(AnsiColor::Cyan.on_default().bold())
        .error(AnsiColor::Red.on_default().bold())
        .valid(AnsiColor::Cyan.on_default().bold())
        .invalid(AnsiColor::Yellow.on_default().bold());

    /// Runs the chosen subcommand.
    fn run(self) -> eyre::Result<()> {
        // Wine runs `open` from inside the prefix, a broken config shouldn't halt it.
        if let Command::Open { path } = &self.command {
            return path.open();
        }

        let config = Config::load(self.config.as_deref())?;
        match self.command {
            Command::Launch { slug } => {
                let instance = config
                    .instances
                    .get(&slug)
                    .ok_or_eyre(format!("no instance is called {slug}"))?;

                eyre::ensure!(
                    !Instance::mod_organizer_running()?,
                    "Mod Organizer is already running"
                );

                instance
                    .sync(&config.release, &config.prefix, &config.steam, false)
                    .wrap_err(format!("failed to sync {slug}"))?;

                Installed::remove_stale(&config.instances)?;
                Err(instance.launch(&config.steam)).wrap_err(format!("failed to launch {slug}"))
            }
            Command::Sync { force } => {
                let mut failed: Vec<&str> = Vec::new();
                for (slug, instance) in &config.instances {
                    tracing::info!("syncing {slug}");
                    if let Err(error) =
                        instance.sync(&config.release, &config.prefix, &config.steam, force)
                    {
                        tracing::error!("failed to sync {slug}: {error:#}");
                        failed.push(slug);
                    }
                }

                let stale = Installed::remove_stale(&config.instances)?;

                eyre::ensure!(failed.is_empty(), "failed to sync {}", failed.join(", "));
                eyre::ensure!(
                    stale.is_empty(),
                    "failed to tear down {} instances",
                    stale.len()
                );
                Ok(())
            }
            Command::Check => {
                tracing::info!("the config is valid");
                Ok(())
            }
            Command::Open { .. } => Ok(()),
        }
    }
}

fn main() -> eyre::Result<()> {
    color_eyre::install()?;

    let terminal = io::stderr().is_terminal();

    // `title` only matters to `Notifications`.
    let fields =
        tracing_subscriber::fmt::format::debug_fn(|writer, field, value| match field.name() {
            "title" => Ok(()),
            "message" => write!(writer, "{value:?}"),
            name => write!(writer, " {name}={value:?}"),
        });
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::fmt::layer()
                .without_time()
                .with_target(false)
                .fmt_fields(fields),
        )
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn,mo2=info")))
        .with((!terminal).then_some(Notifications))
        .init();

    let result = Cli::parse().run();
    if let Err(error) = &result
        && !terminal
    {
        tracing::error!(title = "Mod Organizer 2 failed", "{error:#}");
    }

    result
}
