//! Spec 0033: the artist-tracking commands of `tidal-player playlist`:
//! `new --track`, `track`, `update`, and what 0023's `edit`, `fork` and
//! `list --json` do with a tracking playlist. The block is read and written
//! through the playlist's description, as the TUI does (spec 0032).

use std::io::{BufRead, Write};
use std::time::Duration;

use tidal_player_core::ArtistRef;
use tidal_player_core::item::{Link as ItemLink, parse_link};
use tidal_player_core::library::{
    Candidate, LibraryRequest, LibraryResponse, PageData, PageRequest, PlaylistSummary,
};
use tidal_player_core::tracking::{
    Date, MAX_ARTISTS, TooLong, Tracked, Tracking, parse, render, user_text,
};

use super::{Session, UNEXPECTED, UsageError, confirmed, count, one_line};
use crate::client::Link;

/// How long an update is waited for without a word from the player (spec
/// 0033 decision 5): each progress report gives it again.
pub const UPDATE_IDLE: Duration = Duration::from_secs(120);
/// What `--stop` says with no terminal to ask on and no `--yes`.
pub(super) const NEEDS_YES_STOP: &str = "Use --yes to stop tracking without a terminal";
/// The same, for `--remove` that would leave nothing tracked.
const NEEDS_YES_REMOVE: &str = "Use --stop --yes to stop tracking without a terminal";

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

// --- arguments -----------------------------------------------------------------

/// The artist `text` names: a bare ID, or an artist link.
fn artist_id(text: &str) -> Result<u64, UsageError> {
    let text = text.trim();
    let bare = !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let id = if bare {
        text.parse().ok()
    } else {
        match parse_link(text) {
            Some(ItemLink::Artist(id)) => Some(id),
            _ => None,
        }
    };
    id.ok_or_else(|| UsageError::NotAnArtist(text.to_owned()))
}

