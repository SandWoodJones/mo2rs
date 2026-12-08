pub mod executable;
mod ini;
pub mod installed;
pub mod nxm;
pub mod plugin;
pub mod prefix;
pub mod release;
pub mod run_menu;
pub mod seeds;
mod state;
pub mod tools;

use std::collections::{BTreeMap, BTreeSet};
use std::{
    env, iter, os::unix::process::CommandExt, path::PathBuf, process::Command, str::FromStr,
};

use color_eyre::eyre::{self, Context, eyre};
use ini::ModOrganizerIni;
use serde::{Deserialize, Serialize};

use crate::files::{PathExt, links::Links};
use crate::steam::{AppId, Steam, game::Game, protontricks::Protontricks, wine_path::WinePath};

use executable::{Executable, ExecutablePlaceholders, ExecutableTitle};
use installed::Installed;
use nxm::{NxmDomain, NxmUrl};
use plugin::Plugin;
use prefix::{OpenHandlers, Prefix};
use release::Release;
use run_menu::RunMenu;
use seeds::Seeds;
use state::{State, StateInputs};
use tools::ToolTrees;

/// A value with the key it is found under.
#[derive(Debug, PartialEq, Eq)]
pub struct Keyed<K, V> {
    pub key: K,
    pub value: V,
}

#[derive(Debug, thiserror::Error)]
#[error("slug {0:?} isn't only ASCII letters, digits, `-` and `_`")]
pub struct SlugError(pub String);

/// The key an instance is defined under in `[instances]` and launched by.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, derive_more::Display)]
#[serde(try_from = "String")]
pub struct Slug(String);

impl TryFrom<String> for Slug {
    type Error = SlugError;

    fn try_from(slug: String) -> Result<Self, Self::Error> {
        let valid = !slug.is_empty()
            && slug
                .chars()
                .all(|char| char.is_ascii_alphanumeric() || char == '-' || char == '_');

        if valid {
            Ok(Self(slug))
        } else {
            Err(SlugError(slug))
        }
    }
}

// `clap` parses `mo2 launch`'s argument through `FromStr`.
impl FromStr for Slug {
    type Err = SlugError;

    fn from_str(slug: &str) -> Result<Self, Self::Err> {
        Self::try_from(slug.to_owned())
    }
}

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

/// One Mod Organizer install, set up for one Steam game.
pub struct Instance {
    pub display_name: String,
    pub game_name: String,
    pub dir: InstanceDir,
    pub app_id: AppId,
    pub tricks: Vec<String>,
    pub plugins: Vec<Keyed<String, Plugin>>,
    pub executables: Vec<Keyed<ExecutableTitle, Executable>>,
    pub seeds: Seeds,
    pub nxm_domains: Vec<NxmDomain>,
}

impl Instance {
    /// The `.reg` file `install` writes the prefix's registry tweaks into before importing it.
    const TWEAKS_REG: &str = ".mo2-tweaks.reg";
    /// The symlink to `mo2` that Wine runs to open folders and text files from the prefix.
    const OPEN_LINK: &str = ".mo2-open";

    /// winetricks verbs installed into every MO2 prefix.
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
    pub fn launch(&self, steam: &Steam, url: Option<&NxmUrl>) -> eyre::Report {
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
            .args(url) // MO2 downloads a link it's started with, once it's up.
            // Games launched by MO2 read these to attach to Steam.
            .env("SteamAppId", &app_id)
            .env("SteamGameId", &app_id)
            .current_dir(&self.dir)
            .exec(); // Swaps the running `mo2` process for protontricks-launch.

        // `exec` only returns if it failed.
        eyre::Report::new(error).wrap_err("failed to run protontricks-launch")
    }

    /// Whether `url`'s game is one of the instance's `nxm_domains`.
    pub fn downloads(&self, url: &NxmUrl) -> bool {
        self.nxm_domains.contains(url.domain())
    }

    /// Hands `url` to the Mod Organizer already running from the instance.
    pub fn forward(&self, url: &NxmUrl) -> eyre::Result<()> {
        Protontricks {
            app_id: self.app_id,
        }
        .forward(&self.dir, url)
    }

