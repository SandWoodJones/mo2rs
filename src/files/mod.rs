pub mod links;

use std::path::{Path, PathBuf};
use std::{io, os::unix::fs::PermissionsExt};

use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
#[error("{} isn't a single file name", .0.display())]
pub struct FileNameError(pub PathBuf);

/// The name of one entry in a directory, which can't lead out of it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "PathBuf")]
pub struct FileName(PathBuf);

impl TryFrom<PathBuf> for FileName {
    type Error = FileNameError;

    fn try_from(name: PathBuf) -> Result<Self, Self::Error> {
        if name.is_file_name() {
            Ok(Self(name))
        } else {
            Err(FileNameError(name))
        }
    }
}

// a name read from a directory is always a single file name.
impl From<&fs_err::DirEntry> for FileName {
    fn from(entry: &fs_err::DirEntry) -> Self {
        Self(PathBuf::from(entry.file_name()))
    }
}

impl AsRef<Path> for FileName {
    fn as_ref(&self) -> &Path {
        &self.0
    }
}

/// Operations `mo2` runs on paths.
pub trait PathExt {
    /// Lists this directory's entries in name order, or none if it doesn't exist.
    fn entries(&self) -> io::Result<Vec<PathBuf>>;
    /// Removes whatever is at this path, if anything.
    fn remove(&self) -> io::Result<()>;
    /// Copies this file or directory to `destination`, making the copy writable by its owner.
    fn copy_writable(&self, destination: &Path) -> io::Result<()>;
    /// Creates this path with `create` unless something is already there.
    fn seed_with(&self, create: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()>;
    /// Whether this path is a single file name.
    fn is_file_name(&self) -> bool;
}

impl PathExt for Path {
    fn entries(&self) -> io::Result<Vec<PathBuf>> {
        let entries = match fs_err::read_dir(self) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };

        let mut paths = entries
            .map(|entry| entry.map(|entry| entry.path())) // each item is an `io::Result<DirEntry>` which we `map`, turning an `Ok` into its path. `Err`s passthrough.
            .collect::<io::Result<Vec<PathBuf>>>()?; // stops at the first `Err`.
        paths.sort();
        Ok(paths)
    }

    fn remove(&self) -> io::Result<()> {
        match fs_err::symlink_metadata(self) {
            Ok(metadata) if metadata.is_dir() => fs_err::remove_dir_all(self),
            Ok(_) => fs_err::remove_file(self),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn copy_writable(&self, destination: &Path) -> io::Result<()> {
        // copies of read-only files are also read-only.
        let extra_mode = if self.is_dir() {
            fs_err::create_dir_all(destination)?;
            for entry in fs_err::read_dir(self)? {
                let entry = entry?;
                entry
                    .path()
                    .copy_writable(&destination.join(entry.file_name()))?;
            }
            0o700 // owner read, write and execute.
        } else {
            // `fs::copy` can't open a read-only file an older copy left behind.
            Self::remove(destination)?;
            fs_err::copy(self, destination)?;
            0o200 // owner write.
        };

        let mut permissions = fs_err::metadata(destination)?.permissions();
        permissions.set_mode(permissions.mode() | extra_mode);
        fs_err::set_permissions(destination, permissions)
    }

    fn seed_with(&self, create: impl FnOnce(&Self) -> io::Result<()>) -> io::Result<()> {
        if self.exists() {
            return Ok(());
        }

        tracing::info!("seeding {}", self.display());
        self.parent()
            .map_or(Ok(()), fs_err::create_dir_all) // creates the parent directories, or is `Ok` if `self` has no parent.
            .and_then(|()| create(self)) // creates only if the directories were created.
    }

    fn is_file_name(&self) -> bool {
        self.file_name() == Some(self.as_os_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_name_must_be_one_entry() {
        for name in ["", ".", "..", "/home/user", "../mods", "a/b"] {
            assert!(FileName::try_from(PathBuf::from(name)).is_err());
        }
        assert!(FileName::try_from(PathBuf::from(r"a\b")).is_ok());
    }
}
