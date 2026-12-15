//! Artist-tracking playlists in the UI (spec 0032): the actions that start,
//! edit and stop tracking, the *Tracked artists* checklist, *Update
//! contents* with its *New tracks* page, and the confirm that adds the
//! picked tracks and moves the baseline. The state block itself
//! ([`crate::tracking`]) is pure; everything here is key → action → state.
//!
//! The state lives in the playlist's Tidal description, so this module
//! holds almost none of its own: only what is on its way (an update, the
//! header a confirm reads again) in [`Pending`], and the open checklist.

use std::collections::BTreeSet;

use crate::library::{
    LibraryRequest, LibraryResponse, ListRef, PageData, PageRequest, PlaylistSummary, Updates,
};
use crate::track::{ArtistRef, Track};
use crate::tracking::{Date, MAX_ARTISTS, TooLong, Tracked, Tracking, parse, render, user_text};

use super::browse::{self, Write};
use super::dispatch::step;
use super::keymap::UiCommand;
use super::page::{Header, Load, Page, PageKind, Rows, Window, WindowKind, largest_page};
use super::popup::{Confirmed, MenuAction, Popup, TrackSource};
use super::{Effect, Key, State, select};

#[cfg(test)]
mod tests;

/// An own playlist as the tracking actions act on it: its description as
/// it was loaded, from which the block is read again when the action runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackedPlaylist {
    pub uuid: String,
    pub title: String,
    pub description: String,
}

impl TrackedPlaylist {
    fn of(playlist: &PlaylistSummary) -> Self {
        Self {
            uuid: playlist.uuid.clone(),
            title: playlist.title.clone(),
            description: playlist.description.clone().unwrap_or_default(),
        }
    }
}

/// What a confirm of a *New tracks* page adds, and the baseline it then
/// writes (spec 0032 decision 21: the day the candidates were fetched).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewTracksAdd {
    pub uuid: String,
    pub title: String,
    pub tracks: Vec<Track>,
    pub fetched: Date,
    /// The IDs of the artists this update read: the rewrite moves them to
    /// `fetched`.
    pub read: Vec<u64>,
}

/// The writes of a confirm, waiting for their reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrackWrite {
    /// The `AddToPlaylist`; then the header is read again.
    Added {
        uuid: String,
        title: String,
        count: usize,
        fetched: Date,
        read: Vec<u64>,
    },
    /// The `EditPlaylist` that moves the sinces.
    Baseline {
        uuid: String,
        title: String,
        count: usize,
        /// Whether the tracks were skipped (spec 0034), not added.
        skipped: bool,
    },
}

/// What is on its way for the tracking playlists.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pending {
    updates: Vec<PendingUpdate>,
    headers: Vec<PendingHeader>,
}

/// An *Update contents* waiting for the player's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingUpdate {
    id: u64,
    uuid: String,
    title: String,
    /// How many artists were asked about.
    asked: usize,
    /// Their IDs.
    ids: Vec<u64>,
}

/// The header read again after a confirm's add.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PendingHeader {
    id: u64,
    uuid: String,
    title: String,
    count: usize,
    fetched: Date,
    read: Vec<u64>,
    /// Whether the tracks were skipped, not added (spec 0034).
    skipped: bool,
}

impl Pending {
    /// Whether an update of playlist `uuid` is on its way.
    pub fn updating(&self, uuid: &str) -> bool {
        self.updates.iter().any(|u| u.uuid == uuid)
    }
}

// --- reading a description ------------------------------------------------------

/// The state block of an own playlist; `None` for a followed one, one with
/// no block, and one with a broken block (spec 0032 "Tracking state in the
/// description").
pub fn of_playlist(playlist: &PlaylistSummary) -> Option<Tracking> {
    if !playlist.own {
        return None;
    }
    parse(playlist.description.as_deref().unwrap_or_default()).1
}

/// The description under the page's title (spec 0032 "Marks"): an own
/// playlist's user's text, a followed one's description as it is; `None`
/// where there is none to show.
pub fn shown_description(playlist: &PlaylistSummary) -> Option<String> {
    let description = playlist.description.as_deref()?;
    if !playlist.own {
        return Some(description.to_owned());
    }
    let (text, _) = parse(description);
    (!text.is_empty()).then_some(text)
}

/// The `tracking <names>` part of a playlist page's title: up to three
/// names, then a count.
pub fn title_part(playlist: &PlaylistSummary) -> Option<String> {
    let tracking = of_playlist(playlist)?;
    let artists = &tracking.artists;
    Some(if artists.len() <= 3 {
        let names: Vec<&str> = artists.iter().map(|a| a.artist.name.as_str()).collect();
        format!("tracking {}", names.join(", "))
    } else {
        format!("tracking {} artists", artists.len())
    })
}

// --- the actions ------------------------------------------------------------------

