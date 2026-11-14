use std::path::{Path, PathBuf};
use std::{collections::BTreeMap, io};

use fs_err::os::unix::fs::symlink;

use super::PathExt;

/// A directory of symlinks `mo2 sync` keeps pointing at their targets.
pub struct Links {
    pub dir: PathBuf,
}

impl Links {
    /// Links each name in `targets` to its target, and removes the links of names only in `previous`.
    pub fn update<Name: AsRef<Path> + Ord>(
        &self,
        targets: &BTreeMap<Name, PathBuf>,
        previous: impl IntoIterator<Item = Name>,
    ) -> io::Result<()> {
        fs_err::create_dir_all(&self.dir)?;

        for (name, target) in targets {
            let link = self.dir.join(name);
            // true unless `link` is already a link to `target`.
            if !fs_err::read_link(&link).is_ok_and(|current| current == *target) {
                tracing::debug!("linking {}", link.display());
                link.remove().and_then(|()| symlink(target, &link))?;
            }
        }

        // remove links whose name `targets` dropped.
        for name in previous
            .into_iter()
            .filter(|name| !targets.contains_key(name))
        {
            let link = self.dir.join(name);
            if link.is_symlink() {
                tracing::info!("removing stale {}", link.display());
                fs_err::remove_file(&link)?;
            }
        }

        Ok(())
    }
}
