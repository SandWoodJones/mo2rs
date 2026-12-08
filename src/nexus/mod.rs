pub mod api;
pub mod fetch;
pub mod mod_file;
pub mod mod_url;

use std::{io, path::PathBuf};

use serde::Deserialize;

/// The personal API key `mo2 nexus` calls the Nexus Mods API with.
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NexusKey {
    Key(String),
    KeyFile(PathBuf),
}

impl NexusKey {
    pub fn read(&self) -> io::Result<String> {
        match self {
            Self::Key(key) => Ok(key.clone()),
            Self::KeyFile(path) => Ok(fs_err::read_to_string(path)?.trim().to_string()),
        }
    }
}

/// The number Nexus Mods identifies a mod by within its game.
#[derive(Clone, derive_more::FromStr, derive_more::Display)]
pub struct ModId(u64);

/// The number Nexus Mods identifies an uploaded file by.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    derive_more::FromStr,
    derive_more::Display,
    Deserialize,
)]
pub struct FileId(u64);
