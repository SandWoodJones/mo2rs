use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use color_eyre::eyre;

use crate::checksum::{Crc32, Sha256};
use crate::files::{FileName, InnerPath};
use crate::instance::dir::InstanceDir;

use super::blobs::{BlobState, Blobs};
use super::{Manifests, ModManifests, entry::ManifestEntry, mods_dir::ModsDir};

/// A mismatch between an instance's mods and its manifests.
#[derive(Debug, PartialEq, Eq, derive_more::Display)]
pub enum Problem {
    #[display("{}: has a manifest, but its directory was not found", _0.display())]
    ModMissing(PathBuf),
    #[display("{}: mod has no manifest, run `mo2 snapshot` to record it", _0.display())]
    NoManifest(PathBuf),
    #[display("{}: not listed in the manifest", _0.display())]
    Added(PathBuf),
    #[display("{}: listed in the manifest, but not found", _0.display())]
    Missing(PathBuf),
    #[display("{}: size differs from the manifest (expected {expected} bytes, found {actual})", path.display())]
    Resized {
        path: PathBuf,
        actual: u64,
        expected: u64,
    },
    #[display("{}: contents differ from the manifest", _0.display())]
    Changed(PathBuf),
    #[display("{}: backup missing from the blob store", _0.display())]
    BlobMissing(PathBuf),
    #[display("{}: backup in the blob store is corrupted", _0.display())]
    BlobCorrupt(PathBuf),
}

/// The size and CRC32 checksum of a mod file on disk.
struct Contents {
    size: u64,
    crc32: Crc32,
}

/// The `mo2 verify` command, checking an instance's mods against their manifests.
pub struct Verify {
    recorded: ModManifests,
    kept: BTreeSet<Sha256>,
    mods_dir: ModsDir,
    blobs: Blobs,
}

impl Verify {
    /// Checks every mod in `dir` against its manifest, and every backed-up blob against its SHA-256.
    pub fn run(dir: &InstanceDir) -> eyre::Result<()> {
        let manifests = Manifests::from(dir);
        let recorded = manifests.read_all()?;
        eyre::ensure!(
            !recorded.is_empty(),
            "no manifests in {}, run `mo2 snapshot` first",
            dir.join(Manifests::DIR).display()
        );

        let verify = Self {
            kept: Self::kept(&recorded),
            recorded,
            mods_dir: ModsDir::try_from(dir)?,
            blobs: manifests.blobs(),
        };

        let problems = verify.problems()?;
        verify.report(&problems)
    }

    /// Checks the installed mods, their files and the backed up blobs against `recorded`.
    fn problems(&self) -> eyre::Result<Vec<Problem>> {
        let mods = self.mods_dir.mods()?;
        let mut problems = Self::compare_mods(&self.recorded, &mods);

        // Compares the files of each mod that has both a manifest and a directory.
        for (name, entries) in &self.recorded {
            if let Some(files) = mods.get(name) {
                let found = Self::contents(&self.mods_dir.join(name), files)?;
                problems.extend(Self::compare_files(name, entries, &found));
            }
        }

        let states = self.blob_states()?;
        problems.extend(Self::compare_blobs(&self.recorded, &states));
        Ok(problems)
    }

    /// Logs each of `problems`, then the number of manifests, files and blobs checked. Fails if `problems` isn't empty.
    fn report(&self, problems: &[Problem]) -> eyre::Result<()> {
        for problem in problems {
            tracing::warn!("{problem}");
        }
        tracing::info!(
            "{} manifests, {} files checked\n{} blobs checked",
            self.recorded.len(),
            self.recorded.values().map(Vec::len).sum::<usize>(),
            self.kept.len()
        );

        let unreferenced = self.blobs.unreferenced(&self.kept)?.len();
        if unreferenced > 0 {
            tracing::info!("{unreferenced} blobs unreferenced, run `mo2 snapshot` to prune");
        }

        eyre::ensure!(problems.is_empty(), "{} problems found", problems.len());
        tracing::info!("all mods match their manifests");
        Ok(())
    }