/// The tracking actions of an own playlist's row (spec 0032 "Actions"), for
/// after *Make public* and before *Delete playlist*.
pub fn playlist_actions(playlist: &PlaylistSummary) -> Vec<MenuAction> {
    let this = TrackedPlaylist::of(playlist);
    match of_playlist(playlist) {
        Some(_) => vec![
            MenuAction::UpdateContents(this.clone()),
            MenuAction::UpdateFromStart(this.clone()),
            MenuAction::EditTracked(this.clone()),
            MenuAction::StopTracking(this),
        ],
        None => vec![MenuAction::TrackArtists(this)],
    }
}

/// *Track in playlist…*, for after an artist's *Go to radio*.
pub fn artist_actions(artist: &ArtistRef) -> Vec<MenuAction> {
    vec![MenuAction::TrackInPlaylist(artist.clone())]
}

/// Runs one of the tracking actions of the popup (closed by the caller);
/// `None` for any other action.
pub(super) fn run(state: &mut State, action: MenuAction) -> Option<Vec<Effect>> {
    Some(match action {
        MenuAction::TrackArtists(playlist) | MenuAction::EditTracked(playlist) => {
            open_picker(state, playlist)
        }
        MenuAction::UpdateContents(playlist) => open_update(state, playlist, false),
        MenuAction::UpdateFromStart(playlist) => open_update(state, playlist, true),
        MenuAction::StopTracking(playlist) => {
            let text = parse(&playlist.description).0;
            stop_tracking(state, playlist.uuid, playlist.title, text)
        }
        MenuAction::TrackInPlaylist(artist) => {
            browse::open_picker(state, TrackSource::Tracking(artist))
        }
        _ => return None,
    })
}

/// Writes `tracking` after `user_text` as the description of `uuid`;
/// `done` is the message once it is saved. Refused, with a message, when it
/// would be too long (spec 0032 "Tracking state in the description").
fn write_block(
    state: &mut State,
    uuid: String,
    title: &str,
    user_text: &str,
    tracking: &Tracking,
    done: String,
) -> Option<Vec<Effect>> {
    match render(user_text, tracking) {
        Ok(description) => Some(browse::write(
            state,
            LibraryRequest::EditPlaylist {
                uuid: uuid.clone(),
                title: None,
                description: Some(description),
            },
            Write::Edit { uuid, done },
        )),
        Err(too_long) => {
            state.message = Some(too_long_message(too_long, title));
            None
        }
    }
}

/// What a refused block says.
fn too_long_message(too_long: TooLong, title: &str) -> String {
    match too_long {
        TooLong::Artists => {
            format!("Too many artists to track in {title} (at most {MAX_ARTISTS})")
        }
        TooLong::Characters => format!("The description of {title} would be too long"),
    }
}

/// `1 track`, `3 tracks`.
fn tracks_of(count: usize) -> String {
    match count {
        1 => "1 track".to_owned(),
        n => format!("{n} tracks"),
    }
}

// --- *Track in playlist…* ---------------------------------------------------------

/// The playlist chosen in the picker of *Track in playlist…* (spec 0032):
/// starts tracking `artist` there, or appends it to the block.
pub(super) fn track_in(
    state: &mut State,
    artist: ArtistRef,
    playlist: TrackedPlaylist,
) -> Vec<Effect> {
    let TrackedPlaylist {
        uuid,
        title,
        description,
    } = playlist;
    let next = match parse(&description).1 {
        Some(mut tracking) => {
            if tracking.artists.iter().any(|a| a.artist.id == artist.id) {
                state.message = Some(format!("{title} already tracks {}", artist.name));
                return Vec::new();
            }
            tracking.artists.push(Tracked {
                artist: artist.clone(),
                since: None,
            });
            tracking
        }
        None => Tracking {
            artists: vec![Tracked {
                artist: artist.clone(),
                since: None,
            }],
        },
    };
    let done = format!("Tracking {} in {title}", artist.name);
    write_block(state, uuid, &title, &user_text(&description), &next, done).unwrap_or_default()
}

/// The description of a playlist *Track in playlist…* creates: the typed
/// text, if any, above a block that tracks `artist` from `never`.
pub(super) fn new_description(typed: &str, artist: &ArtistRef) -> Result<String, TooLong> {
    render(
        typed.trim(),
        &Tracking {
            artists: vec![Tracked {
                artist: artist.clone(),
                since: None,
            }],
        },
    )
}

// --- the *Tracked artists* popup ---------------------------------------------------

