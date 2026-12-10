use std::collections::{BTreeMap, BTreeSet};

use crate::{checksum::Crc32, files::InnerPath};

use super::{FileStatus, installation_archive::ArchiveEntry};

/// A mod's archive listing, keyed by path and by CRC.
pub struct Listing {
    by_path: BTreeMap<InnerPath, Crc32>,
    by_crc32: BTreeMap<Crc32, Vec<InnerPath>>,
}

impl Listing {
    /// Compares the mod file at `path` with the installation archive's files. `installed` holds every file path in the mod.
    pub fn classify(
        &self,
        path: &InnerPath,
        crc32: Crc32,
        installed: &BTreeSet<&InnerPath>,
    ) -> FileStatus {
        if path
            .as_ref()
            .extension()
            .is_some_and(|extension| extension == "mohidden")
        {
            return FileStatus::Hidden;
        }
        if self.by_path.is_empty() {
            return FileStatus::Unknown;
        }
        if let Some(&listed) = self.by_path.get(path) {
            return if listed == crc32 {
                FileStatus::Vanilla
            } else {
                FileStatus::Modified
            };
        }

        // Finds the archive files whose CRC matches `crc32`, since these might have been moved from their original path.
        match self.by_crc32.get(&crc32) {
            // Counts the file as moved if no archive file with `crc32` is still installed at its archive path.
            Some(origins) if origins.iter().all(|origin| !installed.contains(origin)) => {
                FileStatus::Vanilla
            }
            _ => FileStatus::Added,
        }
    }
}

impl From<Vec<ArchiveEntry>> for Listing {
    fn from(entries: Vec<ArchiveEntry>) -> Self {
        let mut by_path = BTreeMap::new();
        let mut by_crc32: BTreeMap<Crc32, Vec<InnerPath>> = BTreeMap::new();

        for entry in entries {
            by_crc32
                .entry(entry.crc32)
                .or_default()
                .push(entry.path.clone());
            by_path.insert(entry.path, entry.crc32);
        }
        Self { by_path, by_crc32 }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn path_of(path: &str) -> InnerPath {
        PathBuf::from(path).try_into().unwrap()
    }

    fn listing_of(rows: &[(&str, u64, &str)]) -> Listing {
        rows.iter()
            .map(|&(crc32, size, path)| ArchiveEntry {
                path: path_of(path),
                size,
                crc32: crc32.parse().unwrap(),
            })
            .collect::<Vec<ArchiveEntry>>()
            .into()
    }

    fn status_of(
        listing: &Listing,
        installed: &[InnerPath],
        path: &str,
        crc32: &str,
    ) -> FileStatus {
        listing.classify(
            &path_of(path),
            crc32.parse().unwrap(),
            &installed.iter().collect(),
        )
    }

    #[test]
    fn a_file_is_compared_with_the_archives_file_at_its_path() {
        let listing = listing_of(&[
            ("53CCE1C5", 2_947_857, "SkyUI_SE.bsa"),
            ("C2C1B895", 2_433, "SkyUI_SE.esp"),
        ]);
        let installed = [path_of("SkyUI_SE.bsa"), path_of("SkyUI_SE.esp")];
        let status = |path, crc32| status_of(&listing, &installed, path, crc32);

        assert_eq!(status("SkyUI_SE.esp", "C2C1B895"), FileStatus::Vanilla);
        assert_eq!(status("SkyUI_SE.bsa", "0BADF00D"), FileStatus::Modified);
        assert_eq!(status("SkyUI_SE.ini", "0BADF00D"), FileStatus::Added);
        assert_eq!(
            status("SkyUI_SE.esp.mohidden", "C2C1B895"),
            FileStatus::Hidden
        );
    }

    #[test]
    fn a_file_moved_on_install_is_vanilla() {
        let listing = listing_of(&[
            (
                "6591C95A",
                1_016_832,
                "Papyrus Tweaks 4.1.1/SKSE/Plugins/PapyrusTweaks.dll",
            ),
            (
                "03130133",
                962,
                "Papyrus Tweaks 4.1.1/Scripts/PapyrusTweaks.pex",
            ),
        ]);
        let installed = [
            path_of("SKSE/Plugins/PapyrusTweaks.dll"),
            path_of("Scripts/PapyrusTweaks.pex"),
        ];

        assert_eq!(
            status_of(
                &listing,
                &installed,
                "SKSE/Plugins/PapyrusTweaks.dll",
                "6591C95A"
            ),
            FileStatus::Vanilla
        );
        assert_eq!(
            status_of(
                &listing,
                &installed,
                "Scripts/PapyrusTweaks.pex",
                "0BADF00D"
            ),
            FileStatus::Added
        );
        let both = [
            path_of("Papyrus Tweaks 4.1.1/Scripts/PapyrusTweaks.pex"),
            path_of("Copy.pex"),
        ];
        assert_eq!(
            status_of(&listing, &both, "Copy.pex", "03130133"),
            FileStatus::Added
        );
    }

    #[test]
    fn a_file_without_a_listing_is_unknown() {
        let listing = listing_of(&[]);
        assert_eq!(
            status_of(&listing, &[], "SkyUI_SE.esp", "C2C1B895"),
            FileStatus::Unknown
        );
        assert_eq!(
            status_of(&listing, &[], "SkyUI_SE.esp.mohidden", "C2C1B895"),
            FileStatus::Hidden
        );
    }
}