/// The artists `texts` name, each once, in the order given.
pub(super) fn artist_ids(texts: &[String]) -> Result<Vec<u64>, UsageError> {
    let mut ids = Vec::new();
    for text in texts {
        let id = artist_id(text)?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

/// The plan of `track PLAYLIST …`'s arguments.
pub(super) fn track_change(
    artists: &[String],
    remove: Option<&[String]>,
    stop: bool,
    yes: bool,
    json: bool,
) -> Result<TrackChange, UsageError> {
    let added = artist_ids(artists)?;
    let removed = remove.map(artist_ids).transpose()?;
    if stop {
        if !added.is_empty() {
            return Err(UsageError::ArtistsWithStop);
        }
        if removed.is_some() {
            return Err(UsageError::RemoveWithStop);
        }
        if json {
            return Err(UsageError::JsonWithChange);
        }
        return Ok(TrackChange::Stop { yes });
    }
    if let Some(removed) = removed {
        if !added.is_empty() {
            return Err(UsageError::ArtistsWithRemove);
        }
        if removed.is_empty() {
            return Err(UsageError::RemoveNoArtist);
        }
        if json {
            return Err(UsageError::JsonWithChange);
        }
        if yes {
            return Err(UsageError::YesWithoutStop);
        }
        return Ok(TrackChange::Remove(removed));
    }
    if !added.is_empty() && json {
        return Err(UsageError::JsonWithChange);
    }
    if yes {
        return Err(UsageError::YesWithoutStop);
    }
    Ok(if added.is_empty() {
        TrackChange::State { json }
    } else {
        TrackChange::Add(added)
    })
}

/// The plan of `update PLAYLIST …`'s mode.
pub(super) fn update_mode(
    all: bool,
    skip: bool,
    list: bool,
    json: bool,
) -> Result<UpdateMode, UsageError> {
    let mode = match (all, skip, list) {
        (true, false, false) => UpdateMode::All,
        (false, true, false) => UpdateMode::Skip,
        (false, false, true) => UpdateMode::List { json },
        _ => return Err(UsageError::UpdateMode),
    };
    if json && !list {
        return Err(UsageError::JsonNeedsList);
    }
    Ok(mode)
}

// --- the block -----------------------------------------------------------------

/// `<title> does not track artists`.
fn not_tracking(playlist: &PlaylistSummary) -> String {
    format!("{} does not track artists", playlist.title)
}

fn description(playlist: &PlaylistSummary) -> &str {
    playlist.description.as_deref().unwrap_or_default()
}

/// What the playlist tracks.
fn tracking_of(playlist: &PlaylistSummary) -> Result<Tracking, String> {
    parse(description(playlist))
        .1
        .ok_or_else(|| not_tracking(playlist))
}

/// The description of `text` and `tracking`, within 0032's limits.
fn rendered(title: &str, text: &str, tracking: &Tracking) -> Result<String, String> {
    render(text, tracking).map_err(|e| match e {
        TooLong::Artists => format!("Too many artists to track in {title} (at most {MAX_ARTISTS})"),
        TooLong::Characters => format!("The description of {title} would be too long"),
    })
}

/// The description `edit --description TEXT` writes: `TEXT` before the
/// block when the playlist tracks (spec 0033 AC11), else `TEXT`.
pub(super) fn edited_description(playlist: &PlaylistSummary, text: &str) -> Result<String, String> {
    match parse(description(playlist)).1 {
        Some(tracking) => rendered(&playlist.title, text, &tracking),
        None => Ok(text.to_owned()),
    }
}

/// What `fork` copies: the user's text, without a block.
pub(super) fn forked_description(playlist: &PlaylistSummary) -> String {
    user_text(description(playlist))
}

/// `track --json`'s object, and `list --json`'s `tracking`.
pub(super) fn state_json(tracking: &Tracking) -> serde_json::Value {
    let artists: Vec<serde_json::Value> = tracking
        .artists
        .iter()
        .map(|t| {
            serde_json::json!({
                "id": t.artist.id,
                "name": t.artist.name,
                "since": t.since.map(|d| d.to_string()),
            })
        })
        .collect();
    serde_json::json!({ "artists": artists })
}

/// `list --json`'s `tracking` of `playlist`: `null` for one not tracking
/// and for one followed.
pub(super) fn list_state(playlist: &PlaylistSummary) -> serde_json::Value {
    if !playlist.own {
        return serde_json::Value::Null;
    }
    parse(description(playlist))
        .1
        .map_or(serde_json::Value::Null, |t| state_json(&t))
}

// --- new --track and adding ----------------------------------------------------

impl<L: Link> Session<'_, L> {
    /// The artist's name, from its page.
    fn artist(&mut self, id: u64) -> Result<ArtistRef, String> {
        match self.ask(LibraryRequest::Page(PageRequest::Artist(id)))? {
            LibraryResponse::Page(PageData::Artist { artist, .. }) => Ok(artist),
            _ => Err(UNEXPECTED.to_owned()),
        }
    }

    /// `ids` read, each at `never`.
    fn untracked(&mut self, ids: &[u64]) -> Result<Vec<Tracked>, String> {
        ids.iter()
            .map(|id| {
                Ok(Tracked {
                    artist: self.artist(*id)?,
                    since: None,
                })
            })
            .collect()
    }
}

/// `new --track`: the description of the new playlist, its artists read.
pub(super) fn new_description<L: Link>(
    session: &mut Session<'_, L>,
    title: &str,
    text: &str,
    ids: &[u64],
) -> Result<String, String> {
    if ids.is_empty() {
        return Ok(text.to_owned());
    }
    // The limits that need no names come first, so that nothing is sent.
    let none = Tracking {
        artists: Vec::new(),
    };
    rendered(title, text, &none)?;
    if ids.len() > MAX_ARTISTS {
        return Err(too_many(title));
    }
    let artists = session.untracked(ids)?;
    rendered(title, text, &Tracking { artists })
}

fn too_many(title: &str) -> String {
    format!("Too many artists to track in {title} (at most {MAX_ARTISTS})")
}

/// `track PLAYLIST ARTIST…`.
fn add<L: Link>(
    session: &mut Session<'_, L>,
    err: &mut dyn Write,
    uuid: &str,
    ids: &[u64],
) -> Result<(), String> {
    let playlist = session.own(uuid)?;
    let text = user_text(description(&playlist));
    let mut tracking = parse(description(&playlist)).1.unwrap_or(Tracking {
        artists: Vec::new(),
    });
    let mut fresh = Vec::new();
    for id in ids {
        match tracking.artists.iter().find(|t| t.artist.id == *id) {
            Some(tracked) => {
                let _ = writeln!(
                    err,
                    "{} already tracks {}",
                    playlist.title, tracked.artist.name
                );
            }
            None => fresh.push(*id),
        }
    }
    if fresh.is_empty() {
        return Ok(());
    }
    if tracking.artists.len() + fresh.len() > MAX_ARTISTS {
        return Err(too_many(&playlist.title));
    }
    tracking.artists.extend(session.untracked(&fresh)?);
    let written = rendered(&playlist.title, &text, &tracking)?;
    session.write_description(uuid, written)
}

impl<L: Link> Session<'_, L> {
    /// One `EditPlaylist` of the description.
    fn write_description(&mut self, uuid: &str, description: String) -> Result<(), String> {
        self.ask(LibraryRequest::EditPlaylist {
            uuid: uuid.to_owned(),
            title: None,
            description: Some(description),
        })
        .map(|_| ())
    }
}

