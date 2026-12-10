use std::fmt::{self, Display, Formatter};
use std::{borrow::Borrow, io, path::Path, str::FromStr};

use color_eyre::eyre::{self, Context};
use ini::Ini;

use super::{Keyed, run_menu::RunMenu};

/// A value in `ModOrganizer.ini`, escaped the way Qt writes it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, derive_more::AsRef)]
#[as_ref(str)]
pub struct IniValue(String);

impl IniValue {
    /// Escapes `value` for a Qt 6 ini file.
    fn escape(value: &str) -> String {
        let mut escaped = String::new();
        let mut after_hex_escape = false; // `true` while the last piece written is a `\x` or `\0` escape.
        for character in value.chars() {
            let piece: String = match character {
                // Escapes a hex digit right after `\x...` or `\0`, since Qt would read `\x1b` then `c` as `\x1bc`.
                _ if after_hex_escape && character.is_ascii_hexdigit() => {
                    format!(r"\x{:x}", u32::from(character))
                }
                '\0' => r"\0".into(),
                '\x07' => r"\a".into(),
                '\x08' => r"\b".into(),
                '\x0c' => r"\f".into(),
                '\n' => r"\n".into(),
                '\r' => r"\r".into(),
                '\t' => r"\t".into(),
                '\x0b' => r"\v".into(),
                '\\' | '"' => format!(r"\{character}"),
                // Escapes other control characters as `\x` + their code in hex.
                '\x01'..='\x1f' => format!(r"\x{:x}", u32::from(character)),
                // Writes everything else as UTF-8.
                _ => character.into(),
            };

            after_hex_escape = piece.starts_with(r"\x") || piece == r"\0";
            escaped.push_str(&piece);
        }

        escaped
    }
}

impl From<&str> for IniValue {
    fn from(value: &str) -> Self {
        // Doubles a leading `@`, since Qt reads `@` as the start of a typed value.
        let escaped = if value.starts_with('@') {
            Self::escape(&format!("@{value}"))
        } else {
            Self::escape(value)
        };

        // Quotes values holding `;`, `,` or `=`, or starting or ending with a space.
        if escaped.starts_with(' ') || escaped.ends_with(' ') || value.contains([';', ',', '=']) {
            Self(format!("\"{escaped}\""))
        } else {
            Self(escaped)
        }
    }
}

impl From<String> for IniValue {
    fn from(value: String) -> Self {
        Self::from(value.as_str())
    }
}

impl Borrow<str> for IniValue {
    fn borrow(&self) -> &str {
        &self.0
    }
}

/// The keys and values of one `ModOrganizer.ini` section.
pub type IniSection = Vec<Keyed<String, IniValue>>;

/// An instance's `ModOrganizer.ini`.
pub struct ModOrganizerIni(Ini);

impl ModOrganizerIni {
    /// Qt's `QMessageBox::No`, stored so Mod Organizer doesn't offer to start Steam.
    const STEAM_QUERY_CONTINUE: u32 = 65536;

    /// Builds the `ModOrganizer.ini` a new instance starts with.
    pub fn new(game_name: &str, game_dir: &Path, version: &str) -> Self {
        let game_path = format!("Z:{}", game_dir.display()).replace('/', r"\");

        let mut ini = Ini::new();
        ini.with_section(Some("General"))
            .set("gameName", IniValue::from(game_name).0)
            .set("gamePath", IniValue::from(game_path.as_str()).0)
            .set("game_edition", "Steam")
            .set("version", IniValue::from(version).0)
            .set("first_start", "false"); // Skips MO2's first-run wizard.
        ini.with_section(Some(RunMenu::SECTION)).set("size", "0");
        ini.with_section(Some("DialogChoices"))
            .set("steamQuery", Self::STEAM_QUERY_CONTINUE.to_string());

        Self(ini)
    }

    /// Reads the `ModOrganizer.ini` at `path`.
    pub fn load(path: &Path) -> eyre::Result<Self> {
        fs_err::read_to_string(path)?
            .parse()
            .wrap_err_with(|| format!("failed to parse {}", path.display()))
    }

    /// Writes the ini to `path`.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        fs_err::write(path, self.to_string())
    }

    /// Returns the keys and values in the `name` section, or an empty `Vec` if it's missing.
    pub fn section(&self, name: &str) -> IniSection {
        self.0
            .section(Some(name))
            .into_iter()
            .flatten() // Iterates the section's keys and values, or nothing if the section is missing.
            .map(|(key, value)| Keyed {
                key: key.to_string(),
                value: IniValue(value.to_string()),
            })
            .collect()
    }

    /// Replaces the `name` section with `new`.
    pub fn set_section(&mut self, name: &str, new: IniSection) {
        let mut section = ini::Properties::new();
        for Keyed { key, value } in new {
            section.append(key, value.0);
        }

        *self
            .0
            .entry(Some(name.to_string()))
            .or_insert_with(ini::Properties::new) = section; // Adds the section if it's missing, then replaces what it holds.
    }
}

impl FromStr for ModOrganizerIni {
    type Err = ini::ParseError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        // Keeps quotes and backslashes as written, since `IniValue` holds escaped text.
        let options = ini::ParseOption {
            enabled_quote: false,
            enabled_escape: false,
            ..ini::ParseOption::default()
        };
        Ini::load_from_str_opt(text, options).map(Self)
    }
}

impl Display for ModOrganizerIni {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        // Writes values as they are, with Windows line endings.
        let options = ini::WriteOption {
            escape_policy: ini::EscapePolicy::Nothing,
            line_separator: ini::LineSeparator::CRLF,
            ..ini::WriteOption::default()
        };
        // rust-ini only writes into an `io::Write`, so the text goes through a buffer.
        let mut text = Vec::new();
        self.0
            .write_to_opt(&mut text, options)
            .map_err(|_| fmt::Error)?;

        f.write_str(&String::from_utf8_lossy(&text))
    }
}

#[cfg(test)]
mod tests {
    use indoc::indoc;

    use super::*;

    #[test]
    fn a_new_ini_writes_the_game_path_as_a_windows_path_with_doubled_backslashes() {
        let ini = ModOrganizerIni::new(
            "Skyrim Special Edition",
            Path::new("/home/user/.local/share/Steam/steamapps/common/Skyrim Special Edition"),
            "2.5.2",
        );

        assert_eq!(
            ini.to_string(),
            indoc! {r"
                [General]
                gameName=Skyrim Special Edition
                gamePath=Z:\\home\\user\\.local\\share\\Steam\\steamapps\\common\\Skyrim Special Edition
                game_edition=Steam
                version=2.5.2
                first_start=false

                [customExecutables]
                size=0

                [DialogChoices]
                steamQuery=65536
            "}.replace('\n', "\r\n")
        );
    }

    #[test]
    fn escaping_follows_qt() {
        assert_eq!(
            IniValue::from(r#"-D:"C:\Data""#).as_ref(),
            r#"-D:\"C:\\Data\""#
        );
        assert_eq!(IniValue::from("a, b").as_ref(), r#""a, b""#);
        assert_eq!(IniValue::from("Grüße").as_ref(), "Grüße");
        assert_eq!(IniValue::from("a\tb\x1bc").as_ref(), r"a\tb\x1b\x63");
        assert_eq!(IniValue::from("--mode=fast").as_ref(), r#""--mode=fast""#);
        assert_eq!(IniValue::from("@home").as_ref(), "@@home");
    }
}
