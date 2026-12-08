use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use color_eyre::eyre::{self, Context};
use serde::{Deserialize, Serialize};

use crate::files::FileName;

use super::{dir::InstanceDir, executable::ExecutableTitle, prefix::FontName, tools::ToolTrees};

/// The configuration `mo2 sync` installs an instance from.
#[derive(PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateInputs {
    /// The release tree the instance's entries are linked from.
    pub release_tree: PathBuf,
    /// The tree of each plugin the instance lists, keyed by the plugin's name.
    pub plugins: BTreeMap<String, PathBuf>,
    /// Every winetricks verb installed in the prefix, in order.
    pub tricks: Vec<String>,
    /// Each font's file, keyed by the name it's linked under in the prefix.
    pub fonts: BTreeMap<FontName, PathBuf>,
    /// Each prefix seed's file, keyed by its path under `drive_c`.
    pub prefix_seeds: BTreeMap<PathBuf, PathBuf>,
    /// The trees of the executables the instance lists.
    pub tools: ToolTrees,
    /// The `.reg` text imported into the prefix.
    pub tweaks: String,
}

/// The `.mo2-state.toml` stamp `mo2 sync` leaves in each instance it installs.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    /// The configuration the instance was last installed from.
    pub inputs: StateInputs,

    // The next sync removes the entries listed here that are no longer in the configuration.
    /// Release entries linked into the instance's directory.
    pub linked: BTreeSet<FileName>,
    /// Plugin entries copied into the instance's `plugins` directory.
    pub plugins: BTreeSet<FileName>,
    /// Executable titles added to the instance's run menu.
    pub executables: BTreeSet<ExecutableTitle>,
}

impl State {
    const FILE: &str = ".mo2-state.toml";

    /// Reads the state `sync` left in `dir`, if there is one.
    pub fn load(dir: &InstanceDir) -> Option<Self> {
        let text = fs_err::read_to_string(dir.join(Self::FILE)).ok()?;
        toml::from_str(&text).ok() // A stamp that doesn't parse counts as none, so the next sync installs the instance again.
    }

    /// Writes the state into `dir`.
    pub fn save(&self, dir: &InstanceDir) -> eyre::Result<()> {
        let text = toml::to_string(self).wrap_err("failed to serialize the sync state")?;
        fs_err::write(dir.join(Self::FILE), text)?;
        Ok(())
    }
}
