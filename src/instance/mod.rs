mod ini;
pub mod prefix;
pub mod release;
mod seeds;
mod state;

use std::process::{Command, Stdio};
use std::{os::unix::process::CommandExt, path::PathBuf};

use color_eyre::eyre::{self, Context, eyre};
use indoc::indoc;
use serde::Deserialize;

use crate::files::PathExt;
use crate::steam::{Steam, game::Game, protontricks::Protontricks};

use ini::Ini;
use prefix::Prefix;
use release::Release;
use seeds::Seeds;
use state::{State, StateInputs};

/// One Mod Organizer install, set up for one Steam game.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Instance {
    pub enable: bool,
    pub game_name: String,
    pub dir: PathBuf,
    pub app_id: u32,
    #[serde(default)]
    pub tricks: Vec<String>,
    #[serde(default)]
    pub seeds: Seeds,
}

impl Instance {
    const TWEAKS_REG: &str = ".mo2-tweaks.reg";

    /// winetricks verbs every MO2 prefix gets.
    const COMMON_TRICKS: [&str; 4] = ["win10", "arial", "fontsmooth=rgb", "vcrun2022"];

    /// Entries whose loss makes `sync` reinstall an instance it thinks is in sync.
    const OWNED: [&str; 3] = [
        Release::MOD_ORGANIZER_EXE,
        Release::MOD_ORGANIZER_INI,
        Release::NXM_HANDLER_INI,
    ];
    /// Entries of `dir` that `teardown` keeps.
    const KEPT: [&str; 5] = [
        "mods",
        "downloads",
        "overwrite",
        "profiles",
        Release::MOD_ORGANIZER_INI,
    ];

    /// Starts this instance's Mod Organizer in place of `mo2`.
    pub fn launch(&self, steam: &Steam) -> eyre::Report {
        let exe = self.dir.join(Release::MOD_ORGANIZER_EXE);
        if !exe.is_file() {
            return eyre!(
                "{} has no {}. The instance isn't installed.",
                self.dir.display(),
                Release::MOD_ORGANIZER_EXE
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

        // `exec` only returns if it failed.
        eyre::Report::new(error).wrap_err("failed to run protontricks-launch")
    }

    /// Installs this instance from `release` for its Steam game.
    pub fn sync(
        &self,
        release: &Release,
        prefix: &Prefix,
        steam: &Steam,
        force: bool,
    ) -> eyre::Result<()> {
        let inputs = StateInputs {
            release_tree: release.tree.clone(),
            tricks: Self::COMMON_TRICKS
                .iter()
                .map(ToString::to_string)
                .chain(self.tricks.iter().cloned())
                .collect(),
            fonts: prefix.font_files(),
            tweaks: prefix.to_string(),
            prefix_seeds: self.seeds.prefix_files(),
        };

        // MO2 creates profiles after the first sync so they're seeded even when in sync.
        self.seeds.copy_into_profiles(&self.dir)?;

        let previous = State::load(&self.dir);
        if !force
            && previous
                .as_ref()
                .is_some_and(|previous| previous.inputs == inputs)
            && Self::OWNED.iter().all(|name| self.dir.join(name).exists())
        {
            tracing::info!("already in sync");
            return Ok(());
        }

        let game = Game::find(steam, self.app_id)?;
        if !game.drive_c().is_dir() {
            eyre::bail!(
                "Steam app {} has no Proton prefix yet. Launch the game once in Steam, then re-run.",
                self.app_id
            );
        }
        tracing::info!("game at {}", game.dir.display());

        let (previous_linked, previous_fonts) = previous
            .map(|state| (state.linked, state.inputs.fonts))
            .unwrap_or_default(); // both empty without a stamp.
        let linked = release.link_release(&self.dir, previous_linked)?;
        prefix.install_fonts(&game, previous_fonts.into_keys())?;

        // `seed_with` never overwrites, so MO2's own edits to its ini survive syncs.
        let ini = Ini {
            game_name: self.game_name.clone(),
            game_dir: game.dir.clone(),
            version: release.version.clone(),
        };
        self.dir
            .join(Release::MOD_ORGANIZER_INI)
            .seed_with(|path| fs_err::write(path, ini.to_string()))?;

        // MO2 reads `nxmhandler.ini` from its own directory and from AppData.
        // `noregister` keeps it from claiming `nxm://` links, which `mo2 nxm` handles.
        let app_data = game.local_app_data().join("ModOrganizer");
        for dir in [&self.dir, &app_data] {
            dir.join(Release::NXM_HANDLER_INI).seed_with(|path| {
                fs_err::write(
                    path,
                    indoc! {"
                        [General]
                        noregister=true
                    "},
                )
            })?;
        }

        self.seeds.copy_into_prefix(&game)?;

        // games started outside Steam read this to attach to it.
        let marker = game.dir.join("steam_appid.txt");
        let app_id = format!("{}\n", self.app_id);
        if !fs_err::read_to_string(&marker).is_ok_and(|text| text == app_id) {
            tracing::info!("writing {}", marker.display());
            fs_err::write(&marker, app_id)?;
        }

        let protontricks = Protontricks {
            app_id: self.app_id,
        };
        tracing::info!("installing {}", inputs.tricks.join(" "));
        protontricks.install(&inputs.tricks)?;

        let tweaks = self.dir.join(Self::TWEAKS_REG);
        fs_err::write(&tweaks, &inputs.tweaks)?;
        tracing::info!("importing {}", tweaks.display());
        protontricks.import_registry(&tweaks)?;

        State { inputs, linked }.save(&self.dir)
    }

    /// Deletes everything in this instance that `sync` can recreate.
    pub fn teardown(&self) -> eyre::Result<()> {
        if !self.dir.exists() {
            return Ok(());
        }

        let (kept, removable): (Vec<PathBuf>, Vec<PathBuf>) =
            self.dir.entries()?.into_iter().partition(|path| {
                path.file_name()
                    .is_some_and(|name| Self::KEPT.iter().any(|kept| name == *kept))
            });
        if !removable.is_empty() {
            eyre::ensure!(
                !Self::mod_organizer_running()?,
                "Mod Organizer is running. Close it, then re-run."
            );

            tracing::info!("removing {} entries", removable.len());
            for path in &removable {
                path.remove()?;
            }
        }

        if kept.is_empty() {
            fs_err::remove_dir(&self.dir)?;
            tracing::info!("removed {}", self.dir.display());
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

    /// Whether any Mod Organizer is running under Wine.
    fn mod_organizer_running() -> eyre::Result<bool> {
        // `pgrep` exits successfully only when something matched.
        let status = Command::new("pgrep")
            .args(["-f", r"Z:.*ModOrganizer\.exe"])
            .stdout(Stdio::null())
            .status()
            .wrap_err("failed to run pgrep")?;
        Ok(status.success())
    }
}
