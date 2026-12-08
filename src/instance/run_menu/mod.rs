pub mod entry;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use color_eyre::eyre;

use super::ini::{IniSection, IniValue, ModOrganizerIni};
use super::{Keyed, executable::ExecutableTitle, running::RunningModOrganizer};

use entry::RunMenuEntry;

/// The programs in Mod Organizer's run menu, as `ModOrganizer.ini` stores them.
pub struct RunMenu {
    // each entry maps a key such as `binary` to its value, escaped as Qt writes it.
    entries: Vec<RunMenuEntry>,
}

impl RunMenu {
    /// The `ModOrganizer.ini` section holding the run menu.
    pub const SECTION: &str = "customExecutables";

    /// Puts `declared` in place of the entries an earlier sync declared, keeping the user's own.
    pub fn merge(&mut self, declared: Vec<RunMenuEntry>, previous: &BTreeSet<ExecutableTitle>) {
        // menu stores titles escaped, so the earlier sync's titles are escaped to match.
        let previous: BTreeSet<IniValue> = previous
            .iter()
            .map(|title| IniValue::from(title.as_ref()))
            .collect();
        let mut declared: BTreeMap<String, RunMenuEntry> = declared
            .into_iter()
            .map(|entry| (entry.title().to_string(), entry)) // pairs each entry with its title, or an empty one if it has none.
            .collect();

        let mut merged = Vec::new();
        // goes through the menu in order, emptying it. Only new entries are left in `declared` after this loop.
        for entry in self.entries.drain(..) {
            // `remove` takes the declared entry out of `declared`.
            if let Some(replacement) = declared.remove(entry.title()) {
                // a declared entry takes the place of the menu's entry with its title.
                merged.push(replacement);
            } else if previous.contains(entry.title()) {
                // an earlier sync declared this entry but it's not present in the current config anymore.
                tracing::info!("removing executable {}", entry.title());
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
        declared: Vec<RunMenuEntry>,
        previous: &BTreeSet<ExecutableTitle>,
    ) -> eyre::Result<()> {
        let mut ini = ModOrganizerIni::load(path)?;

        // a missing section reads as an empty menu.
        let section = ini.section(Self::SECTION);
        let mut menu = Self::from(&section);
        menu.merge(declared, previous);
        let merged = IniSection::from(&menu);
        if merged == section {
            return Ok(());
        }

        // MO2 writes its ini back when it closes, which would undo this.
        eyre::ensure!(
            !RunningModOrganizer::any()?,
            "Mod Organizer is running. Close it, then re-run."
        );
        ini.set_section(Self::SECTION, merged);

        tracing::info!("writing the run menu into {}", path.display());
        ini.save(path)?;
        Ok(())
    }
}

impl From<&IniSection> for RunMenu {
    fn from(section: &IniSection) -> Self {
        let mut entries: BTreeMap<usize, RunMenuEntry> = BTreeMap::new();
        for Keyed { key, value } in section {
            // picks out entry keys like `3\binary`, skipping `size`.
            if let Some((index, key)) = key.split_once('\\')
                && let Ok(index) = index.parse()
            {
                entries
                    .entry(index)
                    .or_default() // starts the entry at the first key with this index.
                    .insert(key, value.clone());
            }
        }

        Self {
            entries: entries.into_values().collect(), // in index order.
        }
    }
}

// turns the menu back into the keys and values of its section.
impl From<&RunMenu> for IniSection {
    fn from(menu: &RunMenu) -> Self {
        let mut section = vec![Keyed {
            key: "size".to_string(),
            value: IniValue::from(menu.entries.len().to_string()),
        }];
        // Qt numbers array entries, starting from 1.
        for (index, entry) in (1..).zip(&menu.entries) {
            for (key, value) in entry {
                section.push(Keyed {
                    key: format!("{index}\\{key}"),
                    value: value.clone(),
                });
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

    fn parsed() -> (IniSection, RunMenu) {
        let ini: ModOrganizerIni = SECTION.parse().unwrap();
        let section = ini.section(RunMenu::SECTION);
        let menu = RunMenu::from(&section);
        (section, menu)
    }

    fn entry(title: &str) -> RunMenuEntry {
        RunMenuEntry::from([("title", IniValue::from(title))])
    }

    fn titles(menu: &RunMenu) -> Vec<&str> {
        menu.entries.iter().map(RunMenuEntry::title).collect()
    }

    #[test]
    fn an_untouched_menu_is_written_back_unchanged() {
        let (section, menu) = parsed();
        assert_eq!(IniSection::from(&menu), section);
    }

    #[test]
    fn merging_replaces_declared_entries_removes_dropped_ones_and_keeps_the_users() {
        let (_, mut menu) = parsed();
        menu.merge(
            vec![entry("BethINI"), entry("SKSE")],
            &BTreeSet::from([ExecutableTitle::try_from("LOOT".to_string()).unwrap()]),
        );
        assert_eq!(titles(&menu), ["SKSE", "BethINI"]);
        assert_eq!(menu.entries[0], entry("SKSE"));

        let (_, mut menu) = parsed();
        menu.merge(vec![], &BTreeSet::new());
        assert_eq!(titles(&menu), ["SKSE", "LOOT"]);
    }
}