// --- state, removing, stopping -------------------------------------------------

/// `track PLAYLIST`.
fn state<L: Link>(
    session: &mut Session<'_, L>,
    out: &mut dyn Write,
    uuid: &str,
    json: bool,
) -> Result<(), String> {
    let tracking = tracking_of(&session.own(uuid)?)?;
    if json {
        let _ = writeln!(out, "{}", state_json(&tracking));
        return Ok(());
    }
    for t in &tracking.artists {
        let since = t.since.map_or("never".to_owned(), |d| d.to_string());
        let _ = writeln!(
            out,
            "{}\t{since}\t{}",
            t.artist.id,
            one_line(&t.artist.name)
        );
    }
    Ok(())
}

/// Writes the user's text alone, after the question when it must be asked.
fn stop<L: Link>(
    session: &mut Session<'_, L>,
    err: &mut dyn Write,
    terminal: Option<&mut dyn BufRead>,
    playlist: &PlaylistSummary,
    uuid: &str,
    yes: bool,
) -> Result<(), String> {
    let prompt = format!(
        "Stop tracking artists in {}? Its update dates are forgotten. (y/n) ",
        playlist.title
    );
    let go = yes || terminal.is_some_and(|t| confirmed(err, t, &prompt));
    if go {
        session.write_description(uuid, user_text(description(playlist)))?;
    }
    Ok(())
}

/// `track PLAYLIST --remove ARTIST…`.
fn remove<L: Link>(
    session: &mut Session<'_, L>,
    err: &mut dyn Write,
    terminal: Option<&mut dyn BufRead>,
    uuid: &str,
    ids: &[u64],
) -> Result<(), String> {
    let playlist = session.own(uuid)?;
    let tracking = tracking_of(&playlist)?;
    for id in ids {
        if !tracking.artists.iter().any(|t| t.artist.id == *id) {
            let _ = writeln!(err, "{} does not track artist {id}", playlist.title);
        }
    }
    let kept: Vec<Tracked> = tracking
        .artists
        .iter()
        .filter(|t| !ids.contains(&t.artist.id))
        .cloned()
        .collect();
    if kept.len() == tracking.artists.len() {
        return Ok(());
    }
    if kept.is_empty() {
        // Removing every artist is stopping, with its question.
        if terminal.is_none() {
            return Err(NEEDS_YES_REMOVE.to_owned());
        }
        return stop(session, err, terminal, &playlist, uuid, false);
    }
    let written = rendered(
        &playlist.title,
        &user_text(description(&playlist)),
        &Tracking { artists: kept },
    )?;
    session.write_description(uuid, written)
}

