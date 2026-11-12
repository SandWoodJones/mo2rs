use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::de::DeserializeSeed;
use serde::{Deserialize, Deserializer};

/// The Mod Organizer build every instance is installed from.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub version: String,
    pub tree: PathBuf,
}

/// Where Steam keeps its pid file and client logs.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Steam {
    pub dir: PathBuf,
}

impl Steam {
    /// Where the Steam client writes `steam.pid`.
    fn in_home(home: &Path) -> Self {
        Self {
            dir: home.join(".steam"),
        }
    }
}

/// One Mod Organizer install, set up for one Steam game.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Instance {
    pub app_id: u32,
    pub dir: PathBuf,
}

/// `config.toml` as written before unseriazable defaults.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ConfigFile {
    release: Release,
    steam: Option<Steam>,
    #[serde(default)]
    instances: BTreeMap<String, Instance>,
}

/// Everything `mo2` is configured with, as read from `config.toml`.
pub struct Config {
    pub release: Release,
    pub steam: Steam,
    /// Keyed by slug.
    pub instances: BTreeMap<String, Instance>,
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

        let skyrim = &config.instances["skyrimspecialedition"];
        assert_eq!(skyrim.app_id, 489_830);
        assert_eq!(skyrim.dir, Path::new("/home/user/games/mo2/skyrim_se"));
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
