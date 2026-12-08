pub mod dir;
pub mod executable;
mod ini;
pub mod installed;
pub mod nxm;
pub mod plugin;
pub mod prefix;
pub mod release;
pub mod run_menu;
pub mod running;
pub mod seeds;
pub mod slug;
mod state;
pub mod tools;

use std::collections::{BTreeMap, BTreeSet};
use std::{env, iter, os::unix::process::CommandExt, process::Command};

use color_eyre::eyre::{self, Context, eyre};
use ini::ModOrganizerIni;

use crate::files::{PathExt, links::Links};
use crate::steam::{AppId, Steam, game::Game, protontricks::Protontricks};

use dir::InstanceDir;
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
}
