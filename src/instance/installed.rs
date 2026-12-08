use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use color_eyre::eyre::{self, Context, OptionExt};
use etcetera::BaseStrategy;
use serde::{Deserialize, Serialize};

use super::{Instance, dir::InstanceDir, slug::Slug};

/// The `installed.toml` record of every instance directory `mo2` has installed.
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Installed {
    dirs: BTreeSet<InstanceDir>,
}

impl Installed {
    /// The record's path: `$XDG_STATE_HOME/mo2rs/installed.toml`.
    fn path() -> eyre::Result<PathBuf> {
        let base =
            etcetera::choose_base_strategy().wrap_err("failed to find the home directory")?;
        let state = base
            .state_dir()
            .ok_or_eyre("failed to find the state directory")?;

        Ok(state.join("mo2rs/installed.toml"))
    }

    /// Reads the record at `path`, or returns an empty record if the file is missing or unreadable.
    fn load(path: &Path) -> Self {
        fs_err::read_to_string(path)
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Writes the record to `path`.
    fn save(&self, path: &Path) -> eyre::Result<()> {
        if let Some(parent) = path.parent() {
            fs_err::create_dir_all(parent)?;
        }
        let text = toml::to_string(self).wrap_err("failed to serialize the installed instances")?;

        fs_err::write(path, text)?;
        Ok(())
    }

    /// Records the instance at `dir` as installed.
    pub fn record(dir: InstanceDir) -> eyre::Result<()> {
        let path = Self::path()?;
        let mut installed = Self::load(&path);
        installed.dirs.insert(dir);

        installed.save(&path)
    }

    /// Tears down each recorded instance that none of `instances` is installed in, returning the directories it failed on.
    pub fn remove_stale(instances: &BTreeMap<Slug, Instance>) -> eyre::Result<Vec<InstanceDir>> {
        let path = Self::path()?;
        let mut installed = Self::load(&path);

        // Collects the `dir` of every instance in the config.
        let current: BTreeSet<&InstanceDir> =
            instances.values().map(|instance| &instance.dir).collect();
        // Keeps the recorded dirs that no instance in the config uses.
        let stale: Vec<InstanceDir> = installed
            .dirs
            .iter()
            .filter(|dir| !current.contains(dir))
            .cloned()
            .collect();

        let mut failed = Vec::new();
        for dir in stale {
            tracing::info!("tearing down {}", dir.display());
            match dir.teardown() {
                Ok(()) => {
                    installed.dirs.remove(&dir);
                }
                // A directory that failed stays recorded, so the next `launch` or `sync` retries it.
                Err(error) => {
                    tracing::error!("failed to tear down {}: {error:#}", dir.display());
                    failed.push(dir);
                }
            }
        }

        installed.save(&path)?;
        Ok(failed)
    }
}
