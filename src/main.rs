mod checksum;
mod config;
mod files;
mod instance;
mod manifests;
mod nexus;
mod notifications;
mod steam;

use std::io::{self, IsTerminal};
use std::{env, path::PathBuf};

use clap::builder::{Styles, styling::AnsiColor};
use clap::{ArgMatches, CommandFactory, Parser, Subcommand};
use clap_complete::{ArgValueCandidates, CompleteEnv, CompletionCandidate};
use color_eyre::eyre::{self, Context, OptionExt};
use tracing_subscriber::{EnvFilter, layer::SubscriberExt, util::SubscriberInitExt};

use config::Config;
use files::{FileName, InnerPath};
use instance::{
    Instance, installed::Installed, nxm::NxmUrl, running::RunningModOrganizer, slug::Slug,
};
use manifests::{Manifests, restore::Restore, snapshot::Snapshot, verify::Verify};
use nexus::{FileId, api::Api, fetch::Fetch, mod_url::ModUrl};
use notifications::Notifications;
use steam::wine_path::WinePath;

#[derive(Subcommand)]
enum Command {
    /// Syncs an instance and starts it in its game's Proton prefix, starting Steam first if needed.
    Launch {
        /// The instance to start, by its key in the config.
        #[arg(add = ArgValueCandidates::new(Cli::slugs))]
        slug: Slug,
    },
    /// Installs every instance and tears down the ones removed from the config.
    Sync {
        /// Reinstall instances that are already in sync.
        #[arg(long)]
        force: bool,
    },
    /// Records every file of an instance's mods in manifests, and copies files no download can restore into the blob store.
    Snapshot {
        /// The instance to snapshot, by its key in the config.
        #[arg(add = ArgValueCandidates::new(Cli::slugs))]
        slug: Slug,
    },
    /// Checks every file of an instance's mods against its manifests, and every backup in the blob store against its SHA-256.
    Verify {
        /// The instance to verify, by its key in the config.
        #[arg(add = ArgValueCandidates::new(Cli::slugs))]
        slug: Slug,
    },
    /// Restores changed or missing mod files from their backups in the blob store. Only lists the files unless `--apply` is given.
    Restore {
        /// The instance holding the mod, by its key in the config.
        #[arg(add = ArgValueCandidates::new(Cli::slugs))]
        slug: Slug,
        /// The mod, by its directory name, or every mod if no mod is given.
        #[arg(add = ArgValueCandidates::new(Cli::mods), value_parser = |name: &str| FileName::try_from(PathBuf::from(name)))]
        mod_name: Option<FileName>,
        /// One file to restore, by its path inside the mod, or every file if no path is given.
        #[arg(add = ArgValueCandidates::new(Cli::paths), requires = "mod_name", value_parser = |path: &str| InnerPath::try_from(PathBuf::from(path)))]
        path: Option<InnerPath>,
        /// Copies the backups over the files, instead of only listing the files.
        #[arg(short, long)]
        apply: bool,
    },
    /// Hands an `nxm://` link to the instance whose `nxm_domains` list the link's game, starting that instance's MO2 if no MO2 is running.
    #[command(hide = true)]
    Nxm { url: NxmUrl },
    /// Prints the ids, sanitized name and hash that pin a Nexus Mods file for download, picking the mod's one main file by default.
    Nexus {
        /// The mod's page, like `https://www.nexusmods.com/skyrimspecialedition/mods/17230`.
        url: ModUrl,
        /// Print the file with this id instead of the mod's main file.
        #[arg(long)]
        file_id: Option<FileId>,
    },
    /// Checks the config file without changing anything.
    Check,
    /// Opens a path from a Proton prefix with the host's default program.
    #[command(hide = true)]
    Open { path: WinePath },
}

