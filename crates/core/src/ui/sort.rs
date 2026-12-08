//! Sorting a window (spec 0031): the order a window shows its rows in,
//! like the filter (spec 0012) is a choice of rows. The six track sorts
//! act on the focused track window, the two library sorts on the library
//! page's three windows at once; a list that is not complete is loaded
//! whole first (spec 0006's whole-list load). A sort changes nothing on
//! Tidal, in the queue or in another client.

use crate::track::ArtistRef;

use super::browse::{self, Purpose};
use super::keymap::UiCommand;
use super::page::{Load, MAX_WHOLE_LIST, PageKind, Row, Rows, WindowKind, group};
use super::{Effect, State};

/// What `S D` says where the list has no added dates.
pub const NO_ADDED_DATES: &str = "This list has no added dates";
/// What `C-k`/`C-j` say in a sorted window (spec 0022).
pub const CLEAR_SORT_TO_MOVE: &str = "Clear the sort to move tracks";

/// What a window is sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SortKey {
    /// The title, then the version.
    Title,
    /// The artist names as shown (`A, B`), then the title.
    Artists,
    /// The album title.
    Album,
    /// The duration, tracks without one last.
    Duration,
    /// The date the track was added to the list, newest first.
    AddedDate,
    /// The library's windows by title or name (albums then by artists).
    Name,
}

/// A window's order other than Tidal's: a key (`None`: Tidal's order),
/// ascending or reversed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Sort {
    pub key: Option<SortKey>,
    pub reversed: bool,
}

impl SortKey {
    /// The key in a window's title (spec 0031 "Drawing").
    pub fn label(self) -> &'static str {
        match self {
            Self::Title => "by title",
            Self::Artists => "by artists",
            Self::Album => "by album",
            Self::Duration => "by duration",
            Self::AddedDate => "by added date",
            Self::Name => "by name",
        }
    }
}

impl Sort {
    /// The sort in a window's title: `by title`, `by title, reversed`, or
    /// `reversed` for Tidal's order reversed.
    pub fn label(self) -> String {
        match (self.key, self.reversed) {
            (Some(key), false) => key.label().to_owned(),
            (Some(key), true) => format!("{}, reversed", key.label()),
            (None, true) => "reversed".to_owned(),
            (None, false) => String::new(),
        }
    }
}

/// What a row is compared by: rows without the key's value (a track
/// without a duration or an added date) after the others, then the
/// number, then the text. Rows the key does not apply to are all equal.
type Value = (bool, i128, String, String);

fn lower(text: &str) -> String {
    text.to_lowercase()
}

fn artists(artists: &[ArtistRef]) -> String {
    lower(
        &artists
            .iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(", "),
    )
}

/// Row `index`'s value for `key`.
fn value(row: Row<'_>, added: Option<i64>, key: SortKey) -> Value {
    let text = |a: String, b: String| (false, 0, a, b);
    let number = |n: Option<i128>| {
        (
            n.is_none(),
            n.unwrap_or_default(),
            String::new(),
            String::new(),
        )
    };
    let none = || text(String::new(), String::new());
    if key == SortKey::Name {
        return match row {
            Row::Playlist(p) => text(lower(&p.title), String::new()),
            Row::Album(a) => text(lower(&a.title), artists(&a.artists)),
            Row::Artist(a) => text(lower(&a.name), String::new()),
            _ => none(),
        };
    }
    let Some(track) = row.track() else {
        return none();
    };
    match key {
        SortKey::Title => text(
            lower(&track.title),
            lower(track.version.as_deref().unwrap_or_default()),
        ),
        SortKey::Artists => text(artists(&track.artists), lower(&track.title)),
        SortKey::Album => text(
            lower(track.album.as_ref().map_or("", |a| a.title.as_str())),
            String::new(),
        ),
        SortKey::Duration => number(
            track
                .duration
                .map(|d| i128::try_from(d.as_millis()).unwrap_or(i128::MAX)),
        ),
        // Newest first.
        SortKey::AddedDate => number(added.map(|t| -i128::from(t))),
        SortKey::Name => none(),
    }
}

/// The order (indices into `rows`) in which rows sorted by `key` show
/// (`None`: Tidal's order), `added` holding each row's added date:
/// ascending, equal rows in Tidal's order, or the exact reverse of that.
/// The library's pinned *Collected Tracks* row stays first (spec 0028).
pub fn order(
    rows: &Rows,
    added: &[Option<i64>],
    key: Option<SortKey>,
    reversed: bool,
) -> Vec<usize> {
    let len = rows.len();
    let mut order: Vec<usize> = (0..len).collect();
    if let Some(key) = key {
        let values: Vec<Value> = (0..len)
            .map(|i| match rows.get(i) {
                Some(row) => value(row, added.get(i).copied().flatten(), key),
                None => (true, 0, String::new(), String::new()),
            })
            .collect();
        order.sort_by(|&a, &b| values[a].cmp(&values[b]));
    }
    if reversed {
        order.reverse();
    }
    if let Some(at) = order
        .iter()
        .position(|&i| matches!(rows.get(i), Some(Row::Collected(_))))
    {
        let pinned = order.remove(at);
        order.insert(0, pinned);
    }
    order
}

