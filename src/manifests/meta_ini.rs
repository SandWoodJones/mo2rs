use std::{io, path::Path, str::FromStr};

use color_eyre::eyre::{self, Context};
use ini::Ini;

/// A mod's `meta.ini`, where MO2 keeps the mod's settings and metadata.
#[derive(Default)]
pub struct MetaIni(Ini);

impl MetaIni {
    /// The settings file MO2 keeps in each mod's root and rewrites itself. Left out of manifests.
    pub const FILE: &str = "meta.ini";

    /// Reads the `meta.ini` at `path`. A missing file, usually because the mod wasn't installed by MO2, reads as having no settings.
    pub fn read(path: &Path) -> eyre::Result<Self> {
        match fs_err::read_to_string(path) {
            Ok(text) => text
                .parse()
                .wrap_err_with(|| format!("failed to parse {}", path.display())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.into()),
        }
    }

    /// The name or path of the mod's installation archive, or `None` if `[General]`'s `installationFile` key is empty or missing.
    pub fn installation_file(&self) -> Option<&str> {
        self.0
            .get_from(Some("General"), "installationFile")
            .filter(|value| !value.is_empty())
    }
}

impl FromStr for MetaIni {
    type Err = ini::ParseError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        // Keeps `\` escapes as written.
        let options = ini::ParseOption {
            enabled_escape: false,
            ..ini::ParseOption::default()
        };
        Ini::load_from_str_opt(text, options).map(Self)
    }
}

#[cfg(test)]
mod tests {
    use indoc::indoc;

    use super::*;

    #[test]
    fn the_installation_file_is_read_without_its_quotes() {
        let meta_ini: MetaIni = indoc! {r#"
            [General]
            gameName=SkyrimSE
            modid=1234
            category="8,"
            installationFile="Bows, Arrows 1234 1.0.zip"
            color=@Variant(\0\0\0\x43\x1\xff\xff==\xbe\xbejj\0\0)
        "#}
        .parse()
        .unwrap();

        assert_eq!(
            meta_ini.installation_file(),
            Some("Bows, Arrows 1234 1.0.zip")
        );
    }
}
