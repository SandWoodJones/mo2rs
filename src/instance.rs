use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{ffi::OsString, fmt, fs, io, os::unix::process::CommandExt};

use color_eyre::eyre::{self, Context, eyre};
use indoc::{indoc, writedoc};
use serde::Deserialize;

use super::state::{State, StateInputs};
use super::{
    game::Game, prefix::Prefix, protontricks::Protontricks, release::Release, seeds::Seeds,
    steam::Steam,
};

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

        // `first_start=false` skips MO2's first-run wizard.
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
    #[serde(default)]
    pub tricks: Vec<String>,
    #[serde(default)]
    pub seeds: Seeds,
}

impl Instance {
    const MOD_ORGANIZER_EXE: &str = "ModOrganizer.exe";
    const MOD_ORGANIZER_INI: &str = "ModOrganizer.ini";
    const NXM_HANDLER_INI: &str = "nxmhandler.ini";
    const TWEAKS_REG: &str = ".mo2-tweaks.reg";

    /// winetricks verbs every MO2 prefix gets.
    const COMMON_TRICKS: [&str; 4] = ["win10", "arial", "fontsmooth=rgb", "vcrun2022"];

    /// Release entries `sync` seeds instead of linking.
    const SEEDED: [&str; 2] = [Self::MOD_ORGANIZER_INI, Self::NXM_HANDLER_INI];
    /// Release entries `sync` copies as they're written to.
    const COPIED: [&str; 3] = ["plugins", Self::MOD_ORGANIZER_EXE, "nxmhandler.exe"];
    /// Entries whose loss makes `sync` reinstall an instance it thinks is in sync.
    const OWNED: [&str; 3] = [
        Self::MOD_ORGANIZER_EXE,
        Self::MOD_ORGANIZER_INI,
        Self::NXM_HANDLER_INI,
    ];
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
            fonts: prefix
                .fonts
                .iter()
                .map(|(name, font)| (name.clone(), font.file.clone()))
                .collect(),
            tweaks: prefix.to_string(),
            prefix_seeds: self
                .seeds
                .prefix
                .iter()
                .map(|(path, file)| (path.as_ref().to_path_buf(), file.clone()))
                .collect(),
        };

        // MO2 creates profiles after the first sync so they're seeded even when in sync.
        self.seed_profiles()?;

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
        if !game.prefix.join("drive_c").is_dir() {
            eyre::bail!(
                "Steam app {} has no Proton prefix yet. Launch the game once in Steam, then re-run.",
                self.app_id
            );
        }
        tracing::info!("game at {}", game.dir.display());

        let (previous_linked, previous_fonts) = previous
            .map(|state| (state.linked, state.inputs.fonts))
            .unwrap_or_default(); // both empty without a stamp.
        let linked = self.link_release(release, previous_linked)?;
        Self::link_fonts(&game.prefix, &inputs.fonts, &previous_fonts)?;

        // `seed` never overwrites, so MO2's own edits to its ini survive syncs.
        let ini = ModOrganizerIni {
            game_name: self.game_name.clone(),
            game_dir: game.dir.clone(),
            version: release.version.clone(),
        };
        Self::seed(&self.dir.join(Self::MOD_ORGANIZER_INI), |path| {
            fs::write(path, ini.to_string())
        })?;

        // MO2 reads `nxmhandler.ini` from its own directory and from AppData.
        // `noregister` keeps it from claiming `nxm://` links, which `mo2 nxm` handles.
        let app_data = game
            .prefix
            .join("drive_c/users/steamuser/AppData/Local/ModOrganizer");
        for dir in [&self.dir, &app_data] {
            Self::seed(&dir.join(Self::NXM_HANDLER_INI), |path| {
                fs::write(
                    path,
                    indoc! {"
                        [General]
                        noregister=true
                    "},
                )
            })?;
        }

        let drive_c = game.prefix.join("drive_c");
        for (path, file) in &inputs.prefix_seeds {
            Self::seed(&drive_c.join(path), |path| Self::copy_writable(file, path))?;
        }

        // games started outside Steam read this to attach to it.
        let marker = game.dir.join("steam_appid.txt");
        let app_id = format!("{}\n", self.app_id);
        if !fs::read_to_string(&marker).is_ok_and(|text| text == app_id) {
            tracing::info!("writing {}", marker.display());
            fs::write(&marker, app_id)
                .wrap_err_with(|| format!("failed to write {}", marker.display()))?;
        }

        let protontricks = Protontricks {
            app_id: self.app_id,
        };
        tracing::info!("installing {}", inputs.tricks.join(" "));
        protontricks.install(&inputs.tricks)?;

        let tweaks = self.dir.join(Self::TWEAKS_REG);
        fs::write(&tweaks, &inputs.tweaks)
            .wrap_err_with(|| format!("failed to write {}", tweaks.display()))?;
        tracing::info!("importing {}", tweaks.display());
        protontricks.import_registry(&tweaks)?;

        State { inputs, linked }.save(&self.dir)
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
            .map(|entry| entry.map(|entry| entry.file_name())) // each item is an `io::Result<DirEntry>` which we `map`, turning an `Ok` into its name. `Err`s passthrough.
            .collect::<io::Result<Vec<OsString>>>() // stops at the first `Err`.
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
    fn link_release(
        &self,
        release: &Release,
        previous: BTreeSet<PathBuf>,
    ) -> eyre::Result<BTreeSet<PathBuf>> {
        tracing::info!("linking Mod Organizer {}", release.version);
        fs::create_dir_all(&self.dir)
            .wrap_err_with(|| format!("failed to create {}", self.dir.display()))?;

        let mut linked = BTreeSet::new();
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

            // `sync` seeds these itself after linking.
            if Self::SEEDED.iter().any(|seeded| name == *seeded) {
                continue;
            }
            // a link into a read-only tree can't be written through so the file is copied.
            if Self::COPIED.iter().any(|copied| name == *copied) {
                Self::copy_writable(&source, &destination)
                    .wrap_err_with(|| format!("failed to copy {}", source.display()))?;
            } else {
                linked.insert(PathBuf::from(name));

                // true unless `destination` is already a link to `source`.
                if !fs::read_link(&destination).is_ok_and(|target| target == source) {
                    Self::remove(&destination)
                        .and_then(|()| symlink(&source, &destination))
                        .wrap_err_with(|| format!("failed to link {}", destination.display()))?;
                }
            }
        }

        // Remove entries linked by the previous release but not by this one. Only removes symlinks.
        for name in previous.difference(&linked) {
            let path = self.dir.join(name);
            if path.is_symlink() {
                tracing::info!("removing stale {}", name.display());
                fs::remove_file(&path)
                    .wrap_err_with(|| format!("failed to remove {}", path.display()))?;
            }
        }

        Ok(linked)
    }

    /// Links `fonts` into the prefix's Windows fonts directory.
    fn link_fonts(
        prefix: &Path,
        fonts: &BTreeMap<String, PathBuf>,
        previous: &BTreeMap<String, PathBuf>,
    ) -> eyre::Result<()> {
        let dir = prefix.join("drive_c/windows/Fonts");
        fs::create_dir_all(&dir).wrap_err_with(|| format!("failed to create {}", dir.display()))?;

        for (name, file) in fonts {
            let link = dir.join(name);
            // true unless `link` is already a link to `file`
            if !fs::read_link(&link).is_ok_and(|target| target == *file) {
                tracing::info!("installing font {name}");
                Self::remove(&link)
                    .and_then(|()| symlink(file, &link))
                    .wrap_err_with(|| format!("failed to link {}", link.display()))?;
            }
        }

        // remove fonts linked by the previous sync but no longer in the config.
        for name in previous.keys().filter(|name| !fonts.contains_key(*name)) {
            let link = dir.join(name);
            if link.is_symlink() {
                tracing::info!("removing stale font {name}");
                fs::remove_file(&link)
                    .wrap_err_with(|| format!("failed to remove {}", link.display()))?;
            }
        }

        Ok(())
    }

    /// Copies the profile seeds into every profile in this instance.
    fn seed_profiles(&self) -> eyre::Result<()> {
        let profiles = self.dir.join("profiles");
        let entries = match fs::read_dir(&profiles) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => {
                return Err(error)
                    .wrap_err_with(|| format!("failed to read {}", profiles.display()));
            }
        };

        for entry in entries {
            let profile = entry
                .wrap_err_with(|| format!("failed to list {}", profiles.display()))?
                .path();
            if !profile.is_dir() {
                continue;
            }

            for (path, file) in &self.seeds.profile {
                Self::seed(&profile.join(path), |path| Self::copy_writable(file, path))?;
            }
        }

        Ok(())
    }

    /// Creates `path` with `create` unless something is already there.
    fn seed(path: &Path, create: impl FnOnce(&Path) -> io::Result<()>) -> eyre::Result<()> {
        if path.exists() {
            return Ok(());
        }

        tracing::info!("seeding {}", path.display());
        path.parent()
            .map_or(Ok(()), fs::create_dir_all) // creates the parent directories, or is `Ok` if `path` has no parent.
            .and_then(|()| create(path)) // creates only if the directories were created.
            .wrap_err_with(|| format!("failed to seed {}", path.display()))
    }

    /// Copies `source` to `destination`, making the copy writable by its owner.
    fn copy_writable(source: &Path, destination: &Path) -> io::Result<()> {
        // copies of read-only files are also read-only.
        let extra_mode = if source.is_dir() {
            fs::create_dir_all(destination)?;
            for entry in fs::read_dir(source)? {
                let entry = entry?;
                Self::copy_writable(&entry.path(), &destination.join(entry.file_name()))?;
            }
            0o700 // owner read, write and execute.
        } else {
            // `fs::copy` can't open a read-only file an older copy left behind.
            Self::remove(destination)?;
            fs::copy(source, destination)?;
            0o200 // owner write.
        };

        let mut permissions = fs::metadata(destination)?.permissions();
        permissions.set_mode(permissions.mode() | extra_mode);
        fs::set_permissions(destination, permissions)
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
