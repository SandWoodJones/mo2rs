use std::fmt::{self, Display, Formatter};
use std::path::{Path, PathBuf};
use std::{borrow::Borrow, iter};

use serde::{Deserialize, Serialize};
use serde_inline_default::serde_inline_default;

use crate::{files::PathExt, steam::AppId};

use super::{InstanceDir, ini::IniValue, run_menu::entry::RunMenuEntry};

#[derive(Debug, thiserror::Error)]
#[error("executable title {0:?} isn't a single directory name")]
pub struct ExecutableTitleError(pub String);

/// The title an executable is defined under in `[executables]` and listed by in an instance.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String")]
pub struct ExecutableTitle(String);

impl TryFrom<String> for ExecutableTitle {
    type Error = ExecutableTitleError;

    fn try_from(title: String) -> Result<Self, Self::Error> {
        if Path::new(&title).is_file_name() && !title.contains('\\') {
            Ok(Self(title))
        } else {
            Err(ExecutableTitleError(title))
        }
    }
}

impl AsRef<str> for ExecutableTitle {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl Display for ExecutableTitle {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

// Makes a map keyed by title searchable with a plain `&str`.
impl Borrow<str> for ExecutableTitle {
    fn borrow(&self) -> &str {
        &self.0
    }
}

/// The values `{game}`, `{instance}` and `{game_name}` expand to in an executable.
pub struct ExecutablePlaceholders {
    pub game_dir: PathBuf,
    pub instance_dir: InstanceDir,
    pub game_name: String,
}

impl ExecutablePlaceholders {
    /// `value` with its placeholders expanded, directories as Wine sees them.
    fn expand(&self, value: &str, tree_dir: Option<&Path>) -> String {
        let value = value
            .replace(
                "{game}",
                &Self::wine_path(&self.game_dir.display().to_string()),
            )
            .replace(
                "{instance}",
                &Self::wine_path(&self.instance_dir.display().to_string()),
            )
            .replace("{game_name}", &self.game_name);
        match tree_dir {
            Some(dir) => value.replace("{tree}", &Self::wine_path(&dir.display().to_string())),
            None => value,
        }
    }

    /// `value` expanded as a path, as Wine sees it.
    fn path(&self, value: &str, tree_dir: Option<&Path>) -> String {
        Self::wine_path(&self.expand(value, tree_dir)) // Turns a Linux path written without a placeholder into a Wine path: `/opt/loot/loot.exe` into `Z:/opt/loot/loot.exe`.
    }