/// `track PLAYLIST …`.
pub(super) fn track<L: Link>(
    session: &mut Session<'_, L>,
    out: &mut dyn Write,
    err: &mut dyn Write,
    terminal: Option<&mut dyn BufRead>,
    uuid: &str,
    change: &TrackChange,
) -> Result<(), String> {
    match change {
        TrackChange::State { json } => state(session, out, uuid, *json),
        TrackChange::Add(ids) => add(session, err, uuid, ids),
        TrackChange::Remove(ids) => remove(session, err, terminal, uuid, ids),
        TrackChange::Stop { yes } => {
            let playlist = session.own(uuid)?;
            if parse(description(&playlist)).1.is_none() {
                let _ = writeln!(err, "{}", not_tracking(&playlist));
                return Ok(());
            }
            stop(session, err, terminal, &playlist, uuid, *yes)
        }
    }
}

// --- update --------------------------------------------------------------------

/// What `update` was asked.
pub(super) struct UpdateArgs<'a> {
    pub uuid: &'a str,
    pub artists: &'a [u64],
    pub mode: &'a UpdateMode,
    pub from_start: bool,
    /// Whether stderr is a terminal: progress is shown on it.
    pub progress: bool,
}

/// The line of a progress report, rewritten in place.
fn show(err: &mut dyn Write, text: &str) {
    let _ = write!(err, "\r{text}\x1b[K");
    let _ = err.flush();
}

/// Clears the line [`show`] wrote.
fn clear(err: &mut dyn Write) {
    let _ = write!(err, "\r\x1b[K");
    let _ = err.flush();
}

/// The artists to read, with their since from the block (`never` from the
/// start).
fn chosen(
    playlist: &PlaylistSummary,
    tracking: &Tracking,
    ids: &[u64],
    from_start: bool,
) -> Result<Vec<Tracked>, String> {
    if let Some(id) = ids
        .iter()
        .find(|id| !tracking.artists.iter().any(|t| t.artist.id == **id))
    {
        return Err(format!("{} does not track artist {id}", playlist.title));
    }
    Ok(tracking
        .artists
        .iter()
        .filter(|t| ids.is_empty() || ids.contains(&t.artist.id))
        .map(|t| Tracked {
            artist: t.artist.clone(),
            since: if from_start { None } else { t.since },
        })
        .collect())
}