    /// Collects the SHA-256 of every backed-up copy in `recorded`.
    fn kept(recorded: &ModManifests) -> BTreeSet<Sha256> {
        recorded
            .values()
            .flatten()
            .filter_map(|entry| entry.sha256)
            .collect()
    }

    /// Reads the size and CRC32 checksum of each of `files` inside `mod_dir`.
    fn contents(
        mod_dir: &Path,
        files: &[InnerPath],
    ) -> eyre::Result<BTreeMap<InnerPath, Contents>> {
        let mut found = BTreeMap::new();
        for path in files {
            let file = mod_dir.join(path);
            let contents = Contents {
                size: fs_err::metadata(&file)?.len(),
                crc32: Crc32::of(fs_err::File::open(&file)?)?,
            };
            found.insert(path.clone(), contents);
        }

        Ok(found)
    }

    /// Checks the state of each blob in `kept`.
    fn blob_states(&self) -> io::Result<BTreeMap<Sha256, BlobState>> {
        let mut states = BTreeMap::new();
        for sha256 in &self.kept {
            states.insert(*sha256, self.blobs.state(*sha256)?);
        }
        Ok(states)
    }

    /// Lists the mods with a manifest but no directory, then the mods with a directory but no manifest.
    fn compare_mods(
        recorded: &ModManifests,
        mods: &BTreeMap<FileName, Vec<InnerPath>>,
    ) -> Vec<Problem> {
        let missing = recorded
            .keys()
            .filter(|name| !mods.contains_key(*name))
            .map(|name| Problem::ModMissing(name.as_ref().to_path_buf()));
        let unrecorded = mods
            .keys()
            .filter(|name| !recorded.contains_key(*name))
            .map(|name| Problem::NoManifest(name.as_ref().to_path_buf()));

        missing.chain(unrecorded).collect()
    }

    /// Lists `name`'s files that display problems.
    fn compare_files(
        name: &FileName,
        entries: &[ManifestEntry],
        found: &BTreeMap<InnerPath, Contents>, // found is also another one of the horrible names that needs to be changed everywhere in the future naming pass
    ) -> Vec<Problem> {
        let mut problems = Vec::new();
        for entry in entries {
            let path = name.as_ref().join(&entry.path);
            match found.get(&entry.path) {
                None => problems.push(Problem::Missing(path)),
                // Compares size first as a resized file would also be flagged as changed.
                Some(contents) if contents.size != entry.size => problems.push(Problem::Resized {
                    path,
                    actual: contents.size,
                    expected: entry.size,
                }),
                Some(contents) if contents.crc32 != entry.crc32 => {
                    problems.push(Problem::Changed(path));
                }
                Some(_) => {}
            }
        }

        // Collects the path of every file the manifest lists.
        let listed: BTreeSet<&InnerPath> = entries.iter().map(|entry| &entry.path).collect();
        // Reports every file on disk that isn't listed on the manifest.
        problems.extend(
            found
                .keys()
                .filter(|path| !listed.contains(path))
                .map(|path| Problem::Added(name.as_ref().join(path))),
        );
        problems
    }

    /// Lists the files in `recorded` with a missing or corrupted backup.
    fn compare_blobs(
        recorded: &ModManifests,
        states: &BTreeMap<Sha256, BlobState>,
    ) -> Vec<Problem> {
        let mut problems = Vec::new();
        for (name, entries) in recorded {
            for entry in entries {
                let Some(sha256) = entry.sha256 else {
                    continue; // Skips a file with no blob.
                };
                let path = name.as_ref().join(&entry.path);
                match states.get(&sha256) {
                    Some(BlobState::Missing) => problems.push(Problem::BlobMissing(path)),
                    Some(BlobState::Corrupt) => problems.push(Problem::BlobCorrupt(path)),
                    Some(BlobState::Intact) | None => {}
                }
            }
        }
        problems
    }
}

#[cfg(test)]
mod tests {
    use crate::manifests::FileStatus;

    use super::*;

    fn name(name: &str) -> FileName {
        FileName::try_from(PathBuf::from(name)).unwrap()
    }

    fn path(path: &str) -> InnerPath {
        InnerPath::try_from(PathBuf::from(path)).unwrap()
    }

