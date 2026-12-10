use serde::{Deserialize, Serialize};

use crate::checksum::{Crc32, Sha256};
use crate::files::InnerPath;

use super::FileStatus;

/// A mod file's row in its mod's manifest, as `mo2 snapshot` records it.
#[derive(Serialize, Deserialize)]
pub struct ManifestEntry {
    /// The path inside the mod's directory.
    pub path: InnerPath,
    pub size: u64,
    pub crc32: Crc32,
    pub status: FileStatus,
    /// The SHA-256 of the file's kept copy in the blob store, if it has one.
    pub sha256: Option<Sha256>,
}