/// The checklist of *Track artists…* and *Edit tracked artists…*: the
/// playlist's tracked artists (checked, in the block's order), then the
/// favorite artists that are not tracked (unchecked, in the library's
/// order).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackedPicker {
    uuid: String,
    title: String,
    /// The text before the block (or the description's text, with none).
    user_text: String,
    /// The tracking as it was, whose sinces a save keeps; an artist added
    /// by the save starts at `never`.
    kept: Vec<Tracked>,
    /// Whether the playlist tracked when the popup opened.
    was_tracking: bool,
    tracked: Vec<ArtistRef>,
    /// The favorite artists, loaded whole.
    favorites: Window,
    checked: BTreeSet<u64>,
    /// The cursor, over [`TrackedPicker::visible`].
    pub cursor: usize,
    /// The filter's text (spec 0012), and whether it is being typed.
    pub filter: String,
    pub typing: bool,
}

impl TrackedPicker {
    /// The playlist's title.
    pub fn title(&self) -> &str {
        &self.title
    }

    /// Every row, in the popup's order: the tracked artists, then the
    /// favorites not tracked.
    pub fn rows(&self) -> Vec<&ArtistRef> {
        let favorites: &[ArtistRef] = match &self.favorites.rows {
            Rows::Artists(rows) => rows,
            _ => &[],
        };
        self.tracked
            .iter()
            .chain(
                favorites
                    .iter()
                    .filter(|f| !self.tracked.iter().any(|t| t.id == f.id)),
            )
            .collect()
    }

    /// The rows the filter keeps.
    pub fn visible(&self) -> Vec<&ArtistRef> {
        let needle = self.filter.trim().to_lowercase();
        self.rows()
            .into_iter()
            .filter(|a| needle.is_empty() || a.name.to_lowercase().contains(&needle))
            .collect()
    }

    /// Whether `artist` is checked.
    pub fn is_checked(&self, artist: &ArtistRef) -> bool {
        self.checked.contains(&artist.id)
    }

    /// What the popup says besides its rows while the favorites load or
    /// when they failed to (`true`: a failure).
    pub fn status(&self) -> Option<(String, bool)> {
        match &self.favorites.load {
            Load::Idle => None,
            Load::Loading { .. } => Some(("Loading…".to_owned(), false)),
            Load::Failed(message) => Some((message.clone(), true)),
        }
    }

    /// The checked artists, in the popup's order.
    fn checked_rows(&self) -> Vec<ArtistRef> {
        self.rows()
            .into_iter()
            .filter(|a| self.is_checked(a))
            .cloned()
            .collect()
    }
}

// --- the *Update* popup (spec 0034) ---------------------------------------------------

/// The popup of *Update contents…* and *Update contents from the start…*:
/// *All artists*, then the tracked artists in the block's order, to check
/// the ones to update.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdatePicker {
    uuid: String,
    title: String,
    /// Whether every artist is read from `never` for this update only.
    from_start: bool,
    artists: Vec<Tracked>,
    checked: BTreeSet<u64>,
    /// The cursor, over [`UpdatePicker::visible`].
    pub cursor: usize,
    /// The filter's text (spec 0012), and whether it is being typed.
    pub filter: String,
    pub typing: bool,
}

/// One row of the *Update* popup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateRow<'a> {
    All,
    Artist(&'a Tracked),
}

impl UpdatePicker {
    /// The popup's title: `Update <title>`, with `from the start`.
    pub fn title(&self) -> String {
        match self.from_start {
            true => format!("Update {} from the start", self.title),
            false => format!("Update {}", self.title),
        }
    }

    /// The rows: *All artists* always, then the artists the filter keeps.
    pub fn visible(&self) -> Vec<UpdateRow<'_>> {
        let needle = self.filter.trim().to_lowercase();
        std::iter::once(UpdateRow::All)
            .chain(
                self.artists
                    .iter()
                    .filter(|t| needle.is_empty() || t.artist.name.to_lowercase().contains(&needle))
                    .map(UpdateRow::Artist),
            )
            .collect()
    }

    /// The row's left side: `All artists`, or `[x] name`.
    pub fn label(&self, row: UpdateRow<'_>) -> String {
        match row {
            UpdateRow::All => "All artists".to_owned(),
            UpdateRow::Artist(t) => format!(
                "[{}] {}",
                if self.checked.contains(&t.artist.id) {
                    'x'
                } else {
                    ' '
                },
                t.artist.name
            ),
        }
    }

    /// The artists `Enter` updates: the checked ones, in the block's
    /// order; with none checked, the row under the cursor (every artist
    /// on *All artists*).
    fn chosen(&self) -> Vec<Tracked> {
        let checked: Vec<Tracked> = self
            .artists
            .iter()
            .filter(|t| self.checked.contains(&t.artist.id))
            .cloned()
            .collect();
        if !checked.is_empty() {
            return checked;
        }
        match self.visible().get(self.cursor) {
            Some(UpdateRow::Artist(t)) => vec![(*t).clone()],
            _ => self.artists.clone(),
        }
    }

    /// The row's right side: the artist's since, or `from the start`.
    pub fn since_text(&self, row: UpdateRow<'_>) -> String {
        match row {
            UpdateRow::All => String::new(),
            UpdateRow::Artist(_) if self.from_start => "from the start".to_owned(),
            UpdateRow::Artist(t) => t.since.map_or("never".to_owned(), |d| format!("since {d}")),
        }
    }
}

