use std::collections::{BTreeMap, BTreeSet};
use std::{fmt, path::Path};

use bytesize::ByteSize;
use color_eyre::eyre::{self, Context};

use crate::checksum::{Crc32, Sha256};
use crate::files::{FileName, InnerPath};
use crate::instance::dir::InstanceDir;

use super::crc_cache::{CrcCache, FileStamp};
use super::{
    FileStatus, ManifestEntry, Manifests, blobs::Blobs, installation_archive::InstallationArchive,
    listing::Listing, meta_ini::MetaIni, mods_dir::ModsDir,
};

/// The number of files with each status.
#[derive(Default)]
struct StatusCounts(BTreeMap<FileStatus, usize>);

impl Extend<FileStatus> for StatusCounts {
    fn extend<T: IntoIterator<Item = FileStatus>>(&mut self, statuses: T) {
        for status in statuses {
            let count = self.0.entry(status).or_default();
            *count = count.saturating_add(1);
        }
    }
}

// Writes a `<count> <status>` list. Statuses no file has are left out.
impl fmt::Display for StatusCounts {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        let counts: Vec<String> = self
            .0
            .iter()
            .map(|(status, count)| format!("{count} {status}"))
            .collect();
        formatter.write_str(&counts.join(", "))
    }
}

/// The `mo2 snapshot` command, recording every file of an instance's mods in manifests.
pub struct Snapshot;

impl Snapshot {
    /// Writes a manifest for every mod in `dir`, and copies files no installation archive can restore into the blob store.
    pub fn take(dir: &InstanceDir) -> eyre::Result<()> {
        let mods_dir = ModsDir::try_from(dir)?;
        let mods = mods_dir.mods()?;

        // Stops on an empty mods directory, where `remove_stale` would count every mod as uninstalled and delete all manifests.
        eyre::ensure!(
            !mods.is_empty(),
            "no mods in {}, manifests will be kept",
            mods_dir.display()
        );

        let manifests = Manifests::from(dir);
        let removed = manifests.remove_stale(mods.keys())?;

        let cache_path = dir.join(CrcCache::FILE);
        let mut cache = CrcCache::load(&cache_path); // Loads the CRCs from the last snapshot, so unchanged files aren't read again.
        let blobs = manifests.blobs();
        let downloads_dir = dir.join("downloads");

        let mut kept: BTreeSet<Sha256> = BTreeSet::new(); // The SHA-256 of every blob named in a manifest.
        let mut not_kept: Vec<u64> = Vec::new(); // The size of every file with no source that was too big to be kept.
        let mut statuses = StatusCounts::default();

        // Writes each mod's manifest from its files.
        for (name, files) in &mods {
            let listing =
                Self::list_archive(&mods_dir.join(name), name, &downloads_dir, &manifests)?;
            let entries = Self::entries(
                &mods_dir.join(name),
                files,
                name,
                &listing,
                &mut cache,
                &blobs,
            )
            .wrap_err_with(|| format!("failed to snapshot {}", name.as_ref().display()))?;
            manifests.write(name, &entries)?;

            statuses.extend(entries.iter().map(|entry| entry.status));
            // Records which blobs this mod's manifest uses, so `prune` doesn't delete them.
            kept.extend(entries.iter().filter_map(|entry| entry.sha256));
            // Adds the size of each file with no source that got no blob, for the report.
            not_kept.extend(
                entries
                    .iter()
                    .filter(|entry| entry.status.lacks_source() && entry.sha256.is_none()) // Keeps files with no source that were too big for the blob store.
                    .map(|entry| entry.size),
            );
        }

        let file_count: usize = mods.values().map(Vec::len).sum();
        let pruned = blobs.prune(&kept)?; // Deletes the blobs of files that were removed or changed since an earlier snapshot.
        cache.save(&cache_path)?; // Saves this snapshot's CRCs for the next `mo2 snapshot` run to reuse.

        tracing::info!(
            "{} mods, {file_count} files, {} unchanged, {removed} stale manifests removed\n{}\n{} blobs kept, {pruned} pruned",
            mods.len(),
            cache.hits(),
            statuses,
            kept.len()
        );

        if !not_kept.is_empty() {
            tracing::info!(
                "{} files over {} with no source, {} not kept",
                not_kept.len(),
                ByteSize(Blobs::CEILING),
                ByteSize(not_kept.iter().sum())
            );
        }

        Ok(())
    }

    /// Lists and saves the listing for the installation archive of the mod at `mod_dir`. A missing or unreadable archive falls back to the saved listing.
    fn list_archive(
        mod_dir: &Path,
        mod_name: &FileName,
        downloads_dir: &Path,
        manifests: &Manifests,
    ) -> eyre::Result<Listing> {
        let meta_ini = MetaIni::read(&mod_dir.join(MetaIni::FILE))?;
        let archive = meta_ini
            .installation_file()
            .map(|file| InstallationArchive::new(file, downloads_dir))
            .filter(|archive| archive.is_file()); // Drops archives deleted from `downloads_dir`.
        let Some(archive) = archive else {
            return Ok(manifests.read_source(mod_name)?.into());
        };

        match archive.list() {
            Ok(entries) => {
                manifests.write_source(mod_name, &entries)?;
                Ok(entries.into())
            }
            Err(error) => {
                tracing::warn!(
                    "{}: can't be listed, using the recorded listing: {error:#}",
                    archive.display()
                );
                Ok(manifests.read_source(mod_name)?.into())
            }
        }
    }

    /// Builds the manifest entries of `files` in the mod at `mod_dir`, compared with `listing`. Stores a blob of each file with no source up to `Blobs::CEILING`.
    fn entries(
        mod_dir: &Path,
        files: &[InnerPath],
        name: &FileName,
        listing: &Listing,
        cache: &mut CrcCache,
        blobs: &Blobs,
    ) -> eyre::Result<Vec<ManifestEntry>> {
        let installed: BTreeSet<&InnerPath> = files.iter().collect();
        files
            .iter()
            .map(|path| {
                let file = mod_dir.join(path);
                let metadata = fs_err::metadata(&file)?;

                // Reuses the CRC from the last snapshot if the file's size and modification time are unchanged, otherwise computes it.
                let crc32 = cache.crc(
                    name.as_ref().join(path), // Keys the cache by the path inside the mods directory.
                    FileStamp::try_from(&metadata)?,
                    || Crc32::of(fs_err::File::open(&file)?),
                )?;

                let status = listing.classify(path, crc32, &installed);
                // Copies the file into the blob store if it has no source and fits under `Blobs::CEILING`. `sha256` holds the copy's SHA-256, or `None` if the file wasn't copied.
                let sha256 = if Blobs::keeps(status, metadata.len()) {
                    Some(blobs.store(&file)?)
                } else {
                    None
                };

                Ok(ManifestEntry {
                    path: path.clone(),
                    size: metadata.len(),
                    crc32,
                    status,
                    sha256,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_count_leave_out_statuses_no_file_has() {
        let mut counts = StatusCounts::default();
        counts.extend([FileStatus::Added, FileStatus::Vanilla, FileStatus::Vanilla]);
        assert_eq!(counts.to_string(), "2 vanilla, 1 added");
    }
}
