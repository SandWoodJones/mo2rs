use std::path::{Path, PathBuf};
use std::{collections::BTreeMap, io};

use serde::{Deserialize, Serialize};

use crate::files::PathExt;

use super::Listed;
use super::executable::{Executable, ExecutableTitle};

/// An instance's executable trees, keyed by title.
#[derive(Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ToolTrees(BTreeMap<ExecutableTitle, PathBuf>);

impl ToolTrees {
    /// The trees of `executables`, keyed by title.
    pub fn new(executables: &[Listed<ExecutableTitle, Executable>]) -> Self {
        Self(
            executables
                .iter()
                .filter_map(|executable| {
                    executable
                        .value
                        .tree
                        .clone()
                        .map(|tree| (executable.key.clone(), tree)) // skips executables without a tree.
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
        let executables: BTreeMap<ExecutableTitle, Executable> = toml::from_str(indoc! {r#"
            [LOOT]
            binary = "/opt/loot/LOOT.exe"

            ["Bethini Pie"]
            tree = "/opt/bethini-pie"
            binary = "{tree}/Bethini.exe"
        "#})
        .unwrap();

        let executables: Vec<Listed<ExecutableTitle, Executable>> = executables
            .into_iter()
            .map(|(key, value)| Listed { key, value })
            .collect();

        let trees = ToolTrees::new(&executables);
        assert_eq!(
            trees.0,
            BTreeMap::from([(
                ExecutableTitle::try_from("Bethini Pie".to_string()).unwrap(),
                PathBuf::from("/opt/bethini-pie")
            )])
        );
    }
}
