pub mod game;
pub mod protontricks;
pub mod wine_path;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use std::{
    convert::Infallible, fs, io::ErrorKind, num::NonZeroU32, os::unix::process::CommandExt,
    str::FromStr, thread,
};

use serde::Deserialize;
use strum::EnumString;

/// The Steam client, found through the directory holding its pid file and logs.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Steam {
    pub dir: PathBuf,
}

impl Steam {
    /// The time `mo2` waits for Steam to log on. After that, `mo2` shows a warning and starts MO2 without Steam.
    const STARTUP_TIMEOUT: Duration = Duration::from_secs(90);

    /// Finds the Steam client in `home`'s `.steam` directory.
    pub fn in_home(home: &Path) -> Self {
        Self {
            dir: home.join(".steam"),
        }
    }

    /// Starts Steam unless it's ready, then waits for it to log on.
    pub fn ensure_ready(&self) {
        if !self.ready() && Self::start() {
            self.wait_for_log_on();
        }
    }

    /// Starts the Steam client in the background, returning whether it could be started.
    fn start() -> bool {
        let started = Command::new("steam")
            .arg("-silent")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0) // Starts Steam in its own process group, so a Ctrl-C in the terminal doesn't reach Steam.
            .spawn();

        match started {
            Ok(_) => {
                tracing::info!(
                    title = "Starting Steam",
                    "Mod Organizer will open once Steam is ready"
                );
                true
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {
                tracing::warn!(
                    title = "Steam not found",
                    "Steam games launched from MO2 will not work"
                );
                false
            }
            Err(error) => {
                tracing::warn!(title = "Steam did not start", %error, "Steam games launched from MO2 will not work");
                false
            }
        }
    }

    /// Polls once a second until Steam is ready, warning after `STARTUP_TIMEOUT`.
    fn wait_for_log_on(&self) {
        let waiting = Instant::now();
        while waiting.elapsed() < Self::STARTUP_TIMEOUT {
            if self.ready() {
                return;
            }
            thread::sleep(Duration::from_secs(1));
        }

        tracing::warn!(
            title = "Steam is not running",
            "Steam did not log on. Steam games launched from MO2 will not work"
        );
    }

    /// Whether Steam is up and logged on.
    fn ready(&self) -> bool {
        self.running() && self.connection_log().is_none_or(|log| log.logged_on())
    }

    /// Whether `steam.pid` names a live Steam client.
    fn running(&self) -> bool {
        fs::read_to_string(self.dir.join("steam.pid"))
            .ok()
            .and_then(|pid| pid.trim().parse::<u32>().ok()) // Parses the pid, skipping a file that holds no number.
            .and_then(|pid| fs::read_to_string(format!("/proc/{pid}/comm")).ok()) // Reads the process's name, skipping a pid with no process.
            .is_some_and(|name| name.trim() == "steam") // Rejects a stale `steam.pid` that points at another program.
    }

    /// The client's `connection_log.txt`, if it can be read.
    fn connection_log(&self) -> Option<SteamConnectionLog> {
        let bytes = fs::read(self.dir.join("root/logs/connection_log.txt")).ok()?;
        let Ok(log) = String::from_utf8_lossy(&bytes).parse();
        Some(log)
    }
}

/// A state the client records in `connection_log.txt`.
#[derive(Debug, PartialEq, EnumString)]
enum SteamConnection {
    Connecting,
    Connected,
    #[strum(serialize = "Logging On")]
    LoggingOn,
    #[strum(serialize = "Logged On")]
    LoggedOn,
    #[strum(serialize = "Logging Off")]
    LoggingOff,
    #[strum(serialize = "Logged Off")]
    LoggedOff,
}

/// `connection_log.txt`, reduced to the last state it records.
struct SteamConnectionLog {
    last: Option<SteamConnection>,
}

impl SteamConnectionLog {
    /// Whether the last recorded state is Logged On, or no state is recorded.
    const fn logged_on(&self) -> bool {
        // A log with no states shouldn't hold up a launch.
        matches!(self.last, None | Some(SteamConnection::LoggedOn))
    }
}

impl FromStr for SteamConnectionLog {
    type Err = Infallible;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        // Finds the last state the log records, reading from the newest line back.
        let last = text.lines().rev().find_map(|line| {
            let (_, rest) = line.split_once("] [")?; // Drops the timestamp, skipping a line with no state.
            rest.split([',', ']']).next()?.parse().ok() // Keeps the state name up to the first `,` or `]` and parses it, skipping an unknown state.
        });

        Ok(Self { last })
    }
}

/// The number Steam uses as the identifier for a game or program.
#[derive(Clone, Copy, PartialEq, Eq, Deserialize, derive_more::Display)]
// Read from `config.toml` as a plain integer.
pub struct AppId(pub NonZeroU32);

#[cfg(test)]
mod tests {
    use super::*;

    const LOG: &str =
        "\
        [2026-11-11 14:12:46] [Connecting, 4, 7] [U:1:114687165] ConnectionCompleted() (155.133.227.42:27020, WebSocket)\r
        [2026-11-11 14:12:46] [Connected, 4, 7] [U:1:114687165] Logging on [U:1:114687165]\r
        [2026-11-11 14:12:46] [Logged On, 4, 7] [U:1:114687165] RecvMsgClientLogOnResponse() : processing complete\r
        [2026-11-12 00:12:47] CClientJobGetClientUpdateHosts: cached version not expired\r
        ";

    #[test]
    fn last_state_ignores_lines_without_one() {
        let log: SteamConnectionLog = LOG.parse().unwrap();

        assert_eq!(log.last, Some(SteamConnection::LoggedOn));
    }

    #[test]
    fn logging_off_after_logged_on_is_the_last_state() {
        let text =
            format!("{LOG}[2026-11-12 00:20:00] [Logging Off, 4, 7] [U:1:114687165] Logging off");
        let log: SteamConnectionLog = text.parse().unwrap();

        assert_eq!(log.last, Some(SteamConnection::LoggingOff));
    }

    #[test]
    fn an_app_id_of_zero_is_rejected() {
        assert!(toml::Value::Integer(0).try_into::<AppId>().is_err());
    }
}