/// *Update contents…* and *…from the start…* (spec 0034 "The Update popup"):
/// the popup, or at once the update of the only tracked artist.
fn open_update(state: &mut State, playlist: TrackedPlaylist, from_start: bool) -> Vec<Effect> {
    let TrackedPlaylist {
        uuid,
        title,
        description,
    } = playlist;
    let Some(tracking) = parse(&description).1 else {
        return Vec::new();
    };
    if refuse_running(state, &uuid, &title) {
        return Vec::new();
    }
    if let [only] = tracking.artists.as_slice() {
        let artists = vec![reading(only.clone(), from_start)];
        return start_update(state, uuid, title, artists);
    }
    state.popup = Some(Popup::Update(Box::new(UpdatePicker {
        uuid,
        title,
        from_start,
        artists: tracking.artists,
        checked: BTreeSet::new(),
        cursor: 0,
        filter: String::new(),
        typing: false,
    })));
    Vec::new()
}

/// `artist` as one update reads it: from the start, at `never`.
fn reading(artist: Tracked, from_start: bool) -> Tracked {
    match from_start {
        true => Tracked {
            since: None,
            ..artist
        },
        false => artist,
    }
}

/// Says so, and whether, an update of playlist `uuid` is on its way.
fn refuse_running(state: &mut State, uuid: &str, title: &str) -> bool {
    let running = state.tracking.updating(uuid);
    if running {
        state.message = Some(format!("Already looking for new tracks for {title}"));
    }
    running
}

/// A key the Update popup takes before the keymap: `Space` checks or
/// unchecks the artist under the cursor (not *All artists*); while the
/// filter is typed, every key edits it.
pub(super) fn update_key(state: &mut State, key: Key) -> Vec<Effect> {
    let Some(Popup::Update(picker)) = state.popup.as_mut() else {
        return Vec::new();
    };
    if picker.typing {
        match key {
            Key::Esc => {
                picker.filter.clear();
                picker.typing = false;
            }
            Key::Enter => picker.typing = false,
            Key::Backspace => {
                picker.filter.pop();
            }
            Key::Char(c) => picker.filter.push(c),
            _ => return Vec::new(),
        }
        picker.cursor = 0;
    } else if key == Key::Char(' ') {
        let id = match picker.visible().get(picker.cursor) {
            Some(UpdateRow::Artist(t)) => Some(t.artist.id),
            _ => None,
        };
        if let Some(id) = id
            && !picker.checked.remove(&id)
        {
            picker.checked.insert(id);
        }
    }
    Vec::new()
}

/// A command in the Update popup (taken out of the state by the caller):
/// `Enter` updates, the list moves move the cursor, the filter key starts
/// the filter; `Esc` was the caller's.
pub(super) fn update_command(
    state: &mut State,
    mut picker: Box<UpdatePicker>,
    command: UiCommand,
) -> Vec<Effect> {
    let height = state.list_height;
    match command {
        UiCommand::ChooseSelected => {
            let artists = picker.chosen();
            let UpdatePicker {
                uuid,
                title,
                from_start,
                ..
            } = *picker;
            if refuse_running(state, &uuid, &title) {
                return Vec::new();
            }
            let artists = artists
                .into_iter()
                .map(|t| reading(t, from_start))
                .collect();
            return start_update(state, uuid, title, artists);
        }
        UiCommand::Search => picker.typing = true,
        _ if command.is_list_move() => {
            let rows = picker.visible().len();
            if rows > 0 {
                picker.cursor = step(command, picker.cursor, rows, height);
            }
        }
        _ => {}
    }
    state.popup = Some(Popup::Update(picker));
    Vec::new()
}

/// Opens the checklist for `playlist` and asks for the favorite artists.
fn open_picker(state: &mut State, playlist: TrackedPlaylist) -> Vec<Effect> {
    let tracking = parse(&playlist.description).1;
    let kept = tracking
        .as_ref()
        .map(|t| t.artists.clone())
        .unwrap_or_default();
    let tracked: Vec<ArtistRef> = kept.iter().map(|t| t.artist.clone()).collect();
    let list = ListRef::FavoriteArtists;
    let mut favorites = Window::new(WindowKind::Artists, list.clone());
    let more = LibraryRequest::More {
        list: list.clone(),
        offset: 0,
        limit: largest_page(&list),
    };
    let mut effects = Vec::new();
    favorites.load = match browse::request(state, more, &mut effects) {
        Some(id) => Load::Loading { id },
        None => Load::Failed(browse::connection_message(state)),
    };
    state.popup = Some(Popup::TrackedArtists(Box::new(TrackedPicker {
        user_text: user_text(&playlist.description),
        kept,
        was_tracking: tracking.is_some(),
        checked: tracked.iter().map(|a| a.id).collect(),
        tracked,
        favorites,
        cursor: 0,
        filter: String::new(),
        typing: false,
        uuid: playlist.uuid,
        title: playlist.title,
    })));
    effects
}