/// Launches Mod Organizer 2 instances under Proton.
#[derive(Parser)]
#[command(name = "mo2", styles = Self::STYLES)]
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

    /// Parses the command line typed so far, before Tab was pressed, like `mo2 --config foo.toml restore sk`.
    fn parse_line() -> Option<ArgMatches> {
        let args = env::args_os()
            .skip_while(|arg| arg != "--") // Skips everything before `--`.
            .skip(1); // Skips `--` itself.
        Self::command()
            .ignore_errors(true) // Keeps parsing past the word being typed, which can be empty or half a word.
            .try_get_matches_from(args)
            .ok()
    }

    /// Loads the config file given with `--config` on the typed command line, or the default config if no file is given.
    fn line_config(line: &ArgMatches) -> Option<Config> {
        Config::load(line.get_one::<PathBuf>("config").map(PathBuf::as_path)).ok()
    }

    /// Finds the manifests of the instance typed in `line`.
    fn line_manifests(line: &ArgMatches) -> Option<Manifests> {
        let config = Self::line_config(line)?;
        let slug = line
            .subcommand_matches("restore")?
            .get_one::<Slug>("slug")?;
        Some(Manifests::from(&config.instances.get(slug)?.dir))
    }

    /// Lists each mod with a manifest in the typed instance, or none if the manifests can't be read.
    fn mods() -> Vec<CompletionCandidate> {
        let Some(manifests) = Self::parse_line().and_then(|line| Self::line_manifests(&line))
        else {
            return Vec::new();
        };

        manifests
            .mods()
            .unwrap_or_default()
            .into_iter()
            .map(|name| CompletionCandidate::new(name.as_ref().as_os_str()))
            .collect()
    }

    /// Lists each backed-up file of the typed mod, or none if the manifests can't be read.
    fn paths() -> Vec<CompletionCandidate> {
        Self::line_paths().unwrap_or_default()
    }

    /// Reads the backed-up files listed in the typed mod's manifest.
    fn line_paths() -> Option<Vec<CompletionCandidate>> {
        let line = Self::parse_line()?;
        let manifests = Self::line_manifests(&line)?;
        let name = line
            .subcommand_matches("restore")?
            .get_one::<FileName>("mod_name")?;

        Some(
            manifests
                .read(name)
                .ok()?
                .into_iter()
                .filter(|entry| entry.sha256.is_some())
                .map(|entry| CompletionCandidate::new(entry.path.as_ref().as_os_str()))
                .collect(),
        )
    }

    /// Lists each instance's slug, described by its display name, or none if the config can't be read.
    fn slugs() -> Vec<CompletionCandidate> {
        let Some(config) = Self::parse_line().and_then(|line| Self::line_config(&line)) else {
            return Vec::new();
        };

        config
            .instances
            .into_iter()
            .map(|(slug, instance)| {
                CompletionCandidate::new(slug.to_string()).help(Some(instance.display_name.into()))
            })
            .collect()
    }

    /// Syncs `instance`, tears down the instances removed from `config`, then starts `instance`'s MO2 with `url` as its argument when it's `Some`.
    fn start(
        config: &Config,
        slug: &Slug,
        instance: &Instance,
        url: Option<&NxmUrl>,
    ) -> eyre::Result<()> {
        instance
            .sync(&config.release, &config.prefix, &config.steam, false)
            .wrap_err(format!("failed to sync {slug}"))?;

        Installed::remove_stale(&config.instances)?;
        // `launch` only returns if it failed to turn this process into MO2.
        Err(instance.launch(&config.steam, url)).wrap_err(format!("failed to launch {slug}"))
    }

    /// Runs the chosen subcommand.
    fn run(self) -> eyre::Result<()> {
        // Wine runs `open` from inside the prefix, a broken config shouldn't halt it.
        if let Command::Open { path } = &self.command {
            return path.open();
        }

        let config = Config::load(self.config.as_deref())?;
        match self.command {
            Command::Launch { slug } => {
                let instance = config.instance(&slug)?;

                eyre::ensure!(
                    !RunningModOrganizer::any()?,
                    "Mod Organizer is already running"
                );

                Self::start(&config, &slug, instance, None)
            }
            Command::Sync { force } => {
                let mut failed: Vec<String> = Vec::new();
                for (slug, instance) in &config.instances {
                    tracing::info!("syncing {slug}");
                    if let Err(error) =
                        instance.sync(&config.release, &config.prefix, &config.steam, force)
                    {
                        tracing::error!("failed to sync {slug}: {error:#}");
                        failed.push(slug.to_string());
                    }
                }

                let stale = Installed::remove_stale(&config.instances)?; // The dirs `remove_stale` couldn't tear down yet, retried on the next run.

                eyre::ensure!(failed.is_empty(), "failed to sync {}", failed.join(", "));
                eyre::ensure!(
                    stale.is_empty(),
                    "failed to tear down {} instances",
                    stale.len()
                );
                Ok(())
            }
            Command::Snapshot { slug } => {
                let instance = config.instance(&slug)?;

                Snapshot::take(&instance.dir)
            }
            Command::Verify { slug } => {
                let instance = config.instance(&slug)?;

                Verify::run(&instance.dir)
            }
            Command::Restore {
                slug,
                mod_name,
                path,
                apply,
            } => {
                let instance = config.instance(&slug)?;

                Restore::run(&instance.dir, mod_name.as_ref(), path.as_ref(), apply)
            }
            Command::Nxm { url } => {
                // A running MO2 takes the link only if its instance downloads the link's game.
                if let Some(RunningModOrganizer { dir }) = RunningModOrganizer::all()?.first() {
                    let instance = config
                        .instances
                        .values()
                        .find(|instance| instance.dir == *dir && instance.downloads(&url))
                        .ok_or_eyre(format!(
                            "Mod Organizer is running from {}, which doesn't download {} links",
                            dir.display(),
                            url.domain()
                        ))?;
                    return instance.forward(&url);
                }

                // With none running, the first instance by slug starts with the link.
                let (slug, instance) = config
                    .instances
                    .iter()
                    .find(|(_, instance)| instance.downloads(&url))
                    .ok_or_eyre("no instance downloads links for the game")?;

                Self::start(&config, slug, instance, Some(&url))
            }
            Command::Nexus { url, file_id } => {
                let key = config
                    .nexus
                    .as_ref()
                    .ok_or_eyre("the config has no [nexus] section")?;
                let api = Api::try_from(key).wrap_err("failed to read the Nexus Mods API key")?;

                // The result is the command's output, so it goes to stdout.
                println!("{}", Fetch::resolve(&api, url, file_id)?);
                Ok(())
            }
            Command::Check => {
                tracing::info!("the config is valid");
                Ok(())
            }
            Command::Open { .. } => Ok(()), // `open` already ran at the top of `run`, before the config is loaded, so a broken config can't stop Wine from opening files.
        }
    }
}

fn main() -> eyre::Result<()> {
    // The shell's completion script runs `mo2` with `COMPLETE` set, `complete` then prints the candidates and exits.
    CompleteEnv::with_factory(Cli::command).complete();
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
        .with(EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn,mo2=info"))) // `RUST_LOG` when set, else warnings plus `mo2`'s info.
        .with((!terminal).then_some(Notifications)) // Adds desktop notifications only when stderr isn't a terminal.
        .init();

    let result = Cli::parse().run();
    // Repeats the error as a notification, since there's no terminal to show it.
    if let Err(error) = &result
        && !terminal
    {
        tracing::error!(title = "Mod Organizer 2 failed", "{error:#}");
    }

    result
}
