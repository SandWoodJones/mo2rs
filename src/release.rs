use std::path::PathBuf;

use serde::Deserialize;

/// The Mod Organizer build every instance is installed from.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub version: String,
    pub tree: PathBuf,
}
