//! Artist-tracking playlists, the pure part (spec 0032): the state block in
//! a playlist's description, dates, and which tracks an update offers.
//! Fetching is the API crate's, the page and popups the UI's.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::library::Candidate;
use crate::track::{ArtistRef, Track};

#[cfg(test)]
mod tests;

/// A calendar day (proleptic Gregorian, no time zone).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Date {
    year: i32,
    month: u8,
    day: u8,
}

impl Date {
    /// `None` when the day does not exist.
    pub fn new(year: i32, month: u8, day: u8) -> Option<Date> {
        let valid = (1..=12).contains(&month) && (1..=days_in_month(year, month)).contains(&day);
        valid.then_some(Date { year, month, day })
    }

    /// `YYYY-MM-DD`, nothing else.
    pub fn parse(text: &str) -> Option<Date> {
        let b = text.as_bytes();
        let shape = b.len() == 10
            && b[4] == b'-'
            && b[7] == b'-'
            && b.iter()
                .enumerate()
                .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit());
        if !shape {
            return None;
        }
        // Digits only (checked above), so these slices are on char boundaries.
        Date::new(
            text[..4].parse().ok()?,
            text[5..7].parse().ok()?,
            text[8..].parse().ok()?,
        )
    }

    /// Tidal's `releaseDate` (`2026-11-28`) or `streamStartDate`
    /// (`2026-11-28T00:00:00.000+0000`): the day they start with.
    pub fn parse_tidal(text: &str) -> Option<Date> {
        match text.get(10..) {
            Some("") => Date::parse(text),
            Some(rest) if rest.starts_with('T') => Date::parse(&text[..10]),
            _ => None,
        }
    }

    /// The UTC day `secs` seconds after the Unix epoch.
    pub fn from_unix_secs(secs: i64) -> Date {
        // Howard Hinnant's `civil_from_days`.
        let z = secs.div_euclid(86_400) + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
        let month = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
        let year = (yoe + era * 400 + i64::from(month <= 2)) as i32;
        Date { year, month, day }
    }

    /// `months` earlier, the day clamped to the month's length.
    pub fn minus_months(self, months: u32) -> Date {
        let _ = months;
        self
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Whether a release is offered: dated on or after `range_start`, and not
/// announced for after `fetched` (spec 0032 "Releases").
pub fn is_new(
    release: Option<Date>,
    stream_start: Option<Date>,
    range_start: Date,
    fetched: Date,
) -> bool {
    let _ = (release, stream_start, range_start, fetched);
    false
}

/// The most artists a playlist tracks.
pub const MAX_ARTISTS: usize = 50;
/// The longest description, in characters.
pub const MAX_CHARS: usize = 4000;

/// A tracking playlist's state: the baseline and the artists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tracking {
    /// The day of the last confirmed update; `None` is `never`.
    pub since: Option<Date>,
    pub artists: Vec<ArtistRef>,
}

/// A block that [`render`] refuses to write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TooLong {
    /// More than [`MAX_ARTISTS`] artists.
    Artists,
    /// A description of more than [`MAX_CHARS`] characters.
    Characters,
}

/// Splits a description into the user's text and its state block, `None`
/// when there is no block or it is broken.
pub fn parse(description: &str) -> (String, Option<Tracking>) {
    let _ = description;
    (String::new(), None)
}

/// The text before the last notice line, broken block or not.
pub fn user_text(description: &str) -> String {
    let _ = description;
    String::new()
}

/// The description for `user_text` and `tracking`.
pub fn render(user_text: &str, tracking: &Tracking) -> Result<String, TooLong> {
    let _ = (user_text, tracking);
    Ok(String::new())
}

/// A release fetched for an update: its day and its tracks in album order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub released: Date,
    pub tracks: Vec<Track>,
}

/// The tracks `releases` offer for a playlist holding `playlist`
/// (spec 0032 "Tracks", "Already there", "Repeats", "Order").
pub fn candidates(
    playlist: &[Track],
    releases: &[Release],
    artists: &[ArtistRef],
    hidden_words: &[String],
) -> Vec<Candidate> {
    let _ = (playlist, releases, artists, hidden_words);
    Vec::new()
}
