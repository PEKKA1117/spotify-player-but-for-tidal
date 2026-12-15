//! Spec 0033: the artist-tracking commands of `tidal-player playlist`.

use std::time::Duration;

/// How long an update is waited for without a word from the player.
pub const UPDATE_IDLE: Duration = Duration::from_secs(5);

/// What `track PLAYLIST …` does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrackChange {
    /// Shows the state.
    State { json: bool },
    /// Tracks these artists too.
    Add(Vec<u64>),
    /// Stops tracking these artists.
    Remove(Vec<u64>),
    /// Stops tracking.
    Stop { yes: bool },
}

/// What `update PLAYLIST …` does with the new tracks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateMode {
    /// Lists them, writes nothing.
    List { json: bool },
    /// Adds them and moves the dates.
    All,
    /// Moves the dates only.
    Skip,
}

#[cfg(test)]
mod tests;
