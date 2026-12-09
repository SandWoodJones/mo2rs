use std::{process::Command, str::FromStr};

use color_eyre::eyre::{self, Context};

use crate::steam::wine_path::WinePath;

use super::dir::InstanceDir;

#[derive(Debug, thiserror::Error)]
#[error("{0:?} isn't a `pgrep -a` line for a Mod Organizer under Wine")]
pub struct RunningModOrganizerError(pub String);

/// A `ModOrganizer.exe` running under Wine, found through `pgrep`.
pub struct RunningModOrganizer {
    pub dir: InstanceDir,
}

/// Parses a `pgrep -a` line, like `4242 Z:\home\user\my games\sse\ModOrganizer.exe nxm://...`.
impl FromStr for RunningModOrganizer {
    type Err = RunningModOrganizerError;

    fn from_str(line: &str) -> Result<Self, Self::Err> {
        let error = || RunningModOrganizerError(line.to_owned());

        let (_, command) = line.split_once(' ').ok_or_else(error)?; // Drops the pid.
        let (dir, _) = command.split_once(r"\ModOrganizer.exe").ok_or_else(error)?; // Keeps the instance directory's Windows path.
        let dir: WinePath = dir.parse().map_err(|_| error())?;
        let dir = InstanceDir::try_from(dir.on_host(|_| None)).map_err(|_| error())?; // Turns `Z:\home\user\...` into `/home/user/...`.

        Ok(Self { dir })
    }
}

impl RunningModOrganizer {
    /// Every Mod Organizer currently running under Wine.
    pub fn all() -> eyre::Result<Vec<Self>> {
        let output = Command::new("pgrep")
            .args(["-a", "-f", r"^Z:.*ModOrganizer\.exe"]) // Anchors at `Z:`, where Wine's MO2 command line starts, so shells mentioning the pattern don't match.
            .output()
            .wrap_err("failed to run pgrep")?;

        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| line.parse().ok()) // Skips a line whose path doesn't parse.
            .collect())
    }

    /// `true` if any Mod Organizer instance is currently running under Wine.
    pub fn any() -> eyre::Result<bool> {
        Ok(!Self::all()?.is_empty())
    }

    /// Fails if any Mod Organizer is running under Wine.
    pub fn ensure_none() -> eyre::Result<()> {
        eyre::ensure!(
            !Self::any()?,
            "Mod Organizer is running. Close it, then re-run."
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn a_running_mod_organizer_names_its_instance_directory() {
        let line = r"273906 Z:\home\user\my games\skyrim_se\ModOrganizer.exe nxm://skyrimspecialedition/mods/12604";

        assert_eq!(
            line.parse::<RunningModOrganizer>()
                .ok()
                .map(|running| running.dir),
            InstanceDir::try_from(PathBuf::from("/home/user/my games/skyrim_se")).ok()
        );
    }
}
