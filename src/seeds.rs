use std::path::{self, Path, PathBuf};
use std::{borrow::Borrow, collections::BTreeMap};

use serde::Deserialize;

#[derive(Debug, thiserror::Error)]
pub enum SeedPathError {
    #[error("seed path {} is absolute", .0.display())]
    Absolute(PathBuf),
    #[error("seed path {} leads out of its directory", .0.display())]
    LeavesDir(PathBuf),
}

/// A seed's path inside the directory it's copied into, which can't lead out of it.
#[derive(PartialEq, Eq, PartialOrd, Ord, Deserialize)]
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

// lets a map keyed by `SeedPath` be looked up with a `&Path`.
impl Borrow<Path> for SeedPath {
    fn borrow(&self) -> &Path {
        &self.0
    }
}

/// The files `mo2 sync` copies into an instance's prefix and profiles when nothing is at their path yet.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Seeds {
    /// Keyed by the path under the prefix's `drive_c`.
    #[serde(default)]
    pub prefix: BTreeMap<SeedPath, PathBuf>,
    /// Keyed by the path inside each profile.
    #[serde(default)]
    pub profile: BTreeMap<SeedPath, PathBuf>,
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
