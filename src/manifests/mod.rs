pub mod blobs;
pub mod crc_cache;
pub mod entry;
pub mod installation_archive;
pub mod listing;
pub mod meta_ini;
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
use installation_archive::ArchiveEntry;

/// Every manifest of an instance, keyed by mod name.
pub type ModManifests = BTreeMap<FileName, Vec<ManifestEntry>>;

/// How a mod file compares to the archive the mod was installed from.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, derive_more::Display,
)]
#[serde(rename_all = "lowercase")]
#[display(rename_all = "lowercase")]
pub enum FileStatus {
    /// Identical to a file in the installation archive.
    Vanilla,
    /// Changed from the installation archive's file at the same path.
    Modified,
    /// Absent from the installation archive.
    Added,
    /// No source to compare against.
    Unknown,
    /// Hidden by MO2, which renames the file with a `.mohidden` suffix.
    Hidden,
}

impl FileStatus {
    /// `true` if the installation archive can't restore a file with this status.
    pub const fn lacks_source(self) -> bool {
        matches!(self, Self::Modified | Self::Added | Self::Unknown)
    }
}

/// The `manifests` directory of an instance, holding one manifest and one archive listing per mod, and the blob store.
pub struct Manifests {
    dir: PathBuf,
}

impl Manifests {
    pub const DIR: &str = "manifests";
    const EXTENSION: &str = "tsv";
    /// The subdirectory holding each mod's archive listing.
    const SOURCES: &str = "sources";

    /// The file name of `mod_name`'s manifest and archive listing.
    fn file_name(mod_name: &Path) -> OsString {
        // Appends the extension to the whole name, since `with_extension` would turn `SkyUI 5.2` into `SkyUI 5.tsv`.
        let mut file = OsString::from(mod_name);
        file.push(".");
        file.push(Self::EXTENSION);
        file
    }

    /// The manifest file path for `name`.
    fn path(&self, name: &Path) -> PathBuf {
        self.dir.join(Self::file_name(name))
    }

    /// The archive listing path for `name`.
    fn source_path(&self, name: &Path) -> PathBuf {
        self.dir.join(Self::SOURCES).join(Self::file_name(name))
    }

    /// Lists the `.tsv` files in `dir`.
    fn files(dir: &Path) -> io::Result<Vec<PathBuf>> {
        let mut files = dir.entries()?;
        files.retain(|path| {
            path.extension()
                .is_some_and(|extension| extension == Self::EXTENSION)
        });
        Ok(files)
    }

    /// Lists the mods that have a manifest, by name.
    pub fn mods(&self) -> eyre::Result<BTreeSet<FileName>> {
        let mut mods = BTreeSet::new();
        for file in Self::files(&self.dir)? {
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

    /// Reads the entries in `mod_name`'s archive listing, or no entries if the listing file is missing.
    pub fn read_source(&self, mod_name: &FileName) -> eyre::Result<Vec<ArchiveEntry>> {
        let path = self.source_path(mod_name.as_ref());
        if !path.is_file() {
            return Ok(Vec::new());
        }
        Tsv::read(&path).wrap_err_with(|| format!("failed to read {}", path.display()))
    }

    /// Writes `mod_name`'s archive listing.
    pub fn write_source(&self, mod_name: &FileName, entries: &[ArchiveEntry]) -> eyre::Result<()> {
        fs_err::create_dir_all(self.dir.join(Self::SOURCES))?;
        Tsv::write(&self.source_path(mod_name.as_ref()), entries)
    }

    /// Deletes the manifests and archive listings of uninstalled mods, returning how many were deleted.
    pub fn remove_stale(
        &self,
        mods: impl IntoIterator<Item = impl AsRef<Path>>,
    ) -> eyre::Result<usize> {
        // Lists each mod's manifest and archive listing.
        let installed: BTreeSet<PathBuf> = mods
            .into_iter()
            .flat_map(|name| [self.path(name.as_ref()), self.source_path(name.as_ref())])
            .collect();
        // Lists every manifest and archive listing except for those in `installed`.
        let stale: Vec<PathBuf> = Self::files(&self.dir)?
            .into_iter()
            .chain(Self::files(&self.dir.join(Self::SOURCES))?)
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
