use std::{os::unix::process::CommandExt, path::PathBuf, process::Command};

use color_eyre::eyre::{self, eyre};
use serde::Deserialize;

use super::steam::Steam;

/// One Mod Organizer install, set up for one Steam game.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Instance {
    pub app_id: u32,
    pub dir: PathBuf,
}

impl Instance {
    /// Starts this instance's Mod Organizer in place of `mo2`.
    pub fn launch(&self, steam: &Steam) -> eyre::Report {
        let exe = self.dir.join("ModOrganizer.exe");
        if !exe.is_file() {
            return eyre!(
                "{} has no ModOrganizer.exe. The instance isn't installed.",
                self.dir.display()
            );
        }

        steam.ensure_ready();

        let app_id = self.app_id.to_string();
        let error = Command::new("protontricks-launch")
            .args(["--appid", &app_id])
            .arg(&exe)
            // Games launched by MO2 read these to attach to Steam
            .env("SteamAppId", &app_id)
            .env("SteamGameId", &app_id)
            .current_dir(&self.dir)
            .exec(); // swaps the running `mo2` process for protontricks-launch.

        eyre::Report::new(error).wrap_err("failed to run protontricks-launch")
    }
}
