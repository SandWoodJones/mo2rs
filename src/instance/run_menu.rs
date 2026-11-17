use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use color_eyre::eyre;

use super::{Instance, ini::ModOrganizerIni};

/// The programs in Mod Organizer's run menu, as `ModOrganizer.ini` stores them.
pub struct RunMenu {
    // each entry maps a key such as `binary` to its value, escaped as Qt writes it.
    entries: Vec<BTreeMap<String, String>>,
}

impl RunMenu {
    /// The `ModOrganizer.ini` section holding the run menu.
    pub const SECTION: &str = "customExecutables";

    /// Puts `declared` in place of the entries an earlier sync declared, keeping the user's own.
    pub fn merge(&mut self, declared: Vec<BTreeMap<String, String>>, previous: &BTreeSet<String>) {
        // menu stores titles escaped, so the earlier sync's titles are escaped to match.
        let previous: BTreeSet<String> = previous
            .iter()
            .map(|title| ModOrganizerIni::escape(title))
            .collect();
        let mut declared: BTreeMap<String, BTreeMap<String, String>> = declared
            .into_iter()
            .map(|entry| (entry.get("title").cloned().unwrap_or_default(), entry)) // pairs each entry with its title, or an empty one if it has none.
            .collect();

        let mut merged = Vec::new();
        // goes through the menu in order, emptying it. Only new entries are left in `declared` after this loop.
        for entry in self.entries.drain(..) {
            let title = entry.get("title").cloned().unwrap_or_default();
            // `remove` takes the declared entry out of `declared`.
            if let Some(replacement) = declared.remove(&title) {
                // a declared entry takes the place of the menu's entry with its title.
                merged.push(replacement);
            } else if previous.contains(&title) {
                // an earlier sync declared this entry but it's not present in the current config anymore.
                tracing::info!("removing executable {title}");
            } else {
                // the user added this entry in MO2.
                merged.push(entry);
            }
        }

        // declared entries the menu didn't have yet go at the end.
        for (title, entry) in declared {
            tracing::info!("adding executable {title}");
            merged.push(entry);
        }

        self.entries = merged;
    }

    /// Puts `declared` into the run menu of the `ModOrganizer.ini` at `path`.
    pub fn update(
        path: &Path,
        declared: Vec<BTreeMap<String, String>>,
        previous: &BTreeSet<String>,
    ) -> eyre::Result<()> {
        let mut ini = ModOrganizerIni::load(path)?;

        // a missing section reads as an empty menu.
        let section = ini.section(Self::SECTION);
        let mut menu = Self::from(&*section); // lends `section` out read-only.
        menu.merge(declared, previous);
        let merged = ini::Properties::from(&menu);
        if merged == *section {
            return Ok(());
        }

        // MO2 writes its ini back when it closes, which would undo this.
        eyre::ensure!(
            !Instance::mod_organizer_running()?,
            "Mod Organizer is running. Close it, then re-run."
        );
        *section = merged;

        tracing::info!("writing the run menu into {}", path.display());
        ini.save(path)?;
        Ok(())
    }
}

impl From<&ini::Properties> for RunMenu {
    fn from(section: &ini::Properties) -> Self {
        let mut entries: BTreeMap<usize, BTreeMap<String, String>> = BTreeMap::new();
        for (key, value) in section {
            // picks out entry keys like `3\binary`, skipping `size`.
            if let Some((index, key)) = key.split_once('\\')
                && let Ok(index) = index.parse()
            {
                entries
                    .entry(index)
                    .or_default() // starts the entry at the first key with this index.
                    .insert(key.to_string(), value.to_string());
            }
        }

        Self {
            entries: entries.into_values().collect(), // in index order.
        }
    }
}

impl From<&RunMenu> for ini::Properties {
    fn from(menu: &RunMenu) -> Self {
        let mut section = Self::new();
        section.insert("size", menu.entries.len().to_string());
        // Qt numbers array entries, starting from 1.
        for (index, entry) in (1..).zip(&menu.entries) {
            for (key, value) in entry {
                section.insert(format!("{index}\\{key}"), value);
            }
        }

        section
    }
}

#[cfg(test)]
mod tests {
    use indoc::indoc;

    use super::*;

    const SECTION: &str = indoc! {r#"
        [customExecutables]
        size=2
        1\arguments=
        1\binary=Z:/home/user/.local/share/Steam/steamapps/common/Skyrim Special Edition/skse64_loader.exe
        1\hide=false
        1\ownicon=false
        1\steamAppID=
        1\title=SKSE
        1\toolbar=false
        1\workingDirectory=
        2\arguments=\"--game=Skyrim Special Edition\"
        2\binary=Z:/opt/loot/LOOT.exe
        2\hide=false
        2\ownicon=true
        2\steamAppID=
        2\title=LOOT
        2\toolbar=true
        2\workingDirectory=Z:/opt/loot
    "#};

    fn parsed() -> (ini::Properties, RunMenu) {
        let mut ini: ModOrganizerIni = SECTION.parse().unwrap();
        let section = ini.section(RunMenu::SECTION).clone();
        let menu = RunMenu::from(&section);
        (section, menu)
    }

    fn entry(title: &str) -> BTreeMap<String, String> {
        BTreeMap::from([("title".to_string(), title.to_string())])
    }

    fn titles(menu: &RunMenu) -> Vec<&str> {
        menu.entries
            .iter()
            .map(|entry| entry["title"].as_str())
            .collect()
    }

    #[test]
    fn an_untouched_menu_is_written_back_unchanged() {
        let (section, menu) = parsed();
        assert_eq!(ini::Properties::from(&menu), section);
    }

    #[test]
    fn merging_replaces_declared_entries_removes_dropped_ones_and_keeps_the_users() {
        let (_, mut menu) = parsed();
        menu.merge(
            vec![entry("BethINI"), entry("SKSE")],
            &BTreeSet::from(["LOOT".to_string()]),
        );
        assert_eq!(titles(&menu), ["SKSE", "BethINI"]);
        assert_eq!(menu.entries[0], entry("SKSE"));

        let (_, mut menu) = parsed();
        menu.merge(vec![], &BTreeSet::new());
        assert_eq!(titles(&menu), ["SKSE", "LOOT"]);
    }
}
