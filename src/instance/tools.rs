use std::path::{Path, PathBuf};
use std::{collections::BTreeMap, io};

use serde::{Deserialize, Serialize};

use crate::files::PathExt;

use super::executable::Executable;

/// An instance's executable trees, keyed by title.
#[derive(Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ToolTrees(BTreeMap<String, PathBuf>);

impl ToolTrees {
    /// The trees of the executables titled in `titles`.
    pub fn new(titles: &[String], executables: &BTreeMap<String, Executable>) -> Self {
        Self(
            titles
                .iter()
                .filter_map(|title| {
                    executables[title] // `Config` rejects titles `executables` doesn't define.
                        .tree
                        .clone()
                        .map(|tree| (title.clone(), tree)) // skips executables without a tree.
                })
                .collect(),
        )
    }

    /// Copies each tree into its directory under `instance_dir`, writable by its owner.
    pub fn copy_into(&self, instance_dir: &Path) -> io::Result<()> {
        for (title, tree) in &self.0 {
            tracing::info!("installing tool {title}");
            tree.copy_writable(&Executable::tree_dir(instance_dir, title))?;
        }

        Ok(())
    }

    /// Removes the tool directories under `instance_dir` for titles only `previous` has.
    pub fn remove_stale(&self, instance_dir: &Path, previous: &Self) -> io::Result<()> {
        for title in previous
            .0
            .keys()
            .filter(|title| !self.0.contains_key(*title))
        {
            let dir = Executable::tree_dir(instance_dir, title);
            tracing::info!("removing stale {}", dir.display());
            dir.remove()?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use indoc::indoc;

    use super::*;

    #[test]
    fn tool_trees_come_from_listed_executables_with_a_tree() {
        let executables: BTreeMap<String, Executable> = toml::from_str(indoc! {r#"
            [LOOT]
            binary = "/opt/loot/LOOT.exe"

            ["Bethini Pie"]
            tree = "/opt/bethini-pie"
            binary = "{tree}/Bethini.exe"

            [SSEEdit]
            tree = "/opt/sseedit"
            binary = "{tree}/xTESEdit.exe"
        "#})
        .unwrap();

        let trees = ToolTrees::new(
            &["LOOT".to_string(), "Bethini Pie".to_string()],
            &executables,
        );
        assert_eq!(
            trees.0,
            BTreeMap::from([("Bethini Pie".to_string(), PathBuf::from("/opt/bethini-pie"))])
        );
    }
}
