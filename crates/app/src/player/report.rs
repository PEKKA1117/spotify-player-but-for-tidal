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

/// The reporter that keeps its plays in `state_dir`; `None`, when
/// `report_plays` is off, reads, writes and sends nothing.
pub fn start(
    state_dir: Option<&Path>,
    auth: &Arc<Authenticator>,
    runtime: &tokio::runtime::Handle,
) -> Option<Box<dyn ReportSink>> {
    let state_dir = state_dir?;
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

/// Deletes `plays.json` and `plays.json.bad` (`logout`): the next account
/// does not report this one's plays. A missing file is fine.
pub fn forget(fs: &dyn Fs, dir: &Path) -> io::Result<()> {
    for name in [PLAYS_FILE, PLAYS_TMP, PLAYS_BAD] {
        match fs.remove_file(&dir.join(name)) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

// --- the plays kept ----------------------------------------------------------

/// `plays.json`.
#[derive(Serialize, Deserialize)]
struct PlaysFile {
    version: u32,
    plays: Vec<PendingPlay>,
}

/// The plays not sent yet, oldest first, in memory and in the file.
struct Kept<F> {
    fs: F,
    dir: PathBuf,
    /// Unix time in ms.
    clock: fn() -> u64,
    plays: Vec<PendingPlay>,
}

impl<F: Fs> Kept<F> {
    /// What the last run left. Never fails: a file that cannot be read or
    /// understood is an empty start.
    fn load(fs: F, dir: &Path, clock: fn() -> u64) -> Self {
        let mut kept = Self {
            plays: read(&fs, dir),
            fs,
            dir: dir.to_owned(),
            clock,
        };
        if kept.drop_oldest() {
            kept.save();
        }
        kept
    }

    fn add(&mut self, play: Play) {
        let id = || uuid::Uuid::new_v4().to_string();
        self.plays.push(PendingPlay {
            event_id: id(),
            session_id: id(),
            play,
        });
        self.drop_oldest();
        self.save();
    }

    /// Forgets the plays `reply` settles.
    fn settle(&mut self, reply: &Reply) {
        let before = self.plays.len();
        self.plays.retain(|p| !reply.accepted.contains(&p.event_id));
        let sent = before - self.plays.len();
        self.plays.retain(|p| !reply.refused.contains(&p.event_id));
        let refused = before - sent - self.plays.len();
        if sent > 0 {
            tracing::info!(count = sent, "plays reported to Tidal");
        }
        if refused > 0 {
            tracing::warn!(count = refused, "Tidal refused plays: dropped");
        }
        if sent + refused > 0 {
            self.save();
        }
    }

    /// Applies [`MAX_AGE`] and [`MAX_KEPT`]; whether anything went.
    fn drop_oldest(&mut self) -> bool {
        let before = self.plays.len();
        let oldest = (self.clock)().saturating_sub(MAX_AGE.as_millis() as u64);
        self.plays.retain(|p| p.play.ended_ms >= oldest);
        let over = self.plays.len().saturating_sub(MAX_KEPT);
        self.plays.drain(..over);
        let dropped = before - self.plays.len();
        if dropped > 0 {
            tracing::warn!(count = dropped, "plays never reported were dropped");
        }
        dropped > 0
    }

    /// Writes the file, or removes it when nothing is left to send. A
    /// failure loses nothing yet: the next change writes everything again.
    fn save(&self) {
        let path = self.dir.join(PLAYS_FILE);
        let result = if self.plays.is_empty() {
            match self.fs.remove_file(&path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                other => other,
            }
        } else {
            self.write(&path)
        };
        if let Err(e) = result {
            tracing::warn!("cannot save {}: {e}", path.display());
        }
    }

    fn write(&self, path: &Path) -> io::Result<()> {
        let bytes = serde_json::to_vec(&PlaysFile {
            version: PLAYS_VERSION,
            plays: self.plays.clone(),
        })?;
        self.fs.create_private_dir(&self.dir)?;
        let tmp = self.dir.join(PLAYS_TMP);
        self.fs.write_private(&tmp, &bytes)?;
        self.fs.rename(&tmp, path)
    }
}

fn read(fs: &dyn Fs, dir: &Path) -> Vec<PendingPlay> {
    let path = dir.join(PLAYS_FILE);
    let bytes = match fs.read(&path) {
        Ok(bytes) => bytes,
        Err(e) => {
            if e.kind() != io::ErrorKind::NotFound {
                tracing::warn!("cannot read {}: {e}", path.display());
            }
            return Vec::new();
        }
    };
    match serde_json::from_slice::<PlaysFile>(&bytes) {
        Ok(file) if file.version == PLAYS_VERSION => file.plays,
        // Not the parser's words: they may quote the file.
        _ => {
            tracing::warn!("cannot understand {}: kept as {PLAYS_BAD}", path.display());
            if let Err(e) = fs.rename(&path, &dir.join(PLAYS_BAD)) {
                tracing::warn!("cannot rename {}: {e}", path.display());
            }
            Vec::new()
        }
    }
}

// --- the task ----------------------------------------------------------------

enum Message {
    Play(Play),
    /// Answered once everything before it is saved; the task ends.
    Finish(SyncSender<()>),
}

/// The handle of the task that saves and sends.
struct Reporter {
    task: UnboundedSender<Message>,
}

impl Reporter {
    /// Reads what the last run left in `dir`, and starts sending it.
    fn new<F: Fs + Send + 'static>(
        fs: F,
        dir: &Path,
        clock: fn() -> u64,
        sender: impl SendPlays,
        runtime: &tokio::runtime::Handle,
    ) -> Self {
        let kept = Kept::load(fs, dir, clock);
        let (task, inbox) = unbounded_channel();
        runtime.spawn(work(kept, sender, inbox));
        Self { task }
    }
}

impl ReportSink for Reporter {
    fn record(&mut self, play: Play) {
        let _ = self.task.send(Message::Play(play));
    }

    fn finish(&mut self) {
        let (done, saved) = sync_channel(1);
        if self.task.send(Message::Finish(done)).is_ok() {
            let _ = saved.recv_timeout(SHUTDOWN_WAIT);
        }
    }
}

/// Saves each play as it comes and sends what is kept, one batch at a
/// time: at the start, and again whenever a play is recorded. A batch that
/// fails ends the round.
async fn work<F: Fs>(
    mut kept: Kept<F>,
    sender: impl SendPlays,
    mut inbox: UnboundedReceiver<Message>,
) {
    // The events this round has tried.
    let mut tried: HashSet<String> = HashSet::new();
    // A play came while a batch was out: another round follows this one.
    let mut again = false;
    let mut sending: Option<BoxFuture<'static, Result<Reply, ReportError>>> = None;
    loop {
        if sending.is_none() {
            let batch: Vec<PendingPlay> = kept
                .plays
                .iter()
                .filter(|p| !tried.contains(&p.event_id))
                .take(MAX_BATCH)
                .cloned()
                .collect();
            if !batch.is_empty() {
                tried.extend(batch.iter().map(|p| p.event_id.clone()));
                sending = Some(sender.send(batch));
            } else if std::mem::take(&mut again) {
                tried.clear();
                continue;
            }
        }
        tokio::select! {
            message = inbox.recv() => match message {
                Some(Message::Play(play)) => {
                    kept.add(play);
                    if sending.is_some() {
                        again = true;
                    } else {
                        tried.clear();
                    }
                }
                Some(Message::Finish(done)) => {
                    let _ = done.send(());
                    return;
                }
                None => return,
            },
            result = async { sending.as_mut().expect("a batch is out").await },
                if sending.is_some() =>
            {
                sending = None;
                match result {
                    Ok(reply) => kept.settle(&reply),
                    Err(error) => {
                        tried.extend(kept.plays.iter().map(|p| p.event_id.clone()));
                        tracing::warn!(
                            waiting = kept.plays.len(),
                            "plays not reported, kept for later: {error}"
                        );
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
