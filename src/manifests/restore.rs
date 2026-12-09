use std::io;
use std::path::Path;

use color_eyre::eyre::{self, OptionExt};

use crate::checksum::Sha256;
use crate::files::{FileName, InnerPath, PathExt};
use crate::instance::{dir::InstanceDir, running::RunningModOrganizer};

use super::blobs::{BlobState, Blobs};
use super::{Manifests, ModManifests, entry::ManifestEntry, mods_dir::ModsDir};

/// A mod file to restore from its backup.
struct Restoration {
    /// The mod file's path inside the mods directory.
    path: InnerPath,
    /// The SHA-256 of the file's backup in the blob store.
    backup: Sha256,
}

/// The `mo2 restore` command replaces changed or missing mod files with their backups from the blob store.
pub struct Restore {
    recorded: ModManifests,
    mods_dir: ModsDir,
    blobs: Blobs,
}

impl Restore {
    /// Lists `mod_name`'s files that differ from their backups, copying the backups over those files if `apply`. Covers every mod if no `mod_name` is given, and only `path` if `path` is `Some`.
    pub fn run(
        dir: &InstanceDir,
        mod_name: Option<&FileName>,
        path: Option<&InnerPath>,
        apply: bool,
    ) -> eyre::Result<()> {
        let manifests = Manifests::from(dir);
        let restore = Self {
            recorded: manifests.read_all()?,
            mods_dir: ModsDir::try_from(dir)?,
            blobs: manifests.blobs(),
        };
        // Fails if `mod_name` was specified but can't be restored.
        if let Some(name) = mod_name {
            restore.check_named(name, path)?;
        }

        let restorations = restore.collect_restorations(mod_name, path)?;
        restore.check_backups(&restorations)?;
        if restorations.is_empty() {
            tracing::info!("all backed-up files are unchanged");
        } else if apply {
            restore.write(&restorations)?;
        } else {
            Self::preview(&restorations);
        }

        Ok(())
    }

    /// Fails if `name` has no manifest or no directory, or if `name`'s manifest lists no backup for the given `path`.
    fn check_named(&self, name: &FileName, path: Option<&InnerPath>) -> eyre::Result<()> {
        let shown = name.as_ref().display();

        // Finds `name`'s manifest entries in `recorded`. Fails if `name` has no manifest.
        let entries = self.recorded.get(name).ok_or_else(|| {
            eyre::eyre!("{shown}: mod has no manifest, run `mo2 snapshot` to record it")
        })?;
        // Fails if the mods directory holds no `name` directory, usually because the mod was uninstalled.
        eyre::ensure!(
            self.mods_dir.join(name).is_dir(),
            "{shown}: has a manifest, but its directory was not found"
        );

        // Checks `path` against `name`'s manifest if a `path` was given.
        if let Some(path) = path {
            let shown = name.join(path).as_ref().display().to_string();
            // Fails if `name`'s manifest doesn't list `path`.
            let entry = entries
                .iter()
                .find(|entry| entry.path == *path)
                .ok_or_eyre(format!("{shown}: not listed in the manifest"))?;
            // Fails if `path` has no backup, usually because `path` can be restored by download or because the file is over the size limit.
            eyre::ensure!(
                entry.sha256.is_some(),
                "{shown}: has no backup, reinstall the mod to restore it"
            );
        }
        Ok(())
    }

    /// Lists the files to restore in `mod_name`, or in every mod if no `mod_name` was specified.
    fn collect_restorations(
        &self,
        mod_name: Option<&FileName>,
        path: Option<&InnerPath>,
    ) -> io::Result<Vec<Restoration>> {
        let mut restorations = Vec::new();
        // Collects the changed or missing files for all mods, or for a specific mod if `mod_name` was specified.
        for (name, entries) in &self.recorded {
            if mod_name.is_none_or(|wanted| wanted == name) {
                restorations.extend(self.mod_restorations(name, entries, path)?);
            }
        }

        Ok(restorations)
    }

