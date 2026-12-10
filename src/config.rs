use std::path::{Path, PathBuf};
use std::{collections::BTreeMap, iter};

use color_eyre::eyre::{self, Context, OptionExt};
use etcetera::BaseStrategy;
use serde::de::{self, DeserializeSeed};
use serde::{Deserialize, Deserializer};

use super::instance::executable::{Executable, ExecutableTitle};
use super::instance::{
    Instance, Keyed, dir::InstanceDir, nxm::NxmDomain, plugin::Plugin, prefix::Prefix,
    release::Release, seeds::Seeds, slug::Slug,
};
use super::nexus::NexusKey;
use super::steam::{AppId, Steam};

#[derive(Debug, thiserror::Error)]
enum ConfigError {
    #[error("instance {slug} lists plugin {name}, which [plugins] doesn't define")]
    UndefinedPlugin { slug: Slug, name: String },
    #[error("instance {slug} lists executable {title}, which [executables] doesn't define")]
    UndefinedExecutable { slug: Slug, title: ExecutableTitle },
    #[error("instances {first} and {second} are both installed in {}", .dir.display())]
    SharedDir {
        dir: InstanceDir,
        first: Slug,
        second: Slug,
    },
    #[error("instance {slug} seeds {} from both {first} and {second}", .path.display())]
    SharedSeed {
        slug: Slug,
        path: PathBuf,
        first: String,
        second: String,
    },
}

/// An instance as `config.toml` writes it, listing catalog entries by key.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InstanceFile {
    display_name: String,
    game_name: String,
    dir: InstanceDir,
    app_id: AppId,
    #[serde(default)]
    tricks: Vec<String>,
    #[serde(default)]
    plugins: Vec<String>,
    #[serde(default)]
    executables: Vec<ExecutableTitle>,
    #[serde(default)]
    seeds: Seeds,
    #[serde(default)]
    nxm_domains: Vec<NxmDomain>,
}

impl InstanceFile {
    /// Returns the instance with each plugin and executable it lists taken from the catalogs.
    fn resolve(
        self,
        slug: &Slug,
        plugins: &BTreeMap<String, Plugin>,
        executables: &BTreeMap<ExecutableTitle, Executable>,
    ) -> Result<Instance, ConfigError> {
        let plugins = Self::look_up(self.plugins, plugins, |name| ConfigError::UndefinedPlugin {
            slug: slug.clone(),
            name,
        })?;
        let executables = Self::look_up(self.executables, executables, |title| {
            ConfigError::UndefinedExecutable {
                slug: slug.clone(),
                title,
            }
        })?;

        Ok(Instance {
            display_name: self.display_name,
            game_name: self.game_name,
            dir: self.dir,
            app_id: self.app_id,
            tricks: self.tricks,
            plugins,
            executables,
            seeds: self.seeds,
            nxm_domains: self.nxm_domains,
        })
    }

    /// Pairs each of `keys` with its entry in `catalog`.
    // `K` and `V` are any catalog's keys and entries.
    fn look_up<K: Ord, V: Clone>(
        keys: Vec<K>,
        catalog: &BTreeMap<K, V>,
        undefined: impl Fn(K) -> ConfigError,
    ) -> Result<Vec<Keyed<K, V>>, ConfigError> {
        keys.into_iter()
            // A key the catalog has becomes its entry, one it lacks becomes an error.
            .map(|key| match catalog.get(&key) {
                Some(value) => Ok(Keyed {
                    key,
                    value: value.clone(),
                }),
                None => Err(undefined(key)),
            })
            .collect() // All the entries, or the first error.
    }
}

/// `config.toml` as written, before home-directory defaults.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    release: Release,
    #[serde(default)]
    prefix: Prefix,
    steam: Option<Steam>,
    nexus: Option<NexusKey>,
    #[serde(default)]
    plugins: BTreeMap<String, Plugin>,
    #[serde(default)]
    executables: BTreeMap<ExecutableTitle, Executable>,
    #[serde(default)]
    instances: BTreeMap<Slug, InstanceFile>,
}

