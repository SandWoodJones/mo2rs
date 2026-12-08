use std::path::{self, Path, PathBuf};
use std::{borrow::Borrow, collections::BTreeMap, io};

use serde::Deserialize;

use crate::{files::PathExt, steam::game::Game};

use super::InstanceDir;

#[derive(Debug, thiserror::Error)]
pub enum SeedPathError {
    #[error("seed path {} is absolute", .0.display())]
    Absolute(PathBuf),
    #[error("seed path {} leads out of its directory", .0.display())]
    LeavesDir(PathBuf),
}

/// A seed's path inside the directory it's copied into, which can't lead out of it.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "PathBuf")]
pub struct SeedPath(PathBuf);

impl TryFrom<PathBuf> for SeedPath {
    type Error = SeedPathError;

    fn try_from(path: PathBuf) -> Result<Self, SeedPathError> {
        if path.is_absolute() {
            Err(SeedPathError::Absolute(path))
        } else if path
            .components()
            .any(|component| component == path::Component::ParentDir)
        {
            Err(SeedPathError::LeavesDir(path))
        } else {
            Ok(Self(path))
        }
    }
}

impl AsRef<Path> for SeedPath {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

// Makes a map keyed by `SeedPath` searchable with a `&Path`.
impl Borrow<Path> for SeedPath {
    fn borrow(&self) -> &Path {
        &self.0
    }
}

/// The files `mo2 sync` copies into an instance's prefix and profiles when nothing is at their path yet.
#[derive(Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seeds {
    /// Keyed by the path under the prefix's `drive_c`.
    #[serde(default)]
    pub prefix: BTreeMap<SeedPath, PathBuf>,
    /// Keyed by the path inside each profile.
    #[serde(default)]
    pub profile: BTreeMap<SeedPath, PathBuf>,
}

impl Seeds {
    /// Each prefix seed's file, keyed by its path under `drive_c`.
    pub fn prefix_files(&self) -> BTreeMap<PathBuf, PathBuf> {
        self.prefix
            .iter()
            .map(|(path, file)| (path.as_ref().to_path_buf(), file.clone())) // Turns each `SeedPath` key into a plain `PathBuf` for the stamp.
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
    fn copy_into(seeds: &BTreeMap<SeedPath, PathBuf>, dir: &Path) -> io::Result<()> {
        for (path, file) in seeds {
            dir.join(path).seed_with(|path| file.copy_writable(path))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seed_paths_leading_out_of_their_directory_are_rejected() {
        assert!(matches!(
            SeedPath::try_from(PathBuf::from("/etc/passwd")),
            Err(SeedPathError::Absolute(_))
        ));
        assert!(matches!(
            SeedPath::try_from(PathBuf::from("users/../../windows/win.ini")),
            Err(SeedPathError::LeavesDir(_))
        ));
    }
}
