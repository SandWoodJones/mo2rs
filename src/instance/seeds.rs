use std::path::{Path, PathBuf};
use std::{collections::BTreeMap, io};

use serde::Deserialize;

use crate::files::{InnerPath, PathExt};
use crate::steam::game::Game;

use super::dir::InstanceDir;

/// The files `mo2 sync` copies into an instance's prefix and profiles when nothing is at their path yet.
#[derive(Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seeds {
    /// Keyed by the path under the prefix's `drive_c`.
    #[serde(default)]
    pub prefix: BTreeMap<InnerPath, PathBuf>,
    /// Keyed by the path inside each profile.
    #[serde(default)]
    pub profile: BTreeMap<InnerPath, PathBuf>,
}

impl Seeds {
    /// Each prefix seed's file, keyed by its path under `drive_c`.
    pub fn prefix_files(&self) -> BTreeMap<PathBuf, PathBuf> {
        self.prefix
            .iter()
            .map(|(path, file)| (path.as_ref().to_path_buf(), file.clone())) // Turns each `InnerPath` key into a plain `PathBuf` for the stamp.
            .collect()
    }

    /// Copies the prefix seeds into `game`'s prefix.
    pub fn copy_into_prefix(&self, game: &Game) -> io::Result<()> {
        Self::copy_into(&self.prefix, &game.drive_c())
    }

    /// Copies the profile seeds into every profile of the instance in `dir`.
    pub fn copy_into_profiles(&self, dir: &InstanceDir) -> io::Result<()> {
        for profile in dir.join("profiles").entries()? {
            if profile.is_dir() {
                Self::copy_into(&self.profile, &profile)?;
            }
        }
        Ok(())
    }

    /// Copies each of `seeds` to its path under `dir`, unless the path is occupied by something else.
    fn copy_into(seeds: &BTreeMap<InnerPath, PathBuf>, dir: &Path) -> io::Result<()> {
        for (path, file) in seeds {
            dir.join(path).seed_with(|path| file.copy_writable(path))?;
        }
        Ok(())
    }
}