impl ConfigFile {
    /// Builds the `Config`, resolving each instance's catalog entries and checking the rules between instances.
    fn into_config(self, home: &Path) -> Result<Config, ConfigError> {
        let mut instances = BTreeMap::new();
        let mut dirs = BTreeMap::new(); // Maps each instance's `dir` to its slug.

        for (slug, instance) in self.instances {
            let instance = instance.resolve(&slug, &self.plugins, &self.executables)?;

            // `insert` returns the instance already in this `dir`, if there is one.
            if let Some(first) = dirs.insert(instance.dir.clone(), slug.clone()) {
                return Err(ConfigError::SharedDir {
                    dir: instance.dir,
                    first,
                    second: slug,
                });
            }

            // Pairs the instance's own seeds, then each plugin's, with the source name `SharedSeed` reports.
            let sources = iter::once((String::from("the instance"), &instance.seeds)).chain(
                instance
                    .plugins
                    .iter()
                    .map(|plugin| (format!("plugin {}", plugin.key), &plugin.value.seeds)),
            );

            // Prefix and profile seeds are copied into different directories, so each gets its own map from a seed path to its source.
            let mut prefix = BTreeMap::new();
            let mut profile = BTreeMap::new();
            for (source, seeds) in sources {
                // Checks this source's prefix seeds against `prefix`, then its profile seeds against `profile`.
                for (owners, paths) in
                    [(&mut prefix, &seeds.prefix), (&mut profile, &seeds.profile)]
                {
                    for path in paths.keys() {
                        // `insert` returns the source already mapped to `path`, if there is one.
                        if let Some(first) = owners.insert(path, source.clone()) {
                            return Err(ConfigError::SharedSeed {
                                slug,
                                path: path.as_ref().to_path_buf(),
                                first,
                                second: source,
                            });
                        }
                    }
                }
            }

            instances.insert(slug, instance);
        }

        Ok(Config {
            release: self.release,
            steam: self.steam.unwrap_or_else(|| Steam::in_home(home)),
            nexus: self.nexus,
            prefix: self.prefix,
            instances,
        })
    }
}

/// Everything `mo2` is configured with, as read from `config.toml`.
pub struct Config {
    pub release: Release,
    pub steam: Steam,
    pub nexus: Option<NexusKey>,
    pub prefix: Prefix,
    /// Keyed by slug.
    pub instances: BTreeMap<Slug, Instance>,
}

impl Config {
    /// Returns the instance called `slug`.
    pub fn instance(&self, slug: &Slug) -> eyre::Result<&Instance> {
        self.instances
            .get(slug)
            .ok_or_eyre(format!("no instance is called {slug}"))
    }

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
            .and_then(|deserializer| defaults.deserialize(deserializer)) // Parses into a `ConfigFile`, then `into_config` fills in home-directory defaults.
            .wrap_err_with(|| format!("failed to parse {}", path.display()))
    }
}

/// The defaults for `config.toml` that depend on the user's home directory.
pub struct ConfigDefaults {
    pub home: PathBuf,
}

// Parses `config.toml` given the home directory, since plain `Deserialize` takes no arguments.
impl<'de> DeserializeSeed<'de> for ConfigDefaults {
    type Value = Config;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        ConfigFile::deserialize(deserializer)?
            .into_config(&self.home)
            .map_err(de::Error::custom)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::instance::executable::ExecutablePlaceholders;

    use super::*;

    fn parse(text: &str, home: &str) -> Config {
        let defaults = ConfigDefaults {
            home: PathBuf::from(home),
        };
        defaults
            .deserialize(toml::Deserializer::parse(text).unwrap())
            .unwrap()
    }

    fn check(text: &str) -> Result<Config, ConfigError> {
        toml::from_str::<ConfigFile>(text)
            .unwrap()
            .into_config(Path::new("/home/nobody"))
    }

