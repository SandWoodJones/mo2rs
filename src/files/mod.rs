pub mod links;

use std::path::{Path, PathBuf};
use std::{io, os::unix::fs::PermissionsExt};

/// Filesystem operations `sync` and `teardown` run on paths.
pub trait PathExt {
    /// Lists this directory's entries in name order, or none if it doesn't exist.
    fn entries(&self) -> io::Result<Vec<PathBuf>>;
    /// Removes whatever is at this path, if anything.
    fn remove(&self) -> io::Result<()>;
    /// Copies this file or directory to `destination`, making the copy writable by its owner.
    fn copy_writable(&self, destination: &Path) -> io::Result<()>;
    /// Creates this path with `create` unless something is already there.
    fn seed_with(&self, create: impl FnOnce(&Path) -> io::Result<()>) -> io::Result<()>;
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
}
