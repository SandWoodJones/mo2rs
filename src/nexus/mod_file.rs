use std::path::Path;

use hex::FromHex;
use serde::Deserialize;

use super::FileId;

#[derive(Debug, thiserror::Error)]
pub enum PickError {
    #[error("the mod has no file with id {0}")]
    NoSuchFile(FileId),
    #[error("the mod has {count} main files, pick one with --file-id:\n{listing}")]
    NotOneMain { count: usize, listing: String },
}

#[derive(Deserialize, strum::Display)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[strum(serialize_all = "SCREAMING_SNAKE_CASE")]
enum Category {
    Main,
    Update,
    Optional,
    Miscellaneous,
    #[serde(other)]
    Other,
}

/// A file uploaded to a mod's page on Nexus Mods.
#[derive(Deserialize)]
pub struct ModFile {
    pub file_id: FileId,
    pub name: String,
    pub version: String,
    pub file_name: String,
    #[serde(rename = "category_name")]
    category: Option<Category>,
    external_virus_scan_url: Option<String>,
}

impl ModFile {
    /// Returns the file with `file_id`, or the mod's only main file when `file_id` is `None`.
    pub fn pick(mut files: Vec<Self>, file_id: Option<FileId>) -> Result<Self, PickError> {
        if let Some(file_id) = file_id {
            return files
                .into_iter()
                .find(|file| file.file_id == file_id)
                .ok_or(PickError::NoSuchFile(file_id));
        }

        // Keeps only main, update, optional and miscellaneous files, by their id.
        files.retain(|file| !matches!(file.category, None | Some(Category::Other)));
        files.sort_by_key(|file| file.file_id);

        let count = files.iter().filter(|file| file.is_main()).count();
        if count == 1
            && let Some(index) = files.iter().position(Self::is_main)
        {
            return Ok(files.swap_remove(index));
        }

        let listing = files
            .iter()
            .map(Self::summary)
            .collect::<Vec<String>>()
            .join("\n");
        Err(PickError::NotOneMain { count, listing })
    }

    const fn is_main(&self) -> bool {
        matches!(self.category, Some(Category::Main))
    }

    /// Returns the file's id, category, version and name on one line.
    fn summary(&self) -> String {
        let category = self
            .category
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default();
        format!("{} {category} {} {}", self.file_id, self.version, self.name)
    }

    /// Returns the SHA-256 Nexus Mods published in the file's virus scan link, like `.../gui/file/<sha256>/detection`.
    pub fn published_sha256(&self) -> Option<[u8; 32]> {
        let (_, after) = self
            .external_virus_scan_url
            .as_deref()?
            .split_once("/file/")?; // `<sha256>/detection/...`, or `None` when the file has no scan link.
        let hex = after.split('/').next()?; // Leaves `<sha256>`.
        <[u8; 32]>::from_hex(hex).ok()
    }

    /// Returns a sanitized file name, like `sse-engine-fixes-6.1.1.7z`.
    pub fn sanitized_name(&self) -> String {
        let name = Self::slug(&self.name);
        let version = Self::slug(&self.version);
        // Some names already end with their own version, like `Address Library 11`.
        let stem = if name.ends_with(&version) {
            name
        } else {
            format!("{name}-{version}")
        };

        // Adds the extension of `file_name`, when it has one.
        match Path::new(&self.file_name).extension() {
            Some(extension) => format!("{stem}.{}", extension.display()),
            None => stem,
        }
    }

    /// Returns `text` lowercased, with each run of symbols and whitespace, except `.`, replaced by `-`.
    fn slug(text: &str) -> String {
        text.to_lowercase()
            .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.')) // Splits at every symbol and whitespace, except `.`.
            .filter(|part| !part.is_empty()) // Drops the empty strings between symbols and at the edges.
            .collect::<Vec<&str>>()
            .join("-")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(file_id: u64, category: &str) -> ModFile {
        serde_json::from_value(serde_json::json!({
            "id": [file_id, 1704],
            "file_id": file_id,
            "name": "SSE Engine Fixes",
            "version": "6.1.1",
            "category_id": 1,
            "category_name": category,
            "is_primary": false,
            "file_name": "SSE Engine Fixes-17230-6-1-1-1675366452.7z",
            "uploaded_timestamp": 1_675_366_452,
            "external_virus_scan_url": "https://www.virustotal.com/gui/file/2c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae/detection/f-2c26b46b-1675366452"
        })).unwrap()
    }

    #[test]
    fn the_only_main_file_is_picked() {
        let files = vec![file(1, "OPTIONAL"), file(2, "MAIN"), file(3, "OLD_VERSION")];

        assert_eq!(ModFile::pick(files, None).unwrap().file_id, FileId(2));
    }

    #[test]
    fn two_main_files_need_a_file_id() {
        let files = vec![file(1, "MAIN"), file(2, "MAIN")];

        assert!(matches!(
            ModFile::pick(files, None),
            Err(PickError::NotOneMain { count: 2, .. })
        ));
    }

    #[test]
    fn a_file_id_picks_that_file() {
        let files = vec![file(1, "MAIN"), file(2, "UPDATE")];

        assert_eq!(
            ModFile::pick(files, Some(FileId(2))).unwrap().file_id,
            FileId(2)
        );
    }

    #[test]
    fn the_published_scan_gives_the_hash() {
        let sha256 = file(1, "MAIN").published_sha256().unwrap();

        assert_eq!(
            hex::encode(sha256),
            "2c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae"
        );
    }

    #[test]
    fn the_sanitized_name_joins_name_version_and_extension() {
        assert_eq!(
            file(1, "MAIN").sanitized_name(),
            "sse-engine-fixes-6.1.1.7z"
        );
    }
}
