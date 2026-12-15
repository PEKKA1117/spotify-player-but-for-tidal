//! Browsing the library (spec 0006 "Client model"): the page history,
//! window focus and cursors, scrolling loads, the whole-list load,
//! playing and queueing from a page, the popups and the library writes.

use crate::library::{
    BrowseRef, BrowseSection, FavoriteKind, LibraryRequest, LibraryResponse, ListItems, ListPage,
    ListRef, PageData, PageLink, PlaylistSummary,
};
use crate::protocol::{Command, DeviceEntry, InsertAt};
use crate::track::Track;

use super::dispatch::step;
use super::keymap::{ActionBinding, ActionKind, Target, UiCommand};
use super::page::{
    Header, Load, MAX_HISTORY, MAX_WHOLE_LIST, Page, PageKind, Row, Rows, ViewAll, Window,
    WindowKind, group, is_search_list, largest_page,
};
use super::popup::{
    self, Confirmed, DeviceList, MenuAction, PlaylistField, Popup, Removal, RemoveFrom, Removed,
    RemovedTarget, TrackSource, device_rows,
};
use super::sort::{self, CLEAR_SORT_TO_MOVE, Sort};
use super::tracking::{self, TrackWrite};
use super::{Connection, DISCONNECTED, Effect, Key, SHUT_DOWN, State, filter, select};

/// The message of a removal refused because the playlist changed (`412`),
/// as the player words it (spec 0006 "Talking to the player").
pub const PLAYLIST_CHANGED: &str = "The playlist changed: nothing was changed, try again";

/// A whole-list load in progress (spec 0006 "The whole list is needed").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WholeList {
    pub source: WholeListSource,
    pub purpose: Purpose,
}

/// The list being loaded whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WholeListSource {
    /// A window of a page in the history.
    Window { page: usize, window: usize },
    /// A list no page shows (an album row's tracks); boxed, as a window
    /// is large beside the other variant.
    Detached(Box<Window>),
}

/// What happens once the list is whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Purpose {
    /// `LoadQueue` from the visible row `start`.
    Play { start: usize },
    /// `Open` of every track at `at` (spec 0028: *Collected Tracks*'
    /// *Add to queue* and *Play next*).
    Queue { at: InsertAt },
    /// `AddToPlaylist` to `uuid`, asking first when a track is in a loaded
    /// copy of it (`check_duplicates`).
    AddToPlaylist {
        uuid: String,
        title: String,
        check_duplicates: bool,
    },
    /// Sorts the window by `sort` (spec 0031).
    Sort { sort: Option<Sort> },
    /// Sorts the library page's windows by `sort`, once each is whole
    /// (spec 0031): the next incomplete one is loaded after this one.
    SortLibrary { sort: Option<Sort> },
}

/// A library write waiting for its reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Write {
    Favorite {
        add: bool,
        kind: FavoriteKind,
    },
    /// Then adds `tracks` to the created playlist.
    Create {
        title: String,
        tracks: Option<TrackSource>,
    },
    AddToPlaylist {
        uuid: String,
        title: String,
        count: usize,
    },
    RemoveFromPlaylist {
        uuid: String,
        title: String,
    },
    DeletePlaylist {
        uuid: String,
        title: String,
    },
    /// A rename, a description, public or private: `done` is the message.
    Edit {
        uuid: String,
        done: String,
    },
    /// A move to position `to` (spec 0022).
    Move {
        uuid: String,
        to: u32,
    },
    /// One of the two writes of a *New tracks* confirm (spec 0032).
    Tracking(TrackWrite),
}

/// A move on its way (spec 0022 "Holding the key"): the page it started on
/// and where the screen has the track now, which is ahead of Tidal when
/// keys were pressed since.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moving {
    page: usize,
    screen: u32,
}

/// Whether requests can reach the player.
pub(super) fn connected(state: &State) -> bool {
    state.connection == Connection::Connected
}

/// Why nothing can be asked: the connection's message.
pub(super) fn connection_message(state: &State) -> String {
    match &state.connection {
        Connection::Disconnected { shut_down: true } => SHUT_DOWN.to_owned(),
        Connection::Refused(message) => message.clone(),
        _ => DISCONNECTED.to_owned(),
    }
}

/// Emits `request` with a fresh ID; `None` (nothing emitted) while not
/// connected.
pub(super) fn request(
    state: &mut State,
    request: LibraryRequest,
    effects: &mut Vec<Effect>,
) -> Option<u64> {
    if !connected(state) {
        return None;
    }
    let id = state.next_request;
    state.next_request += 1;
    effects.push(Effect::Library { id, request });
    Some(id)
}

/// The `limit` of a `More` for `list`: the page size (a search list's:
/// the search page size), at most the endpoint's largest page.
fn limit(state: &State, list: &ListRef) -> u32 {
    let size = if is_search_list(list) {
        state.search_page_size
    } else {
        state.page_size
    };
    size.clamp(1, largest_page(list))
}

pub(super) fn top(state: &State) -> usize {
    state.history.len() - 1
}

/// Asks for page `index` (a page of the history): `Loading`, or failed
/// with the connection's message while disconnected.
pub(super) fn fetch_page(state: &mut State, index: usize, effects: &mut Vec<Effect>) {
    let Some(page) = state.history[index].request() else {
        return;
    };
    let load = match request(state, LibraryRequest::Page(page), effects) {
        Some(id) => Load::Loading { id },
        None => Load::Failed(connection_message(state)),
    };
    state.history[index].load = load;
}

/// Fetches again every page of the history `affected` names (after a
/// successful edit).
pub(super) fn refetch(
    state: &mut State,
    affected: impl Fn(&PageKind) -> bool,
    effects: &mut Vec<Effect>,
) {
    for index in 0..state.history.len() {
        if affected(&state.history[index].kind) {
            fetch_page(state, index, effects);
        }
    }
}

/// Opens `kind`: pushed and fetched, unless it is the page on top (then
/// fetched again only if it failed).
pub(super) fn open(state: &mut State, kind: PageKind) -> Vec<Effect> {
    let mut effects = Vec::new();
    let page = state.page();
    if page.kind == kind {
        if matches!(page.load, Load::Failed(_)) {
            fetch_page(state, top(state), &mut effects);
        }
        return effects;
    }
    let page = if kind == PageKind::Lyrics {
        super::lyrics::page(state.current().map(|e| e.track.clone()))
    } else {
        Page::new(kind)
    };
    push(state, page);
    fetch_page(state, top(state), &mut effects);
    effects
}

/// Pushes `page` on the history, dropping the oldest page above the queue
/// past [`MAX_HISTORY`].
pub(super) fn push(state: &mut State, mut page: Page) {
    // The library opens sorted as it was left (spec 0031 decision 6).
    if page.kind == PageKind::Library {
        for window in &mut page.windows {
            window.set_sort(state.library_sort);
        }
    }
    select::leave_page(state);
    state.history.push(page);
    if state.history.len() > MAX_HISTORY + 1 {
        state.history.remove(1);
    }
}

/// `Backspace`/`C-q`: back to the page under; the queue stays.
pub(super) fn back(state: &mut State) -> Vec<Effect> {
    if state.history.len() > 1 {
        select::leave_page(state);
        state.history.pop();
    }
    // A lyrics page coming back on top follows the track (spec 0021); a
    // logs page asks for what it missed (spec 0027).
    let mut effects = super::lyrics::follow_track(state);
    effects.extend(super::logs::come_back(state));
    effects
}

/// `Tab`/`BackTab`: the next or previous pane, wrapping.
pub(super) fn cycle_focus(state: &mut State, forward: bool) -> Vec<Effect> {
    let index = top(state);
    let left = state.history[index].focus;
    state.history[index].cycle_pane(forward);
    // Only a focus that moved ends motion mode (spec 0020).
    if state.history[index].focus != left {
        select::leave_window(state, left);
    }
    let mut effects = Vec::new();
    first_shown(state, index, &mut effects);
    effects
}

/// `[`/`]`: the previous or next tab of the focused pane, wrapping.
pub(super) fn cycle_tab(state: &mut State, forward: bool) -> Vec<Effect> {
    let index = top(state);
    let left = state.history[index].focus;
    state.history[index].cycle_tab(forward);
    if state.history[index].focus != left {
        select::leave_window(state, left);
    }
    let mut effects = Vec::new();
    first_shown(state, index, &mut effects);
    effects
}

