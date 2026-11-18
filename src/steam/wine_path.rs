use std::{convert::Infallible, env, path::PathBuf, str::FromStr};

use ashpd::desktop::open_uri::OpenFileRequest;
use color_eyre::eyre::{self, Context};

/// A Windows path from a program in a Proton prefix, like `C:\users\steamuser`.
#[derive(Clone)]
pub struct WinePath {
    drive: Option<char>,
    path: PathBuf,
}

impl WinePath {
    /// Turns the Windows path into a Linux path, like `C:\users` into `<prefix>/drive_c/users`.
    pub fn on_host(&self, drive_dir: impl FnOnce(char) -> Option<PathBuf>) -> PathBuf {
        let Some(drive) = self.drive else {
            return self.path.clone();
        };

        drive_dir(drive)
            .unwrap_or_else(|| PathBuf::from("/")) // takes a drive the prefix doesn't know to be the root.
            .join(&self.path)
    }

    /// Opens the path with the host's default program.
    pub fn open(&self) -> eyre::Result<()> {
        let wine_prefix = env::var_os("WINEPREFIX").map(PathBuf::from);
        // each drive is a link in the prefix's `dosdevices`, like `c:` to `../drive_c`.
        let host = self.on_host(|drive| {
            let device = wine_prefix?.join("dosdevices").join(format!("{drive}:")); // builds `<prefix>/dosdevices/c:`, or returns early when `$WINEPREFIX` isn't set.
            fs_err::canonicalize(device).ok()
        });

        let file = fs_err::File::open(&host)?;
        ashpd::zbus::block_on(OpenFileRequest::default().send_file(&file)).wrap_err_with(|| {
            format!(
                "failed to ask the desktop portal to open {}",
                host.display()
            )
        })?;
        Ok(())
    }
}

impl FromStr for WinePath {
    type Err = Infallible;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let text = text.trim_matches('"').replace('\\', "/"); // drops quotes around the path and turns all `\` into `/`.
        let mut chars = text.chars();

        // a path starts with a drive when its second character is `:`.
        Ok(match (chars.next(), chars.next()) {
            (Some(drive), Some(':')) => Self {
                drive: Some(drive.to_ascii_lowercase()),
                path: PathBuf::from(chars.as_str().trim_start_matches('/')), // keeps what follows `C:` without its leading `/`.
            },
            _ => Self {
                drive: None,
                path: PathBuf::from(text),
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drive_letter_maps_to_its_host_directory() {
        let path: WinePath = r#""C:\users\steamuser\Documents\My Games""#.parse().unwrap();
        let host = path.on_host(|drive| (drive == 'c').then(|| PathBuf::from("/pfx/drive_c")));

        assert_eq!(
            host,
            PathBuf::from("/pfx/drive_c/users/steamuser/Documents/My Games")
        );
    }
}
