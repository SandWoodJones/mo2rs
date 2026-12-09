use std::path::Path;

use atomic_write_file::AtomicWriteFile;
use color_eyre::eyre;
use serde::{Serialize, de::DeserializeOwned};

/// The tab-separated format of `mo2`'s manifests and caches.
pub struct Tsv;

impl Tsv {
    /// Reads every row of the file at `path`.
    pub fn read<T: DeserializeOwned>(path: &Path) -> csv::Result<Vec<T>> {
        csv::ReaderBuilder::new()
            .delimiter(b'\t')
            .quoting(false) // Fields are never quoted, since Windows file names can't hold tabs or newlines.
            .from_path(path)?
            .deserialize()
            .collect()
    }

    /// Writes `rows` to the file at `path`, one column per field of `T`, replacing the old file only once every row is written.
    pub fn write<T: Serialize>(path: &Path, rows: impl IntoIterator<Item = T>) -> eyre::Result<()> {
        let mut writer = csv::WriterBuilder::new()
            .delimiter(b'\t')
            .quote_style(csv::QuoteStyle::Never)
            .from_writer(AtomicWriteFile::open(path)?);

        for row in rows {
            writer.serialize(row)?;
        }
        writer.into_inner()?.commit()?; // Writes out the rows `csv` still holds in memory, then saves the finished file over the old one.
        Ok(())
    }
}
