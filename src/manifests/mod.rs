pub mod blobs;
pub mod crc_cache;
pub mod entry;
pub mod mods_dir;
pub mod restore;
pub mod snapshot;
pub mod verify;

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::{collections::BTreeSet, ffi::OsString};

use color_eyre::eyre::{self, Context};
use serde::{Deserialize, Serialize};

use crate::files::{FileName, PathExt, tsv::Tsv};
use crate::instance::dir::InstanceDir;

use blobs::Blobs;
use entry::ManifestEntry;

/// Every manifest of an instance, keyed by mod name.
pub type ModManifests = BTreeMap<FileName, Vec<ManifestEntry>>;

/// How a mod file compares to the archive the mod was installed from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    /// No source to compare against.
    Unknown,
    /// Hidden by MO2, which renames the file with a `.mohidden` suffix.
    Hidden,
}

impl Status {
    /// `true` if no download can restore a file with this status.
    pub const fn lacks_source(self) -> bool {
        matches!(self, Self::Unknown)
    }
}

// Marks a file as `Hidden` by its `.mohidden` suffix, and any other file as `Unknown`.
impl From<&Path> for Status {
    fn from(path: &Path) -> Self {
        if path
            .extension()
            .is_some_and(|extension| extension == "mohidden")
        {
            Self::Hidden
        } else {
            Self::Unknown
        }
    }
}

/// The `manifests` directory of an instance, holding one manifest per mod and the blob store.
pub struct Manifests {
    dir: PathBuf,
}

impl Manifests {
    pub const DIR: &str = "manifests";
    const EXTENSION: &str = "tsv";

    /// The manifest file path for `name`.
    fn path(&self, name: &Path) -> PathBuf {
        // Appends the extension to the whole name, since `with_extension` would turn `SkyUI 5.2` into `SkyUI 5.tsv`.
        let mut file = OsString::from(name);
        file.push(".");
        file.push(Self::EXTENSION);
        self.dir.join(file)
    }

    /// Lists the `.tsv` files in the manifests directory.
    fn files(&self) -> io::Result<Vec<PathBuf>> {
        let mut files = self.dir.entries()?;
        files.retain(|path| {
            path.extension()
                .is_some_and(|extension| extension == Self::EXTENSION)
        });
        Ok(files)
    }

    /// Lists the mods that have a manifest, by name.
    pub fn mods(&self) -> eyre::Result<BTreeSet<FileName>> {
        let mut mods = BTreeSet::new();
        for file in self.files()? {
            if let Some(name) = file.file_stem() {
                mods.insert(FileName::try_from(PathBuf::from(name))?);
            }
        }
        Ok(mods)
    }

    /// Reads the manifest entries for `name`.
    pub fn read(&self, name: &FileName) -> eyre::Result<Vec<ManifestEntry>> {
        let path = self.path(name.as_ref());
        Tsv::read(&path).wrap_err_with(|| format!("failed to read {}", path.display()))
    }

    /// Reads every manifest, keyed by mod name.
    pub fn read_all(&self) -> eyre::Result<ModManifests> {
        let mut manifests = BTreeMap::new();
        for name in self.mods()? {
            let entries = self.read(&name)?;
            manifests.insert(name, entries);
        }
        Ok(manifests)
    }

    /// Writes the manifest for `name`.
    pub fn write(&self, name: &FileName, entries: &[ManifestEntry]) -> eyre::Result<()> {
        fs_err::create_dir_all(&self.dir)?;
        Tsv::write(&self.path(name.as_ref()), entries)
    }

    /// Deletes the manifests of uninstalled mods, returning how many were deleted.
    pub fn remove_stale(
        &self,
        mods: impl IntoIterator<Item = impl AsRef<Path>>,
    ) -> eyre::Result<usize> {
        // Lists the manifest file for each mod.
        let installed: BTreeSet<PathBuf> = mods
            .into_iter()
            .map(|name| self.path(name.as_ref()))
            .collect();
        // Lists every manifest file except those in `installed`.
        let stale: Vec<PathBuf> = self
            .files()?
            .into_iter()
            .filter(|path| !installed.contains(path))
            .collect();

        for path in &stale {
            path.remove()?;
        }
        Ok(stale.len())
    }

    /// Returns the blob store inside the manifests directory.
    pub fn blobs(&self) -> Blobs {
        Blobs {
            dir: self.dir.join("blobs"),
        }
    }
}

impl From<&InstanceDir> for Manifests {
    fn from(instance: &InstanceDir) -> Self {
        Self {
            dir: instance.join(Self::DIR),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn a_file_mo2_hid_is_hidden() {
        assert_eq!(
            Status::from(Path::new("textures/sky.dds.mohidden")),
            Status::Hidden
        );
        assert_eq!(Status::from(Path::new("textures/sky.dds")), Status::Unknown);
    }
}
