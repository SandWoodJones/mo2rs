use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use color_eyre::eyre;
use walkdir::WalkDir;

use crate::files::{FileName, InnerPath};
use crate::instance::dir::InstanceDir;

/// The `mods` directory of an instance, holding one directory per mod.
#[derive(derive_more::Deref)]
pub struct ModsDir(PathBuf);

impl ModsDir {
    /// The name suffix of a separator, an empty mod MO2 shows as a heading in its mod list.
    const SEPARATOR: &str = "_separator";
    /// The settings file MO2 keeps in each mod's root and rewrites itself. Left out of manifests.
    const META_INI: &str = "meta.ini";

    /// Lists each mod with its files. Empty separators are left out.
    pub fn mods(&self) -> eyre::Result<BTreeMap<FileName, Vec<InnerPath>>> {
        let mut mods = BTreeMap::new();
        for entry in fs_err::read_dir(&self.0)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let files = Self::files(&entry.path())?;
            let name = FileName::from(&entry);

            // Skips an empty separator. Separators holding files get a manifest, with a warning.
            if name.as_ref().to_string_lossy().ends_with(Self::SEPARATOR) {
                if files.is_empty() {
                    continue;
                }
                tracing::warn!(
                    "{} is a separator holding {} files",
                    name.as_ref().display(),
                    files.len()
                );
            }

            mods.insert(name, files);
        }

        Ok(mods)
    }

    /// Lists the paths of the files inside `mod_dir`, in name order.
    fn files(mod_dir: &Path) -> eyre::Result<Vec<InnerPath>> {
        let mut files = Vec::new();
        for entry in WalkDir::new(mod_dir).sort_by_file_name() {
            let entry = entry?;
            let path = entry.relative_path();

            // Keeps only regular files, not directories or symlinks, and leaves out the mod's `meta.ini`.
            if entry.file_type().is_file() && path != Path::new(Self::META_INI) {
                files.push(InnerPath::try_from(path.to_path_buf())?);
            }
        }

        Ok(files)
    }
}

impl TryFrom<&InstanceDir> for ModsDir {
    type Error = eyre::Report;

    fn try_from(instance: &InstanceDir) -> eyre::Result<Self> {
        let dir = instance.join("mods");
        eyre::ensure!(dir.is_dir(), "no mods directory at {}", dir.display());
        Ok(Self(dir))
    }
}
