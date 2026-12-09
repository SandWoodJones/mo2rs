pub mod links;
pub mod tsv;

use std::path::{self, Path, PathBuf};
use std::{borrow::Borrow, io, os::unix::fs::PermissionsExt};

use atomic_write_file::AtomicWriteFile;
use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
#[error("{} isn't a single file name", .0.display())]
pub struct FileNameError(pub PathBuf);

/// The name of one entry in a directory, which can't lead out of it.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, derive_more::AsRef)]
#[serde(try_from = "PathBuf")]
#[as_ref(Path)]
pub struct FileName(PathBuf);

impl FileName {
    /// Prefixes `path` with `self`.
    pub fn join(&self, path: &InnerPath) -> InnerPath {
        InnerPath(self.0.join(&path.0)) // Skips `InnerPath`'s check as a file name followed by an inner path can't lead out of a directory.
    }
}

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

// A name read from a directory is always a single file name, so `from` skips the check.
impl From<&fs_err::DirEntry> for FileName {
    fn from(entry: &fs_err::DirEntry) -> Self {
        Self(PathBuf::from(entry.file_name()))
    }
}

#[derive(Debug, thiserror::Error)]
pub enum InnerPathError {
    #[error("path {} is absolute", .0.display())]
    Absolute(PathBuf),
    #[error("path {} leads out of its directory", .0.display())]
    LeavesDir(PathBuf),
}

/// A path inside a directory, which can't lead out of it.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, derive_more::AsRef)]
#[serde(try_from = "PathBuf")]
#[as_ref(Path)]
pub struct InnerPath(PathBuf);

impl TryFrom<PathBuf> for InnerPath {
    type Error = InnerPathError;

    fn try_from(path: PathBuf) -> Result<Self, InnerPathError> {
        if path.is_absolute() {
            Err(InnerPathError::Absolute(path))
        } else if path
            .components()
            .any(|component| component == path::Component::ParentDir)
        {
            Err(InnerPathError::LeavesDir(path))
        } else {
            Ok(Self(path))
        }
    }
}

// Makes a map keyed by `InnerPath` searchable with a `&Path`.
impl Borrow<Path> for InnerPath {
    fn borrow(&self) -> &Path {
        &self.0
    }
}

/// Operations `mo2` runs on paths.
pub trait PathExt {
    /// Lists the directory's entries in name order, or none if it doesn't exist.
    fn entries(&self) -> io::Result<Vec<PathBuf>>;
    /// Removes whatever is at the path, if anything.
    fn remove(&self) -> io::Result<()>;
    /// Copies the file or directory to `destination`, making the copy writable by its owner.
    fn copy_writable(&self, destination: &Path) -> io::Result<()>;
    /// Creates the path with `create` unless something is already there.
    fn seed_with(&self, create: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()>;
    /// Copies the file to `destination`, replacing `destination` only once the copy is finished.
    fn copy_atomic(&self, destination: &Path) -> io::Result<()>;
    /// `true` if the path is a single file name.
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
            .map(|entry| entry.map(|entry| entry.path())) // Turns each `Ok` entry into its path. `Err`s pass through.
            .collect::<io::Result<Vec<PathBuf>>>()?; // Stops at the first `Err`.
        paths.sort();
        Ok(paths)
    }

    fn remove(&self) -> io::Result<()> {
        // `symlink_metadata` doesn't follow links, so a link to a directory is deleted as a file and the directory is left alone.
        match fs_err::symlink_metadata(self) {
            Ok(metadata) if metadata.is_dir() => fs_err::remove_dir_all(self),
            Ok(_) => fs_err::remove_file(self),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }

    fn copy_writable(&self, destination: &Path) -> io::Result<()> {
        // Copies of read-only files are also read-only.
        let extra_mode = if self.is_dir() {
            fs_err::create_dir_all(destination)?;
            for entry in fs_err::read_dir(self)? {
                let entry = entry?;
                entry
                    .path()
                    .copy_writable(&destination.join(entry.file_name()))?;
            }
            0o700 // Owner read, write and execute.
        } else {
            // `fs::copy` can't open a read-only file an older copy left behind.
            Self::remove(destination)?;
            fs_err::copy(self, destination)?;
            0o200 // Owner write.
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
            .map_or(Ok(()), fs_err::create_dir_all) // Creates the parent directories, or is `Ok` if `self` has no parent.
            .and_then(|()| create(self)) // Calls `create` only if the directories were created.
    }

    fn copy_atomic(&self, destination: &Path) -> io::Result<()> {
        let mut copy = AtomicWriteFile::open(destination)?;
        io::copy(&mut fs_err::File::open(self)?, &mut copy)?;
        copy.commit() // Moves the finished copy over `destination`. An interrupted copy never lands.
    }

    fn is_file_name(&self) -> bool {
        self.file_name() == Some(self.as_os_str()) // True only when the path's last component is the whole path: `a` passes, `a/b`, `..` and `/` don't.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_inner_path_leading_out_of_its_directory_is_rejected() {
        assert!(matches!(
            InnerPath::try_from(PathBuf::from("/etc/passwd")),
            Err(InnerPathError::Absolute(_))
        ));
        assert!(matches!(
            InnerPath::try_from(PathBuf::from("users/../../windows/win.ini")),
            Err(InnerPathError::LeavesDir(_))
        ));
    }

    #[test]
    fn a_file_name_must_be_one_entry() {
        for name in ["", ".", "..", "/home/user", "../mods", "a/b"] {
            assert!(FileName::try_from(PathBuf::from(name)).is_err());
        }
        assert!(FileName::try_from(PathBuf::from(r"a\b")).is_ok());
    }
}
