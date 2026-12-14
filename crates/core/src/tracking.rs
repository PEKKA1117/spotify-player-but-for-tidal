//! Artist-tracking playlists, the pure part (spec 0032): the state block in
//! a playlist's description, dates, and which tracks an update offers.
//! Fetching is the API crate's, the page and popups the UI's.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::library::{Candidate, hidden_version};
use crate::track::{ArtistRef, Track, TrackId};

#[cfg(test)]
mod tests;

/// A calendar day (proleptic Gregorian, no time zone). It crosses the
/// protocol as `"YYYY-MM-DD"`, the form the state block writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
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
        let index = i64::from(self.year) * 12 + i64::from(self.month) - 1 - i64::from(months);
        let year = index.div_euclid(12) as i32;
        let month = index.rem_euclid(12) as u8 + 1;
        Date {
            year,
            month,
            day: self.day.min(days_in_month(year, month)),
        }
    }
}

impl From<Date> for String {
    fn from(date: Date) -> Self {
        date.to_string()
    }
}

impl TryFrom<String> for Date {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Date::parse(&text).ok_or_else(|| format!("not a YYYY-MM-DD date: {text}"))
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

/// Whether a release is offered: dated on or after `range_start` (`None`
/// is no lower bound, but the release still needs a date), and not
/// announced for after `fetched` (specs 0032 "Releases", 0034 AC3).
pub fn is_new(
    release: Option<Date>,
    stream_start: Option<Date>,
    range_start: Option<Date>,
    fetched: Date,
) -> bool {
    release.is_some_and(|r| range_start.is_none_or(|s| r >= s))
        && stream_start.is_none_or(|s| s <= fetched)
}

/// The first day of an artist's range (spec 0034 "An artist's range"): its
/// since when it has one; else, with a `cap` in months, `fetched` minus the
/// cap; else `None`, the whole catalogue.
pub fn range_start(since: Option<Date>, cap: Option<u32>, fetched: Date) -> Option<Date> {
    since.or_else(|| cap.map(|months| fetched.minus_months(months)))
}

/// The most artists a playlist tracks.
pub const MAX_ARTISTS: usize = 50;
/// The longest description, in characters.
pub const MAX_CHARS: usize = 4000;

/// A tracked artist and the day of the last update confirmed or skipped for
/// it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tracked {
    pub artist: ArtistRef,
    /// `None` is `never`.
    pub since: Option<Date>,
}

/// A tracking playlist's state: the artists, each with its own since.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tracking {
    pub artists: Vec<Tracked>,
}

impl Tracking {
    /// The block after an update confirmed or skipped on `fetched`: the
    /// artists in `read` (IDs) move to `fetched`, the others keep their
    /// since; IDs not tracked are ignored (spec 0034 AC2).
    pub fn advanced(&self, read: &[u64], fetched: Date) -> Tracking {
        Tracking {
            artists: self
                .artists
                .iter()
                .map(|t| Tracked {
                    artist: t.artist.clone(),
                    since: if read.contains(&t.artist.id) {
                        Some(fetched)
                    } else {
                        t.since
                    },
                })
                .collect(),
        }
    }
}

/// A block that [`render`] refuses to write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TooLong {
    /// More than [`MAX_ARTISTS`] artists.
    Artists,
    /// A description of more than [`MAX_CHARS`] characters.
    Characters,
}

const NOTICE_START: &str = "[tidal-player] ";
const NOTICE: &str = "[tidal-player] New tracks by the artists below are added by tidal-player. Edit them there, not here.";

/// Splits a description into the user's text and its state block, `None`
/// when there is no block or it is broken (spec 0032 AC1).
pub fn parse(description: &str) -> (String, Option<Tracking>) {
    match split(description) {
        None => (description.to_owned(), None),
        Some((text, block)) => match parse_block(block) {
            Some(tracking) => (text.to_owned(), Some(tracking)),
            None => (description.to_owned(), None),
        },
    }
}

/// The text before the last notice line, broken block or not.
pub fn user_text(description: &str) -> String {
    split(description)
        .map_or(description, |(text, _)| text)
        .to_owned()
}

/// The user's text and the block (from its notice line on), split at the
/// last notice line.
fn split(description: &str) -> Option<(&str, &str)> {
    let mut start = 0;
    let mut last = None;
    for line in description.split_inclusive('\n') {
        if line.starts_with(NOTICE_START) {
            last = Some(start);
        }
        start += line.len();
    }
    let at = last?;
    // Without the line break before the notice and the blank line that
    // separates the text from it.
    let mut text = &description[..at];
    for _ in 0..2 {
        if let Some(rest) = text.strip_suffix('\n') {
            text = rest.strip_suffix('\r').unwrap_or(rest);
        }
    }
    Some((text, &description[at..]))
}

