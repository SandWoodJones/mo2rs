use std::{fmt, path::PathBuf};

use indoc::writedoc;

/// The `ModOrganizer.ini` a new instance starts with.
pub struct ModOrganizerIni {
    pub game_name: String,
    pub game_dir: PathBuf,
    pub version: String,
}

impl ModOrganizerIni {
    /// Qt's `QMessageBox::No`, stored so Mod Organizer doesn't offer to start Steam.
    const STEAM_QUERY_CONTINUE: u32 = 65536;
}

impl fmt::Display for ModOrganizerIni {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let game_path = self.game_dir.display().to_string().replace('/', r"\\");

        // `first_start=false` skips MO2's first-run wizard.
        writedoc!(
            f,
            "
                [General]
                gameName={}
                gamePath=Z:{}
                game_edition=Steam
                version={}
                first_start=false

                [customExecutables]
                size=0

                [DialogChoices]
                steamQuery={}

                [Settings]
            ",
            self.game_name,
            game_path,
            self.version,
            Self::STEAM_QUERY_CONTINUE
        )
    }
}

#[cfg(test)]
mod tests {
    use indoc::indoc;

    use super::*;

    #[test]
    fn ini_writes_the_game_path_as_a_windows_path_with_doubled_backslashes() {
        let ini = ModOrganizerIni {
            game_name: "Skyrim Special Edition".to_string(),
            game_dir: PathBuf::from(
                "/home/user/.local/share/Steam/steamapps/common/Skyrim Special Edition",
            ),
            version: "2.5.2".to_string(),
        };

        assert_eq!(
            ini.to_string(),
            indoc! {"
                [General]
                gameName=Skyrim Special Edition
                gamePath=Z:\\\\home\\\\user\\\\.local\\\\share\\\\Steam\\\\steamapps\\\\common\\\\Skyrim Special Edition
                game_edition=Steam
                version=2.5.2
                first_start=false

                [customExecutables]
                size=0

                [DialogChoices]
                steamQuery=65536

                [Settings]
            "}
        );
    }
}