/// What a tab asks for when first shown: *All tracks* its first page
/// (spec 0006), a browse section with a `viewAll` its whole list (spec
/// 0024 "Lists").
fn first_shown(state: &mut State, index: usize, effects: &mut Vec<Effect>) {
    let page = &state.history[index];
    if page.load != Load::Idle {
        return;
    }
    let focus = page.focus;
    let Some(window) = page.windows.get(focus) else {
        return;
    };
    if window.kind == WindowKind::AllTracks && window.total.is_none() && window.load == Load::Idle {
        ask_more(state, index, focus, effects);
    } else if window.view_all == ViewAll::Waiting && window.load == Load::Idle {
        ask_view_all(state, index, focus, effects);
    }
}

/// Asks for a browse section's whole list: once, with no paging of its own
/// (the `limit` is not read).
fn ask_view_all(state: &mut State, page: usize, window: usize, effects: &mut Vec<Effect>) {
    let w = &state.history[page].windows[window];
    let more = LibraryRequest::More {
        list: w.list.clone(),
        offset: 0,
        limit: limit(state, &w.list),
    };
    if let Some(id) = request(state, more, effects) {
        state.history[page].windows[window].load = Load::Loading { id };
    }
}

/// Takes the links to `hidden` pages out of `page`, returning how many: they
/// count as `hidden`, so the next `offset` follows Tidal's list.
fn hide_in_page(page: &mut ListPage<PageLink>, hidden: &[String]) -> usize {
    let before = page.items.len();
    page.items.retain(|link| match &link.target {
        BrowseRef::Page(path) => path
            .strip_prefix("pages/")
            .is_none_or(|name| !hidden.iter().any(|h| h == name)),
        _ => true,
    });
    let removed = before - page.items.len();
    // `total` stays Tidal's: a section is finished by it (the rows counted
    // once it is).
    page.hidden += removed as u32;
    removed
}

/// Takes out of `sections` the links to the pages `hidden` names (the name
/// after `pages/`, spec 0024 "Hiding pages"); a section all of whose links
/// were hidden goes too.
pub(super) fn hide_links(sections: &mut Vec<BrowseSection>, hidden: &[String]) {
    if hidden.is_empty() {
        return;
    }
    sections.retain_mut(|section| {
        let ListItems::Links(page) = &mut section.rows else {
            return true;
        };
        hide_in_page(page, hidden) == 0 || !page.items.is_empty()
    });
}

/// Asks for the next page of window `window` of page `page`.
fn ask_more(state: &mut State, page: usize, window: usize, effects: &mut Vec<Effect>) {
    let w = &state.history[page].windows[window];
    // Whole lists (spec 0011) have nothing more to ask for.
    if w.whole {
        return;
    }
    let more = LibraryRequest::More {
        list: w.list.clone(),
        offset: w.next_offset,
        limit: limit(state, &w.list),
    };
    if let Some(id) = request(state, more, effects) {
        state.history[page].windows[window].load = Load::Loading { id };
    }
}

/// Asks for the next page when the window's cursor is within one window
/// height of its last loaded row (of the rows shown: a filtered window
/// measures over its matches, spec 0012), nothing is pending and the list
/// goes on.
pub(super) fn near_end(state: &mut State, page: usize, window: usize, effects: &mut Vec<Effect>) {
    let w = &state.history[page].windows[window];
    if matches!(w.load, Load::Loading { .. }) || w.total.is_none() || w.complete() {
        return;
    }
    if w.cursor + state.list_height + 1 >= w.len() {
        ask_more(state, page, window, effects);
    }
}

/// Moves the focused window's cursor to `to(cursor, len)` (clamped); a
/// loading, failed or empty window ignores it.
pub(super) fn move_window_cursor(
    state: &mut State,
    to: impl Fn(usize, usize) -> usize,
) -> Vec<Effect> {
    let index = top(state);
    let page = &mut state.history[index];
    let focus = page.focus;
    if page.load != Load::Idle || !page.windows_focused() {
        return Vec::new();
    }
    let Some(window) = page.windows.get_mut(focus) else {
        return Vec::new();
    };
    let len = window.len();
    if len == 0 {
        return Vec::new();
    }
    window.cursor = to(window.cursor, len).min(len - 1);
    let mut effects = Vec::new();
    near_end(state, index, focus, &mut effects);
    effects
}

/// A list command on a browse page: the cursor moves, `Enter`, `Z`/`C-z`
/// and `f`; `d` (the queue's) does nothing here.
pub(super) fn list_command(state: &mut State, command: UiCommand) -> Vec<Effect> {
    let height = state.list_height;
    match command {
        UiCommand::ChooseSelected => enter(state),
        UiCommand::AddSelectedItemToQueue => queue_selected(state),
        UiCommand::RemoveSelectedItem => remove_selected(state),
        UiCommand::RoleFilter => {
            open_role_filter(state);
            Vec::new()
        }
        _ if command.is_list_move() => {
            move_window_cursor(state, |i, len| step(command, i, len, height))
        }
        _ => Vec::new(),
    }
}

/// Whether `d d` (`RemoveSelectedItem`) acts in window `kind` of `page`:
/// the lists that are yours (spec 0019 AC10). The queue is the dispatcher's.
pub(super) fn removable(page: &Page, kind: WindowKind) -> bool {
    match kind {
        WindowKind::FavoriteTracks
        | WindowKind::Albums
        | WindowKind::Artists
        | WindowKind::Playlists => true,
        WindowKind::PlaylistTracks => page.own_playlist().is_some(),
        _ => false,
    }
}

/// The row's title and the removal `d d` makes on it: among the actions
/// the popup would list, *Delete playlist* for a playlist of yours, else
/// *Remove from favorites*; *Remove from this playlist* in an own
/// playlist's tracks. Nothing in a list that is not yours.
fn removal_action(state: &State) -> Option<(String, MenuAction)> {
    let page = state.page();
    let kind = page.focused()?.kind;
    if !removable(page, kind) {
        return None;
    }
    let (title, actions) = selected_actions(state)?;
    let find = |wanted: fn(&MenuAction) -> bool| actions.iter().find(|a| wanted(a)).cloned();
    let action = match kind {
        WindowKind::PlaylistTracks => find(|a| matches!(a, MenuAction::RemoveFromPlaylist { .. })),
        WindowKind::Playlists => find(|a| matches!(a, MenuAction::DeletePlaylist { .. }))
            .or_else(|| find(|a| matches!(a, MenuAction::RemoveFavorite(..)))),
        _ => find(|a| matches!(a, MenuAction::RemoveFavorite(..))),
    }?;
    Some((title, action))
}

/// `d d` on a browse page (spec 0019 AC10).
fn remove_selected(state: &mut State) -> Vec<Effect> {
    match removal_action(state) {
        Some((title, action)) => run(state, &title, action),
        None => Vec::new(),
    }
}

/// The row under the focus on a loaded browse page (a search's top hit
/// included).
fn selected(state: &State) -> Option<Row<'_>> {
    state.page().selected()
}

/// `Enter`: opens an album, playlist or artist; plays from a track.
fn enter(state: &mut State) -> Vec<Effect> {
    match selected(state) {
        Some(row) => match row.page() {
            Some(kind) => open(state, kind),
            None => play_from(state),
        },
        None => Vec::new(),
    }
}

fn too_many(total: usize) -> String {
    let total = u32::try_from(total).unwrap_or(u32::MAX);
    format!("Too many tracks to queue at once ({})", group(total))
}

/// `Enter` on a track: the whole list from it, loading the rest first.
fn play_from(state: &mut State) -> Vec<Effect> {
    if !connected(state) {
        return Vec::new();
    }
    let page = top(state);
    let focus = state.history[page].focus;
    let window = &state.history[page].windows[focus];
    let start = window.track_position(window.cursor);
    if window.complete() {
        return play(state, window.tracks(), start);
    }
    let total = window.total.unwrap_or(0);
    if total > MAX_WHOLE_LIST {
        state.message = Some(too_many(total as usize));
        return Vec::new();
    }
    load_whole(state, page, focus, Purpose::Play { start })
}

/// Starts the whole-list load of window `window` of page `page` for
/// `purpose` (spec 0006 "The whole list is needed"): its next page is
/// asked for, unless one is on its way. Nothing while disconnected.
pub(super) fn load_whole(
    state: &mut State,
    page: usize,
    window: usize,
    purpose: Purpose,
) -> Vec<Effect> {
    if !connected(state) {
        return Vec::new();
    }
    let loading = matches!(
        state.history[page].windows[window].load,
        Load::Loading { .. }
    );
    state.whole_list = Some(WholeList {
        source: WholeListSource::Window { page, window },
        purpose,
    });
    let mut effects = Vec::new();
    if !loading {
        ask_more(state, page, window, &mut effects);
    }
    progress(state);
    effects
}

