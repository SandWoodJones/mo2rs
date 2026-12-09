use std::path::{Path, PathBuf};
use std::{collections::BTreeSet, ffi::OsStr, io};

use atomic_write_file::AtomicWriteFile;
use color_eyre::eyre;

use crate::checksum::Sha256;
use crate::files::PathExt;

use super::Status;

/// The blob store in an instance's `manifests` directory, keeping copies of files no download can restore, each named by its SHA-256.
pub struct Blobs {
    pub dir: PathBuf,
}

impl Blobs {
    /// The largest file `keeps` accepts, 4 MiB.
    pub const CEILING: u64 = 4 << 20;

    pub const fn keeps(status: Status, size: u64) -> bool {
        status.lacks_source() && size <= Self::CEILING
    }

    /// Keeps a copy of `file` unless one is already stored, returning its SHA-256.
    pub fn store(&self, file: &Path) -> eyre::Result<Sha256> {
        let sha256 = Sha256::of(fs_err::File::open(file)?)?;
        let blob = self.dir.join(sha256.to_string());

        // A blob of the same name is guaranteed to hold the same bytes.
        if !blob.exists() {
            fs_err::create_dir_all(&self.dir)?; // Creates the store on first use.
            let mut copy = AtomicWriteFile::open(&blob)?;
            io::copy(&mut fs_err::File::open(file)?, &mut copy)?;
            copy.commit()?; // Only moves the copy when it is finished. An interrupted copy never lands.
        }
        Ok(sha256)
    }

    /// Deletes every blob not in `kept`, returning how many were deleted.
    pub fn prune(&self, kept: &BTreeSet<Sha256>) -> eyre::Result<usize> {
        // Lists the files in the store that no kept SHA-256 names, stray files included.
        let unreferenced: Vec<PathBuf> = self
            .dir
            .entries()?
            .into_iter()
            .filter(|blob| {
                !blob
                    .file_name()
                    .and_then(OsStr::to_str) // Reads the name as text, or `None` if it isn't UTF-8.
                    .and_then(|name| name.parse::<Sha256>().ok()) // Reads the name as a SHA-256, or `None` if it isn't one.
                    .is_some_and(|sha256| kept.contains(&sha256)) // Checks that `kept` holds the SHA-256. A `None` fails the check, so a stray file is deleted too.
            })
            .collect();

        for blob in &unreferenced {
            blob.remove()?;
        }
        Ok(unreferenced.len())
    }
}
