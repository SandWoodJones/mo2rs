use std::io;

use color_eyre::eyre::{self, Context, OptionExt};
use serde::{Deserialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};

use crate::nexus::NexusKey;

use super::{mod_file::ModFile, mod_url::ModUrl};

#[derive(Deserialize)]
struct ModInfo {
    name: String,
}

#[derive(Deserialize)]
struct FileList {
    files: Vec<ModFile>,
}

#[derive(Deserialize)]
struct DownloadLink {
    #[serde(rename = "URI")]
    uri: String,
}

/// The Nexus Mods v1 API, called with a personal API key.
pub struct Api {
    key: String,
}

impl Api {
    const URL: &str = "https://api.nexusmods.com/v1";

    /// Returns the JSON at `games/<game>/mods/<mod id><path>`, parsed into `T`.
    fn get<T: DeserializeOwned>(&self, url: &ModUrl, path: &str) -> eyre::Result<T> {
        let path = format!("games/{}/mods/{}{path}", url.game, url.mod_id);
        ureq::get(format!("{}/{path}", Self::URL))
            .header("apikey", &self.key)
            .header("Application-Name", env!("CARGO_PKG_NAME"))
            .header("Application-Version", env!("CARGO_PKG_VERSION"))
            .call()
            .and_then(|mut response| response.body_mut().read_json())
            .wrap_err_with(|| format!("failed to get {path}"))
    }

    pub fn mod_name(&self, url: &ModUrl) -> eyre::Result<String> {
        let info: ModInfo = self.get(url, ".json")?;
        Ok(info.name)
    }

    /// Returns every file on the mod's page.
    pub fn files(&self, url: &ModUrl) -> eyre::Result<Vec<ModFile>> {
        let list: FileList = self.get(url, "/files.json")?;
        Ok(list.files)
    }

    /// Downloads `file` and returns its SHA-256, which needs Nexus Mods Premium.
    pub fn download_sha256(&self, url: &ModUrl, file: &ModFile) -> eyre::Result<[u8; 32]> {
        let links: Vec<DownloadLink> =
            self.get(url, &format!("/files/{}/download_link.json", file.file_id))?;
        let link = links
            .into_iter()
            .next()
            .ok_or_eyre("the API returned no download link")?;

        let mut response = ureq::get(link.uri.replace(' ', "%20"))
            .call()
            .wrap_err_with(|| format!("failed to download {}", file.file_name))?;
        let mut sha256 = Sha256::new();
        io::copy(&mut response.body_mut().as_reader(), &mut sha256)?; // Hashes the download as it streams, without keeping it.
        Ok(sha256.finalize().into())
    }
}

impl TryFrom<&NexusKey> for Api {
    type Error = io::Error;

    fn try_from(key: &NexusKey) -> io::Result<Self> {
        Ok(Self { key: key.read()? })
    }
}
