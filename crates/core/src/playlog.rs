//! Plays to report to Tidal (spec 0035), the pure part: which playthroughs
//! count as a play, and what each one was. The request is
//! `tidal_player_api::playlog`, keeping and sending them the binary's
//! `player::report`.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::hook::Transition;
use crate::protocol::{PlaybackState, PlayerSnapshot};
use crate::{AudioQuality, EntryId, Track, TrackId};

#[cfg(test)]
mod tests;

/// How much has to be heard for a play to count; of a shorter track, all
/// but [`SHORT_TRACK_SLACK`].
pub const MIN_LISTENED: Duration = Duration::from_secs(30);
/// What may be missing of a track shorter than [`MIN_LISTENED`].
pub const SHORT_TRACK_SLACK: Duration = Duration::from_secs(1);

/// When an input was handled.
#[derive(Debug, Clone, Copy)]
pub struct Now {
    /// Unix time in milliseconds: what Tidal is told.
    pub wall_ms: u64,
    /// What listening is measured with: nobody can set it.
    pub mono: Instant,
}

/// Whether the sound stopped or started.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionKind {
    Start,
    Stop,
}

/// A pause, a resume or half a seek within a play.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    pub at_ms: u64,
    pub position_ms: u64,
    pub kind: ActionKind,
}

/// One playthrough that counts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Play {
    pub track: TrackId,
    /// The track's album, the source of every play that has one.
    pub album: Option<u64>,
    /// The quality Tidal granted.
    pub quality: AudioQuality,
    pub started_ms: u64,
    pub start_position_ms: u64,
    pub ended_ms: u64,
    pub end_position_ms: u64,
    pub actions: Vec<Action>,
}

/// A play waiting to be sent, with the IDs it keeps however often it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingPlay {
    pub event_id: String,
    pub session_id: String,
    pub play: Play,
}

/// The playthrough under way.
#[derive(Debug, Clone)]
struct Current {
    entry: EntryId,
    track: Track,
    quality: AudioQuality,
    /// When it was first heard, and where in the track.
    begun: Option<(Now, Duration)>,
    /// Heard before `sounding_since`.
    listened: Duration,
    sounding_since: Option<Instant>,
    actions: Vec<Action>,
}

/// Turns inputs into plays.
#[derive(Debug, Clone, Default)]
pub struct PlayTracker {
    current: Option<Current>,
}

impl PlayTracker {
    /// The play that `input` ended, when it counts.
    pub fn update(&mut self, _input: Transition<'_>, _now: Now) -> Option<Play> {
        None
    }

    /// The play under way when the player shuts down in `snapshot`'s state.
    pub fn shutdown(&mut self, _snapshot: &PlayerSnapshot, _now: Now) -> Option<Play> {
        None
    }
}