/// A sorted window keeps loading until it is whole (spec 0031: a sort
/// needs the whole list), page after page, without the whole-list load's
/// keys: after a reload, or the library opened sorted.
pub(super) fn load_sorted(
    state: &mut State,
    page: usize,
    window: usize,
    effects: &mut Vec<Effect>,
) {
    let w = &state.history[page].windows[window];
    if w.sorted() && w.total.is_some() && !w.complete() && w.load == Load::Idle {
        ask_more(state, page, window, effects);
    }
}

/// `LoadQueue` of `tracks` from `start`, unless there are too many.
fn play(state: &mut State, tracks: Vec<Track>, start: usize) -> Vec<Effect> {
    if tracks.len() > MAX_WHOLE_LIST as usize {
        state.message = Some(too_many(tracks.len()));
        return Vec::new();
    }
    vec![Effect::Send(Command::LoadQueue { tracks, start })]
}

/// The whole-list load's window.
fn whole_list_window(state: &State) -> Option<&Window> {
    match &state.whole_list.as_ref()?.source {
        WholeListSource::Window { page, window } => state.history.get(*page)?.windows.get(*window),
        WholeListSource::Detached(window) => Some(window),
    }
}

/// `Loading 300 of 1 234…` in the message row.
fn progress(state: &mut State) {
    let Some(window) = whole_list_window(state) else {
        return;
    };
    let loaded = u32::try_from(window.rows.len()).unwrap_or(u32::MAX);
    state.message = Some(match window.total {
        Some(total) => format!("Loading {} of {}…", group(loaded), group(total)),
        None => "Loading…".to_owned(),
    });
}

/// After a page of the whole-list load: asks for the next or, when the
/// list is whole, does what it was for.
fn continue_whole_list(state: &mut State, effects: &mut Vec<Effect>) {
    let Some(window) = whole_list_window(state) else {
        return;
    };
    if matches!(window.load, Load::Loading { .. }) {
        return;
    }
    // Spec 0028: a collection above the limit is refused as soon as its
    // total is known, as `play_from` refuses.
    if let (Some(total), Some(WholeListSource::Detached(_))) =
        (window.total, state.whole_list.as_ref().map(|w| &w.source))
        && total > MAX_WHOLE_LIST
    {
        cancel_whole_list(state);
        state.message = Some(too_many(total as usize));
        return;
    }
    if !window.complete() {
        let asked = match state.whole_list.as_ref().map(|w| &w.source) {
            Some(WholeListSource::Window { page, window }) => {
                let (page, window) = (*page, *window);
                ask_more(state, page, window, effects);
                matches!(
                    state.history[page].windows[window].load,
                    Load::Loading { .. }
                )
            }
            _ => ask_detached(state, effects),
        };
        if asked {
            progress(state);
        } else {
            cancel_whole_list(state);
        }
        return;
    }
    // A sorted window plays from the row under the cursor, wherever the
    // rows that arrived put it (spec 0031).
    let sorted_start = window
        .sorted()
        .then(|| window.track_position(window.cursor));
    let tracks = window.tracks();
    let collected = window.kind == WindowKind::FavoriteTracks
        && matches!(
            state.whole_list.as_ref().map(|w| &w.source),
            Some(WholeListSource::Detached(_))
        );
    let Some(whole) = state.whole_list.take() else {
        return;
    };
    state.message = None;
    if let WholeListSource::Window { page, window } = whole.source {
        match whole.purpose {
            Purpose::Sort { sort } => {
                state.history[page].windows[window].set_sort(sort);
                return;
            }
            Purpose::SortLibrary { sort } => {
                let next = state.history[page]
                    .windows
                    .iter()
                    .position(|w| !w.complete());
                match next {
                    Some(next) => {
                        effects.extend(load_whole(state, page, next, Purpose::SortLibrary { sort }))
                    }
                    None => sort::apply_library(state, page, sort),
                }
                return;
            }
            _ => {}
        }
    }
    // Spec 0028: nothing to send for an empty *Collected Tracks*.
    if collected && tracks.is_empty() {
        state.message = Some("Collected Tracks is empty".to_owned());
        return;
    }
    match whole.purpose {
        Purpose::Queue { at } => {
            // The loaded tracks, not their IDs: the player need not resolve
            // each one again (spec 0028 Bugs).
            effects.push(Effect::Send(Command::AddToQueue { tracks, at }));
        }
        Purpose::Play { start } => {
            effects.extend(play(state, tracks, sorted_start.unwrap_or(start)));
        }
        Purpose::AddToPlaylist {
            uuid,
            title,
            check_duplicates,
        } => effects.extend(add_tracks(state, uuid, title, tracks, check_duplicates)),
        // Answered above: a sort's source is a page's window.
        Purpose::Sort { .. } | Purpose::SortLibrary { .. } => {}
    }
}

/// Asks for the next page of the detached whole-list window.
fn ask_detached(state: &mut State, effects: &mut Vec<Effect>) -> bool {
    let Some(WholeList {
        source: WholeListSource::Detached(window),
        ..
    }) = state.whole_list.as_ref()
    else {
        return false;
    };
    let more = LibraryRequest::More {
        list: window.list.clone(),
        offset: window.next_offset,
        limit: limit(state, &window.list),
    };
    let Some(id) = request(state, more, effects) else {
        return false;
    };
    if let Some(WholeList {
        source: WholeListSource::Detached(window),
        ..
    }) = state.whole_list.as_mut()
    {
        window.load = Load::Loading { id };
    }
    true
}

fn cancel_whole_list(state: &mut State) {
    if state.whole_list.take().is_some() {
        state.message = None;
    }
}

/// `Z`/`C-z`: the selected track, album or playlist at the end of the
/// queue (`Open`, the player expands it); nothing for an artist.
fn queue_selected(state: &mut State) -> Vec<Effect> {
    if matches!(selected(state), Some(Row::Collected(_))) {
        return load_collected(state, Purpose::Queue { at: InsertAt::End });
    }
    match selected(state).and_then(Row::item) {
        Some(item) => vec![Effect::Send(Command::Open {
            items: vec![item],
            at: Some(InsertAt::End),
        })],
        None => Vec::new(),
    }
}

/// `f` in *All tracks*: the role filter.
fn open_role_filter(state: &mut State) {
    let page = state.page();
    if page.load != Load::Idle {
        return;
    }
    if let Some(window) = page.focused().filter(|w| w.kind == WindowKind::AllTracks) {
        state.popup = Some(Popup::Roles {
            checked: window.roles,
            cursor: 0,
        });
    }
}

/// `g a`/`C-Space`: the actions popup for the selected row (the queue's
/// entry under the cursor on the queue page).
pub(super) fn actions_on_selected(state: &mut State) -> Vec<Effect> {
    if let Some((title, actions)) = selected_actions(state) {
        state.popup = Some(Popup::Actions {
            title,
            actions,
            cursor: 0,
        });
    }
    Vec::new()
}

/// The title and the entries of the actions popup on the selected row.
fn selected_actions(state: &State) -> Option<(String, Vec<MenuAction>)> {
    let page = state.page();
    if page.kind == PageKind::Queue {
        filter::queue_selected(state)
            .and_then(|id| state.queue().iter().find(|e| e.id == id))
            .map(|entry| {
                (
                    entry.track.title.clone(),
                    popup::entry_actions(&entry.track, entry.id, false),
                )
            })
    } else {
        selected(state).and_then(|row| {
            Some(match row {
                Row::Track(_) | Row::Credit(_) => {
                    let track = row.track().expect("a track row");
                    let own = page.own_playlist().and_then(|playlist| {
                        let window = page.focused()?;
                        if window.kind != WindowKind::PlaylistTracks {
                            return None;
                        }
                        let position = *window.positions.get(window.index(window.cursor)?)?;
                        Some((playlist, position, page.etag()))
                    });
                    (track.title.clone(), popup::track_actions(track, own))
                }
                Row::Album(album) => (album.title.clone(), popup::album_actions(album)),
                // A search playlist is never the user's own (spec 0007).
                Row::Playlist(playlist) if page.search.is_some() => {
                    let playlist = PlaylistSummary {
                        own: false,
                        ..playlist.clone()
                    };
                    (playlist.title.clone(), popup::playlist_actions(&playlist))
                }
                Row::Playlist(playlist) => {
                    (playlist.title.clone(), popup::playlist_actions(playlist))
                }
                Row::Artist(artist) => (artist.name.clone(), popup::artist_actions(artist)),
                Row::Mix(mix) => (mix.title.clone(), popup::mix_actions(mix)),
                // A link has no actions (spec 0024 AC10).
                Row::Link(_) => return None,
                Row::Collected(_) => (
                    super::page::COLLECTED_TRACKS.to_owned(),
                    popup::collected_actions(),
                ),
            })
        })
    }
}