fn names(artists: &[ArtistRef]) -> String {
    artists
        .iter()
        .map(|a| a.name.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

/// `--list`'s lines.
fn candidate_lines(candidates: &[Candidate]) -> String {
    candidates
        .iter()
        .map(|c| {
            format!(
                "{}\t{}\t{}\t{}\n",
                c.released,
                c.track.id.0,
                one_line(&c.track.artist_names()),
                one_line(&c.track.display_title()),
            )
        })
        .collect()
}

/// `--list --json`.
fn candidate_json(candidates: &[Candidate]) -> String {
    let rows: Vec<serde_json::Value> = candidates
        .iter()
        .map(|c| {
            let t = &c.track;
            serde_json::json!({
                "id": t.id.0,
                "title": t.title,
                "version": t.version,
                "artists": t.artists.iter()
                    .map(|a| serde_json::json!({"id": a.id, "name": a.name}))
                    .collect::<Vec<_>>(),
                "album": t.album_title(),
                "released": c.released.to_string(),
                "isrc": t.isrc,
            })
        })
        .collect();
    format!("{}\n", serde_json::Value::Array(rows))
}

/// How moving the dates ended.
enum Moved {
    Saved,
    /// The block was gone or broken by then.
    Gone,
    NotSaved,
}

/// Reads the playlist again and rewrites its block with the `read` artists
/// at `fetched` (spec 0034 "The New tracks page's confirm").
fn move_dates<L: Link>(
    session: &mut Session<'_, L>,
    uuid: &str,
    read: &[u64],
    fetched: Date,
) -> Moved {
    let Ok(playlist) = session.header(uuid) else {
        return Moved::NotSaved;
    };
    let (text, Some(tracking)) = parse(description(&playlist)) else {
        return Moved::Gone;
    };
    let advanced = tracking.advanced(read, fetched);
    match rendered(&playlist.title, &text, &advanced)
        .and_then(|written| session.write_description(uuid, written))
    {
        Ok(()) => Moved::Saved,
        Err(_) => Moved::NotSaved,
    }
}

/// `update PLAYLIST …`.
pub(super) fn update<L: Link>(
    session: &mut Session<'_, L>,
    out: &mut dyn Write,
    err: &mut dyn Write,
    args: &UpdateArgs<'_>,
) -> Result<(), String> {
    let playlist = session.own(args.uuid)?;
    let tracking = tracking_of(&playlist)?;
    let asked = chosen(&playlist, &tracking, args.artists, args.from_start)?;
    let title = playlist.title.as_str();

    let lead = format!("Looking for new tracks for {title}…");
    if args.progress {
        show(err, &lead);
    }
    let request = LibraryRequest::ArtistUpdates {
        uuid: args.uuid.to_owned(),
        artists: asked.clone(),
    };
    let answered = session.ask_update(request, &mut |done, total| {
        if args.progress {
            show(err, &format!("{lead} {done}/{total} releases"));
        }
    });
    if args.progress {
        clear(err);
    }
    let LibraryResponse::Updates(updates) = answered? else {
        return Err(UNEXPECTED.to_owned());
    };

    let range = updates
        .range_start
        .map_or("in all releases".to_owned(), |d| format!("since {d}"));
    let found = &updates.candidates;
    if let UpdateMode::List { json } = args.mode {
        let text = if *json {
            candidate_json(found)
        } else {
            candidate_lines(found)
        };
        let _ = out.write_all(text.as_bytes());
    }
    if found.is_empty() {
        return if updates.failed.is_empty() {
            let _ = writeln!(err, "No new tracks for {title} {range}");
            Ok(())
        } else {
            Err(format!(
                "No new tracks for {title} {range}; could not load {}",
                names(&updates.failed)
            ))
        };
    }
    let kept = format!(
        "Could not load {}; their update dates were kept",
        names(&updates.failed)
    );
    let n = count(found.len(), "track");
    let read: Vec<u64> = asked
        .iter()
        .map(|t| t.artist.id)
        .filter(|id| !updates.failed.iter().any(|f| f.id == *id))
        .collect();
    match args.mode {
        UpdateMode::List { .. } => {
            let _ = writeln!(
                err,
                "{} for {title} {range}",
                count(found.len(), "new track")
            );
            if !updates.failed.is_empty() {
                return Err(format!("Could not load {}", names(&updates.failed)));
            }
            return Ok(());
        }
        UpdateMode::All => {
            let ids: Vec<_> = found.iter().map(|c| c.track.id).collect();
            session.add(args.uuid, title, &ids)?;
            match move_dates(session, args.uuid, &read, updates.fetched) {
                Moved::Saved => {
                    let _ = writeln!(out, "Added {n} to {title}");
                }
                Moved::Gone => {
                    let _ = writeln!(err, "Added {n} to {title}; it no longer tracks artists");
                }
                Moved::NotSaved => {
                    return Err(format!(
                        "Added {n} to {title}, but its update date was not saved"
                    ));
                }
            }
        }
        UpdateMode::Skip => match move_dates(session, args.uuid, &read, updates.fetched) {
            Moved::Saved => {
                let _ = writeln!(out, "Skipped {n} for {title}");
            }
            Moved::Gone => {
                let _ = writeln!(err, "Skipped {n} for {title}; it no longer tracks artists");
            }
            Moved::NotSaved => return Err(format!("The update date of {title} was not saved")),
        },
    }
    if updates.failed.is_empty() {
        Ok(())
    } else {
        Err(kept)
    }
}

#[cfg(test)]
mod tests;