    /// Collects the restorations for `name`'s files. Skips `name` with a warning if `name`'s directory is missing.
    fn mod_restorations(
        &self,
        name: &FileName,
        entries: &[ManifestEntry],
        path: Option<&InnerPath>,
    ) -> io::Result<Vec<Restoration>> {
        let directory = self.mods_dir.join(name);
        // Skips an uninstalled mod as restoring its backed-up files alone would recreate a partial mod.
        if !directory.is_dir() {
            tracing::warn!(
                "{}: has a manifest, but its directory was not found, skipped",
                name.as_ref().display()
            );
            return Ok(Vec::new());
        }

        // Keeps every entry if no `path` is given, otherwise keeps ONLY `path`'s entry.
        let entries: Vec<&ManifestEntry> = entries
            .iter()
            .filter(|entry| path.is_none_or(|path| *path == entry.path))
            .collect();
        for lost in Self::lost(&directory, name, &entries) {
            tracing::warn!(
                "{}: missing and has no backup, reinstall the mod to restore it",
                lost.as_ref().display()
            );
        }
        Self::plan(&directory, name, &entries)
    }

    /// Lists the backed-up files in `entries` that are missing from `directory` or changed.
    fn plan(
        directory: &Path,
        name: &FileName,
        entries: &[&ManifestEntry],
    ) -> io::Result<Vec<Restoration>> {
        let mut restorations = Vec::new();
        for entry in entries {
            let Some(sha256) = entry.sha256 else {
                continue; // Skips files with no backup.
            };
            // Adds the file to `restorations` if the file is missing or changed since its backup.
            if Sha256::of_file(&directory.join(&entry.path))? != Some(sha256) {
                restorations.push(Restoration {
                    path: name.join(&entry.path),
                    backup: sha256,
                });
            }
        }

        Ok(restorations)
    }

    /// Lists the files in `entries` that have no backup and are missing from `directory`.
    fn lost(directory: &Path, name: &FileName, entries: &[&ManifestEntry]) -> Vec<InnerPath> {
        entries
            .iter()
            .filter(|entry| entry.sha256.is_none() && !directory.join(&entry.path).is_file())
            .map(|entry| name.join(&entry.path))
            .collect()
    }

    /// Fails if the backup of any of `restorations` is missing or corrupted.
    fn check_backups(&self, restorations: &[Restoration]) -> eyre::Result<()> {
        for restoration in restorations {
            let shown = restoration.path.as_ref().display();
            match self.blobs.state(restoration.backup)? {
                BlobState::Intact => {}
                BlobState::Missing => eyre::bail!("{shown}: backup is missing"),
                BlobState::Corrupt => eyre::bail!("{shown}: backup is corrupted"),
            }
        }
        Ok(())
    }

    /// Logs each file in `restorations`, then the number of files to restore.
    fn preview(restorations: &[Restoration]) {
        for restoration in restorations {
            tracing::info!(
                "{}: differs from its backup",
                restoration.path.as_ref().display()
            );
        }
        tracing::info!(
            "{} files to restore, pass `--apply` to write them",
            restorations.len()
        );
    }

    /// Copies the backup of each of `restorations` over its mod file. Fails while MO2 is running.
    fn write(&self, restorations: &[Restoration]) -> eyre::Result<()> {
        RunningModOrganizer::ensure_none()?;

        for restoration in restorations {
            let file = self.mods_dir.join(&restoration.path);
            if let Some(parent) = file.parent() {
                fs_err::create_dir_all(parent)?; // Recreates the directories of a missing file.
            }
            self.blobs.path(restoration.backup).copy_atomic(&file)?;
            tracing::info!(
                "{}: restored from its backup",
                restoration.path.as_ref().display()
            );
        }

        tracing::info!(
            "{} files restored, run `mo2 verify` to confirm",
            restorations.len()
        );
        Ok(())
    }
}