/// Whether the open checklist waits for the favorites' answer `id`.
pub(super) fn waits_favorites(state: &State, id: u64) -> bool {
    matches!(
        &state.popup,
        Some(Popup::TrackedArtists(p)) if p.favorites.load == Load::Loading { id }
    )
}

/// The favorites' answer: the artists are kept, and the next page asked
/// for until the list is whole.
pub(super) fn favorites_reply(
    state: &mut State,
    result: Result<LibraryResponse, String>,
) -> Vec<Effect> {
    let list = ListRef::FavoriteArtists;
    let Some(Popup::TrackedArtists(picker)) = state.popup.as_mut() else {
        return Vec::new();
    };
    let mut effects = Vec::new();
    match result {
        Ok(LibraryResponse::Items(items)) => {
            picker.favorites.append(items, largest_page(&list));
            if !picker.favorites.complete() {
                let more = LibraryRequest::More {
                    offset: picker.favorites.next_offset,
                    limit: largest_page(&list),
                    list,
                };
                if let Some(id) = browse::request(state, more, &mut effects)
                    && let Some(Popup::TrackedArtists(picker)) = state.popup.as_mut()
                {
                    picker.favorites.load = Load::Loading { id };
                }
            }
        }
        Ok(_) => picker.favorites.load = Load::Failed("Unexpected answer".into()),
        Err(message) => picker.favorites.load = Load::Failed(message),
    }
    effects
}

/// A key the checklist takes before the keymap: `Space` checks or unchecks
/// the row under the cursor; while the filter is typed, every key edits it.
pub(super) fn picker_key(state: &mut State, key: Key) -> Vec<Effect> {
    let Some(Popup::TrackedArtists(picker)) = state.popup.as_mut() else {
        return Vec::new();
    };
    if picker.typing {
        match key {
            Key::Esc => {
                picker.filter.clear();
                picker.typing = false;
            }
            Key::Enter => picker.typing = false,
            Key::Backspace => {
                picker.filter.pop();
            }
            Key::Char(c) => picker.filter.push(c),
            _ => return Vec::new(),
        }
        picker.cursor = 0;
    } else if key == Key::Char(' ') {
        let id = picker.visible().get(picker.cursor).map(|a| a.id);
        if let Some(id) = id
            && !picker.checked.remove(&id)
        {
            picker.checked.insert(id);
        }
    }
    Vec::new()
}

/// A command in the checklist (taken out of the state by the caller):
/// `Enter` saves, the list moves move the cursor, the filter key starts
/// the filter; `Esc` was the caller's.
pub(super) fn popup_command(
    state: &mut State,
    mut picker: Box<TrackedPicker>,
    command: UiCommand,
) -> Vec<Effect> {
    let height = state.list_height;
    match command {
        UiCommand::ChooseSelected => return save(state, picker),
        UiCommand::Search => picker.typing = true,
        _ if command.is_list_move() => {
            let rows = picker.visible().len();
            if rows > 0 {
                picker.cursor = step(command, picker.cursor, rows, height);
            }
        }
        _ => {}
    }
    state.popup = Some(Popup::TrackedArtists(picker));
    Vec::new()
}

/// `Enter`: writes the checked artists (spec 0032 "Picking artists").
fn save(state: &mut State, picker: Box<TrackedPicker>) -> Vec<Effect> {
    let artists = picker.checked_rows();
    let unchanged = if picker.was_tracking {
        artists
            .iter()
            .map(|a| a.id)
            .eq(picker.tracked.iter().map(|a| a.id))
    } else {
        artists.is_empty()
    };
    if unchanged {
        return Vec::new();
    }
    if artists.is_empty() {
        let text = picker.user_text.clone();
        return stop_tracking(state, picker.uuid, picker.title, text);
    }
    let count = artists.len();
    let next = Tracking {
        artists: artists
            .into_iter()
            .map(|artist| {
                let since = picker
                    .kept
                    .iter()
                    .find(|t| t.artist.id == artist.id)
                    .and_then(|t| t.since);
                Tracked { artist, since }
            })
            .collect(),
    };
    let done = format!(
        "Tracking {count} {} in {}",
        if count == 1 { "artist" } else { "artists" },
        picker.title
    );
    match write_block(
        state,
        picker.uuid.clone(),
        &picker.title,
        &picker.user_text,
        &next,
        done,
    ) {
        Some(effects) => effects,
        // Refused: the checklist stays, to uncheck some.
        None => {
            state.popup = Some(Popup::TrackedArtists(picker));
            Vec::new()
        }
    }
}

