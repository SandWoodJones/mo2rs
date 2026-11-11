use std::{path::PathBuf, str::FromStr};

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

/// Everything `mo2` is configured with, as read from `config.toml`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub release: Release,
    pub steam: Steam,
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
    }
}
