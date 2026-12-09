use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use bytesize::ByteSize;
use color_eyre::eyre::{self, Context};
use walkdir::WalkDir;

use crate::checksum::{Crc32, Sha256};
use crate::files::{FileName, InnerPath};
use crate::instance::dir::InstanceDir;

use super::crc_cache::{CrcCache, FileStamp};
use super::{ManifestEntry, Manifests, Status, blobs::Blobs};

/// The `mo2 snapshot` command, recording every file of an instance's mods in manifests.
pub struct Snapshot;

impl Snapshot {
    /// The name suffix of a separator, an empty mod MO2 shows as a heading in its mod list.
    const SEPARATOR: &str = "_separator";
    /// The settings file MO2 keeps in each mod's root and rewrites itself. Left out of manifests.
    const META_INI: &str = "meta.ini";

    /// Writes a manifest for every mod in `dir`, and copies files no download can restore into the blob store.
    pub fn take(dir: &InstanceDir) -> eyre::Result<()> {
        let mods_dir = dir.join("mods");
        eyre::ensure!(
            mods_dir.is_dir(),
            "no mods directory at {}",
            mods_dir.display()
        );

        let mods = Self::mods(&mods_dir)?;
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

        let mut kept: BTreeSet<Sha256> = BTreeSet::new(); // The SHA-256 of every blob named in a manifest.
        let mut not_kept: Vec<u64> = Vec::new(); // The size of every file with no source that was too big to be kept.

        // Writes each mod's manifest from its files.
        for (name, files) in &mods {
            let entries = Self::entries(&mods_dir.join(name), files, name, &mut cache, &blobs)
                .wrap_err_with(|| format!("failed to snapshot {}", name.as_ref().display()))?;
            manifests.write(name, &entries)?;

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
        let pruned = blobs.prune(&kept)?; // Deletes the blobs of files taht were removed or changed since an earlier snapshot.
        cache.save(&cache_path)?; // Saves this snapshot's CRCs for the next `mo2 snapshot` run to reuse.

        tracing::info!(
            "{} mods, {file_count} files, {} unchanged, {removed} stale manifests removed\n{} blobs kept, {pruned} pruned",
            mods.len(),
            cache.hits(),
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

    /// Lists each mod in `mods_dir` with its files. Empty separators are left out.
    fn mods(mods_dir: &Path) -> eyre::Result<BTreeMap<FileName, Vec<InnerPath>>> {
        let mut mods = BTreeMap::new();
        for entry in fs_err::read_dir(mods_dir)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let files = Self::files(&entry.path())?;
            let name = FileName::from(&entry);

            // Skips an empty separator. Separators holding files get a manifest, with a warning.
            if name.as_ref().to_string_lossy().ends_with(Self::SEPARATOR) {
                if files.is_empty() {
                    continue;
                }
                tracing::warn!(
                    "snapshotting {}, which is a separator holding {} files",
                    name.as_ref().display(),
                    files.len()
                );
            }

            mods.insert(name, files);
        }

        Ok(mods)
    }

    /// Lists the paths of the files inside `mod_dir`, in name order.
    fn files(mod_dir: &Path) -> eyre::Result<Vec<InnerPath>> {
        let mut files = Vec::new();
        for entry in WalkDir::new(mod_dir).sort_by_file_name() {
            let entry = entry?;
            let path = entry.relative_path();

            // Keeps only regular files, not directories or symlinks, and leaves out the mod's `meta.ini`.
            if entry.file_type().is_file() && path != Path::new(Self::META_INI) {
                files.push(InnerPath::try_from(path.to_path_buf())?);
            }
        }

        Ok(files)
    }

    /// Builds the manifest entries of `files` in the mod at `mod_dir`. Stores a blob of each file with no source that fits under `Blobs::CEILING`.
    fn entries(
        mod_dir: &Path,
        files: &[InnerPath],
        name: &FileName,
        cache: &mut CrcCache,
        blobs: &Blobs,
    ) -> eyre::Result<Vec<ManifestEntry>> {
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

                let status = Status::from(path.as_ref());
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