// --- *Stop tracking* -----------------------------------------------------------------

/// *Stop tracking*: asks first (spec 0019's question), or at once with
/// `confirm_removals` off.
fn stop_tracking(state: &mut State, uuid: String, title: String, user_text: String) -> Vec<Effect> {
    if !state.confirm_removals {
        return stopped(state, uuid, title, user_text);
    }
    state.popup = Some(Popup::Confirm {
        question: format!("Stop tracking artists in {title}? Its update date is forgotten. (y/n)"),
        on_yes: Confirmed::StopTracking {
            uuid,
            title,
            user_text,
        },
        scroll: 0,
    });
    Vec::new()
}

/// `y`: the user's text alone is the description.
pub(super) fn stopped(
    state: &mut State,
    uuid: String,
    title: String,
    user_text: String,
) -> Vec<Effect> {
    let done = format!("{title} no longer tracks artists");
    browse::write(
        state,
        LibraryRequest::EditPlaylist {
            uuid: uuid.clone(),
            title: None,
            description: Some(user_text),
        },
        Write::Edit { uuid, done },
    )
}

// --- *Update contents* ------------------------------------------------------------------

/// Asks the player for the new tracks of `artists`, each read over its own
/// range (spec 0034 "Running an update"), and says so; the page stays
/// where it is.
fn start_update(
    state: &mut State,
    uuid: String,
    title: String,
    artists: Vec<Tracked>,
) -> Vec<Effect> {
    if refuse_running(state, &uuid, &title) {
        return Vec::new();
    }
    let asked = artists.len();
    let ids: Vec<u64> = artists.iter().map(|t| t.artist.id).collect();
    let mut effects = Vec::new();
    let request = LibraryRequest::ArtistUpdates {
        uuid: uuid.clone(),
        artists,
    };
    if let Some(id) = browse::request(state, request, &mut effects) {
        state.message = Some(format!("Looking for new tracks for {title}…"));
        state.tracking.updates.push(PendingUpdate {
            id,
            uuid,
            title,
            asked,
            ids,
        });
    }
    effects
}

/// Whether request `id` is one of the tracking's own (an update or a
/// header read again).
pub(super) fn waits(state: &State, id: u64) -> bool {
    state.tracking.updates.iter().any(|u| u.id == id)
        || state.tracking.headers.iter().any(|h| h.id == id)
}

/// The answer to an update or a header read (spec 0032 "Update contents",
/// step 3; "Edge cases").
pub(super) fn reply(
    state: &mut State,
    id: u64,
    result: Result<LibraryResponse, String>,
) -> Vec<Effect> {
    if let Some(at) = state.tracking.updates.iter().position(|u| u.id == id) {
        let update = state.tracking.updates.remove(at);
        match result {
            Ok(LibraryResponse::Updates(updates)) => answered(state, update, updates),
            Ok(_) => state.message = Some("Unexpected answer".into()),
            Err(message) => state.message = Some(message),
        }
        return Vec::new();
    }
    if let Some(at) = state.tracking.headers.iter().position(|h| h.id == id) {
        let header = state.tracking.headers.remove(at);
        return header_read(state, header, result);
    }
    Vec::new()
}

/// Opens the *New tracks* page, or says there is nothing.
fn answered(state: &mut State, update: PendingUpdate, updates: Updates) {
    let PendingUpdate {
        uuid,
        title,
        asked,
        ids,
        ..
    } = update;
    let names: Vec<&str> = updates.failed.iter().map(|a| a.name.as_str()).collect();
    let names = names.join(", ");
    if updates.candidates.is_empty() {
        state.message = Some(if updates.failed.is_empty() {
            format!(
                "No new tracks for {title} {}",
                range_text(updates.range_start)
            )
        } else if updates.failed.len() >= asked {
            format!("Could not load {names}")
        } else {
            format!("No new tracks for {title}; could not load {names}")
        });
        return;
    }
    state.message = (!updates.failed.is_empty()).then(|| format!("Could not load {names}"));
    // A new update of the same playlist replaces the page.
    let kind = PageKind::NewTracks(uuid.clone());
    state.history.retain(|page| page.kind != kind);
    browse::push(state, new_tracks_page(&uuid, &title, &ids, updates));
}

/// `since <date>`, or `all releases` for a range with no lower bound.
fn range_text(start: Option<Date>) -> String {
    start.map_or("in all releases".to_owned(), |d| format!("since {d}"))
}

