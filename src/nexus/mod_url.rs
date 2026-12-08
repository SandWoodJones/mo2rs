use std::str::FromStr;

use crate::instance::nxm::NxmDomain;

use super::{FileId, ModId};

#[derive(Debug, thiserror::Error)]
#[error("{0} isn't a Nexus Mods mod page")]
pub struct ModUrlError(pub String);

/// A mod's page on Nexus Mods, like `https://www.nexusmods.com/skyrimspecialedition/mods/12604`.
#[derive(Clone)]
pub struct ModUrl {
    pub game: NxmDomain,
    pub mod_id: ModId,
    pub file_id: Option<FileId>,
}

impl FromStr for ModUrl {
    type Err = ModUrlError;

    fn from_str(url: &str) -> Result<Self, Self::Err> {
        let error = || ModUrlError(url.to_string()); // A closure, so each failed check below gets its own error.

        // The page's path and query, like `skyrimspecialedition/mods/12604` and `tab=files&file_id=749043`.
        let (_, path) = url.split_once("nexusmods.com/").ok_or_else(error)?; // Cuts off the scheme and host, rejecting a URL from another site.
        let path = path.strip_prefix("games/").unwrap_or(path); // Drops `games/`, present in some links.
        let (path, query) = path.split_once('?').unwrap_or((path, ""));

        // Takes the first three segments of the path, which must be `<game>/mods/<mod id>`.
        let mut parts = path.split('/');
        let (Some(game), Some("mods"), Some(mod_id)) = (parts.next(), parts.next(), parts.next())
        else {
            return Err(error());
        };

        // The number after `file_id=` in the query, like `749043`, or `None` when the query has none.
        let file_id = query
            .split(['&', '#']) // Splits the query into `key=value` pairs, also splitting at a `#`.
            .find_map(|pair| pair.strip_prefix("file_id=")) // Keeps the value of the first `file_id` pair.
            .map(str::parse)
            .transpose() // `Option<Result>` to `Result<Option>`, so `?` rejects a value that isn't a number.
            .map_err(|_| error())?;

        Ok(Self {
            game: NxmDomain::from(game.to_string()),
            mod_id: mod_id.parse().map_err(|_| error())?,
            file_id,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_gives_its_game_mod_and_file() {
        let url: ModUrl =
            "https://www.nexusmods.com/skyrimspecialedition/mods/12604?tab=files&file_id=749043"
                .parse()
                .unwrap();

        assert_eq!(url.game.to_string(), "skyrimspecialedition");
        assert_eq!(url.mod_id.0, 12604);
        assert_eq!(url.file_id, Some(FileId(749_043)));
    }

    #[test]
    fn a_page_under_games_is_read_the_same() {
        let url: ModUrl = "https://www.nexusmods.com/games/skyrimspecialedition/mods/12604"
            .parse()
            .unwrap();

        assert_eq!(url.game.to_string(), "skyrimspecialedition");
        assert_eq!(url.mod_id.0, 12604);
        assert_eq!(url.file_id, None);
    }

    #[test]
    fn a_page_that_isnt_a_mod_is_rejected() {
        for url in [
            "https://www.nexusmods.com/skyrimspecialedition",
            "https://www.nexusmods.com/skyrimspecialedition/images/12604",
            "https://www.nexusmods.com/skyrimspecialedition/mods/latest",
            "https://example.com/skyrimspecialedition/mods/12604",
        ] {
            assert!(url.parse::<ModUrl>().is_err(), "{url}");
        }
    }
}
