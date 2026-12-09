use std::path::PathBuf;

use color_eyre::eyre;
use serde::{Deserialize, Serialize};

use crate::{files::PathExt, manifests::Manifests};

use super::{release::Release, running::RunningModOrganizer, state::State};

#[derive(Debug, thiserror::Error)]
#[error("instance dir {} isn't absolute", .0.display())]
pub struct InstanceDirError(pub PathBuf);

/// The absolute directory an instance's Mod Organizer is installed into.
#[derive(
    Clone,
    Debug,
    PartialOrd,
    Ord,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    derive_more::Deref,
    derive_more::AsRef,
)]
#[serde(try_from = "PathBuf")]
#[as_ref(forward)]
pub struct InstanceDir(PathBuf);

impl InstanceDir {
    /// Entries of an instance dir that `teardown` keeps.
    const KEPT: [&str; 6] = [
        "mods",
        "downloads",
        "overwrite",
        "profiles",
        Release::MOD_ORGANIZER_INI,
        Manifests::DIR,
    ];

    /// Deletes everything in this instance dir that `sync` can recreate.
    pub fn teardown(&self) -> eyre::Result<()> {
        if !self.exists() {
            return Ok(());
        }

        // Only a directory `sync` installed has a stamp, so any other directory is ignored.
        eyre::ensure!(
            State::load(self).is_some(),
            "{} isn't a Mod Organizer instance",
            self.display()
        );

        // Entries named in `KEPT` go to `kept`, the rest to `removable`.
        let (kept, removable): (Vec<PathBuf>, Vec<PathBuf>) =
            self.entries()?.into_iter().partition(|path| {
                path.file_name()
                    .is_some_and(|name| Self::KEPT.iter().any(|kept| name == *kept))
            });
        if !removable.is_empty() {
            eyre::ensure!(
                !RunningModOrganizer::any()?,
                "Mod Organizer is running. Close it, then re-run."
            );

            tracing::info!("removing {} entries", removable.len());
            for path in &removable {
                path.remove()?;
            }
        }

        if kept.is_empty() {
            fs_err::remove_dir(self)?;
            tracing::info!("removed {}", self.display());
        } else {
            let kept: Vec<String> = kept
                .iter()
                .filter_map(|path| path.file_name())
                .map(|name| name.to_string_lossy().into_owned())
                .collect();
            tracing::info!("kept {}", kept.join(", "));
        }

        Ok(())
    }
}

impl TryFrom<PathBuf> for InstanceDir {
    type Error = InstanceDirError;

    fn try_from(dir: PathBuf) -> Result<Self, Self::Error> {
        if dir.is_absolute() {
            Ok(Self(dir))
        } else {
            Err(InstanceDirError(dir))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_instance_dir_must_be_absolute() {
        assert!(InstanceDir::try_from(PathBuf::from("games/mo2/skyrim_se")).is_err());
        assert!(InstanceDir::try_from(PathBuf::from("/home/user/games/mo2/skyrim_se")).is_ok());
    }
}
