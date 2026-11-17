use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use color_eyre::eyre::{self, Context};
use etcetera::BaseStrategy;
use serde::de::{self, DeserializeSeed};
use serde::{Deserialize, Deserializer};

use super::instance::{
    Instance, executable::Executable, plugin::Plugin, prefix::Prefix, release::Release,
};
use super::steam::Steam;

#[derive(Debug, thiserror::Error)]
enum ConfigError {
    #[error("instance {slug} lists plugin {name}, which [plugins] doesn't define")]
    UndefinedPlugin { slug: String, name: String },
    #[error("instance {slug} lists executable {title}, which [executables] doesn't define")]
    UndefinedExecutable { slug: String, title: String },
    #[error("executable {title} uses {{tree}} but has no tree")]
    UndefinedTree { title: String },
    #[error("instance {slug} seeds {} from both {first} and {second}", .path.display())]
    SharedSeed {
        slug: String,
        path: PathBuf,
        first: String,
        second: String,
    },
}

/// `config.toml` as written before unseriazable defaults.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    release: Release,
    #[serde(default)]
    prefix: Prefix,
    steam: Option<Steam>,
    #[serde(default)]
    plugins: BTreeMap<String, Plugin>,
    #[serde(default)]
    executables: BTreeMap<String, Executable>,
    #[serde(default)]
    instances: BTreeMap<String, Instance>,
}

impl ConfigFile {
    /// Checks each catalog entry, and each instance against the catalog entries it lists.
    fn check(&self) -> Result<(), ConfigError> {
        for (title, executable) in &self.executables {
            if executable.tree.is_none() && executable.uses_tree() {
                return Err(ConfigError::UndefinedTree {
                    title: title.clone(),
                });
            }
        }

        for (slug, instance) in &self.instances {
            let mut sources = vec![(String::from("the instance"), &instance.seeds)];

            for name in &instance.plugins {
                let Some(plugin) = self.plugins.get(name) else {
                    return Err(ConfigError::UndefinedPlugin {
                        slug: slug.clone(),
                        name: name.clone(),
                    });
                };
                sources.push((format!("plugin {name}"), &plugin.seeds));
            }
            for title in &instance.executables {
                if !self.executables.contains_key(title) {
                    return Err(ConfigError::UndefinedExecutable {
                        slug: slug.clone(),
                        title: title.clone(),
                    });
                }
            }

            // prefix and profile seeds are copied into different directories, so each gets its own map mapping a seed path to the source that seeds it.
            let mut prefix = BTreeMap::new();
            let mut profile = BTreeMap::new();
            for (source, seeds) in &sources {
                // checks this source's prefix seeds against `prefix`, then its profile seeds against `profile`.
                for (owners, paths) in
                    [(&mut prefix, &seeds.prefix), (&mut profile, &seeds.profile)]
                {
                    for path in paths.keys() {
                        // `insert` returns the source already mapped to `path`, if there is one.
                        if let Some(first) = owners.insert(path, source) {
                            return Err(ConfigError::SharedSeed {
                                slug: slug.clone(),
                                path: path.as_ref().to_path_buf(),
                                first: first.clone(),
                                second: source.clone(),
                            });
                        }
                    }
                }
            }
        }

        Ok(())
    }
}

/// Everything `mo2` is configured with, as read from `config.toml`.
pub struct Config {
    pub release: Release,
    pub steam: Steam,
    pub prefix: Prefix,
    /// Keyed by name.
    pub plugins: BTreeMap<String, Plugin>,
    /// Keyed by title.
    pub executables: BTreeMap<String, Executable>,
    /// Keyed by slug.
    pub instances: BTreeMap<String, Instance>,
}

impl Config {
    /// Reads `path`, or `$XDG_CONFIG_HOME/mo2rs/config.toml` by default.
    pub fn load(path: Option<&Path>) -> eyre::Result<Self> {
        let base =
            etcetera::choose_base_strategy().wrap_err("failed to find the home directory")?;

        let defaults = ConfigDefaults {
            home: base.home_dir().to_path_buf(),
        };

        let path = path.map_or_else(
            || base.config_dir().join("mo2rs/config.toml"),
            Path::to_path_buf,
        );
        let text = fs_err::read_to_string(&path)?;
        toml::Deserializer::parse(&text)
            .and_then(|deserializer| defaults.deserialize(deserializer))
            .wrap_err_with(|| format!("failed to parse {}", path.display()))
    }
}

pub struct ConfigDefaults {
    pub home: PathBuf,
}

impl<'de> DeserializeSeed<'de> for ConfigDefaults {
    type Value = Config;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        let file = ConfigFile::deserialize(deserializer)?;
        file.check().map_err(de::Error::custom)?;