/// The *New tracks* page for `updates` (spec 0032 "The New tracks page").
fn new_tracks_page(uuid: &str, title: &str, asked: &[u64], updates: Updates) -> Page {
    let mut page = Page::new(PageKind::NewTracks(uuid.to_owned()));
    // The artists read: those asked, not failed.
    let read = asked
        .iter()
        .copied()
        .filter(|id| !updates.failed.iter().any(|f| f.id == *id))
        .collect();
    page.header = Some(Header::NewTracks {
        title: title.to_owned(),
        since: updates.range_start,
        fetched: updates.fetched,
        read,
    });
    page.windows[0].fill_candidates(updates.candidates);
    page
}

// --- `u`: the confirm ---------------------------------------------------------------------

/// `u` (`ConfirmUpdate`): on a *New tracks* page, adds the selected tracks
/// at once, or asks before adding every row shown; nothing elsewhere.
pub(super) fn confirm(state: &mut State) -> Vec<Effect> {
    let page = state.page();
    let (
        PageKind::NewTracks(uuid),
        Some(Header::NewTracks {
            title,
            fetched,
            read,
            ..
        }),
    ) = (&page.kind, &page.header)
    else {
        return Vec::new();
    };
    if page.load != Load::Idle || !browse::connected(state) {
        return Vec::new();
    }
    let (uuid, title, fetched, read) = (uuid.clone(), title.clone(), *fetched, read.clone());
    if busy(state, &uuid) {
        return Vec::new();
    }
    let selected = select::confirm_selection(state);
    let shown = state.page().windows[0].tracks();
    let (tracks, ask) = match selected.is_empty() {
        false => (selected, false),
        true => (shown, true),
    };
    if tracks.is_empty() {
        return Vec::new();
    }
    let add = NewTracksAdd {
        uuid,
        title,
        tracks,
        fetched,
        read,
    };
    if ask {
        state.popup = Some(Popup::Confirm {
            question: format!(
                "Add all {} tracks to {}, skip them all, or cancel? (a/s/n)",
                add.tracks.len(),
                add.title
            ),
            on_yes: Confirmed::AddNew(add),
            scroll: 0,
        });
        return Vec::new();
    }
    add_new(state, add, true)
}

/// Whether the confirm of playlist `uuid` is under way: its two writes
/// cannot be started twice.
fn busy(state: &State, uuid: &str) -> bool {
    state.tracking.headers.iter().any(|h| h.uuid == uuid)
        || state.writes.iter().any(|(_, w)| {
            matches!(
                w,
                Write::Tracking(
                    TrackWrite::Added { uuid: u, .. } | TrackWrite::Baseline { uuid: u, .. }
                ) if u == uuid
            )
        })
}

/// The first write of a confirm: `AddToPlaylist`, asking first when a
/// track is in a loaded copy of the playlist (`check_duplicates`, as
/// *Add to playlist…* does).
pub(super) fn add_new(state: &mut State, add: NewTracksAdd, check_duplicates: bool) -> Vec<Effect> {
    if add.tracks.is_empty() {
        return Vec::new();
    }
    if check_duplicates && browse::in_loaded_copy(state, &add.uuid, &add.tracks) {
        state.popup = Some(Popup::Confirm {
            question: format!("Already in {}: add again? (y/n)", add.title),
            on_yes: Confirmed::AddNewAgain(add),
            scroll: 0,
        });
        return Vec::new();
    }
    let NewTracksAdd {
        uuid,
        title,
        tracks,
        fetched,
        read,
    } = add;
    let count = tracks.len();
    browse::write(
        state,
        LibraryRequest::AddToPlaylist {
            uuid: uuid.clone(),
            tracks: tracks.iter().map(|t| t.id).collect(),
            allow_duplicates: !check_duplicates,
        },
        Write::Tracking(TrackWrite::Added {
            uuid,
            title,
            count,
            fetched,
            read,
        }),
    )
}

/// `s` of the question (spec 0034): adds nothing; the header is read again
/// and the block rewritten with the read artists at the fetched day.
pub(super) fn skip_new(state: &mut State, skip: NewTracksAdd) -> Vec<Effect> {
    let NewTracksAdd {
        uuid,
        title,
        tracks,
        fetched,
        read,
    } = skip;
    let count = tracks.len();
    let mut effects = Vec::new();
    let request = LibraryRequest::Page(PageRequest::Playlist(uuid.clone()));
    match browse::request(state, request, &mut effects) {
        Some(id) => state.tracking.headers.push(PendingHeader {
            id,
            uuid,
            title,
            count,
            fetched,
            read,
            skipped: true,
        }),
        None => finish(state, &uuid, not_saved(&title, count, true), &mut effects),
    }
    effects
}

