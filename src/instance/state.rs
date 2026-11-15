use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use color_eyre::eyre::{self, Context};
use serde::{Deserialize, Serialize};

/// The configuration `mo2 sync` installs an instance from.
#[derive(PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateInputs {
    pub release_tree: PathBuf,
    // The tree of each plugin the instance lists, keyed by the plugin's name.
    pub plugins: BTreeMap<String, PathBuf>,
    /// Every winetricks verb installed in the prefix, in order.
    pub tricks: Vec<String>,
    /// Each font's file, keyed by the name it's linked under in the prefix.
    pub fonts: BTreeMap<String, PathBuf>,
    // Each prefix seed's file, keyed by its path under `drive_c`
    pub prefix_seeds: BTreeMap<PathBuf, PathBuf>,
    /// The `.reg` text imported into the prefix
    pub tweaks: String,
}

/// The `.mo2-state.toml` stamp `mo2 sync` leaves in each instance it installs.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub inputs: StateInputs,
    /// Release entries `sync` linked, so it can remove the ones a later release drops.
    pub linked: BTreeSet<PathBuf>,
    /// Names `sync` copied into the instance's `plugins` directory, so it can remove the ones a later sync drops.
    pub plugins: BTreeSet<PathBuf>,
}

impl State {
    const FILE: &str = ".mo2-state.toml";

    /// Reads the state `sync` left in `dir`, if there is one.
    pub fn load(dir: &Path) -> Option<Self> {
        let text = fs_err::read_to_string(dir.join(Self::FILE)).ok()?;
        toml::from_str(&text).ok()
    }

    /// Writes this state into `dir`.
    pub fn save(&self, dir: &Path) -> eyre::Result<()> {
        let text = toml::to_string(self).wrap_err("failed to serialize the sync state")?;
        fs_err::write(dir.join(Self::FILE), text)?;
        Ok(())
    }
}
