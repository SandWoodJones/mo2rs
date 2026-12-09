use std::path::{Path, PathBuf};
use std::{collections::BTreeMap, fs::Metadata, time::SystemTime};

use color_eyre::eyre;
use serde::{Deserialize, Serialize};

use crate::{checksum::Crc32, files::tsv::Tsv};

/// A file's size and modification time.
#[derive(PartialEq, Eq)]
pub struct FileStamp {
    pub size: u64,
    pub modified_ns: u128,
}

impl TryFrom<&Metadata> for FileStamp {
    type Error = eyre::Report;

    fn try_from(metadata: &Metadata) -> eyre::Result<Self> {
        Ok(Self {
            size: metadata.len(),
            modified_ns: metadata
                .modified()?
                .duration_since(SystemTime::UNIX_EPOCH)?
                .as_nanos(),
        })
    }
}

/// A file's CRC from the last snapshot, stored with its size and modification time at that snapshot.
#[derive(Serialize, Deserialize)]
struct CachedCrc {
    path: PathBuf,
    size: u64,
    modified_ns: u128,
    crc32: Crc32,
}

impl CachedCrc {
    const fn stamp(&self) -> FileStamp {
        FileStamp {
            size: self.size,
            modified_ns: self.modified_ns,
        }
    }
}

/// The CRCs computed during the last snapshot, reused for files whose stamp hasn't changed.
pub struct CrcCache {
    old: BTreeMap<PathBuf, CachedCrc>,
    new: Vec<CachedCrc>,
}

impl CrcCache {
    /// The cache file's name in an instance dir.
    pub const FILE: &str = ".mo2-crc-cache.tsv";

    /// Reads the cache at `path`, or starts empty if it is missing or unreadable.
    pub fn load(path: &Path) -> Self {
        // Indexes the last snapshot's rows by path.
        let old = Tsv::read(path)
            .unwrap_or_default() // Empty when the file is missing or unreadable, so every CRC is computed again.
            .into_iter()
            .map(|cached: CachedCrc| (cached.path.clone(), cached))
            .collect();
        Self {
            old,
            new: Vec::new(),
        }
    }

    /// Returns the CRC of the file at `path`, reused from the cache if `stamp` is unchanged, or computed otherwise. Also records the CRC for the next snapshot to reuse.
    pub fn crc(
        &mut self,
        path: PathBuf,
        stamp: FileStamp,
        compute: impl FnOnce() -> eyre::Result<Crc32>,
    ) -> eyre::Result<Crc32> {
        // Takes the cached CRC only while the file's size and modification time match the cached ones.
        let crc32 = match self.old.get(&path) {
            Some(cached) if cached.stamp() == stamp => cached.crc32,
            _ => compute()?,
        };

        self.new.push(CachedCrc {
            path,
            size: stamp.size,
            modified_ns: stamp.modified_ns,
            crc32,
        });
        Ok(crc32)
    }

    /// Counts the CRCs this snapshot reused from the cache.
    pub fn hits(&self) -> usize {
        // Counts this snapshot's files whose stamp matched their row in the old cache.
        self.new
            .iter()
            .filter(|new| {
                self.old
                    .get(&new.path)
                    .is_some_and(|old| old.stamp() == new.stamp())
            })
            .count()
    }

    /// Writes the CRCs of this snapshot to `path`.
    pub fn save(&self, path: &Path) -> eyre::Result<()> {
        Tsv::write(path, &self.new)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_file_with_its_old_stamp_reuses_the_cached_crc() {
        let stamp = FileStamp {
            size: 1_203_393,
            modified_ns: 1_796_738_551_055_130_786,
        };
        let cached = CachedCrc {
            path: PathBuf::from("Cleaned AE Masters/ccbgssse001-fish.esm"),
            size: stamp.size,
            modified_ns: stamp.modified_ns,
            crc32: "6B3BE132".parse().unwrap(),
        };
        let mut cache = CrcCache {
            old: BTreeMap::from([(cached.path.clone(), cached)]),
            new: Vec::new(),
        };
        let path = PathBuf::from("Cleaned AE Masters/ccbgssse001-fish.esm");
        let recomputed: Crc32 = "70E3300E".parse().unwrap();
        let touched = FileStamp {
            modified_ns: stamp.modified_ns + 1,
            ..stamp
        };

        assert_eq!(
            cache.crc(path.clone(), stamp, || Ok(recomputed)).unwrap(),
            "6B3BE132".parse().unwrap()
        );
        assert_eq!(
            cache.crc(path, touched, || Ok(recomputed)).unwrap(),
            recomputed
        );
        assert_eq!(cache.hits(), 1);
    }
}
