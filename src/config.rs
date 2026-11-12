use std::{collections::BTreeMap, path::PathBuf, str::FromStr};

use serde::Deserialize;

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

/// One Mod Organizer install, set up for one Steam game.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Instance {
    pub app_id: u32,
    pub dir: PathBuf,
}

/// Everything `mo2` is configured with, as read from `config.toml`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub release: Release,
    pub steam: Steam,
    /// Keyed by slug.
    #[serde(default)]
    pub instances: BTreeMap<String, Instance>,
}

impl FromStr for Config {
    type Err = toml::de::Error;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        toml::from_str(text)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn example_config_parses() {
        let config: Config = include_str!("../config.example.toml").parse().unwrap();

        assert_eq!(config.release.version, "2.5.2");
        assert_eq!(config.release.tree, Path::new("/opt/modorganizer2/2.5.2"));
        assert_eq!(config.steam.dir, Path::new("/home/user/.steam"));

        let skyrim = &config.instances["skyrimspecialedition"];
        assert_eq!(skyrim.app_id, 489_830);
        assert_eq!(skyrim.dir, Path::new("/home/user/games/mo2/skyrim_se"));
    }
}
