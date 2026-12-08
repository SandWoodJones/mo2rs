use std::collections::{BTreeMap, btree_map};
use std::fmt::{self, Display, Formatter};
use std::path::{Path, PathBuf};
use std::{borrow::Borrow, ffi::OsStr, io};

use indoc::writedoc;
use serde::{Deserialize, Serialize};

use crate::files::{PathExt, links::Links};
use crate::steam::game::Game;

#[derive(Debug, thiserror::Error)]
#[error("{0:?} can't be a font's name in the prefix")]
pub struct FontNameError(pub String);

/// The name a font is linked under in the prefix, a single Windows file name.
#[derive(
    Clone,
    Debug,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    derive_more::AsRef,
    derive_more::Display,
)]
#[serde(try_from = "String")]
#[as_ref(Path)]
pub struct FontName(String);

impl TryFrom<String> for FontName {
    type Error = FontNameError;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        // Rejects the characters Windows forbids in file names.
        if Path::new(&name).is_file_name()
            && !name.contains(['\\', '"', '<', '>', ':', '|', '?', '*'])
        {
            Ok(Self(name))
        } else {
            Err(FontNameError(name))
        }
    }
}

impl Borrow<str> for FontName {
    fn borrow(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PrefixError {
    #[error("{} has no UTF-8 file name", .0.display())]
    NotUtf8(PathBuf),
    #[error(transparent)]
    Name(#[from] FontNameError),
    #[error("{} and {} would both be installed as {name}", .first.display(), .second.display())]
    Shared {
        name: FontName,
        first: PathBuf,
        second: PathBuf,
    },
}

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
    pub fonts: BTreeMap<FontName, Font>,
}

impl Prefix {
    /// Each font's file, keyed by the name it's installed under.
    pub fn font_files(&self) -> BTreeMap<FontName, PathBuf> {
        self.fonts
            .iter()
            .map(|(name, font)| (name.clone(), font.file.clone()))
            .collect()
    }

    /// Links the fonts into `game`'s prefix, and removes the links of fonts only in `previous`.
    pub fn install_fonts(
        &self,
        game: &Game,
        previous: impl IntoIterator<Item = FontName>,
    ) -> io::Result<()> {
        let links = Links {
            dir: game.drive_c().join("windows/Fonts"),
        };
        links.update(&self.font_files(), previous)
    }
}

impl TryFrom<PrefixFile> for Prefix {
    type Error = PrefixError;

    fn try_from(file: PrefixFile) -> Result<Self, Self::Error> {
        let mut fonts: BTreeMap<FontName, Font> = BTreeMap::new();
        for font in file.fonts {
            let name = FontName::try_from(
                font.file
                    .file_name()
                    .and_then(OsStr::to_str)
                    .ok_or_else(|| PrefixError::NotUtf8(font.file.clone()))?
                    .to_owned(),
            )?;

            // Rejects a second font with the same name, whose link would replace the first one's.
            match fonts.entry(name) {
                btree_map::Entry::Occupied(entry) => {
                    return Err(PrefixError::Shared {
                        name: entry.key().clone(),
                        first: entry.get().file.clone(),
                        second: font.file,
                    });
                }
                btree_map::Entry::Vacant(entry) => entry.insert(font),
            };
        }

        Ok(Self { fonts })
    }
}

impl fmt::Display for Prefix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // `QT_QPA_PLATFORM` makes MO2's Qt draw text with FreeType. The Chromium flags run MO2's web views in one unsandboxed process with smoother text.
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

        // Registers each font file under its family, like `"DejaVu Sans (TrueType)"="DejaVuSans.ttf"`.
        for (name, font) in &self.fonts {
            writeln!(f, r#""{} (TrueType)"="{name}""#, font.family)?;
        }

        writeln!(
            f,
            "\n[HKEY_CURRENT_USER\\Software\\Wine\\Fonts\\Replacements]"
        )?;

        // Points each Windows family a font replaces at the font's family, like `"Segoe UI"="DejaVu Sans"`.
        for font in self.fonts.values() {
            for family in &font.replaces {
                writeln!(f, r#""{family}"="{}""#, font.family)?;
            }
        }

        Ok(())
    }
}

/// The registry keys that make the prefix open folders and text files with `mo2 open`.
pub struct OpenHandlers {
    pub program: PathBuf,
}

impl Display for OpenHandlers {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let program = self
            .program
            .display()
            .to_string()
            .replace('\\', r"\\") // Escapes each `\`.
            .replace('"', r#"\""#); // Escapes each `"`.
        let command = format!(r#"\"{program}\" open \"%1\""#);

        writedoc!(
            f,
            r#"
            [HKEY_CLASSES_ROOT\folder\shell\open\command]
            @="{command}"

            [HKEY_CLASSES_ROOT\folder\shell\explore\command]
            @="{command}"

            [HKEY_CLASSES_ROOT\.ini]
            @="inifile"
            "Content Type"="text/plain"

            [HKEY_CLASSES_ROOT\inifile\shell\open\command]
            @="{command}"

            [HKEY_CLASSES_ROOT\.txt]
            @="txtfile"
            "Content Type"="text/plain"

            [HKEY_CLASSES_ROOT\txtfile\shell\open\command]
            @="{command}"
        "#
        )
    }
}

#[cfg(test)]
mod tests {
    use indoc::indoc;

    use super::*;

    #[test]
    fn fonts_sharing_a_file_name_are_rejected() {
        let file: PrefixFile = toml::from_str(
            r#"
            [[fonts]]
            file = "/usr/share/fonts/TTF/DejaVuSans.ttf"
            family = "DejaVu Sans"

            [[fonts]]
            file = "/opt/fonts/DejaVuSans.ttf"
            family = "DejaVu Sans Patched"  
            "#,
        )
        .unwrap();

        assert!(matches!(
            Prefix::try_from(file),
            Err(PrefixError::Shared { .. })
        ));
    }

    #[test]
    fn a_font_name_must_be_one_windows_file_name() {
        for name in ["../../x.ttf", r"a\b.ttf", r#"a"b.ttf"#, "a:b.ttf"] {
            assert!(FontName::try_from(name.to_string()).is_err());
        }
        assert!(FontName::try_from("DejaVuSans.ttf".to_string()).is_ok());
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
