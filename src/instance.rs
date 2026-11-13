use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{ffi::OsString, fmt, fs, io, os::unix::process::CommandExt};

use color_eyre::eyre::{self, Context, eyre};
use indoc::{indoc, writedoc};
use serde::Deserialize;

use super::{game::Game, release::Release, steam::Steam};

/// The `ModOrganizer.ini` a new instance starts with.
struct ModOrganizerIni {
    game_name: String,
    game_dir: PathBuf,
    version: String,
}

impl ModOrganizerIni {
    /// Qt's `QMessageBox::No`, stored so Mod Organizer doesn't offer to start Steam.
    const STEAM_QUERY_CONTINUE: u32 = 65536;
}

impl fmt::Display for ModOrganizerIni {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let game_path = self.game_dir.display().to_string().replace('/', r"\\");

        writedoc!(
            f,
            "
                [General]
                gameName={}
                gamePath=Z:{}
                game_edition=Steam
                version={}
                first_start=false

                [customExecutables]
                size=0

                [DialogChoices]
                steamQuery={}

                [Settings]
            ",
            self.game_name,
            game_path,
            self.version,
            Self::STEAM_QUERY_CONTINUE
        )
    }
}

/// One Mod Organizer install, set up for one Steam game.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Instance {
    pub enable: bool,
    pub game_name: String,
    pub dir: PathBuf,
    pub app_id: u32,
}

impl Instance {
    const MOD_ORGANIZER_EXE: &str = "ModOrganizer.exe";
    const MOD_ORGANIZER_INI: &str = "ModOrganizer.ini";
    const NXM_HANDLER_INI: &str = "nxmhandler.ini";

    /// Release entries `sync` seeds instead of linking.
    const SEEDED: [&str; 2] = [Self::MOD_ORGANIZER_INI, Self::NXM_HANDLER_INI];
    /// Release entries `sync` copies as they're written to.
    const COPIED: [&str; 3] = ["plugins", Self::MOD_ORGANIZER_EXE, "nxmhandler.exe"];
    /// Entries of `dir` that `teardown` keeps.
    const KEPT: [&str; 5] = [
        "mods",
        "downloads",
        "overwrite",
        "profiles",
        Self::MOD_ORGANIZER_INI,
    ];