/// `a`: the actions popup for the playing track.
pub(super) fn actions_on_playing(state: &mut State) -> Vec<Effect> {
    if let Some((title, actions)) = playing_actions(state) {
        state.popup = Some(Popup::Actions {
            title,
            actions,
            cursor: 0,
        });
    }
    Vec::new()
}

/// The title and the entries of the actions popup on the playing track.
fn playing_actions(state: &State) -> Option<(String, Vec<MenuAction>)> {
    let entry = state.current()?;
    Some((
        entry.track.title.clone(),
        popup::entry_actions(&entry.track, entry.id, true),
    ))
}

/// An `[[actions]]` binding (spec 0008): runs the entry of the actions
/// popup it names on its target, exactly as choosing it there would;
/// nothing where the popup would not list it.
pub(super) fn run_action(state: &mut State, binding: ActionBinding) -> Vec<Effect> {
    let actions = match binding.target {
        Target::SelectedItem => selected_actions(state),
        Target::PlayingTrack => playing_actions(state),
    };
    let chosen = actions.and_then(|(title, actions)| {
        actions
            .into_iter()
            .find(|action| names(binding.action, action))
            .map(|action| (title, action))
    });
    match chosen {
        Some((title, action)) => run(state, &title, action),
        None => Vec::new(),
    }
}

/// Whether `action` is a popup entry of kind `kind` (the first *Go to
/// artist* is the one `GoToArtist` runs, as it comes first).
fn names(kind: ActionKind, action: &MenuAction) -> bool {
    matches!(
        (kind, action),
        (ActionKind::GoToAlbum, MenuAction::GoToAlbum(_))
            | (ActionKind::GoToArtist, MenuAction::GoToArtist(_))
            | (ActionKind::GoToRadio, MenuAction::GoToRadio(_))
            | (ActionKind::AddToQueue, MenuAction::AddToQueue(_))
            | (
                ActionKind::AddToQueue,
                MenuAction::QueueCollected(InsertAt::End)
            )
            | (ActionKind::PlayNext, MenuAction::PlayNext(_))
            | (
                ActionKind::PlayNext,
                MenuAction::QueueCollected(InsertAt::Next)
            )
            | (ActionKind::AddToLiked, MenuAction::AddFavorite(..))
            | (ActionKind::DeleteFromLiked, MenuAction::RemoveFavorite(..))
            | (ActionKind::AddToPlaylist, MenuAction::AddToPlaylist(_))
            | (
                ActionKind::DeleteFromPlaylist,
                MenuAction::RemoveFromPlaylist { .. }
            )
            | (ActionKind::RemoveFromQueue, MenuAction::RemoveFromQueue(_))
            | (
                ActionKind::DeletePlaylist,
                MenuAction::DeletePlaylist { .. }
            )
            | (ActionKind::CopyLink, MenuAction::CopyLink(_))
    )
}

/// The popup's fixed keys (spec 0008 decision 6): the name prompt takes
/// every key, a question its `y`/`n`, the role filter its `Space`. `None`:
/// the key goes to the keymap.
pub(super) fn popup_fixed_key(state: &mut State, key: Key) -> Option<Vec<Effect>> {
    match (state.popup.as_mut()?, key) {
        (Popup::NewPlaylist { .. }, _) => Some(name_key(state, key)),
        (Popup::EditPlaylist { .. }, _) => Some(edit_key(state, key)),
        // Spec 0034: the question of `u` without a selection is `a/s/n`.
        (
            Popup::Confirm {
                on_yes: Confirmed::AddNew(_),
                ..
            },
            Key::Char(c @ ('a' | 's')),
        ) => match state.popup.take() {
            Some(Popup::Confirm {
                on_yes: Confirmed::AddNew(add),
                ..
            }) => Some(match c {
                'a' => tracking::add_new(state, add, true),
                _ => tracking::skip_new(state, add),
            }),
            _ => Some(Vec::new()),
        },
        (
            Popup::Confirm {
                on_yes: Confirmed::AddNew(_),
                ..
            },
            Key::Char('y'),
        ) => Some(Vec::new()),
        (Popup::Confirm { .. }, Key::Char('y')) => match state.popup.take() {
            Some(Popup::Confirm { on_yes, .. }) => Some(confirmed(state, on_yes)),
            _ => Some(Vec::new()),
        },
        (Popup::Confirm { on_yes, .. }, Key::Char('n')) => {
            if matches!(on_yes, Confirmed::AddToPlaylist { .. }) {
                state.selection_add = None;
            }
            state.popup = None;
            Some(Vec::new())
        }
        // Spec 0020: `p`, `N` and `a` run their action of the selection
        // popup.
        (Popup::SelectionActions { actions, .. }, Key::Char(c))
            if actions.iter().any(|a| a.key() == Some(c)) =>
        {
            let Some(Popup::SelectionActions {
                actions, origin, ..
            }) = state.popup.take()
            else {
                return Some(Vec::new());
            };
            let action = actions.into_iter().find(|a| a.key() == Some(c))?;
            Some(select::run(state, origin, action))
        }
        (Popup::TrackedArtists(picker), key) if picker.typing || key == Key::Char(' ') => {
            Some(tracking::picker_key(state, key))
        }
        (Popup::Update(picker), key) if picker.typing || key == Key::Char(' ') => {
            Some(tracking::update_key(state, key))
        }
        (Popup::Roles { checked, cursor }, Key::Char(' ')) => {
            checked[*cursor] = !checked[*cursor];
            Some(Vec::new())
        }
        // Spec 0014: `q` closes the devices popup, `r` reads the list again.
        (Popup::Devices { .. }, Key::Char('q')) => {
            state.popup = None;
            Some(Vec::new())
        }
        (Popup::Devices { .. }, Key::Char('r')) => Some(open_devices(state)),
        // Spec 0017: `q` goes back to the theme in use, as `Esc` does.
        (Popup::Themes { .. }, Key::Char('q')) => {
            super::theme::cancel(state);
            Some(Vec::new())
        }
        _ => None,
    }
}

/// A key that edits a prompt's `text`.
fn edit_text(text: &mut String, key: Key) {
    match key {
        Key::Char(c) => text.push(c),
        Key::Backspace => {
            text.pop();
        }
        _ => {}
    }
}

/// A key in the new-playlist prompts: `Enter` goes from the name to the
/// description (a blank name closes the prompt), then creates the playlist;
/// `Esc` closes them.
fn name_key(state: &mut State, key: Key) -> Vec<Effect> {
    let Some(Popup::NewPlaylist {
        tracks,
        mut name,
        mut description,
    }) = state.popup.take()
    else {
        return Vec::new();
    };
    match (key, &description) {
        (Key::Esc, _) => state.selection_add = None,
        (Key::Enter, None) => {
            if !name.trim().is_empty() {
                state.popup = Some(Popup::NewPlaylist {
                    tracks,
                    name,
                    description: Some(String::new()),
                });
            }
        }
        (Key::Enter, Some(text)) => {
            let title = name.trim().to_owned();
            let mut description = text.trim().to_owned();
            // *Track in playlist…*: a block tracking the artist ends it.
            if let Some(TrackSource::Tracking(artist)) = &tracks {
                match tracking::new_description(&description, artist) {
                    Ok(block) => description = block,
                    Err(_) => {
                        state.message =
                            Some(format!("The description of {title} would be too long"));
                        return Vec::new();
                    }
                }
            }
            return write(
                state,
                LibraryRequest::CreatePlaylist {
                    title: title.clone(),
                    description,
                },
                Write::Create { title, tracks },
            );
        }
        _ => {
            edit_text(description.as_mut().unwrap_or(&mut name), key);
            state.popup = Some(Popup::NewPlaylist {
                tracks,
                name,
                description,
            });
        }
    }
    Vec::new()
}

