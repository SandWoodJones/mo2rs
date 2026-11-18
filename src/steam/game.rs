use std::{io, path::PathBuf};

use color_eyre::eyre::{self, Context, OptionExt};
use steamlocate::SteamDir;

use super::{AppId, Steam};

/// A Steam game's install directory and its Proton prefix.
pub struct Game {
    pub dir: PathBuf,
    pub prefix: PathBuf,
}

impl Game {
    /// Finds the game Steam installed under `app_id`.
    pub fn find(steam: &Steam, app_id: AppId) -> eyre::Result<Self> {
        let steam_dir = SteamDir::from_dir(&steam.dir.join("root"))  // `root` links to the Steam install, which lists every library.
            .wrap_err_with(|| format!("failed to read Steam at {}", steam.dir.display()))?;
        let (app, library) = steam_dir
            .find_app(app_id.0.get())
            .wrap_err_with(|| format!("failed to look up Steam app {app_id}"))?
            .ok_or_eyre(format!("Steam app {app_id} isn't installed"))?;

        Ok(Self {
            dir: library.resolve_app_dir(&app),
            prefix: library
                .path()
                .join(format!("steamapps/compatdata/{app_id}/pfx")),
        })
    }

    /// Writes `app_id` into the game directory's `steam_appid.txt`, unless it already has it.
    /// Games started outside Steam, read this file to attach to Steam.
    pub fn write_app_id(&self, app_id: AppId) -> io::Result<()> {
        let marker = self.dir.join("steam_appid.txt");
        let app_id = format!("{app_id}\n");
        if !fs_err::read_to_string(&marker).is_ok_and(|text| text == app_id) {
            tracing::info!("writing {}", marker.display());
            fs_err::write(&marker, app_id)?;
        }

        Ok(())
    }

    /// The prefix's `C:` drive.
    pub fn drive_c(&self) -> PathBuf {
        self.prefix.join("drive_c")
    }

    /// The prefix's `%LOCALAPPDATA%`.
    pub fn local_app_data(&self) -> PathBuf {
        self.drive_c().join("users/steamuser/AppData/Local")
    }
}