    /// Installs this instance from `release` for its Steam game.
    pub fn sync(
        &self,
        release: &Release,
        prefix: &Prefix,
        steam: &Steam,
        force: bool,
    ) -> eyre::Result<()> {
        let seeds = self.seeds();

        let inputs = StateInputs {
            release_tree: release.tree.clone(),
            plugins: self
                .plugins
                .iter()
                .map(|plugin| (plugin.key.clone(), plugin.value.tree.clone()))
                .collect(),
            tricks: Self::COMMON_TRICKS
                .iter()
                .map(ToString::to_string)
                .chain(self.tricks.iter().cloned())
                .collect(),
            fonts: prefix.font_files(),
            prefix_seeds: seeds
                .iter()
                .flat_map(|seeds| seeds.prefix_files()) // Merges the prefix seeds of the instance and each plugin into one map.
                .collect(),
            tools: ToolTrees::new(&self.executables),
            // Joins `prefix`'s Qt and font keys with the keys that open folders and text files through `.mo2-open`.
            tweaks: format!(
                "{prefix}\n{}",
                OpenHandlers {
                    program: self.dir.join(Self::OPEN_LINK)
                }
            ),
        };

        // MO2 creates profiles after the first sync so they're seeded even when in sync.
        for seeds in &seeds {
            seeds.copy_into_profiles(&self.dir)?;
        }

        // Repoints `.mo2-open` at the running `mo2` every sync. The registry runs the symlink instead of `mo2` itself, so a new build doesn't reinstall the instance.
        let program = env::current_exe().wrap_err("failed to find the mo2 executable")?;
        Links {
            dir: self.dir.to_path_buf(),
        }
        // `update` also deletes the links an earlier sync made that its second argument lists. `.mo2-open` is the only link and is never dropped, so `[]` lists none.
        .update(&BTreeMap::from([(Self::OPEN_LINK, program)]), [])?;

        let game = Game::find(steam, self.app_id)?;
        let previous = State::load(&self.dir);
        let in_sync = !force
            && previous
                .as_ref()
                .is_some_and(|previous| previous.inputs == inputs) // The last sync installed from these same `inputs`.
            && Self::OWNED.iter().all(|name| self.dir.join(name).exists()); // Every `OWNED` entry is still in `dir`.

        // An instance in sync keeps its stamp. Anything else is installed, from the previous stamp if there is one.
        let mut state = match previous {
            Some(previous) if in_sync => {
                tracing::info!("already in sync");
                previous
            }
            previous => self.install(release, prefix, &game, inputs, previous)?,
        };
        // Saved before the run menu, so a refused menu write doesn't redo the install next sync.
        state.save(&self.dir)?;

        // Run menu is written even when in sync, so declared entries edited in MO2 are put back.
        let placeholders = ExecutablePlaceholders {
            game_dir: game.dir,
            instance_dir: self.dir.clone(),
            game_name: self.game_name.clone(),
        };
        let declared_exes = self
            .executables
            .iter()
            .map(|executable| executable.value.entry(&executable.key, &placeholders))
            .collect();
        RunMenu::update(
            &self.dir.join(Release::MOD_ORGANIZER_INI),
            declared_exes,
            &state.executables,
        )?;
        // Records the declared titles, so the next sync removes the run menu entry of a title dropped from the config.
        state.executables = self
            .executables
            .iter()
            .map(|executable| executable.key.clone())
            .collect();

        state.save(&self.dir)?;
        Installed::record(self.dir.clone())
    }

    /// The instance's own seeds, then each listed plugin's.
    fn seeds(&self) -> Vec<&Seeds> {
        iter::once(&self.seeds)
            .chain(self.plugins.iter().map(|plugin| &plugin.value.seeds))
            .collect()
    }