/// A key in the prompt of *Rename…* or *Edit description…*: `Enter` saves
/// what changed (a blank name is refused: Tidal ignores an empty one and
/// stores spaces, spec 0022), `Esc` closes it.
fn edit_key(state: &mut State, key: Key) -> Vec<Effect> {
    let Some(Popup::EditPlaylist {
        uuid,
        title,
        field,
        original,
        mut text,
        block,
    }) = state.popup.take()
    else {
        return Vec::new();
    };
    match key {
        Key::Esc => Vec::new(),
        Key::Enter => {
            let new = text.trim().to_owned();
            if new == original.trim() || (field == PlaylistField::Title && new.is_empty()) {
                return Vec::new();
            }
            // A tracking playlist keeps its block after the text (spec 0032).
            let new = match (block.as_ref(), field) {
                (Some(kept), PlaylistField::Description) => {
                    match crate::tracking::render(&new, kept) {
                        Ok(description) => description,
                        Err(_) => {
                            state.message =
                                Some(format!("The description of {title} would be too long"));
                            state.popup = Some(Popup::EditPlaylist {
                                uuid,
                                title,
                                field,
                                original,
                                text,
                                block,
                            });
                            return Vec::new();
                        }
                    }
                }
                _ => new,
            };
            let (request, done) = match field {
                PlaylistField::Title => (
                    LibraryRequest::EditPlaylist {
                        uuid: uuid.clone(),
                        title: Some(new.clone()),
                        description: None,
                    },
                    format!("Renamed {new}"),
                ),
                PlaylistField::Description => (
                    LibraryRequest::EditPlaylist {
                        uuid: uuid.clone(),
                        title: None,
                        description: Some(new),
                    },
                    format!("Saved the description of {title}"),
                ),
            };
            write(state, request, Write::Edit { uuid, done })
        }
        _ => {
            edit_text(&mut text, key);
            state.popup = Some(Popup::EditPlaylist {
                uuid,
                title,
                field,
                original,
                text,
                block,
            });
            Vec::new()
        }
    }
}

/// `N` on the library page (spec 0022).
pub(super) fn create_playlist(state: &mut State) {
    if state.page().kind == PageKind::Library {
        state.popup = Some(Popup::NewPlaylist {
            tracks: None,
            name: String::new(),
            description: None,
        });
    }
}

/// `C-j`/`C-k` (spec 0022): the row under the cursor swaps with its
/// neighbour at once; the request goes now, or when the one on its way is
/// answered ([`moved`]).
pub(super) fn move_item(state: &mut State, down: bool) -> Vec<Effect> {
    let index = top(state);
    let page = &state.history[index];
    let focus = page.focus;
    let window = page
        .windows
        .get(focus)
        .filter(|w| w.kind == WindowKind::PlaylistTracks);
    let (Some(_), Some(window), Load::Idle, true) = (
        page.own_playlist(),
        window,
        &page.load,
        page.windows_focused(),
    ) else {
        return Vec::new();
    };
    if window.filter.active() {
        state.message = Some("Clear the filter to move tracks".into());
        return Vec::new();
    }
    // Spec 0031: neighbours on screen are not neighbours in the playlist.
    if window.sorted() {
        state.message = Some(CLEAR_SORT_TO_MOVE.into());
        return Vec::new();
    }
    if window.selection.motion() {
        state.message = Some("Leave motion mode to move tracks".into());
        return Vec::new();
    }
    let Some(row) = window.index(window.cursor) else {
        return Vec::new();
    };
    let from = window.positions[row];
    if let Some(moving) = &state.moving
        && (moving.page != index || moving.screen != from)
    {
        return Vec::new();
    }
    if state.moving.is_none() && !connected(state) {
        return Vec::new();
    }
    let neighbour = if down { row + 1 } else { row.wrapping_sub(1) };
    if neighbour >= window.rows.len() {
        let mut effects = Vec::new();
        if down {
            near_end(state, index, focus, &mut effects);
        }
        return effects;
    }
    let etag = page.etag().unwrap_or_default().to_owned();
    let PageKind::Playlist(uuid) = page.kind.clone() else {
        return Vec::new();
    };

    let window = &mut state.history[index].windows[focus];
    window.move_row(row, neighbour);
    window.selection.swap(row, neighbour);
    window.cursor = neighbour;
    let to = window.positions[neighbour];
    let mut effects = Vec::new();
    if let Some(moving) = &mut state.moving {
        moving.screen = to;
    } else {
        state.moving = Some(Moving {
            page: index,
            screen: to,
        });
        effects = send_move(state, uuid, from, to, etag);
    }
    near_end(state, index, focus, &mut effects);
    effects
}

/// Sends a move; with no connection there is nothing on its way.
fn send_move(state: &mut State, uuid: String, from: u32, to: u32, etag: String) -> Vec<Effect> {
    let request = LibraryRequest::MovePlaylistItem {
        uuid: uuid.clone(),
        from,
        to,
        etag,
    };
    let (effects, id) = write_id(state, request, Write::Move { uuid, to });
    if id.is_none() {
        state.moving = None;
    }
    effects
}

/// A move's answer: the page keeps the new ETag and what was pressed since
/// goes in one request; a failure drops that and shows Tidal's order.
fn moved(
    state: &mut State,
    uuid: String,
    to: u32,
    result: Result<LibraryResponse, String>,
    effects: &mut Vec<Effect>,
) {
    let Some(moving) = state.moving.take() else {
        return;
    };
    let etag = match result {
        Ok(LibraryResponse::Moved { etag: Some(etag) }) => etag,
        other => {
            if let Err(message) = other {
                state.message = Some(message);
            }
            refetch(
                state,
                |k| matches!(k, PageKind::Playlist(u) if *u == uuid),
                effects,
            );
            return;
        }
    };
    if let Some(page) = state.history.get_mut(moving.page)
        && page.kind == PageKind::Playlist(uuid.clone())
        && let Some(Header::Playlist { etag: held, .. }) = &mut page.header
    {
        *held = Some(etag.clone());
    }
    if moving.screen != to {
        let screen = moving.screen;
        state.moving = Some(moving);
        effects.extend(send_move(state, uuid, to, screen, etag));
    }
}

/// A command while a popup is open: only the popup's act (the list
/// commands, `ChooseSelected`, `ClosePopup`); any other leaves it as it is.
pub(super) fn popup_command(state: &mut State, command: UiCommand) -> Vec<Effect> {
    if matches!(state.popup, Some(Popup::Themes { .. })) {
        return super::theme::popup_command(state, command);
    }
    let Some(popup) = state.popup.take() else {
        return Vec::new();
    };
    let height = state.list_height;
    let close = command == UiCommand::ClosePopup;
    let choose = command == UiCommand::ChooseSelected;
    match popup {
        _ if close => {
            // A cancelled *Add to playlist…* of the selection keeps it.
            if matches!(
                popup,
                Popup::AddToPlaylist { .. }
                    | Popup::Confirm {
                        on_yes: Confirmed::AddToPlaylist { .. },
                        ..
                    }
            ) {
                state.selection_add = None;
            }
        }
        Popup::SelectionActions {
            title,
            actions,
            cursor,
            origin,
        } => {
            if choose {
                if let Some(action) = actions.get(cursor).cloned() {
                    return select::run(state, origin, action);
                }
            } else {
                state.popup = Some(Popup::SelectionActions {
                    cursor: step(command, cursor, actions.len(), height),
                    title,
                    actions,
                    origin,
                });
            }
        }
        // Spec 0020: the list moves scroll a question's target list.
        Popup::Confirm {
            question,
            on_yes,
            scroll,
        } => {
            let lines = popup::target_lines(&on_yes).len();
            let scroll = if lines > 0 && command.is_list_move() {
                step(command, scroll, lines, height)
            } else {
                scroll
            };
            state.popup = Some(Popup::Confirm {
                question,
                on_yes,
                scroll,
            });
        }
        Popup::Actions {
            title,
            actions,
            cursor,
        } => {
            if choose {
                if let Some(action) = actions.get(cursor).cloned() {
                    return run(state, &title, action);
                }
            } else {
                state.popup = Some(Popup::Actions {
                    cursor: step(command, cursor, actions.len(), height),
                    title,
                    actions,
                });
            }
        }
        Popup::AddToPlaylist {
            tracks,
            playlists,
            cursor,
        } => {
            let own: Vec<PlaylistSummary> = popup::own(&playlists).into_iter().cloned().collect();
            if choose && cursor == 0 {
                // *Track in playlist…* names the new playlist after the
                // artist (spec 0032).
                let name = match &tracks {
                    TrackSource::Tracking(artist) => artist.name.clone(),
                    _ => String::new(),
                };
                state.popup = Some(Popup::NewPlaylist {
                    tracks: Some(tracks),
                    name,
                    description: None,
                });
            } else if choose {
                if let Some(playlist) = own.get(cursor - 1) {
                    if let TrackSource::Tracking(artist) = tracks {
                        let playlist = tracking::TrackedPlaylist {
                            uuid: playlist.uuid.clone(),
                            title: playlist.title.clone(),
                            description: playlist.description.clone().unwrap_or_default(),
                        };
                        return tracking::track_in(state, artist, playlist);
                    }
                    let (uuid, title) = (playlist.uuid.clone(), playlist.title.clone());
                    return add_source(state, tracks, uuid, title, true);
                }
            } else {
                state.popup = Some(Popup::AddToPlaylist {
                    cursor: step(command, cursor, own.len() + 1, height),
                    tracks,
                    playlists,
                });
            }
        }
        Popup::Devices { list, cursor } => {
            let selected = state.player.as_ref().map(|p| p.device.as_str());
            let rows = device_rows(&list, selected);
            if choose && let Some(row) = rows.get(cursor) {
                // The selected device: just closed.
                return if row.selected {
                    Vec::new()
                } else {
                    vec![Effect::Send(Command::SetDevice(row.name.clone()))]
                };
            }
            state.popup = Some(Popup::Devices {
                cursor: if rows.is_empty() {
                    0
                } else {
                    step(command, cursor, rows.len(), height)
                },
                list,
            });
        }
        Popup::Roles { checked, cursor } => {
            if choose {
                return apply_roles(state, checked);
            }
            state.popup = Some(Popup::Roles {
                cursor: step(command, cursor, checked.len(), height),
                checked,
            });
        }
        // Their keys are fixed: only `ClosePopup` acts on them; the Themes
        // popup's commands are its own (above).
        Popup::TrackedArtists(picker) => return tracking::popup_command(state, picker, command),
        Popup::Update(picker) => return tracking::update_command(state, picker, command),
        popup @ (Popup::NewPlaylist { .. } | Popup::EditPlaylist { .. } | Popup::Themes { .. }) => {
            state.popup = Some(popup);
        }
    }
    Vec::new()
}