        Ok(Config {
            release: file.release,
            steam: file.steam.unwrap_or_else(|| Steam::in_home(&self.home)),
            prefix: file.prefix,
            plugins: file.plugins,
            executables: file.executables,
            instances: file.instances,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::steam::AppId;

    use super::*;

    fn parse(text: &str, home: &str) -> Config {
        let defaults = ConfigDefaults {
            home: PathBuf::from(home),
        };
        defaults
            .deserialize(toml::Deserializer::parse(text).unwrap())
            .unwrap()
    }

    fn check(text: &str) -> Result<(), ConfigError> {
        toml::from_str::<ConfigFile>(text).unwrap().check()
    }

    #[test]
    fn example_config_parses() {
        let config = parse(include_str!("../config.example.toml"), "/home/nobody");

        assert_eq!(config.release.version, "2.5.2");
        assert_eq!(config.release.tree, Path::new("/opt/modorganizer2/2.5.2"));
        assert_eq!(config.steam.dir, Path::new("/home/user/.steam"));

        let dejavu = &config.prefix.fonts["DejaVuSans.ttf"];
        assert_eq!(dejavu.family, "DejaVu Sans");
        assert_eq!(
            dejavu.replaces,
            ["Segoe UI", "MS Shell Dlg", "MS Shell Dlg 2"]
        );

        let notes = &config.plugins["notes"];
        assert_eq!(notes.tree, Path::new("/home/user/mo2-plugins/notes"));
        assert_eq!(
            notes.seeds.profile[Path::new("notes_style.css")],
            Path::new("/home/user/mo2-seeds/notes_style.css")
        );

        let loot = &config.executables["LOOT"];
        assert_eq!(loot.arguments, ["--game={game_name}", "--game-path={game}"]);
        assert!(loot.toolbar);
        assert!(loot.own_icon);
        assert_eq!(loot.working_directory, None);
        assert_eq!(
            config.executables["SKSE"].steam_app_id,
            Some(AppId(489_830))
        );
        assert_eq!(
            config.executables["Bethini Pie"].tree.as_deref(),
            Some(Path::new("/opt/bethini-pie"))
        );

        let skyrim = &config.instances["skyrimspecialedition"];
        assert!(skyrim.enable);
        assert_eq!(skyrim.game_name, "Skyrim Special Edition");
        assert_eq!(skyrim.dir, Path::new("/home/user/games/mo2/skyrim_se"));
        assert_eq!(skyrim.app_id, AppId(489_830));
        assert_eq!(skyrim.plugins, ["notes"]);
        assert_eq!(skyrim.executables, ["LOOT", "SKSE", "Bethini Pie"]);
        assert_eq!(
            skyrim.seeds.prefix[Path::new("users/steamuser/AppData/Local/LOOT/settings.toml")],
            Path::new("/home/user/mo2-seeds/loot-settings.toml")
        );
        assert_eq!(
            skyrim.seeds.profile[Path::new("SkyrimCustom.ini")],
            Path::new("/home/user/mo2-seeds/SkyrimCustom.ini")
        );
    }

    #[test]
    fn missing_steam_section_defaults_to_home() {
        let config = parse(
            r#"
            [release]
            version = "2.5.2"
            tree = "/opt/modorganizer2/2.5.2"
            "#,
            "/home/user",
        );

        assert_eq!(config.steam.dir, Path::new("/home/user/.steam"));
    }

    #[test]
    fn an_instance_listing_an_undefined_plugin_is_rejected() {
        let result = check(
            r#"
            [release]
            version = "2.5.2"
            tree = "/opt/modorganizer2/2.5.2"

            [instances.skyrimspecialedition]
            enable = true
            game_name = "Skyrim Special Edition"
            dir = "/home/user/games/mo2/skyrim_se"
            app_id = 489830
            plugins = ["notes"]
            "#,
        );

        assert!(matches!(result, Err(ConfigError::UndefinedPlugin { .. })));
    }

    #[test]
    fn an_instance_listing_an_undefined_executable_is_rejected() {
        let result = check(
            r#"
            [release]
            version = "2.5.2"
            tree = "/opt/modorganizer2/2.5.2"

            [instances.skyrimspecialedition]
            enable = true
            game_name = "Skyrim Special Edition"
            dir = "/home/user/games/mo2/skyrim_se"
            app_id = 489830
            executables = ["LOOT"]
            "#,
        );

        assert!(matches!(
            result,
            Err(ConfigError::UndefinedExecutable { .. })
        ));
    }

    #[test]
    fn an_executable_using_tree_without_one_is_rejected() {
        let result = check(
            r#"
            [release]
            version = "2.5.2"
            tree = "/opt/modorganizer2/2.5.2"

            [executables."Bethini Pie"]
            binary = "{tree}/Bethini.exe"
            "#,
        );

        assert!(matches!(result, Err(ConfigError::UndefinedTree { .. })));
    }

    #[test]
    fn a_plugin_sharing_a_seed_path_with_its_instance_is_rejected() {
        let result = check(
            r#"
            [release]
            version = "2.5.2"
            tree = "/opt/modorganizer2/2.5.2"

            [plugins.notes]
            tree = "/home/user/mo2-plugins/notes"

            [plugins.notes.seeds.profile]
            "notes_style.css" = "/home/user/mo2-seeds/notes_style.css"

            [instances.skyrimspecialedition]
            enable = true
            game_name = "Skyrim Special Edition"
            dir = "/home/user/games/mo2/skyrim_se"
            app_id = 489830
            plugins = ["notes"]

            [instances.skyrimspecialedition.seeds.profile]
            "notes_style.css" = "/home/user/mo2-seeds/my_notes_style.css"
            "#,
        );

        assert!(matches!(result, Err(ConfigError::SharedSeed { .. })));
    }
}
