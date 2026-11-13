use std::path::{Path, PathBuf};
use std::{collections::BTreeSet, fs};

use color_eyre::eyre::{self, Context};
use serde::{Deserialize, Serialize};

use super::release::Release;

/// The `.mo2-state.toml` stamp `mo2 sync` leaves in each instance it installs.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub release_tree: PathBuf,
    /// Release entries `sync` linked, so it can remove the ones a later release drops.
    pub linked: BTreeSet<PathBuf>,
}

impl State {
    const FILE: &str = ".mo2-state.toml";

    /// Reads the state `sync` left in `dir`, if there is one.
    pub fn load(dir: &Path) -> Option<Self> {
        let text = fs::read_to_string(dir.join(Self::FILE)).ok()?;
        toml::from_str(&text).ok()
    }

    /// Writes this state into `dir`.
    pub fn save(&self, dir: &Path) -> eyre::Result<()> {
        let path = dir.join(Self::FILE);
        let text = toml::to_string(self).wrap_err("failed to serialize the sync state")?;
        fs::write(&path, text).wrap_err_with(|| format!("failed to write {}", path.display()))
    }

    /// Whether this state was installed from `release`
    pub fn installed_from(&self, release: &Release) -> bool {
        self.release_tree == release.tree
    }
}