/// Opens the devices popup (spec 0014), or reads its list again: asks the
/// player for its devices; while not connected the popup says why.
pub(super) fn open_devices(state: &mut State) -> Vec<Effect> {
    let mut effects = Vec::new();
    let list = if connected(state) {
        let id = state.next_request;
        state.next_request += 1;
        effects.push(Effect::Devices { id });
        DeviceList::Loading { id }
    } else {
        DeviceList::Failed(connection_message(state))
    };
    state.popup = Some(Popup::Devices { list, cursor: 0 });
    effects
}

/// The player's answer to the devices popup's request `id`: the list with
/// the cursor on the selected device, or why not; dropped when the popup
/// is closed or asked again since.
pub(super) fn devices_reply(state: &mut State, id: u64, result: Result<Vec<DeviceEntry>, String>) {
    let selected = state.player.as_ref().map(|p| p.device.clone());
    let Some(Popup::Devices { list, cursor }) = state.popup.as_mut() else {
        return;
    };
    if *list != (DeviceList::Loading { id }) {
        return;
    }
    *list = match result {
        Ok(devices) => DeviceList::Loaded(devices),
        Err(message) => DeviceList::Failed(message),
    };
    *cursor = device_rows(list, selected.as_deref())
        .iter()
        .position(|row| row.selected)
        .unwrap_or(0);
}

/// The role filter applied to *All tracks*: the cursor stays among the
/// shown rows, which may need the next page.
fn apply_roles(state: &mut State, checked: [bool; 4]) -> Vec<Effect> {
    let index = top(state);
    let page = &mut state.history[index];
    let focus = page.focus;
    let Some(window) = page
        .windows
        .get_mut(focus)
        .filter(|w| w.kind == WindowKind::AllTracks)
    else {
        return Vec::new();
    };
    window.set_roles(checked);
    let mut effects = Vec::new();
    near_end(state, index, focus, &mut effects);
    effects
}

/// Runs one action of the actions popup (closed by the caller) on the row
/// titled `title`.
fn run(state: &mut State, title: &str, action: MenuAction) -> Vec<Effect> {
    let queue = |item, at| {
        vec![Effect::Send(Command::Open {
            items: vec![item],
            at: Some(at),
        })]
    };
    match action {
        MenuAction::Open(kind) => open(state, kind),
        MenuAction::GoToAlbum(id) => open(state, PageKind::Album(id)),
        MenuAction::GoToArtist(artist) => open(state, PageKind::Artist(artist.id)),
        MenuAction::GoToRadio(kind) => open(state, kind),
        MenuAction::AddToQueue(item) => queue(item, InsertAt::End),
        MenuAction::PlayNext(item) => queue(item, InsertAt::Next),
        MenuAction::QueueCollected(at) => load_collected(state, Purpose::Queue { at }),
        MenuAction::AddFavorite(kind, id) => write(
            state,
            LibraryRequest::AddFavorite(kind, id),
            Write::Favorite { add: true, kind },
        ),
        MenuAction::RemoveFavorite(kind, id) => ask_removal(
            state,
            Removal {
                from: RemoveFrom::Favorites(kind),
                items: vec![Removed {
                    title: title.to_owned(),
                    target: RemovedTarget::Favorite(id),
                }],
            },
        ),
        MenuAction::AddToPlaylist(tracks) => {
            state.selection_add = None;
            open_picker(state, tracks)
        }
        MenuAction::RemoveFromPlaylist {
            uuid,
            title: playlist,
            index,
            etag,
        } => ask_removal(
            state,
            Removal {
                from: RemoveFrom::Playlist {
                    uuid,
                    title: playlist,
                    etag,
                },
                items: vec![Removed {
                    title: title.to_owned(),
                    target: RemovedTarget::Position(index),
                }],
            },
        ),
        MenuAction::RemoveFromQueue(entry) => ask_removal(
            state,
            Removal {
                from: RemoveFrom::Queue,
                items: vec![Removed {
                    title: title.to_owned(),
                    target: RemovedTarget::Entry(entry),
                }],
            },
        ),
        MenuAction::RenamePlaylist { uuid, title } => {
            state.popup = Some(Popup::EditPlaylist {
                uuid,
                original: title.clone(),
                text: title.clone(),
                title,
                field: PlaylistField::Title,
                block: None,
            });
            Vec::new()
        }
        MenuAction::EditDescription {
            uuid,
            title,
            description,
        } => {
            // The prompt is one line, and holds the user's text only: a
            // tracking playlist's block stays as it was (spec 0032).
            let (user, block) = crate::tracking::parse(&description);
            let text = user.lines().collect::<Vec<_>>().join(" ");
            state.popup = Some(Popup::EditPlaylist {
                uuid,
                title,
                field: PlaylistField::Description,
                original: text.clone(),
                text,
                block,
            });
            Vec::new()
        }
        MenuAction::SetPublic {
            uuid,
            title,
            public,
        } => {
            let done = format!(
                "{title} is now {}",
                if public { "public" } else { "private" }
            );
            write(
                state,
                LibraryRequest::SetPlaylistPublic {
                    uuid: uuid.clone(),
                    public,
                },
                Write::Edit { uuid, done },
            )
        }
        MenuAction::CopyLink(link) => vec![Effect::Copy(link.url())],
        MenuAction::DeletePlaylist { uuid, title } => {
            state.popup = Some(Popup::Confirm {
                question: format!("Delete {title}? (y/n)"),
                on_yes: Confirmed::DeletePlaylist { uuid, title },
                scroll: 0,
            });
            Vec::new()
        }
        tracked @ (MenuAction::TrackArtists(_)
        | MenuAction::UpdateContents(_)
        | MenuAction::UpdateFromStart(_)
        | MenuAction::EditTracked(_)
        | MenuAction::StopTracking(_)
        | MenuAction::TrackInPlaylist(_)) => tracking::run(state, tracked).unwrap_or_default(),
    }
}

/// Opens *Add to playlist…*'s picker for `tracks`, asking for the user's
/// playlists.
pub(super) fn open_picker(state: &mut State, tracks: TrackSource) -> Vec<Effect> {
    let mut playlists = Window::new(WindowKind::Playlists, ListRef::Playlists);
    let more = LibraryRequest::More {
        list: ListRef::Playlists,
        offset: 0,
        limit: limit(state, &ListRef::Playlists),
    };
    let mut effects = Vec::new();
    playlists.load = match request(state, more, &mut effects) {
        Some(id) => Load::Loading { id },
        None => Load::Failed(connection_message(state)),
    };
    state.popup = Some(Popup::AddToPlaylist {
        tracks,
        playlists: Box::new(playlists),
        cursor: 0,
    });
    effects
}

/// Opens the question for `removal`, or removes at once with
/// `confirm_removals` off (spec 0019). The one way the popup, the
/// `[[actions]]` bindings and the queue's key remove.
pub(super) fn ask_removal(state: &mut State, removal: Removal) -> Vec<Effect> {
    if !state.confirm_removals {
        return remove(state, removal);
    }
    state.popup = Some(Popup::Confirm {
        question: popup::question(&removal),
        on_yes: Confirmed::Remove(removal),
        scroll: 0,
    });
    Vec::new()
}

