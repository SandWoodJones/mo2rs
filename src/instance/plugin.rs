use std::path::{Path, PathBuf};
use std::{collections::BTreeSet, io};

use serde::Deserialize;

use crate::files::{FileName, PathExt};

use super::seeds::Seeds;

/// A Mod Organizer plugin installed into the instances that list it.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plugin {
    pub tree: PathBuf,
    #[serde(default)]
    pub seeds: Seeds,
}

impl Plugin {
    /// The names of the files and directories at the top of this plugin's tree.
    pub fn entries(&self) -> io::Result<BTreeSet<FileName>> {
        fs_err::read_dir(&self.tree)?
            .map(|entry| entry.map(|entry| FileName::from(&entry))) // turns each `Ok` entry into its name. `Err`s pass through.
            .collect() // stops at the first `Err`.
    }

    /// Copies this plugin's files into `plugins_dir`, writable by their owner.
    pub fn copy_into(&self, plugins_dir: &Path) -> io::Result<()> {
        fs_err::create_dir_all(plugins_dir)?;
        for name in self.entries()? {
            self.tree
                .join(&name)
                .copy_writable(&plugins_dir.join(&name))?;
        }

        Ok(())
    }

    /// Removes the entries of `plugins_dir` named in `previous` but not in `current`.
    pub fn remove_stale(
        plugins_dir: &Path,
        previous: impl IntoIterator<Item = FileName>,
        current: &BTreeSet<FileName>,
    ) -> io::Result<()> {
        for name in previous.into_iter().filter(|name| !current.contains(name)) {
            let path = plugins_dir.join(name);
            // true if `path` resolves to anything.
            if path.symlink_metadata().is_ok() {
                tracing::info!("removing stale {}", path.display());
                path.remove()?;
            }
        }

        Ok(())
    }
}