    /// Starts this instance's Mod Organizer in place of `mo2`.
    pub fn launch(&self, steam: &Steam) -> eyre::Report {
        let exe = self.dir.join(Self::MOD_ORGANIZER_EXE);
        if !exe.is_file() {
            return eyre!(
                "{} has no {}. The instance isn't installed.",
                self.dir.display(),
                Self::MOD_ORGANIZER_EXE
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

    /// Installs this instance from `release` for its Steam game.
    pub fn sync(&self, release: &Release, steam: &Steam) -> eyre::Result<()> {
        let game = Game::find(steam, self.app_id)?;
        if !game.prefix.join("drive_c").is_dir() {
            eyre::bail!(
                "Steam app {} has no Proton prefix yet. Launch the game once in Steam, then re-run.",
                self.app_id
            );
        }
        tracing::info!("game at {}", game.dir.display());

        self.link_release(release)?;

        let ini = ModOrganizerIni {
            game_name: self.game_name.clone(),
            game_dir: game.dir.clone(),
            version: release.version.clone(),
        };
        Self::seed(&self.dir.join(Self::MOD_ORGANIZER_INI), &ini.to_string())?;

        // MO2 reads `nxmhandler.ini` from its own directory and from AppData.
        // `noregister` keeps it from claiming `nxm://` links, which `mo2 nxm` handles.
        let app_data = game
            .prefix
            .join("drive_c/users/steamuser/AppData/Local/ModOrganizer");
        for dir in [&self.dir, &app_data] {
            Self::seed(
                &dir.join(Self::NXM_HANDLER_INI),
                indoc! {"
                    [General]
                    noregister=true
                "},
            )?;
        }

        // games started outside Steam read this to attach to it.
        let marker = game.dir.join("steam_appid.txt");
        let app_id = format!("{}\n", self.app_id);
        if !fs::read_to_string(&marker).is_ok_and(|text| text == app_id) {
            tracing::info!("writing {}", marker.display());
            fs::write(&marker, app_id)
                .wrap_err_with(|| format!("failed to write {}", marker.display()))?;
        }

        Ok(())
    }

    /// Deletes everything in this instance that `sync` can recreate.
    pub fn teardown(&self) -> eyre::Result<()> {
        let entries = match fs::read_dir(&self.dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => {
                return Err(error)
                    .wrap_err_with(|| format!("failed to read {}", self.dir.display()));
            }
        };

        let mut names = entries
            .map(|entry| entry.map(|entry| entry.file_name()))
            .collect::<io::Result<Vec<OsString>>>()
            .wrap_err_with(|| format!("failed to list {}", self.dir.display()))?;
        names.sort();

        let (kept, removable): (Vec<OsString>, Vec<OsString>) = names
            .into_iter()
            .partition(|name| Self::KEPT.iter().any(|kept| name == *kept));
        if !removable.is_empty() {
            eyre::ensure!(
                !Self::mod_organizer_running()?,
                "Mod Organizer is running. Close it, then re-run."
            );
            tracing::info!("removing {} entries", removable.len());
            for name in &removable {
                let path = self.dir.join(name);
                Self::remove(&path)
                    .wrap_err_with(|| format!("failed to remove {}", path.display()))?;
            }
        }

        if kept.is_empty() {
            fs::remove_dir(&self.dir)
                .wrap_err_with(|| format!("failed to remove {}", self.dir.display()))?;
            tracing::info!("removed {}", self.dir.display());
        } else {
            let kept: Vec<String> = kept
                .iter()
                .map(|name| name.to_string_lossy().into_owned())
                .collect();
            tracing::info!("kept {}", kept.join(", "));
        }

        Ok(())
    }

    /// Links every entry of `release` into this instance, copying the ones Mod Organizer writes to.
    fn link_release(&self, release: &Release) -> eyre::Result<()> {
        tracing::info!("linking Mod Organizer {}", release.version);
        fs::create_dir_all(&self.dir)
            .wrap_err_with(|| format!("failed to create {}", self.dir.display()))?;

        let entries = fs::read_dir(&release.tree)
            .wrap_err_with(|| format!("failed to read {}", release.tree.display()))?;
        for entry in entries {
            let source = entry
                .wrap_err_with(|| format!("failed to list {}", release.tree.display()))?
                .path();
            let Some(name) = source.file_name() else {
                continue;
            };
            let destination = self.dir.join(name);

            if Self::SEEDED.iter().any(|seeded| name == *seeded) {
                continue;
            }
            if Self::COPIED.iter().any(|copied| name == *copied) {
                Self::copy_writable(&source, &destination)
                    .wrap_err_with(|| format!("failed to copy {}", source.display()))?;
            } else if !fs::read_link(&destination).is_ok_and(|target| target == source) {
                Self::remove(&destination)
                    .and_then(|()| symlink(&source, &destination))
                    .wrap_err_with(|| format!("failed to link {}", destination.display()))?;
            }
        }

        Ok(())
    }

    /// Writes `contents` to `path` unless something is already there.
    fn seed(path: &Path, contents: &str) -> eyre::Result<()> {
        if path.exists() {
            return Ok(());
        }

        tracing::info!("seeding {}", path.display());
        path.parent()
            .map_or(Ok(()), fs::create_dir_all)
            .and_then(|()| fs::write(path, contents))
            .wrap_err_with(|| format!("failed to write {}", path.display()))
    }

    /// Copies `source` to `destination`, making the copy writable by its owner.
    fn copy_writable(source: &Path, destination: &Path) -> io::Result<()> {
        let extra_mode = if source.is_dir() {
            fs::create_dir_all(destination)?;
            for entry in fs::read_dir(source)? {
                let entry = entry?;
                Self::copy_writable(&entry.path(), &destination.join(entry.file_name()))?;
            }
            0o700
        } else {
            Self::remove(destination)?;
            fs::copy(source, destination)?;
            0o200
        };

        let mut permissions = fs::metadata(destination)?.permissions();
        permissions.set_mode(permissions.mode() | extra_mode);
        fs::set_permissions(destination, permissions)
    }

    /// Whether any Mod Organizer is running under Wine.
    fn mod_organizer_running() -> eyre::Result<bool> {
        let status = Command::new("pgrep")
            .args(["-f", r"Z:.*ModOrganizer\.exe"])
            .stdout(Stdio::null())
            .status()
            .wrap_err("failed to run pgrep")?;
        Ok(status.success())
    }

    /// Removes whatever is at `path`, if anything.
    fn remove(path: &Path) -> io::Result<()> {
        match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(path),
            Ok(_) => fs::remove_file(path),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ini_writes_the_game_path_as_a_windows_path_with_doubled_backslashes() {
        let ini = ModOrganizerIni {
            game_name: "Skyrim Special Edition".to_string(),
            game_dir: PathBuf::from(
                "/home/user/.local/share/Steam/steamapps/common/Skyrim Special Edition",
            ),
            version: "2.5.2".to_string(),
        };

        assert_eq!(
            ini.to_string(),
            indoc! {"
                [General]
                gameName=Skyrim Special Edition
                gamePath=Z:\\\\home\\\\user\\\\.local\\\\share\\\\Steam\\\\steamapps\\\\common\\\\Skyrim Special Edition
                game_edition=Steam
                version=2.5.2
                first_start=false

                [customExecutables]
                size=0

                [DialogChoices]
                steamQuery=65536

                [Settings]
            "}
        );
    }
}