    #[test]
    fn example_config_parses() {
        let config = parse(include_str!("../config.example.toml"), "/home/nobody");

        assert_eq!(config.release.version, "2.5.2");
        assert_eq!(config.release.tree, Path::new("/opt/modorganizer2/2.5.2"));
        assert_eq!(config.steam.dir, Path::new("/home/user/.steam"));
        assert!(
            matches!(&config.nexus, Some(NexusKey::KeyFile(path)) if path == Path::new("/home/user/secrets/nexus-api-key"))
        );

        let dejavu = &config.prefix.fonts["DejaVuSans.ttf"];
        assert_eq!(dejavu.family, "DejaVu Sans");
        assert_eq!(
            dejavu.replaces,
            ["Segoe UI", "MS Shell Dlg", "MS Shell Dlg 2"]
        );

        let skyrim = &config.instances[&"skyrimspecialedition".parse::<Slug>().unwrap()];
        assert_eq!(skyrim.display_name, "Skyrim Special Edition");
        assert_eq!(skyrim.game_name, "Skyrim Special Edition");
        assert_eq!(*skyrim.dir, Path::new("/home/user/games/mo2/skyrim_se"));
        assert_eq!(skyrim.app_id.0.get(), 489_830);
        assert!(skyrim.downloads(&"nxm://skyrim/mods/1".parse().unwrap()));
        assert_eq!(
            skyrim.seeds.prefix[Path::new("users/steamuser/AppData/Local/LOOT/settings.toml")],
            Path::new("/home/user/mo2-seeds/loot-settings.toml")
        );
        assert_eq!(
            skyrim.seeds.profile[Path::new("SkyrimCustom.ini")],
            Path::new("/home/user/mo2-seeds/SkyrimCustom.ini")
        );

        let notes = &skyrim.plugins[0];
        assert_eq!(notes.key, "notes");
        let notes = &notes.value;
        assert_eq!(notes.tree, Path::new("/home/user/mo2-plugins/notes"));
        assert_eq!(
            notes.seeds.profile[Path::new("notes_style.css")],
            Path::new("/home/user/mo2-seeds/notes_style.css")
        );

        let [loot, skse, bethini] = &skyrim.executables[..] else {
            panic!("expected three executables");
        };
        assert_eq!(
            [&loot.key, &skse.key, &bethini.key].map(AsRef::as_ref),
            ["LOOT", "SKSE", "Bethini Pie"]
        );
        let placeholders = ExecutablePlaceholders {
            game_dir: PathBuf::from("/game"),
            instance_dir: InstanceDir::try_from(PathBuf::from("/instance")).unwrap(),
            game_name: "Skyrim".to_string(),
        };
        let loot = loot.value.entry(&loot.key, &placeholders);
        assert_eq!(
            loot.get("arguments"),
            Some(r#""--game=Skyrim --game-path=Z:/game""#)
        );
        assert_eq!(loot.get("toolbar"), Some("true"));
        assert_eq!(loot.get("ownicon"), Some("true"));
        assert_eq!(loot.get("workingDirectory"), Some("Z:/opt/loot"));
        let skse = skse.value.entry(&skse.key, &placeholders);
        assert_eq!(skse.get("steamAppID"), Some("489830"));
        assert_eq!(bethini.value.tree(), Some(Path::new("/opt/bethini-pie")));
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
            display_name = "Skyrim Special Edition"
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
            display_name = "Skyrim Special Edition"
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
            display_name = "Skyrim Special Edition"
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

    #[test]
    fn two_instances_in_one_directory_are_rejected() {
        let result = check(
            r#"
            [release]
            version = "2.5.2"
            tree = "/opt/modorganizer2/2.5.2"

            [instances.skyrimspecialedition]
            display_name = "Skyrim Special Edition"
            game_name = "Skyrim Special Edition"
            dir = "/home/user/games/mo2/skyrim"
            app_id = 489830

            [instances.skyrim]
            display_name = "Skyrim"
            game_name = "Skyrim"
            dir = "/home/user/games/mo2/skyrim/"
            app_id = 72850
            "#,
        );

        assert!(matches!(result, Err(ConfigError::SharedDir { .. })));
    }
}