    fn entry(path: &str, size: u64, crc32: &str) -> ManifestEntry {
        ManifestEntry {
            path: self::path(path),
            size,
            crc32: crc32.parse().unwrap(),
            status: FileStatus::Unknown,
            sha256: None,
        }
    }

    fn contents(size: u64, crc32: &str) -> Contents {
        Contents {
            size,
            crc32: crc32.parse().unwrap(),
        }
    }

    fn sha256(hex: &str) -> Sha256 {
        hex.parse().unwrap()
    }

    #[test]
    fn mods_without_a_directory_or_a_manifest_are_reported() {
        let recorded = BTreeMap::from([
            (name("po3 Tweaks"), Vec::new()),
            (name("SkyUI"), Vec::new()),
        ]);
        let mods = BTreeMap::from([(name("SkyUI"), Vec::new()), (name("USSEP"), Vec::new())]);

        assert_eq!(
            Verify::compare_mods(&recorded, &mods),
            [
                Problem::ModMissing(PathBuf::from("po3 Tweaks")),
                Problem::NoManifest(PathBuf::from("USSEP"))
            ]
        );
    }

    #[test]
    fn every_kind_of_file_difference_from_the_manifest_is_recorded() {
        let entries = [
            entry("SKSE/Plugins/po3_Tweaks.dll", 1_046_016, "6B3BE132"),
            entry("SKSE/Plugins/po3_Tweaks.ini", 2_418, "0334C355"),
            entry("SKSE/Plugins/po3_Tweaks.pdb", 4_096, "414FA339"),
            entry("po3_Tweaks.esp", 512, "70E3300E"),
        ];
        let found = BTreeMap::from([
            (
                path("SKSE/Plugins/po3_Tweaks.dll"),
                contents(1_046_016, "6B3BE133"),
            ),
            (
                path("SKSE/Plugins/po3_Tweaks.ini"),
                contents(2_500, "0334C355"),
            ),
            (path("po3_Tweaks.esp"), contents(512, "70E3300E")),
            (path("readme.txt"), contents(80, "414FA339")),
        ]);

        assert_eq!(
            Verify::compare_files(&name("po3 Tweaks"), &entries, &found),
            [
                Problem::Changed(PathBuf::from("po3 Tweaks/SKSE/Plugins/po3_Tweaks.dll")),
                Problem::Resized {
                    path: PathBuf::from("po3 Tweaks/SKSE/Plugins/po3_Tweaks.ini"),
                    actual: 2_500,
                    expected: 2_418
                },
                Problem::Missing(PathBuf::from("po3 Tweaks/SKSE/Plugins/po3_Tweaks.pdb")),
                Problem::Added(PathBuf::from("po3 Tweaks/readme.txt"))
            ]
        );
    }

    #[test]
    fn a_missing_or_corrupted_blob_is_reported() {
        let missing = sha256("9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08");
        let corrupt = sha256("2c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae");
        let intact = sha256("fcde2b2edba56bf408601fb721fe9b5c338d10ee429ea04fae5511b68fbf8fb9");
        let recorded = BTreeMap::from([(
            name("po3 Tweaks"),
            vec![
                ManifestEntry {
                    sha256: Some(missing),
                    ..entry("po3_Tweaks.esp", 512, "70E3300E")
                },
                ManifestEntry {
                    sha256: Some(corrupt),
                    ..entry("po3_Tweaks.ini", 2_418, "0334C355")
                },
                ManifestEntry {
                    sha256: Some(intact),
                    ..entry("readme.txt", 80, "414FA339")
                },
            ],
        )]);

        assert_eq!(
            Verify::compare_blobs(
                &recorded,
                &BTreeMap::from([
                    (missing, BlobState::Missing),
                    (corrupt, BlobState::Corrupt),
                    (intact, BlobState::Intact)
                ])
            ),
            [
                Problem::BlobMissing(PathBuf::from("po3 Tweaks/po3_Tweaks.esp")),
                Problem::BlobCorrupt(PathBuf::from("po3 Tweaks/po3_Tweaks.ini"))
            ]
        );
    }
}
