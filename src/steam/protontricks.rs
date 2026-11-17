use std::{env, path::Path, process::Command};

use color_eyre::eyre::{self, Context};

use super::AppId;

/// The protontricks commands `mo2 sync` runs in one game's Proton prefix.
pub struct Protontricks {
    pub app_id: AppId,
}

impl Protontricks {
    /// Installs winetricks `verbs` into the prefix.
    pub fn install(&self, verbs: &[String]) -> eyre::Result<()> {
        let status = Self::command()
            .args(["--no-bwrap", &self.app_id.to_string(), "-q"])
            .args(verbs)
            .status()
            .wrap_err("failed to run protontricks")?;

        eyre::ensure!(
            status.success(),
            "protontricks failed to install {}",
            verbs.join(" ")
        );
        Ok(())
    }

    /// Imports the `.reg` file at `path` into the prefix's registry.
    pub fn import_registry(&self, path: &Path) -> eyre::Result<()> {
        let status = Self::command()
            // path goes through the environment to avoid the need for quoting.
            .args(["-c", r#"wine regedit /S "Z:$MO2_REGISTRY_FILE""#])
            .arg(self.app_id.to_string())
            .env("MO2_REGISTRY_FILE", path)
            .status()
            .wrap_err("failed to run protontricks")?;

        eyre::ensure!(
            status.success(),
            "wine regedit failed to import {}",
            path.display()
        );
        Ok(())
    }

    /// Builds the protontricks command, behind `xvfb-run` when there's no display for winetricks' windows.
    fn command() -> Command {
        if env::var_os("DISPLAY").is_some() || env::var_os("WAYLAND_DISPLAY").is_some() {
            return Command::new("protontricks");
        }

        let mut command = Command::new("xvfb-run");
        command.args(["-a", "protontricks"]);
        command
    }
}
