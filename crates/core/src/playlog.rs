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
    pub fn update(&mut self, input: Transition<'_>, now: Now) -> Option<Play> {
        let Transition {
            before,
            after,
            started,
            ended,
            seek,
        } = input;
        let over = started
            || ended
            || !matches!(
                after.state,
                PlaybackState::Playing | PlaybackState::Buffering | PlaybackState::Paused
            )
            || self
                .current
                .as_ref()
                .is_some_and(|current| after.current != Some(current.entry));
        let play = if over {
            // `before`: a stopped player is at 0:00.
            let end = |track: &Track| match track.duration {
                Some(duration) if ended => duration,
                _ => before.position,
            };
            self.current.take().and_then(|c| {
                let end = end(&c.track);
                c.finish(end, now)
            })
        } else {
            None
        };
        if started {
            self.current = Current::new(after);
        }
        if let Some(current) = &mut self.current {
            let sounding = after.state == PlaybackState::Playing;
            let moved = seek && !started && before.position != after.position;
            if moved || !sounding {
                let position = if moved { before } else { after }.position;
                current.silence(position, now);
            }
            if sounding {
                current.sound(after.position, now);
            }
        }
        play
    }

    /// The play under way when the player shuts down in `snapshot`'s state.
    pub fn shutdown(&mut self, snapshot: &PlayerSnapshot, now: Now) -> Option<Play> {
        self.current.take()?.finish(snapshot.position, now)
    }
}

impl Current {
    fn new(snapshot: &PlayerSnapshot) -> Option<Self> {
        let entry = snapshot.current?;
        let track = &snapshot.queue.iter().find(|e| e.id == entry)?.track;
        Some(Self {
            entry,
            track: track.clone(),
            quality: snapshot.now_playing.as_ref()?.quality,
            begun: None,
            listened: Duration::ZERO,
            sounding_since: None,
            actions: Vec::new(),
        })
    }

    /// The sound goes on from `position`, unless it already does.
    fn sound(&mut self, position: Duration, now: Now) {
        if self.sounding_since.is_some() {
            return;
        }
        self.sounding_since = Some(now.mono);
        if self.begun.is_none() {
            self.begun = Some((now, position));
        } else {
            self.act(ActionKind::Start, position, now);
        }
    }

    /// The sound stops at `position`, unless there was none.
    fn silence(&mut self, position: Duration, now: Now) {
        let Some(since) = self.sounding_since.take() else {
            return;
        };
        self.listened += now.mono.saturating_duration_since(since);
        self.act(ActionKind::Stop, position, now);
    }

    fn act(&mut self, kind: ActionKind, position: Duration, now: Now) {
        self.actions.push(Action {
            at_ms: self.wall_ms(now),
            position_ms: millis(position),
            kind,
        });
    }

    /// `now` as the wall clock read when the play began plus what has
    /// passed since: a clock set in between bends no play.
    fn wall_ms(&self, now: Now) -> u64 {
        self.begun.map_or(now.wall_ms, |(begun, _)| {
            begun.wall_ms + millis(now.mono.saturating_duration_since(begun.mono))
        })
    }

    fn finish(self, end: Duration, now: Now) -> Option<Play> {
        let (begun, start) = self.begun?;
        let listened = self.listened
            + self
                .sounding_since
                .map_or(Duration::ZERO, |s| now.mono.saturating_duration_since(s));
        (listened >= threshold(self.track.duration)).then(|| Play {
            track: self.track.id,
            album: self.track.album.as_ref().map(|album| album.id),
            quality: self.quality,
            started_ms: begun.wall_ms,
            start_position_ms: millis(start),
            ended_ms: self.wall_ms(now),
            end_position_ms: millis(end),
            actions: self.actions,
        })
    }
}

/// How much of a track of this length has to be heard.
fn threshold(duration: Option<Duration>) -> Duration {
    duration.map_or(MIN_LISTENED, |d| {
        MIN_LISTENED.min(d.saturating_sub(SHORT_TRACK_SLACK))
    })
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}