/// A confirm's write answered (spec 0032 "The New tracks page", "Edge
/// cases"): the add leads to the header read again, the baseline's
/// `EditPlaylist` to the end.
pub(super) fn written(
    state: &mut State,
    write: TrackWrite,
    result: Result<LibraryResponse, String>,
    effects: &mut Vec<Effect>,
) {
    match write {
        TrackWrite::Added {
            uuid,
            title,
            count,
            fetched,
            read,
        } => {
            if let Err(message) = result {
                // The page stays as it was.
                state.message = Some(message);
                return;
            }
            let request = LibraryRequest::Page(PageRequest::Playlist(uuid.clone()));
            match browse::request(state, request, effects) {
                Some(id) => state.tracking.headers.push(PendingHeader {
                    id,
                    uuid,
                    title,
                    count,
                    fetched,
                    read,
                    skipped: false,
                }),
                None => finish(state, &uuid, not_saved(&title, count, false), effects),
            }
        }
        TrackWrite::Baseline {
            uuid,
            title,
            count,
            skipped,
        } => {
            let message = match (result, skipped) {
                (Ok(_), false) => format!("Added {} to {title}", tracks_of(count)),
                (Ok(_), true) => format!("Skipped {} for {title}", tracks_of(count)),
                (Err(_), _) => not_saved(&title, count, skipped),
            };
            finish(state, &uuid, message, effects);
        }
    }
}

fn not_saved(title: &str, count: usize, skipped: bool) -> String {
    match skipped {
        true => format!("The update date of {title} was not saved"),
        false => format!(
            "Added {} to {title}, but its update date was not saved",
            tracks_of(count)
        ),
    }
}

/// The playlist's header, read again: the block is rewritten from it with
/// the read artists' sinces moved.
fn header_read(
    state: &mut State,
    header: PendingHeader,
    result: Result<LibraryResponse, String>,
) -> Vec<Effect> {
    let PendingHeader {
        uuid,
        title,
        count,
        fetched,
        read,
        skipped,
        ..
    } = header;
    let mut effects = Vec::new();
    let Ok(LibraryResponse::Page(PageData::Playlist { playlist, .. })) = result else {
        finish(
            state,
            &uuid,
            not_saved(&title, count, skipped),
            &mut effects,
        );
        return effects;
    };
    let description = playlist.description.unwrap_or_default();
    let Some(tracking) = parse(&description).1 else {
        let message = match skipped {
            true => format!(
                "Skipped {} for {title}; it no longer tracks artists",
                tracks_of(count)
            ),
            false => format!(
                "Added {} to {title}; it no longer tracks artists",
                tracks_of(count)
            ),
        };
        finish(state, &uuid, message, &mut effects);
        return effects;
    };
    let tracking = tracking.advanced(&read, fetched);
    let Ok(next) = render(&user_text(&description), &tracking) else {
        finish(
            state,
            &uuid,
            not_saved(&title, count, skipped),
            &mut effects,
        );
        return effects;
    };
    let (sent, id) = browse::write_id(
        state,
        LibraryRequest::EditPlaylist {
            uuid: uuid.clone(),
            title: None,
            description: Some(next),
        },
        Write::Tracking(TrackWrite::Baseline {
            uuid: uuid.clone(),
            title: title.clone(),
            count,
            skipped,
        }),
    );
    effects.extend(sent);
    if id.is_none() {
        finish(
            state,
            &uuid,
            not_saved(&title, count, skipped),
            &mut effects,
        );
    }
    effects
}

/// The end of a confirm: its message, the page closed and dropped from the
/// history, and the playlist's pages (and the library, whose row shows the
/// description) fetched again.
fn finish(state: &mut State, uuid: &str, message: String, effects: &mut Vec<Effect>) {
    state.message = Some(message);
    let kind = PageKind::NewTracks(uuid.to_owned());
    if state.page().kind == kind {
        effects.extend(browse::back(state));
    } else if let Some(page) = state.history.iter_mut().find(|p| p.kind == kind) {
        // Not on top: its rows go, so it cannot be confirmed again.
        page.windows[0].fill_candidates(Vec::new());
    }
    browse::refetch(
        state,
        |k| *k == PageKind::Library || matches!(k, PageKind::Playlist(u) if u == uuid),
        effects,
    );
}

/// The connection is gone: an update on its way is forgotten (its page
/// never opens), the confirm's header read too, and the checklist's
/// favorites fail.
pub(super) fn disconnected(state: &mut State, message: &str) {
    state.tracking.updates.clear();
    state.tracking.headers.clear();
    if let Some(Popup::TrackedArtists(picker)) = state.popup.as_mut()
        && matches!(picker.favorites.load, Load::Loading { .. })
    {
        picker.favorites.load = Load::Failed(message.to_owned());
    }
}

/// Progress of the library request `id` (spec 0034 AC7): `done` of `total`
/// releases read; a request that is not an update on its way changes
/// nothing.
pub(crate) fn library_progress(state: &mut State, id: u64, done: u32, total: u32) {
    if let Some(update) = state.tracking.updates.iter().find(|u| u.id == id) {
        state.message = Some(format!(
            "Looking for new tracks for {}… {done}/{total} releases",
            update.title
        ));
    }
}
