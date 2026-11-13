use std::path::{Path, PathBuf};
use std::{collections::BTreeMap, fs};

use color_eyre::eyre::{self, Context};
use etcetera::BaseStrategy;
use serde::{Deserialize, Deserializer, de::DeserializeSeed};

use super::{instance::Instance, prefix::Prefix, release::Release, steam::Steam};

/// `config.toml` as written before unseriazable defaults.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    release: Release,
    #[serde(default)]
    prefix: Prefix,
    steam: Option<Steam>,
    #[serde(default)]
    instances: BTreeMap<String, Instance>,
}

/// Everything `mo2` is configured with, as read from `config.toml`.
pub struct Config {
    pub release: Release,
    pub steam: Steam,
    pub prefix: Prefix,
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
        let text = fs::read_to_string(&path)
            .wrap_err_with(|| format!("failed to read {}", path.display()))?;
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

        Ok(Config {
            release: file.release,
            steam: file.steam.unwrap_or_else(|| Steam::in_home(&self.home)),
            prefix: file.prefix,
            instances: file.instances,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn parse(text: &str, home: &str) -> Config {
        let defaults = ConfigDefaults {
            home: PathBuf::from(home),
        };
        defaults
            .deserialize(toml::Deserializer::parse(text).unwrap())
            .unwrap()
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

        let skyrim = &config.instances["skyrimspecialedition"];
        assert!(skyrim.enable);
        assert_eq!(skyrim.game_name, "Skyrim Special Edition");
        assert_eq!(skyrim.dir, Path::new("/home/user/games/mo2/skyrim_se"));
        assert_eq!(skyrim.app_id, 489_830);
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
}
