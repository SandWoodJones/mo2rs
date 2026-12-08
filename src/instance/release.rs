use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};

use indoc::indoc;
use serde::Deserialize;

use crate::files::{FileName, PathExt, links::Links};

use super::dir::InstanceDir;

/// The Mod Organizer build every instance is installed from.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub version: String,
    pub tree: PathBuf,
}

impl Release {
    pub const MOD_ORGANIZER_EXE: &str = "ModOrganizer.exe";
    pub const MOD_ORGANIZER_INI: &str = "ModOrganizer.ini";
    pub const NXM_HANDLER_INI: &str = "nxmhandler.ini";

    /// Entries `sync` seeds instead of linking.
    const SEEDED: [&str; 2] = [Self::MOD_ORGANIZER_INI, Self::NXM_HANDLER_INI];
    /// Entries MO2 writes to, which `link_release` copies instead of linking.
    const COPIED: [&str; 3] = ["plugins", Self::MOD_ORGANIZER_EXE, "nxmhandler.exe"];

    /// Seeds `nxmhandler.ini` into each of `dirs` unless one is already there.
    /// MO2 reads this file from its own directory and from `AppData`.
    pub fn seed_nxm_handler_ini(
        dirs: impl IntoIterator<Item = impl AsRef<Path>>,
    ) -> io::Result<()> {
        for dir in dirs {
            // `noregister` keeps MO2 from claiming `nxm://` links, which `mo2 nxm` handles.
            dir.as_ref().join(Self::NXM_HANDLER_INI).seed_with(|path| {
                fs_err::write(
                    path,
                    indoc! {"
                        [General]
                        noregister=true
                    "},
                )
            })?;
        }

        Ok(())
    }

    /// Links the release into `dir`, copying what Mod Organizer writes to, and returns the names it linked.
    pub fn link_release(
        &self,
        dir: &InstanceDir,
        previous: BTreeSet<FileName>,
    ) -> io::Result<BTreeSet<FileName>> {
        tracing::info!("linking Mod Organizer {}", self.version);
        fs_err::create_dir_all(dir)?;

        // Maps each name to link to its file in the release tree.
        let mut targets = BTreeMap::new();
        for entry in fs_err::read_dir(&self.tree)? {
            let entry = entry?;
            let source = entry.path();
            let name = FileName::from(&entry);

            // `sync` seeds these itself after linking.
            if Self::SEEDED
                .iter()
                .any(|seeded| name.as_ref() == Path::new(seeded))
            {
                continue;
            }

            // A link into a read-only tree can't be written through so the file is copied.
            if Self::COPIED
                .iter()
                .any(|copied| name.as_ref() == Path::new(copied))
            {
                source.copy_writable(&dir.join(name))?;
            } else {
                targets.insert(name, source);
            }
        }

        let links = Links {
            dir: dir.to_path_buf(),
        };
        links.update(&targets, previous)?;
        Ok(targets.into_keys().collect())
    }
}