fn parse_block(block: &str) -> Option<Tracking> {
    let mut lines: Vec<&str> = block
        .split('\n')
        .map(|l| l.trim_end_matches([' ', '\r']))
        .collect();
    // A description may end with line breaks.
    while lines.last() == Some(&"") {
        lines.pop();
    }
    let mut lines = lines.into_iter().skip(1).peekable();
    let artists = if let Some(line) = lines.next_if(|l| l.starts_with("since:")) {
        // 0032's form: one since for every artist.
        let since = parse_since(line.strip_prefix("since:")?.trim())?;
        lines
            .map(|line| {
                let (id, name) = split_id(line.strip_prefix("artist:")?.trim())?;
                // A dated line under a `since:` line mixes the forms.
                if parse_since(name.split(' ').next().unwrap_or("")).is_some() {
                    return None;
                }
                Some(Tracked {
                    artist: ArtistRef {
                        id,
                        name: name.trim().to_owned(),
                    },
                    since,
                })
            })
            .collect::<Option<Vec<_>>>()?
    } else {
        lines
            .map(|line| {
                let (id, rest) = split_id(line.strip_prefix("artist:")?.trim())?;
                let (since, name) = rest.split_once(' ').unwrap_or((rest, ""));
                Some(Tracked {
                    artist: ArtistRef {
                        id,
                        name: name.trim().to_owned(),
                    },
                    since: parse_since(since)?,
                })
            })
            .collect::<Option<Vec<_>>>()?
    };
    (!artists.is_empty()).then_some(Tracking { artists })
}

/// `never` is `Some(None)`, a real day `Some(Some(day))`.
fn parse_since(text: &str) -> Option<Option<Date>> {
    if text == "never" {
        Some(None)
    } else {
        Date::parse(text).map(Some)
    }
}

/// An `artist:` line's ID and what follows it.
fn split_id(rest: &str) -> Option<(u64, &str)> {
    let (id, rest) = rest.split_once(' ').unwrap_or((rest, ""));
    Some((id.parse().ok()?, rest))
}

/// The description for `user_text` and `tracking` (spec 0032 AC1); refused
/// when it would pass [`MAX_ARTISTS`] or [`MAX_CHARS`].
pub fn render(user_text: &str, tracking: &Tracking) -> Result<String, TooLong> {
    if tracking.artists.len() > MAX_ARTISTS {
        return Err(TooLong::Artists);
    }
    let mut out = String::new();
    if !user_text.is_empty() {
        out.push_str(user_text);
        out.push_str("\n\n");
    }
    out.push_str(NOTICE);
    for tracked in &tracking.artists {
        let name = tracked.artist.name.replace(['\r', '\n'], " ");
        let since = tracked.since.map_or("never".to_owned(), |d| d.to_string());
        out.push_str(&format!(
            "\nartist: {} {since} {}",
            tracked.artist.id,
            name.trim()
        ));
    }
    if out.chars().count() > MAX_CHARS {
        return Err(TooLong::Characters);
    }
    Ok(out)
}

/// A release fetched for an update: its day and its tracks in album order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub released: Date,
    pub tracks: Vec<Track>,
}

/// The tracks `releases` offer for a playlist holding `playlist`, newest
/// release first and in album order within one (spec 0032 "Tracks",
/// "Already there", "Repeats", "Order"). `releases` are the new releases of
/// all the tracked artists and lists, in any order.
pub fn candidates(
    playlist: &[Track],
    releases: &[Release],
    artists: &[ArtistRef],
    hidden_words: &[String],
) -> Vec<Candidate> {
    let have_ids: HashSet<TrackId> = playlist.iter().map(|t| t.id).collect();
    let have_isrcs: HashSet<&str> = playlist.iter().filter_map(|t| t.isrc.as_deref()).collect();

    // (release index, track index, release's day, track)
    let mut found: Vec<(usize, usize, Date, &Track)> = Vec::new();
    for (r, release) in releases.iter().enumerate() {
        for (t, track) in release.tracks.iter().enumerate() {
            let wanted = track
                .artists
                .iter()
                .any(|a| artists.iter().any(|x| x.id == a.id))
                && track.streamable
                && !hidden_version(track, hidden_words)
                && !have_ids.contains(&track.id)
                && !track
                    .isrc
                    .as_deref()
                    .is_some_and(|i| have_isrcs.contains(i));
            if wanted {
                found.push((r, t, release.released, track));
            }
        }
    }

    // One per ID and per ISRC: the earlier release first, then the lower ID.
    let mut order: Vec<usize> = (0..found.len()).collect();
    order.sort_by_key(|&i| (found[i].2, found[i].3.id, found[i].0, found[i].1));
    let mut seen_ids = HashSet::new();
    let mut seen_isrcs = HashSet::new();
    let mut kept: Vec<usize> = order
        .into_iter()
        .filter(|&i| {
            let track = found[i].3;
            let new_id = !seen_ids.contains(&track.id);
            let new_isrc = track
                .isrc
                .as_deref()
                .is_none_or(|x| !seen_isrcs.contains(x));
            if new_id && new_isrc {
                seen_ids.insert(track.id);
                if let Some(isrc) = track.isrc.as_deref() {
                    seen_isrcs.insert(isrc);
                }
            }
            new_id && new_isrc
        })
        .collect();

    kept.sort_by_key(|&i| (Reverse(found[i].2), found[i].0, found[i].1));
    kept.into_iter()
        .map(|i| Candidate {
            track: found[i].3.clone(),
            released: found[i].2,
        })
        .collect()
}
