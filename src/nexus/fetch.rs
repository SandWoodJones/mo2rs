use std::fmt::{self, Display, Formatter};

use base64::{Engine, prelude::BASE64_STANDARD};
use color_eyre::eyre;
use indoc::writedoc;

use crate::instance::nxm::NxmDomain;

use super::{FileId, ModId, api::Api, mod_file::ModFile, mod_url::ModUrl};

/// One Nexus Mods file pinned for download, with the hash to check against it.
pub struct Fetch {
    title: String,
    game: NxmDomain,
    mod_id: ModId,
    file_id: FileId,
    name: String,
    sha256: [u8; 32],
}

impl Fetch {
    /// Looks up the file `file_id` names on `url`'s mod page, or the page's one main file.
    pub fn resolve(api: &Api, url: ModUrl, file_id: Option<FileId>) -> eyre::Result<Self> {
        let mod_name = api.mod_name(&url)?;
        let file = ModFile::pick(api.files(&url)?, file_id.or(url.file_id))?; // Prefers `--file-id` over `url.file_id`.

        // Downloads and hashes the file only when Nexus Mods hasn't published its hash.
        let sha256 = file.published_sha256().map_or_else(
            || {
                tracing::info!(
                    "no published scan for {}, downloading it to hash it",
                    file.file_name
                );
                api.download_sha256(&url, &file)
            },
            Ok,
        )?;

        Ok(Self {
            title: format!("{mod_name} - {} {}", file.name, file.version),
            name: file.sanitized_name(),
            game: url.game,
            mod_id: url.mod_id,
            file_id: file.file_id,
            sha256,
        })
    }
}

impl Display for Fetch {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let Self {
            title,
            game,
            mod_id,
            file_id,
            name,
            sha256,
        } = self;
        let sha256 = BASE64_STANDARD.encode(sha256); // Encodes the hash for SRI form.

        writedoc!(
            f,
            r#"
            # {title}
            game = "{game}";
            modId = {mod_id};
            fileId = {file_id};
            name = "{name}";
            hash = "sha256-{sha256}";"#
        )
    }
}

#[cfg(test)]
mod tests {
    use hex::FromHex;
    use indoc::indoc;

    use super::*;

    #[test]
    fn a_fetch_prints_one_line_per_field_under_its_title() {
        let fetch = Fetch {
            title: "SSE Engine Fixes - SSE Engine Fixes 6.1.1".to_string(),
            game: NxmDomain::from("skyrimspecialedition".to_string()),
            mod_id: ModId(17230),
            file_id: FileId(229_424),
            name: "sse-engine-fixes-6.1.1.7z".to_string(),
            sha256: <[u8; 32]>::from_hex(
                "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            )
            .unwrap(),
        };

        assert_eq!(
            fetch.to_string(),
            indoc! {r#"
                # SSE Engine Fixes - SSE Engine Fixes 6.1.1
                game = "skyrimspecialedition";
                modId = 17230;
                fileId = 229424;
                name = "sse-engine-fixes-6.1.1.7z";
                hash = "sha256-47DEQpj8HBSa+/TImW+5JCeuQeRkm5NMpJWZG3hSuFU=";"#}
        );
    }
}