/// Whether a window of `kind` holds tracks (where the track sorts act).
pub fn track_window(kind: WindowKind) -> bool {
    matches!(
        kind,
        WindowKind::FavoriteTracks
            | WindowKind::AlbumTracks
            | WindowKind::PlaylistTracks
            | WindowKind::TopTracks
            | WindowKind::AllTracks
            | WindowKind::SearchTracks
            | WindowKind::MixTracks
            | WindowKind::RadioTracks
            | WindowKind::ArtistRadioTracks
            | WindowKind::NewTracks
    )
}

/// Whether a window of `kind` knows when its tracks were added:
/// *Collected Tracks* and a playlist's tracks.
pub fn has_dates(kind: WindowKind) -> bool {
    matches!(
        kind,
        WindowKind::FavoriteTracks | WindowKind::PlaylistTracks
    )
}

/// Whether a window of `kind` is one of the library page's.
fn library_window(kind: WindowKind) -> bool {
    matches!(
        kind,
        WindowKind::Playlists | WindowKind::Albums | WindowKind::Artists
    )
}

/// The key of a track sort command; `None` for `ReverseTrackOrder` and
/// the library sorts.
fn track_key(command: UiCommand) -> Option<SortKey> {
    Some(match command {
        UiCommand::SortTrackByTitle => SortKey::Title,
        UiCommand::SortTrackByArtists => SortKey::Artists,
        UiCommand::SortTrackByAlbum => SortKey::Album,
        UiCommand::SortTrackByDuration => SortKey::Duration,
        UiCommand::SortTrackByAddedDate => SortKey::AddedDate,
        _ => return None,
    })
}

/// What a track sort command makes of a window sorted by `now`: the
/// active key again returns to Tidal's order, another key sorts by it
/// ascending, `S r` flips the direction (Tidal's order reversed and back).
fn next(now: Option<Sort>, command: UiCommand) -> Option<Sort> {
    match track_key(command) {
        Some(key) if now.and_then(|s| s.key) == Some(key) => None,
        Some(key) => Some(Sort {
            key: Some(key),
            reversed: false,
        }),
        None => {
            let flipped = match now {
                Some(sort) => Sort {
                    reversed: !sort.reversed,
                    ..sort
                },
                None => Sort {
                    key: None,
                    reversed: true,
                },
            };
            (flipped.key.is_some() || flipped.reversed).then_some(flipped)
        }
    }
}

/// A sort command on the page shown (no popup, prompt, text input or
/// load: dispatch keeps those): a track sort on the focused track window,
/// a library sort on the library page; nothing anywhere else.
pub(super) fn command(state: &mut State, command: UiCommand) -> Vec<Effect> {
    let index = browse::top(state);
    let page = &state.history[index];
    if page.load != Load::Idle {
        return Vec::new();
    }
    if matches!(
        command,
        UiCommand::SortLibraryAlphabetically | UiCommand::SortLibraryByRecent
    ) {
        return library(state, index, command);
    }
    let focus = page.focus;
    let Some(window) = page.focused().filter(|w| track_window(w.kind)) else {
        return Vec::new();
    };
    if command == UiCommand::SortTrackByAddedDate && !has_dates(window.kind) {
        state.message = Some(NO_ADDED_DATES.to_owned());
        return Vec::new();
    }
    let sort = next(window.sort, command);
    if sort.is_none() || window.complete() {
        state.history[index].windows[focus].set_sort(sort);
        return Vec::new();
    }
    if let Some(total) = window.total.filter(|&t| t > MAX_WHOLE_LIST) {
        state.message = Some(format!(
            "Too many tracks to sort at once ({})",
            group(total)
        ));
        return Vec::new();
    }
    browse::load_whole(state, index, focus, Purpose::Sort { sort })
}

/// `S l a` / `S l r` on the library page: its three windows sorted by
/// name (once each incomplete one is loaded whole), or back in Tidal's
/// order, which is recently added first.
fn library(state: &mut State, index: usize, command: UiCommand) -> Vec<Effect> {
    let page = &state.history[index];
    let in_library =
        page.kind == PageKind::Library && page.focused().is_some_and(|w| library_window(w.kind));
    if !in_library {
        return Vec::new();
    }
    let sort = (command == UiCommand::SortLibraryAlphabetically).then_some(Sort {
        key: Some(SortKey::Name),
        reversed: false,
    });
    let incomplete = page.windows.iter().position(|w| !w.complete());
    match incomplete {
        Some(window) if sort.is_some() => {
            browse::load_whole(state, index, window, Purpose::SortLibrary { sort })
        }
        _ => {
            apply_library(state, index, sort);
            Vec::new()
        }
    }
}

/// Sorts the library page `index`'s windows by `sort`, which lasts for
/// the run (decision 6).
pub(super) fn apply_library(state: &mut State, index: usize, sort: Option<Sort>) {
    for window in &mut state.history[index].windows {
        window.set_sort(sort);
    }
    state.library_sort = sort;
}

#[cfg(test)]
mod tests;
