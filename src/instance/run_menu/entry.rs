use std::collections::{BTreeMap, btree_map};

use crate::instance::ini::IniValue;

/// A program in Mod Organizer's run menu, as `ModOrganizer.ini` stores it.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct RunMenuEntry(BTreeMap<String, IniValue>);

impl RunMenuEntry {
    /// The entry's title, or an empty string if it has none.
    pub fn title(&self) -> &str {
        self.get("title").unwrap_or_default()
    }

    /// The value of `key`, if it exists.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(AsRef::as_ref)
    }

    /// Sets `key` to `value`.
    pub fn insert(&mut self, key: &str, value: IniValue) {
        self.0.insert(key.to_string(), value);
    }
}

// builds an entry from an array of any length of key and value pairs.
impl<const N: usize> From<[(&str, IniValue); N]> for RunMenuEntry {
    fn from(values: [(&str, IniValue); N]) -> Self {
        Self(
            values
                .into_iter()
                .map(|(key, value)| (key.to_string(), value))
                .collect(),
        )
    }
}

// a `for` loop over `&entry` yields each key with its escaped value.
impl<'entry> IntoIterator for &'entry RunMenuEntry {
    type Item = (&'entry String, &'entry IniValue); // a key and its value, borrowed from the entry.
    type IntoIter = btree_map::Iter<'entry, String, IniValue>; // the inner map's own iterator, so keys come out sorted, as Qt writes them.

    fn into_iter(self) -> Self::IntoIter {
        self.0.iter()
    }
}