/// What `y` to a removal question does: today's request or command.
fn remove(state: &mut State, removal: Removal) -> Vec<Effect> {
    let Removal { from, items } = removal;
    match from {
        RemoveFrom::Favorites(kind) => items
            .into_iter()
            .filter_map(|item| match item.target {
                RemovedTarget::Favorite(id) => Some(write(
                    state,
                    LibraryRequest::RemoveFavorite(kind, id),
                    Write::Favorite { add: false, kind },
                )),
                _ => None,
            })
            .flatten()
            .collect(),
        RemoveFrom::Queue => items
            .into_iter()
            .filter_map(|item| match item.target {
                RemovedTarget::Entry(entry) => Some(Effect::Send(Command::RemoveFromQueue(entry))),
                _ => None,
            })
            .collect(),
        RemoveFrom::OwnPlaylists => Vec::new(),
        RemoveFrom::Playlist { uuid, title, etag } => match items.as_slice() {
            [item] => match item.target {
                RemovedTarget::Position(index) => write(
                    state,
                    LibraryRequest::RemoveFromPlaylist {
                        uuid: uuid.clone(),
                        indices: vec![index],
                        etag: etag.unwrap_or_default(),
                    },
                    Write::RemoveFromPlaylist { uuid, title },
                ),
                _ => Vec::new(),
            },
            // Several positions shift after each removal, so they are not
            // one request each: how they go is multi-select's to specify
            // (#71). Nothing asks about several yet.
            _ => Vec::new(),
        },
    }
}

/// Sends a library write and remembers it for its reply.
pub(super) fn write(state: &mut State, request_: LibraryRequest, write: Write) -> Vec<Effect> {
    write_id(state, request_, write).0
}

/// [`write`], with the request's ID (`None`: not sent, disconnected).
pub(super) fn write_id(
    state: &mut State,
    request_: LibraryRequest,
    write: Write,
) -> (Vec<Effect>, Option<u64>) {
    let mut effects = Vec::new();
    let id = request(state, request_, &mut effects);
    if let Some(id) = id {
        state.writes.push((id, write));
    }
    (effects, id)
}

/// `y` to a question.
fn confirmed(state: &mut State, on_yes: Confirmed) -> Vec<Effect> {
    match on_yes {
        Confirmed::AddToPlaylist {
            uuid,
            title,
            tracks,
        } => send_add(state, uuid, title, tracks, true),
        Confirmed::DeletePlaylist { uuid, title } => write(
            state,
            LibraryRequest::DeletePlaylist { uuid: uuid.clone() },
            Write::DeletePlaylist { uuid, title },
        ),
        Confirmed::Remove(removal) => remove(state, removal),
        Confirmed::RemoveSelection(removal) => select::remove(state, removal),
        Confirmed::StopTracking {
            uuid,
            title,
            user_text,
        } => tracking::stopped(state, uuid, title, user_text),
        Confirmed::AddNew(add) => tracking::add_new(state, add, true),
        Confirmed::AddNewAgain(add) => tracking::add_new(state, add, false),
    }
}

/// Adds `source`'s tracks to playlist `uuid`: an album's are fetched
/// whole first.
fn add_source(
    state: &mut State,
    source: TrackSource,
    uuid: String,
    title: String,
    check_duplicates: bool,
) -> Vec<Effect> {
    match source {
        TrackSource::Tracks(tracks) => add_tracks(state, uuid, title, tracks, check_duplicates),
        TrackSource::Album(id) => load_detached(
            state,
            Window::new(WindowKind::AlbumTracks, ListRef::AlbumTracks(id)),
            Purpose::AddToPlaylist {
                uuid,
                title,
                check_duplicates,
            },
        ),
        TrackSource::Collected => load_collected(
            state,
            Purpose::AddToPlaylist {
                uuid,
                title,
                check_duplicates,
            },
        ),
        // Tracking adds no track (spec 0032): the picker's choice is
        // [`tracking::track_in`]'s.
        TrackSource::Tracking(_) => Vec::new(),
    }
}

/// Loads every favorite track (the pinned row's list, spec 0028) and then
/// does `purpose` with them.
fn load_collected(state: &mut State, purpose: Purpose) -> Vec<Effect> {
    load_detached(
        state,
        Window::new(WindowKind::FavoriteTracks, ListRef::FavoriteTracks),
        purpose,
    )
}

/// Starts a whole-list load of `window`, a list no page shows.
fn load_detached(state: &mut State, window: Window, purpose: Purpose) -> Vec<Effect> {
    if !connected(state) {
        return Vec::new();
    }
    state.whole_list = Some(WholeList {
        source: WholeListSource::Detached(Box::new(window)),
        purpose,
    });
    let mut effects = Vec::new();
    if ask_detached(state, &mut effects) {
        progress(state);
    } else {
        cancel_whole_list(state);
    }
    effects
}

/// Adds `tracks`, asking first when one is in a loaded copy of the
/// playlist (`check_duplicates`).
fn add_tracks(
    state: &mut State,
    uuid: String,
    title: String,
    tracks: Vec<Track>,
    check_duplicates: bool,
) -> Vec<Effect> {
    if check_duplicates && in_loaded_copy(state, &uuid, &tracks) {
        state.popup = Some(Popup::Confirm {
            question: format!("Already in {title}: add again? (y/n)"),
            on_yes: Confirmed::AddToPlaylist {
                uuid,
                title,
                tracks,
            },
            scroll: 0,
        });
        return Vec::new();
    }
    send_add(state, uuid, title, tracks, false)
}

/// Whether one of `tracks` is in a loaded copy of playlist `uuid`.
pub(super) fn in_loaded_copy(state: &State, uuid: &str, tracks: &[Track]) -> bool {
    state
        .history
        .iter()
        .filter(|page| matches!(&page.kind, PageKind::Playlist(u) if u == uuid))
        .flat_map(|page| &page.windows)
        .any(|window| match &window.rows {
            Rows::Tracks(rows) => rows.iter().any(|r| tracks.iter().any(|t| t.id == r.id)),
            _ => false,
        })
}

fn send_add(
    state: &mut State,
    uuid: String,
    title: String,
    tracks: Vec<Track>,
    allow_duplicates: bool,
) -> Vec<Effect> {
    if tracks.is_empty() {
        return Vec::new();
    }
    let count = tracks.len();
    let (effects, id) = write_id(
        state,
        LibraryRequest::AddToPlaylist {
            uuid: uuid.clone(),
            tracks: tracks.iter().map(|t| t.id).collect(),
            allow_duplicates,
        },
        Write::AddToPlaylist { uuid, title, count },
    );
    // Spec 0020: from the selection, it clears once added.
    select::adding(state, id);
    effects
}

/// A command during a whole-list load: `ClosePopup` (`Esc`) cancels it;
/// `Quit` quits; nothing else acts until it ends.
pub(super) fn whole_list_command(state: &mut State, command: UiCommand) -> Vec<Effect> {
    match command {
        UiCommand::ClosePopup => {
            cancel_whole_list(state);
            Vec::new()
        }
        UiCommand::Quit => vec![Effect::Quit],
        _ => Vec::new(),
    }
}

/// How a page's fetch failure reads in the page.
fn page_error(kind: &PageKind, message: String) -> String {
    match kind {
        PageKind::Library => format!("Could not load the library: {message}"),
        PageKind::FavoriteTracks => format!("Could not load Collected Tracks: {message}"),
        PageKind::Search(_) => format!("Could not search: {message}"),
        PageKind::Mixes => format!("Could not load the mixes: {message}"),
        PageKind::Lyrics => format!("Could not load the lyrics: {message}"),
        _ => message,
    }
}

