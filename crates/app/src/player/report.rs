//! Reporting plays to Tidal (spec 0035), the player's side: a task that
//! keeps the finished plays in `plays.json` in the state directory and
//! sends them, so playback never waits for either. Which playthroughs
//! count is `tidal_player_core::playlog`, the request
//! `tidal_player_api::playlog`.
//!
//! The log says how many plays went out or why they did not, never what a
//! play or a request holds.

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tidal_player_api::auth::{Authenticator, BoxFuture};
use tidal_player_api::playlog::{ClientInfo, MAX_BATCH, PlayReporter, Reply, ReportError};
use tidal_player_core::playlog::{Now, PendingPlay, Play};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

use crate::player::persist::{Fs, RealFs};

/// The file's name in the state directory.
pub const PLAYS_FILE: &str = "plays.json";
/// Where a save is written before the rename.
pub const PLAYS_TMP: &str = "plays.json.tmp";
/// Where a file that cannot be understood is kept.
pub const PLAYS_BAD: &str = "plays.json.bad";
/// The file's `version`.
const PLAYS_VERSION: u32 = 1;
/// A play older than this is not sent any more.
pub const MAX_AGE: Duration = Duration::from_secs(14 * 24 * 3600);
/// The most plays kept.
pub const MAX_KEPT: usize = 500;
/// How long a shutting-down player waits for the last save.
pub const SHUTDOWN_WAIT: Duration = Duration::from_secs(2);

/// The time, as a play is measured with it.
pub fn now() -> Now {
    Now {
        wall_ms: wall_ms(),
        mono: Instant::now(),
    }
}

fn wall_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// What the player's runtime hands finished plays to.
pub trait ReportSink: Send {
    /// Takes `play` without waiting for a file or the network.
    fn record(&mut self, play: Play);
    /// The player is going away: waits a bounded time until every play is
    /// saved, not until it is sent.
    fn finish(&mut self);
}

/// Sends one batch: Tidal, or a fake in tests.
pub trait SendPlays: Send + Sync + 'static {
    fn send(&self, plays: Vec<PendingPlay>) -> BoxFuture<'static, Result<Reply, ReportError>>;
}

impl SendPlays for PlayReporter {
    fn send(&self, plays: Vec<PendingPlay>) -> BoxFuture<'static, Result<Reply, ReportError>> {
        let reporter = self.clone();
        Box::pin(async move { reporter.send(&plays).await })
    }
}

/// The reporter of a player whose state is in `state_dir`; `None` when
/// `report_plays` is off: nothing is read, written or sent.
pub fn start(
    enabled: bool,
    state_dir: &Path,
    auth: &Arc<Authenticator>,
    runtime: &tokio::runtime::Handle,
) -> Option<Box<dyn ReportSink>> {
    if !enabled {
        return None;
    }
    let sender = PlayReporter::new(Arc::clone(auth), this_client());
    let reporter = Reporter::new(RealFs, state_dir, wall_ms, sender, runtime);
    Some(Box::new(reporter))
}

/// tidal-player on this machine, as it is.
fn this_client() -> ClientInfo {
    let linux = cfg!(target_os = "linux");
    let os_version = std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    ClientInfo {
        version: env!("CARGO_PKG_VERSION").into(),
        os_name: if linux { "Linux" } else { std::env::consts::OS }.into(),
        os_version: match os_version.trim() {
            "" => "unknown".into(),
            version => version.into(),
        },
    }
}

/// Deletes `plays.json` and `plays.json.bad` (`logout`).
pub fn forget(_fs: &dyn Fs, _dir: &Path) -> io::Result<()> {
    Ok(())
}

/// The handle of the task that saves and sends.
struct Reporter;

impl Reporter {
    fn new<F: Fs + Send + 'static>(
        _fs: F,
        _dir: &Path,
        _clock: fn() -> u64,
        _sender: impl SendPlays,
        _runtime: &tokio::runtime::Handle,
    ) -> Self {
        Self
    }
}

impl ReportSink for Reporter {
    fn record(&mut self, _play: Play) {}
    fn finish(&mut self) {}
}

#[cfg(test)]
mod tests;