    /// Installs everything `inputs` describes into this instance and `game`'s prefix
    fn install(
        &self,
        release: &Release,
        prefix: &Prefix,
        game: &Game,
        inputs: StateInputs,
        previous: Option<State>,
    ) -> eyre::Result<State> {
        if !game.drive_c().is_dir() {
            eyre::bail!(
                "Steam app {} has no Proton prefix yet. Launch the game once in Steam, then re-run.",
                self.app_id
            );
        }
        tracing::info!(
            title = "Installing Mod Organizer",
            "an install can take minutes while winetricks runs"
        );
        tracing::info!("game at {}", game.dir.display());

        // Unpacks the previous stamp's release links, plugin files, font links, run menu titles and tool directories.
        let (prev_linked, prev_plugins, prev_fonts, prev_executables, prev_tools) = previous
            .map(|state| {
                (
                    state.linked,
                    state.plugins,
                    state.inputs.fonts,
                    state.executables,
                    state.inputs.tools,
                )
            })
            .unwrap_or_default(); // Leaves every `prev_` value empty without a stamp.

        let plugins_dir = self.dir.join("plugins");
        // Collects the names of the entries every plugin copies into `plugins_dir`.
        let mut copied_plugins = BTreeSet::new();
        for plugin in &self.plugins {
            copied_plugins.extend(plugin.value.entries()?);
        }
        // `remove_stale` runs before `link_release`, so a release entry that a dropped plugin has replaced is copied back into `plugins_dir`.
        Plugin::remove_stale(&plugins_dir, prev_plugins, &copied_plugins)?;
        let linked = release.link_release(&self.dir, prev_linked)?;
        for plugin in &self.plugins {
            tracing::info!("installing plugin {}", plugin.key);
            plugin.value.copy_into(&plugins_dir)?;
        }

        inputs.tools.remove_stale(&self.dir, &prev_tools)?;
        inputs.tools.copy_into(&self.dir)?;

        prefix.install_fonts(game, prev_fonts.into_keys())?;

        // `seed_with` never overwrites, so MO2's own edits to its ini survive syncs.
        let ini = ModOrganizerIni::new(&self.game_name, &game.dir, &release.version);
        self.dir
            .join(Release::MOD_ORGANIZER_INI)
            .seed_with(|path| ini.save(path))?;

        let app_data = game.local_app_data().join("ModOrganizer");
        Release::seed_nxm_handler_ini([&self.dir, &app_data])?;

        for seed in self.seeds() {
            seed.copy_into_prefix(game)?;
        }

        game.write_app_id(self.app_id)?;

        let protontricks = Protontricks {
            app_id: self.app_id,
        };
        tracing::info!("installing {}", inputs.tricks.join(" "));
        protontricks.install(&inputs.tricks)?;

        let tweaks = self.dir.join(Self::TWEAKS_REG);
        fs_err::write(&tweaks, &inputs.tweaks)?;
        tracing::info!("importing {}", tweaks.display());
        protontricks.import_registry(&tweaks)?;

        Ok(State {
            inputs,
            linked,
            plugins: copied_plugins,
            // `sync` updates the run menu from these after installing.
            executables: prev_executables,
        })
    }

    /// Deletes everything in the instance at `dir` that `sync` can recreate.
    pub fn teardown(dir: &InstanceDir) -> eyre::Result<()> {
        if !dir.exists() {
            return Ok(());
        }

        // Only a directory `sync` installed has a stamp, so any other directory is ignored.
        eyre::ensure!(
            State::load(dir).is_some(),
            "{} isn't a Mod Organizer instance",
            dir.display()
        );

        // Entries named in `KEPT` go to `kept`, the rest to `removable`.
        let (kept, removable): (Vec<PathBuf>, Vec<PathBuf>) =
            dir.entries()?.into_iter().partition(|path| {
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
            fs_err::remove_dir(dir)?;
            tracing::info!("removed {}", dir.display());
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
    pub fn mod_organizer_running() -> eyre::Result<bool> {
        Ok(!Self::running_dirs()?.is_empty())
    }

    /// The directory of each `ModOrganizer.exe` running under Wine.
    pub fn running_dirs() -> eyre::Result<Vec<InstanceDir>> {
        let output = Command::new("pgrep")
            .args(["-a", "-f", r"^Z:.*ModOrganizer\.exe"]) // Anchors at `Z:`, where Wine's MO2 command line starts, so shells mentioning the pattern don't match.
            .output()
            .wrap_err("failed to run pgrep")?;

        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(Self::running_dir)
            .collect())
    }

    /// The instance directory in a `pgrep -a` line, like `/home/user/my games/sse` in `4242 Z:\home\user\my games\sse\ModOrganizer.exe nxm://...`.
    fn running_dir(line: &str) -> Option<InstanceDir> {
        let (_, command) = line.split_once(' ')?; // Drops the pid.
        let (dir, _) = command.split_once(r"\ModOrganizer.exe")?;
        let dir: WinePath = dir.parse().ok()?;
        InstanceDir::try_from(dir.on_host(|_| None)).ok() // Turns `Z:\home\user\...` into `/home/user/...`.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_running_mod_organizer_names_its_instance_directory() {
        let line = r"273906 Z:\home\user\my games\skyrim_se\ModOrganizer.exe nxm://skyrimspecialedition/mods/12604";

        assert_eq!(
            Instance::running_dir(line),
            InstanceDir::try_from(PathBuf::from("/home/user/my games/skyrim_se")).ok()
        );
    }

    #[test]
    fn a_slug_must_be_ascii_letters_digits_dashes_and_underscores() {
        for slug in ["", "skyrim se", "../skyrim"] {
            assert!(Slug::try_from(slug.to_string()).is_err());
        }
        assert!(Slug::try_from("skyrim_se-2".to_string()).is_ok());
    }

    #[test]
    fn an_instance_dir_must_be_absolute() {
        assert!(InstanceDir::try_from(PathBuf::from("games/mo2/skyrim_se")).is_err());
        assert!(InstanceDir::try_from(PathBuf::from("/home/user/games/mo2/skyrim_se")).is_ok());
    }
}