    // Wine's `Z:` drive is the Linux root.
    fn wine_path(path: &str) -> String {
        if path.starts_with('/') {
            format!("Z:{path}")
        } else {
            path.to_string()
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ExecutableError {
    #[error("uses {{tree}} but has no tree")]
    UndefinedTree,
    #[error("uses {{{0}}}, which isn't a placeholder")]
    UnknownPlaceholder(String),
}

/// `[executables.<title>]` as written in `config.toml`.
#[serde_inline_default]
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExecutableFile {
    tree: Option<PathBuf>,
    binary: String,
    #[serde(default)]
    arguments: Vec<String>,
    working_directory: Option<String>,
    #[serde(default)]
    toolbar: bool,
    #[serde_inline_default(true)]
    own_icon: bool,
    #[serde(default)]
    hide: bool,
    steam_app_id: Option<AppId>,
}

/// A program added to Mod Organizer's run menu in the instances that list it.
#[derive(Clone, Deserialize)]
#[serde(try_from = "ExecutableFile")]
pub struct Executable(ExecutableFile);

impl Executable {
    /// The directory under `instance_dir` that a program's tree is copied into.
    pub fn tree_dir(instance_dir: &InstanceDir, title: &ExecutableTitle) -> PathBuf {
        instance_dir.join("tools").join(&title.0)
    }

    /// The program's files copied into each instance's `tools/<title>` directory, if it has any.
    pub fn tree(&self) -> Option<&Path> {
        self.0.tree.as_deref()
    }

    /// The program's run menu entry, titled `title`.
    pub fn entry(
        &self,
        title: &ExecutableTitle,
        placeholders: &ExecutablePlaceholders,
    ) -> RunMenuEntry {
        // Falls back to `binary`'s parent directory, or none if `binary` has no parent.
        let working_directory = self.0.working_directory.clone().unwrap_or_else(|| {
            Path::new(&self.0.binary)
                .parent()
                .map(|parent| parent.display().to_string())
                .unwrap_or_default()
        });

        // The program's `tools/<title>` directory, or `None` when `tree` is missing.
        let tree_dir = self
            .0
            .tree
            .as_ref()
            .map(|_| Self::tree_dir(&placeholders.instance_dir, title));

        let arguments: Vec<String> = self
            .0
            .arguments
            .iter()
            .map(|argument| placeholders.expand(argument, tree_dir.as_deref()))
            // Arguments become one command line, so arguments with spaces are quoted.
            .map(|argument| {
                if argument.contains(' ') {
                    format!("\"{argument}\"")
                } else {
                    argument
                }
            })
            .collect();

        RunMenuEntry::from([
            ("arguments", IniValue::from(arguments.join(" "))),
            (
                "binary",
                IniValue::from(placeholders.path(&self.0.binary, tree_dir.as_deref())),
            ),
            ("hide", IniValue::from(self.0.hide.to_string())),
            ("ownicon", IniValue::from(self.0.own_icon.to_string())),
            (
                "steamAppID",
                IniValue::from(
                    self.0
                        .steam_app_id
                        .map(|id| id.to_string())
                        .unwrap_or_default(),
                ), // Empty when the program gets no app id.
            ),
            ("title", IniValue::from(title.as_ref())),
            ("toolbar", IniValue::from(self.0.toolbar.to_string())),
            (
                "workingDirectory",
                IniValue::from(placeholders.path(&working_directory, tree_dir.as_deref())),
            ),
        ])
    }
}

impl TryFrom<ExecutableFile> for Executable {
    type Error = ExecutableError;

    fn try_from(file: ExecutableFile) -> Result<Self, Self::Error> {
        // The name between the braces of each placeholder, like `game_name` in `--game={game_name}`.
        let names = iter::once(&file.binary)
            .chain(&file.arguments)
            .chain(&file.working_directory)
            .flat_map(|value| value.split('{').skip(1)) // Splits each value at every `{`, keeping `<placeholder>}`.
            .filter_map(|after| after.split_once('}')) // Cuts each piece at the first `}`, skipping a `{` that is never closed.
            .map(|(name, _)| name); // Keeps the placeholder name before the `}`.

        for name in names {
            match name {
                "tree" if file.tree.is_none() => return Err(ExecutableError::UndefinedTree),
                "game" | "instance" | "game_name" | "tree" => {}
                _ => return Err(ExecutableError::UnknownPlaceholder(name.to_string())),
            }
        }

        Ok(Self(file))
    }
}

#[cfg(test)]
mod tests {
    use indoc::indoc;

    use super::*;

    fn placeholders() -> ExecutablePlaceholders {
        ExecutablePlaceholders {
            game_dir: PathBuf::from(
                "/home/user/.local/share/Steam/steamapps/common/Skyrim Special Edition",
            ),
            instance_dir: InstanceDir::try_from(PathBuf::from("/home/user/games/mo2/skyrim_se"))
                .unwrap(),
            game_name: "Skyrim Special Edition".to_string(),
        }
    }

    #[test]
    fn an_entry_matches_what_mo2_writes() {
        let loot: Executable = toml::from_str(indoc! {r#"
            binary = "/opt/loot/LOOT.exe"
            arguments = ["--game={game_name}", "--game-path={game}"]
            toolbar = true
        "#})
        .unwrap();

        let entry = loot.entry(&"LOOT".to_string().try_into().unwrap(), &placeholders());
        assert_eq!(
            entry.get("arguments"),
            Some(
                r#"\"--game=Skyrim Special Edition\" \"--game-path=Z:/home/user/.local/share/Steam/steamapps/common/Skyrim Special Edition\""#
            )
        );
        assert_eq!(entry.get("binary"), Some("Z:/opt/loot/LOOT.exe"));
        assert_eq!(entry.get("workingDirectory"), Some("Z:/opt/loot"));
        assert_eq!(entry.get("steamAppID"), Some(""));
        assert_eq!(entry.get("toolbar"), Some("true"));
    }

    #[test]
    fn placeholders_in_paths_expand_to_wine_paths() {
        let skse: Executable = toml::from_str(indoc! {r#"
            binary = "{game}/skse64_loader.exe"
            steam_app_id = 489830        
        "#})
        .unwrap();

        let entry = skse.entry(&"SKSE".to_string().try_into().unwrap(), &placeholders());
        assert_eq!(
            entry.get("binary"),
            Some(
                "Z:/home/user/.local/share/Steam/steamapps/common/Skyrim Special Edition/skse64_loader.exe"
            )
        );
        assert_eq!(
            entry.get("workingDirectory"),
            Some("Z:/home/user/.local/share/Steam/steamapps/common/Skyrim Special Edition")
        );
        assert_eq!(entry.get("steamAppID"), Some("489830"));
    }

    #[test]
    fn a_tree_placeholder_expands_to_the_tools_directory() {
        let bethini: Executable = toml::from_str(indoc! {r#"
            tree = "/opt/bethini-pie"
            binary = "{tree}/Bethini.exe"
        "#})
        .unwrap();

        let entry = bethini.entry(
            &"Bethini Pie".to_string().try_into().unwrap(),
            &placeholders(),
        );
        assert_eq!(
            entry.get("binary"),
            Some("Z:/home/user/games/mo2/skyrim_se/tools/Bethini Pie/Bethini.exe")
        );
        assert_eq!(
            entry.get("workingDirectory"),
            Some("Z:/home/user/games/mo2/skyrim_se/tools/Bethini Pie")
        );
    }

    #[test]
    fn a_tree_placeholder_without_a_tree_is_rejected() {
        let bethini: ExecutableFile = toml::from_str(indoc! {r#"
            binary = "{tree}/Bethini.exe"
        "#})
        .unwrap();

        assert!(matches!(
            Executable::try_from(bethini),
            Err(ExecutableError::UndefinedTree)
        ));
    }

    #[test]
    fn an_unknown_placeholder_is_rejected() {
        let loot: ExecutableFile = toml::from_str(indoc! {r#"
            binary = "/opt/loot/LOOT.exe"
            arguments = ["--game={gameName}"]
        "#})
        .unwrap();

        assert!(matches!(
            Executable::try_from(loot),
            Err(ExecutableError::UnknownPlaceholder(_))
        ));
    }

    #[test]
    fn a_title_must_be_one_directory_name() {
        for title in ["../mods", r"a\b"] {
            assert!(ExecutableTitle::try_from(title.to_string()).is_err());
        }
        assert!(ExecutableTitle::try_from("Bethini Pie".to_string()).is_ok());
    }
}
