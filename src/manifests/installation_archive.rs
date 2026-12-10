use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
};

use color_eyre::eyre;
use serde::{Deserialize, Serialize};
use zip::ZipArchive;

use crate::{checksum::Crc32, files::InnerPath, steam::wine_path::WinePath};

/// A file in a mod's installation archive.
#[derive(Serialize, Deserialize)]
pub struct ArchiveEntry {
    /// The path inside the archive.
    pub path: InnerPath,
    pub size: u64,
    pub crc32: Crc32,
}

/// A mod's installation archive.
#[derive(derive_more::Deref)]
pub struct InstallationArchive(PathBuf);

impl InstallationArchive {
    /// The host path of `installation_file`, either a file in `downloads_dir` or a full Windows path.
    pub fn new(installation_file: &str, downloads_dir: &Path) -> Self {
        let Ok(path) = installation_file.parse::<WinePath>();
        let host = path.on_host(|drive| (drive == 'z').then(|| PathBuf::from("/"))); // Maps `Z:` to `/`. A path without a drive stays relative.
        Self(downloads_dir.join(host)) // Joins a file name onto `downloads_dir`. An absolute path stays unchanged.
    }

    /// Lists the files in the installation archive.
    pub fn list(&self) -> eyre::Result<Vec<ArchiveEntry>> {
        let extension = self
            .extension()
            .and_then(OsStr::to_str)
            .map(str::to_ascii_lowercase);
        match extension.as_deref() {
            Some("zip") => self.list_zip(),
            Some("7z") => self.list_7z(),
            _ => eyre::bail!("only zip and 7z archives can be listed"),
        }
    }

    /// Lists the files in the zip archive, skipping folders.
    fn list_zip(&self) -> eyre::Result<Vec<ArchiveEntry>> {
        let mut archive = ZipArchive::new(fs_err::File::open(&self.0)?)?;
        let mut entries = Vec::new();
        for index in 0..archive.len() {
            let file = archive.by_index_raw(index)?;
            if file.is_dir() {
                continue;
            }

            entries.push(ArchiveEntry {
                path: PathBuf::from(file.name()?.as_ref()).try_into()?,
                size: file.size(),
                crc32: file.crc32().into(),
            });
        }
        Ok(entries)
    }

    /// Lists the files in the 7z archive, skipping folders.
    fn list_7z(&self) -> eyre::Result<Vec<ArchiveEntry>> {
        let archive = sevenz_rust2::Archive::open(&self.0)?;
        let mut entries = Vec::new();
        // Skips folders and empty files, which have no CRC.
        for file in archive.files.iter().filter(|file| file.has_crc) {
            entries.push(ArchiveEntry {
                path: PathBuf::from(&file.name).try_into()?,
                size: file.size,
                crc32: u32::try_from(file.crc)?.into(),
            });
        }
        Ok(entries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_archive_is_found_by_name_or_by_its_full_windows_path() {
        let downloads = Path::new("/games/skyrim/downloads");
        assert_eq!(
            InstallationArchive::new("SkyUI-12604-6-11-1778020881.zip", downloads).0,
            downloads.join("SkyUI-12604-6-11-1778020881.zip")
        );
        assert_eq!(
            InstallationArchive::new("Z:/home/user/downloads/SKSE 30379 2.3.1.7z", downloads).0,
            PathBuf::from("/home/user/downloads/SKSE 30379 2.3.1.7z")
        );
    }
}