/// The player's answer to request `id`: applied to the page, window or
/// write that asked; dropped when nothing waits for it.
pub(super) fn reply(
    state: &mut State,
    id: u64,
    mut result: Result<LibraryResponse, String>,
) -> Vec<Effect> {
    let mut effects = Vec::new();
    let waiting = Load::Loading { id };
    // A page.
    if let Some(index) = state.history.iter().position(|p| p.load == waiting) {
        let page = &state.history[index];
        let page_size = if page.search.is_some() {
            state.search_page_size
        } else {
            state.page_size
        };
        match result {
            Ok(LibraryResponse::Page(mut data)) => {
                if let PageData::Browse { sections, .. } = &mut data {
                    hide_links(sections, &state.hide_browse_pages);
                }
                let page = &mut state.history[index];
                page.apply(data, page_size);
                first_shown(state, index, &mut effects);
                for window in 0..state.history[index].windows.len() {
                    load_sorted(state, index, window, &mut effects);
                }
            }
            Ok(other) => {
                state.history[index].load = Load::Failed(format!("Unexpected answer: {other:?}"));
            }
            Err(message) => {
                let page = &mut state.history[index];
                page.load = Load::Failed(page_error(&page.kind, message));
            }
        }
        return effects;
    }
    // A window of a page.
    let found = state.history.iter().enumerate().find_map(|(p, page)| {
        let w = page.windows.iter().position(|w| w.load == waiting)?;
        Some((p, w))
    });
    if let Some((p, w)) = found {
        let limit = limit(state, &state.history[p].windows[w].list);
        let ours = matches!(
            state.whole_list.as_ref().map(|w| &w.source),
            Some(WholeListSource::Window { page, window }) if (*page, *window) == (p, w)
        );
        if let Ok(LibraryResponse::Items(ListItems::Links(page))) = &mut result {
            hide_in_page(page, &state.hide_browse_pages);
        }
        let window = &mut state.history[p].windows[w];
        // A section's `viewAll` replaces its preview, whatever the kinds
        // (spec 0024 AC7); failing, it leaves the preview and says so.
        if matches!(window.list, ListRef::BrowseViewAll(_)) && window.view_all == ViewAll::Waiting {
            match result {
                Ok(LibraryResponse::Items(items)) => window.replace(items),
                Ok(_) | Err(_) => {
                    window.load = Load::Idle;
                    window.view_all = ViewAll::Done;
                    state.message =
                        Some(result.err().unwrap_or_else(|| "Unexpected answer".into()));
                }
            }
            return effects;
        }
        match result {
            Ok(LibraryResponse::Items(items)) => {
                window.append(items, limit);
                if ours {
                    continue_whole_list(state, &mut effects);
                } else {
                    load_sorted(state, p, w, &mut effects);
                    filter::arrived(state, p, w, &mut effects);
                }
            }
            Ok(_) | Err(_) => {
                let message = result.err().unwrap_or_else(|| "Unexpected answer".into());
                window.load = Load::Failed(message.clone());
                if ours {
                    cancel_whole_list(state);
                    state.message = Some(message);
                }
            }
        }
        return effects;
    }
    // The playlists of *Add to playlist…*: loaded to their end.
    if let Some(Popup::AddToPlaylist { playlists, .. }) = state.popup.as_mut()
        && playlists.load == waiting
    {
        match result {
            Ok(LibraryResponse::Items(items)) => {
                playlists.append(items, largest_page(&ListRef::Playlists));
                if !playlists.complete() {
                    let more = LibraryRequest::More {
                        list: ListRef::Playlists,
                        offset: playlists.next_offset,
                        limit: largest_page(&ListRef::Playlists),
                    };
                    let mut asked = Vec::new();
                    if let Some(id) = request(state, more, &mut asked)
                        && let Some(Popup::AddToPlaylist { playlists, .. }) = state.popup.as_mut()
                    {
                        playlists.load = Load::Loading { id };
                    }
                    effects.extend(asked);
                }
            }
            Ok(_) => playlists.load = Load::Failed("Unexpected answer".into()),
            Err(message) => playlists.load = Load::Failed(message),
        }
        return effects;
    }
    // The favorite artists of the *Tracked artists* popup (spec 0032).
    if tracking::waits_favorites(state, id) {
        return tracking::favorites_reply(state, result);
    }
    // An update's answer, or the header a confirm reads again.
    if tracking::waits(state, id) {
        return tracking::reply(state, id, result);
    }
    // The detached list of a whole-list load.
    if let Some(WholeList {
        source: WholeListSource::Detached(window),
        ..
    }) = state.whole_list.as_mut()
        && window.load == waiting
    {
        match result {
            Ok(LibraryResponse::Items(items)) => {
                let limit = state.page_size.clamp(1, largest_page(&window.list));
                window.append(items, limit);
                continue_whole_list(state, &mut effects);
            }
            Ok(_) | Err(_) => {
                cancel_whole_list(state);
                state.message = Some(result.err().unwrap_or_else(|| "Unexpected answer".into()));
            }
        }
        return effects;
    }
    // A write.
    if let Some(index) = state.writes.iter().position(|(w, _)| *w == id) {
        let (_, write) = state.writes.remove(index);
        let before = state.message.clone();
        let error = result.as_ref().err().cloned();
        written(state, write, result, &mut effects);
        select::answered(state, id, error, before);
    }
    effects
}

/// A write's answer: its message, and the pages showing the changed list
/// fetched again.
fn written(
    state: &mut State,
    write: Write,
    result: Result<LibraryResponse, String>,
    effects: &mut Vec<Effect>,
) {
    if let Write::Move { uuid, to } = write {
        moved(state, uuid, to, result, effects);
        return;
    }
    if let Write::Tracking(write) = write {
        tracking::written(state, write, result, effects);
        return;
    }
    let response = match result {
        Ok(response) => response,
        Err(message) => {
            if matches!(write, Write::Create { .. }) {
                state.selection_add = None;
            }
            if let Write::RemoveFromPlaylist { uuid, .. } = &write
                && message == PLAYLIST_CHANGED
            {
                refetch(
                    state,
                    |k| matches!(k, PageKind::Playlist(u) if u == uuid),
                    effects,
                );
            }
            state.message = Some(message);
            return;
        }
    };
    let is_playlist =
        |uuid: String| move |k: &PageKind| matches!(k, PageKind::Playlist(u) if *u == uuid);
    match write {
        Write::Favorite { add, kind } => {
            let to = popup::collection(kind);
            state.message = Some(if add {
                format!("Added to {to}")
            } else {
                format!("Removed from {to}")
            });
            if kind == FavoriteKind::Track {
                refetch(state, |k| *k == PageKind::FavoriteTracks, effects);
                // The pinned row's count follows (spec 0028).
                refetch(state, |k| *k == PageKind::Library, effects);
            } else {
                refetch(state, |k| *k == PageKind::Library, effects);
            }
        }
        Write::Create { title, tracks } => {
            let LibraryResponse::Created(playlist) = response else {
                state.message = Some(format!("Created {title}"));
                return;
            };
            refetch(state, |k| *k == PageKind::Library, effects);
            if let Some(TrackSource::Tracking(artist)) = &tracks {
                state.message = Some(format!("Tracking {} in {}", artist.name, playlist.title));
                return;
            }
            state.message = Some(format!("Created {}", playlist.title));
            if let Some(tracks) = tracks {
                effects.extend(add_source(
                    state,
                    tracks,
                    playlist.uuid,
                    playlist.title,
                    false,
                ));
            }
        }
        Write::AddToPlaylist { uuid, title, count } => {
            state.message = Some(match count {
                1 => format!("Added 1 track to {title}"),
                n => format!("Added {n} tracks to {title}"),
            });
            refetch(state, is_playlist(uuid), effects);
        }
        Write::RemoveFromPlaylist { uuid, title } => {
            state.message = Some(format!("Removed from {title}"));
            refetch(state, is_playlist(uuid), effects);
        }
        Write::DeletePlaylist { title, .. } => {
            state.message = Some(format!("Deleted {title}"));
            refetch(state, |k| *k == PageKind::Library, effects);
        }
        Write::Edit { uuid, done } => {
            state.message = Some(done);
            refetch(
                state,
                |k| *k == PageKind::Library || matches!(k, PageKind::Playlist(u) if *u == uuid),
                effects,
            );
        }
        // Answered above.
        Write::Move { .. } | Write::Tracking(_) => {}
    }
}

/// The connection is gone: pending loads fail with its message, pending
/// writes and a whole-list load are dropped.
pub(super) fn disconnected(state: &mut State) {
    state.moving = None;
    let message = connection_message(state);
    tracking::disconnected(state, &message);
    let fail = |load: &mut Load| {
        if matches!(load, Load::Loading { .. }) {
            *load = Load::Failed(message.clone());
        }
    };
    for page in &mut state.history {
        fail(&mut page.load);
        for window in &mut page.windows {
            fail(&mut window.load);
        }
    }
    if let Some(Popup::AddToPlaylist { playlists, .. }) = state.popup.as_mut() {
        fail(&mut playlists.load);
    }
    if let Some(Popup::Devices { list, .. }) = state.popup.as_mut()
        && matches!(list, DeviceList::Loading { .. })
    {
        *list = DeviceList::Failed(message);
    }
    cancel_whole_list(state);
    state.writes.clear();
    super::logs::disconnected(state);
    // Nothing of a selection's writes succeeded: the selections stay.
    state.batches.clear();
    state.selection_add = None;
}

/// Joined again: the page on top is fetched again if it failed because
/// the player was gone.
pub(super) fn reconnected(state: &mut State) -> Vec<Effect> {
    let mut effects = Vec::new();
    let start = std::mem::take(&mut state.start_pending);
    if start || matches!(&state.page().load, Load::Failed(m) if m == DISCONNECTED || m == SHUT_DOWN)
    {
        fetch_page(state, top(state), &mut effects);
    }
    effects
}

#[cfg(test)]
mod tests;
