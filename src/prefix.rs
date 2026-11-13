use std::collections::{BTreeMap, btree_map};
use std::{ffi::OsStr, fmt, path::PathBuf};

use color_eyre::eyre::{self, OptionExt};
use indoc::writedoc;
use serde::Deserialize;

/// A font file installed into the prefix, and the Windows families it stands in for.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Font {
    pub file: PathBuf,
    pub family: String,
    #[serde(default)]
    pub replaces: Vec<String>,
}

/// `[prefix]` as written in `config.toml`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PrefixFile {
    #[serde(default)]
    fonts: Vec<Font>,
}

/// The Proton prefix setup every instance shares.
#[derive(Default, Deserialize)]
#[serde(try_from = "PrefixFile")]
pub struct Prefix {
    /// Keyed by the file name each font is installed under.
    pub fonts: BTreeMap<String, Font>,
}

impl TryFrom<PrefixFile> for Prefix {
    type Error = eyre::Report;

    fn try_from(file: PrefixFile) -> eyre::Result<Self> {
        let mut fonts: BTreeMap<String, Font> = BTreeMap::new();
        for font in file.fonts {
            let name = font
                .file
                .file_name()
                .and_then(OsStr::to_str)
                .ok_or_eyre(format!("{} has no UTF-8 file name", font.file.display()))?
                .to_owned();

            match fonts.entry(name) {
                btree_map::Entry::Occupied(entry) => eyre::bail!(
                    "{} and {} would both be installed as {}",
                    entry.get().file.display(),
                    font.file.display(),
                    entry.key()
                ),
                btree_map::Entry::Vacant(entry) => entry.insert(font),
            };
        }

        Ok(Self { fonts })
    }
}

impl fmt::Display for Prefix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writedoc!(
            f,
            r#"
                Windows Registry Editor Version 5.00

                [HKEY_CURRENT_USER\Environment]
                "QT_QPA_PLATFORM"="windows:fontengine=freetype"
                "QTWEBENGINE_CHROMIUM_FLAGS"="--no-sandbox --single-process --font-render-hinting=medium --enable-lcd-text"

                [HKEY_LOCAL_MACHINE\Software\Microsoft\Windows NT\CurrentVersion\Fonts]
            "#
        )?;
        for (name, font) in &self.fonts {
            writeln!(f, r#""{} (TrueType)"="{name}""#, font.family)?;
        }

        writeln!(
            f,
            "\n[HKEY_CURRENT_USER\\Software\\Wine\\Fonts\\Replacements]"
        )?;
        for font in self.fonts.values() {
            for family in &font.replaces {
                writeln!(f, r#""{family}"="{}""#, font.family)?;
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use indoc::indoc;

    use super::*;

    #[test]
    fn fonts_sharing_a_file_name_are_rejected() {
        let error = toml::from_str::<Prefix>(
            r#"
            [[fonts]]
            file = "/usr/share/fonts/TTF/DejaVuSans.ttf"
            family = "DejaVu Sans"

            [[fonts]]
            file = "/opt/fonts/DejaVuSans.ttf"
            family = "DejaVu Sans Patched"  
            "#,
        )
        .err()
        .unwrap();

        assert!(
            error
                .message()
                .contains("would both be installed as DejaVuSans.ttf")
        );
    }

    #[test]
    fn tweaks_register_each_font_and_the_families_it_replaces() {
        let prefix: Prefix = toml::from_str(
            r#"
            [[fonts]]
            file = "/usr/share/fonts/TTF/DejaVuSans.ttf"
            family = "DejaVu Sans"
            replaces = ["Segoe UI", "MS Shell Dlg"]

            [[fonts]]
            file = "/usr/share/fonts/TTF/Hack-Regular.ttf"
            family = "Hack"
            "#,
        )
        .unwrap();

        assert_eq!(
            prefix.to_string(),
            indoc! {r#"
                Windows Registry Editor Version 5.00

                [HKEY_CURRENT_USER\Environment]
                "QT_QPA_PLATFORM"="windows:fontengine=freetype"
                "QTWEBENGINE_CHROMIUM_FLAGS"="--no-sandbox --single-process --font-render-hinting=medium --enable-lcd-text"

                [HKEY_LOCAL_MACHINE\Software\Microsoft\Windows NT\CurrentVersion\Fonts]
                "DejaVu Sans (TrueType)"="DejaVuSans.ttf"
                "Hack (TrueType)"="Hack-Regular.ttf"

                [HKEY_CURRENT_USER\Software\Wine\Fonts\Replacements]
                "Segoe UI"="DejaVu Sans"
                "MS Shell Dlg"="DejaVu Sans"
            "#}
        );
    }
}
