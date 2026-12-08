//! Spec 0020 AC1, AC2, AC4, AC5, AC7, AC8 and AC9: selecting rows, counts,
//! motion mode, clearing, the selection actions popup and what it sends,
//! and the cursor-row keys beside a selection.

use std::time::Duration;

use crate::item::Item;
use crate::library::{
    AlbumKind, AlbumSummary, BrowseMore, BrowseRef, BrowseSection, FavoriteKind, LibraryRequest,
    LibraryResponse, ListItems, ListPage, ListRef, MixSummary, MixedRow, PageData, PageLink,
    PlaylistSummary,
};
use crate::protocol::{
    self, Command, InsertAt, PlaybackState, PlayerSnapshot, QueueEntry, RepeatMode,
};
use crate::track::{AlbumRef, ArtistRef, EntryId, Track, TrackId};

use super::super::keymap::{ActionEntry, KeymapFile, Target, build};
use super::super::{
    Action, BaseKey, Effect, Key, PLAYLIST_CHANGED, Popup, Rows, SelectionAction, State,
    TrackSource, Window, apply_keymap, help, update,
};
use super::{queue_entries, queue_marks, window_marks, window_rows};

// --- fixtures ----------------------------------------------------------------

const GL: [Key; 2] = [Key::Char('g'), Key::Char('l')];
const GY: [Key; 2] = [Key::Char('g'), Key::Char('y')];
const GS: [Key; 2] = [Key::Char('g'), Key::Char('s')];
const GM: [Key; 2] = [Key::Char('g'), Key::Char('m')];
const GA: [Key; 2] = [Key::Char('g'), Key::Char('a')];

fn artist(id: u64) -> ArtistRef {
    ArtistRef {
        id,
        name: format!("Ar{id}"),
    }
}

fn track(id: u64) -> Track {
    Track {
        id: TrackId(id),
        title: format!("T{id}"),
        version: None,
        artists: vec![artist(20)],
        album: Some(AlbumRef {
            id: 10,
            title: "Al10".into(),
            cover: None,
        }),
        duration: Some(Duration::from_secs(100)),
        streamable: true,
        isrc: None,
    }
}

fn tracks(ids: impl IntoIterator<Item = u64>) -> Vec<Track> {
    ids.into_iter().map(track).collect()
}

fn album(id: u64) -> AlbumSummary {
    AlbumSummary {
        id,
        title: format!("Al{id}"),
        artists: vec![artist(20)],
        year: Some(2020),
        kind: AlbumKind::Album,
        tracks: Some(3),
        duration: None,
    }
}

fn playlist(uuid: &str, title: &str, own: bool) -> PlaylistSummary {
    PlaylistSummary {
        uuid: uuid.into(),
        title: title.into(),
        tracks: Some(2),
        duration: None,
        own,
        description: None,
        public: false,
    }
}

fn list<T>(items: Vec<T>, offset: u32, total: u32) -> ListPage<T> {
    ListPage {
        items,
        offset,
        total,
        hidden: 0,
        positions: Vec::new(),
        added: Vec::new(),
    }
}

/// Playlists Mine (own), Theirs (followed), Other (own); albums 10–12;
/// artists 20–22.
fn library_data() -> PageData {
    PageData::Library {
        playlists: list(
            vec![
                playlist("p1", "Mine", true),
                playlist("p2", "Theirs", false),
                playlist("p3", "Other", true),
            ],
            0,
            3,
        ),
        albums: list(vec![album(10), album(11), album(12)], 0, 3),
        artists: list(vec![artist(20), artist(21), artist(22)], 0, 3),
        collected_tracks: Some(362),
    }
}

/// A snapshot whose queue holds entries `ids` (track = entry ID + 100).
fn snapshot(ids: &[u64], current: Option<u64>) -> PlayerSnapshot {
    PlayerSnapshot {
        queue: ids
            .iter()
            .map(|id| QueueEntry {
                id: EntryId(*id),
                track: track(id + 100),
                suggested: false,
            })
            .collect(),
        current: current.map(EntryId),
        state: PlaybackState::Playing,
        position: Duration::ZERO,
        shuffle: false,
        repeat: RepeatMode::Off,
        autoplay: false,
        volume: 100,
        muted: false,
        now_playing: None,
        message: None,
        device: "default".into(),
    }
}

fn apply(state: &mut State, ids: &[u64], current: Option<u64>) {
    update(
        state,
        Action::Player(protocol::Event::Player(snapshot(ids, current))),
    );
}

/// The queue page with entries `ids`, the cursor on the first.
fn queue_of(ids: &[u64]) -> State {
    let mut state = State::default();
    apply(&mut state, ids, ids.first().copied());
    state
}

fn press(state: &mut State, keys: &[Key]) -> Vec<Effect> {
    keys.iter()
        .flat_map(|k| update(state, Action::Key(*k)))
        .collect()
}

/// The keys of `text`, one per character (`"s3j"`).
fn keys(text: &str) -> Vec<Key> {
    text.chars().map(Key::Char).collect()
}

fn requests(effects: &[Effect]) -> Vec<(u64, LibraryRequest)> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Library { id, request } => Some((*id, request.clone())),
            _ => None,
        })
        .collect()
}

/// What the effects ask for, without request IDs.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Out {
    Send(Command),
    Library(LibraryRequest),
    Other,
}

fn outs(effects: &[Effect]) -> Vec<Out> {
    effects
        .iter()
        .map(|e| match e {
            Effect::Send(c) => Out::Send(c.clone()),
            Effect::Library { request, .. } => Out::Library(request.clone()),
            _ => Out::Other,
        })
        .collect()
}

fn reply(state: &mut State, id: u64, result: Result<LibraryResponse, String>) -> Vec<Effect> {
    update(state, Action::LibraryReply { id, result })
}

/// Presses `keys`, which must ask for one page, and answers it.
fn open(state: &mut State, keys: &[Key], data: PageData) {
    let effects = press(state, keys);
    let asked = requests(&effects);
    assert_eq!(asked.len(), 1, "one request: {effects:?}");
    reply(state, asked[0].0, Ok(LibraryResponse::Page(data)));
}

/// Favorite tracks `ids`, all loaded, over the queue (entries 1–3).
fn favorites(ids: impl IntoIterator<Item = u64>) -> State {
    let tracks = tracks(ids);
    let total = tracks.len() as u32;
    let mut state = queue_of(&[1, 2, 3]);
    open(
        &mut state,
        &GY,
        PageData::FavoriteTracks {
            tracks: list(tracks, 0, total),
        },
    );
    state
}

/// The library page, loaded, the Playlists window focused with the cursor
/// on the first playlist (row 0 is the pinned *Collected Tracks*, spec
/// 0028).
fn library() -> State {
    let mut state = queue_of(&[1, 2, 3]);
    open(&mut state, &GL, library_data());
    press(&mut state, &keys("j"));
    state
}

/// Album 10's page (tracks 1–3), opened from the library's Albums.
fn album_page() -> State {
    let mut state = library();
    open(
        &mut state,
        &[Key::Tab, Key::Enter],
        PageData::Album {
            album: album(10),
            tracks: list(tracks(1..4), 0, 3),
        },
    );
    state
}

/// Playlist p1 Mine (`own`), tracks 4, 6, 8, 9, ETag `e1`.
fn playlist_page(own: bool) -> State {
    let mut state = library();
    open(
        &mut state,
        &[Key::Enter],
        PageData::Playlist {
            playlist: playlist("p1", "Mine", own),
            etag: Some("e1".into()),
            tracks: list(tracks([4, 6, 8, 9]), 0, 4),
        },
    );
    state
}

/// A search page with results; `window` (0 tracks … 3 playlists) focused.
fn searched(window: usize) -> State {
    let mut state = queue_of(&[1, 2, 3]);
    press(&mut state, &GS);
    press(&mut state, &keys("q"));
    open(
        &mut state,
        &[Key::Enter],
        PageData::Search {
            top_hit: None,
            tracks: list(tracks(1..4), 0, 3),
            albums: list(vec![album(10), album(11)], 0, 2),
            artists: list(vec![artist(20), artist(21)], 0, 2),
            playlists: list(
                vec![playlist("s1", "S1", false), playlist("s2", "S2", false)],
                0,
                2,
            ),
        },
    );
    for _ in 0..window {
        press(&mut state, &[Key::Tab]);
    }
    state
}

/// Mix m1's page (tracks 1–3), opened from the mixes page.
fn mix_page() -> State {
    let mix = MixSummary {
        id: "m1".into(),
        title: "Mix 1".into(),
        subtitle: None,
    };
    let mut state = queue_of(&[1, 2, 3]);
    open(
        &mut state,
        &GM,
        PageData::Mixes {
            mixes: list(vec![mix.clone()], 0, 1),
        },
    );
    open(
        &mut state,
        &[Key::Enter],
        PageData::Mix {
            mix,
            tracks: list(tracks(1..4), 0, 3),
        },
    );
    state
}

/// The focused window of the page on top.
fn focused(state: &State) -> &Window {
    let page = state.page();
    &page.windows[page.focus]
}

/// The rows selected in the focused window (indices into its rows).
fn rows(state: &State) -> Vec<usize> {
    window_rows(focused(state)).into_iter().collect()
}

/// The IDs of the selected tracks of the focused window, in list order.
fn selected_ids(state: &State) -> Vec<u64> {
    let window = focused(state);
    rows(state)
        .into_iter()
        .filter_map(|i| window.rows.get(i)?.track().map(|t| t.id.0))
        .collect()
}

/// The rows selected in window `w` of the page on top.
fn rows_of(state: &State, w: usize) -> Vec<usize> {
    window_rows(&state.page().windows[w]).into_iter().collect()
}

/// The queue entries selected.
fn entries(state: &State) -> Vec<u64> {
    queue_entries(state).iter().map(|e| e.0).collect()
}

/// The open selection popup's title and labels.
fn popup(state: &State) -> Option<(String, Vec<&'static str>)> {
    match &state.popup {
        Some(Popup::SelectionActions { title, actions, .. }) => Some((
            title.clone(),
            actions.iter().map(SelectionAction::label).collect(),
        )),
        _ => None,
    }
}

/// Moves the open selection popup's cursor to `label`.
fn to_label(state: &mut State, label: &str) {
    let at = popup(state)
        .unwrap_or_else(|| panic!("no selection popup: {:?}", state.popup))
        .1
        .iter()
        .position(|l| *l == label)
        .unwrap_or_else(|| panic!("no {label:?}"));
    press(state, &vec![Key::Char('j'); at]);
}

fn open_items(items: Vec<Item>, at: Option<InsertAt>) -> Vec<Out> {
    vec![Out::Send(Command::Open { items, at })]
}

/// `LoadQueue` of tracks `ids` as loaded, from the first.
fn load_tracks(ids: &[u64]) -> Vec<Out> {
    vec![Out::Send(Command::LoadQueue {
        tracks: tracks(ids.iter().copied()),
        start: 0,
    })]
}

/// `AddToQueue` of tracks `ids` as loaded.
fn add_tracks(ids: &[u64], at: InsertAt) -> Vec<Out> {
    vec![Out::Send(Command::AddToQueue {
        tracks: tracks(ids.iter().copied()),
        at,
    })]
}

// --- AC1 -----------------------------------------------------------------------

/// AC1: `s c` selects an unselected cursor row and unselects a selected
/// one; the cursor stays; an empty window changes nothing; with a filter,
/// the row under the cursor is the filtered one.
#[test]
fn ac1_select_current() {
    use Key::{Char, Enter, Tab};
    let sc = keys("sc");
    // (name, state, keys moving the cursor, the row selected)
    type Case = (&'static str, fn() -> State, Vec<Key>, usize);
    let cases: Vec<Case> = vec![
        ("favorite tracks", || favorites(1..5), vec![Char('j')], 1),
        ("library albums", library, vec![Tab, Char('j')], 1),
        ("an album's tracks", album_page, vec![Char('G')], 2),
        ("a search window", || searched(1), vec![Char('j')], 1),
        (
            "favorite tracks, filtered",
            || favorites(1..5),
            [vec![Char('/')], keys("3"), vec![Enter]].concat(),
            2,
        ),
    ];
    for (name, setup, moves, row) in cases {
        let mut state = setup();
        press(&mut state, &moves);
        let cursor = focused(&state).cursor;
        assert_eq!(press(&mut state, &sc), vec![], "{name}");
        assert_eq!(rows(&state), vec![row], "{name}: selected");
        assert_eq!(focused(&state).cursor, cursor, "{name}: cursor moved");
        assert_eq!(state.pending, vec![], "{name}: pending");
        press(&mut state, &sc);
        assert_eq!(rows(&state), Vec::<usize>::new(), "{name}: unselected");
        assert_eq!(focused(&state).cursor, cursor, "{name}: cursor moved");
    }

    // The queue: by entry ID.
    let mut state = queue_of(&[7, 3, 9]);
    press(&mut state, &[Char('j')]);
    press(&mut state, &sc);
    assert_eq!(entries(&state), vec![3]);
    assert_eq!(state.cursor, Some(EntryId(3)));
    press(&mut state, &sc);
    assert_eq!(entries(&state), Vec::<u64>::new());

    // An empty window and an empty queue: nothing changes.
    for mut state in [favorites([]), State::default()] {
        let before = state.clone();
        assert_eq!(press(&mut state, &sc), vec![]);
        assert_eq!(state, before);
    }
}

// --- AC2 -----------------------------------------------------------------------

/// AC2: `s j`, `s <N> j`, `s <N> k`: the rows from the cursor, the cursor
/// on the last; the ends of the list; already selected rows stay; `s 0 j`,
/// `s 3 x` and `s 3 esc` select nothing and leave nothing pending; a lazy
/// list's next page is asked for as `j` asks for it.
#[test]
fn ac2_select_rows_with_count() {
    use Key::Esc;
    // (name, list length, keys, rows selected, cursor after)
    type Case = (&'static str, u64, Vec<Key>, Vec<usize>, usize);
    let cases: Vec<Case> = vec![
        ("s j: the cursor row", 5, keys("sj"), vec![0], 0),
        ("s 3 j", 5, keys("js3j"), vec![1, 2, 3], 3),
        ("s 3 k", 5, keys("Gs3k"), vec![2, 3, 4], 2),
        ("s 1 2 j", 15, keys("s12j"), (0..12).collect(), 11),
        ("s 1 j is s c", 5, keys("js1j"), vec![1], 1),
        ("past the end", 5, keys("Gks9j"), vec![3, 4], 4),
        ("past the start", 5, keys("js9k"), vec![0, 1], 0),
        ("selected rows stay", 5, keys("scs3j"), vec![0, 1, 2], 2),
        ("s j never unselects", 5, keys("scsj"), vec![0], 0),
        ("s 0 j", 5, keys("s0j"), vec![], 0),
        ("s 3 x", 5, keys("s3x"), vec![], 0),
        ("s 3 esc", 5, [keys("s3"), vec![Esc]].concat(), vec![], 0),
        ("s 3 k at the top", 5, keys("s3k"), vec![0], 0),
    ];
    for (name, n, pressed, selected, cursor) in cases {
        let mut state = favorites(1..=n);
        press(&mut state, &pressed);
        assert_eq!(rows(&state), selected, "{name}: rows");
        assert_eq!(focused(&state).cursor, cursor, "{name}: cursor");
        assert_eq!(state.pending, vec![], "{name}: pending");
        assert_eq!(state.popup, None, "{name}: popup");
    }

    // The queue: by entry ID, the cursor on the last.
    let mut state = queue_of(&[7, 3, 9, 5]);
    press(&mut state, &keys("js2j"));
    assert_eq!(entries(&state), vec![3, 9]);
    assert_eq!(state.cursor, Some(EntryId(9)));
    press(&mut state, &keys("Gs9k"));
    assert_eq!(entries(&state), vec![7, 3, 9, 5]);
    assert_eq!(state.cursor, Some(EntryId(7)));

    // A lazy list (5 of 1 000 loaded): the next page is asked for as the
    // cursor's move by `j` asks for it.
    let lazy = || {
        let mut state = queue_of(&[1]);
        state.list_height = 1;
        open(
            &mut state,
            &GY,
            PageData::FavoriteTracks {
                tracks: list(tracks(1..6), 0, 1000),
            },
        );
        state
    };
    let by_j = press(&mut lazy(), &keys("jjj"));
    assert_eq!(requests(&by_j).len(), 1, "j asks: {by_j:?}");
    let mut state = lazy();
    let by_count = press(&mut state, &keys("s4j"));
    assert_eq!(outs(&by_count), outs(&by_j));
    assert_eq!(rows(&state), vec![0, 1, 2, 3]);
}

// --- AC4 -----------------------------------------------------------------------

/// AC4: motion mode: the range from the anchor to the cursor reads as
/// selected; `s m` adds it and ends the mode; both directions, `G` and
/// `g g`; `Esc` ends it and clears; a focus change adds the range, a page
/// change clears; `s a` and `d s` act on selection and range and end the
/// mode; `s c` changes nothing and the keys help dims it.
#[test]
fn ac4_motion_mode() {
    use Key::{Backspace, Esc, Tab};
    let motion = |state: &State| window_marks(focused(state)).motion;
    // (name, keys, rows read as selected, motion on after)
    type Case = (&'static str, Vec<Key>, Vec<usize>, bool);
    let cases: Vec<Case> = vec![
        ("s m alone: the anchor", keys("sm"), vec![0], true),
        ("s m, j j", keys("smjj"), vec![0, 1, 2], true),
        ("s m, j j, s m", keys("smjjsm"), vec![0, 1, 2], false),
        (
            "earlier rows stay",
            keys("Gscggsmjsm"),
            vec![0, 1, 5],
            false,
        ),
        (
            "back past the anchor",
            keys("jjjsmkkk"),
            vec![0, 1, 2, 3],
            true,
        ),
        ("G extends it", keys("jsmG"), vec![1, 2, 3, 4, 5], true),
        ("g g extends it", keys("Gsmgg"), (0..6).collect(), true),
        ("s c changes nothing", keys("smjsc"), vec![0, 1], true),
        (
            "Esc clears",
            [keys("scjjsmj"), vec![Esc]].concat(),
            vec![],
            false,
        ),
    ];
    for (name, pressed, selected, on) in cases {
        let mut state = favorites(1..7);
        press(&mut state, &pressed);
        assert_eq!(rows(&state), selected, "{name}: rows");
        assert_eq!(motion(&state), on, "{name}: motion");
        assert_eq!(state.pending, vec![], "{name}: pending");
    }

    // The queue too.
    let mut state = queue_of(&[7, 3, 9, 5]);
    press(&mut state, &keys("jsmj"));
    assert_eq!(entries(&state), vec![3, 9]);
    assert!(queue_marks(&state).motion);
    press(&mut state, &keys("sm"));
    assert!(!queue_marks(&state).motion);
    assert_eq!(entries(&state), vec![3, 9]);

    // A focus change adds the range to the window left.
    let mut state = library();
    press(&mut state, &[Tab]);
    press(&mut state, &keys("smj"));
    press(&mut state, &[Tab]);
    assert_eq!(rows_of(&state, 1), vec![0, 1]);
    assert!(!window_marks(&state.page().windows[1]).motion);

    // A `Tab` (or `[`/`]`) that moves nothing leaves the mode on.
    for pressed in [vec![Tab], vec![Key::BackTab], keys("]"), keys("[")] {
        let mut state = favorites(1..7);
        press(&mut state, &keys("smj"));
        press(&mut state, &pressed);
        assert!(motion(&state), "{pressed:?}: motion");
        assert_eq!(rows(&state), vec![0, 1], "{pressed:?}: rows");
    }

    // A page change clears; coming back does not restore it.
    let mut state = favorites(1..7);
    press(&mut state, &keys("smj"));
    open(&mut state, &GL, library_data());
    press(&mut state, &[Backspace]);
    assert_eq!(rows(&state), Vec::<usize>::new());
    assert!(!motion(&state));

    // `s a` acts on selection and range, and ends the mode.
    let mut state = favorites(1..7);
    press(&mut state, &keys("Gscggsmj"));
    press(&mut state, &keys("sa"));
    assert_eq!(popup(&state).map(|(t, _)| t).as_deref(), Some("3 selected"));
    assert_eq!(rows(&state), vec![0, 1, 5]);
    assert!(!motion(&state));

    // `d s` too.
    let mut state = favorites(1..7);
    press(&mut state, &keys("smj"));
    press(&mut state, &keys("ds"));
    match &state.popup {
        Some(Popup::Confirm { question, .. }) => {
            assert_eq!(question, "Remove 2 tracks from Collected Tracks? (y/n)")
        }
        other => panic!("no question: {other:?}"),
    }
    assert!(!motion(&state));

    // The keys help dims `s c` in motion mode.
    let mut state = favorites(1..7);
    let dim = |state: &State| {
        help(state)
            .into_iter()
            .flat_map(|s| s.rows)
            .find(|r| r.command == "SelectCurrent")
            .map(|r| r.dim)
    };
    assert_eq!(dim(&state), Some(false));
    press(&mut state, &keys("sm"));
    assert_eq!(dim(&state), Some(true));
}

// --- AC5 -----------------------------------------------------------------------

/// AC5: what clears a selection and what keeps it.
#[test]
fn ac5_clearing() {
    use Key::{BackTab, Char, Esc, Tab};
    // `Esc` with nothing open clears the focused window's selection only.
    let mut state = library();
    press(&mut state, &keys("sc"));
    press(&mut state, &[Tab]);
    press(&mut state, &keys("sc"));
    press(&mut state, &[Esc]);
    assert_eq!(rows_of(&state, 0), vec![1], "Esc: the other window");
    assert_eq!(rows_of(&state, 1), Vec::<usize>::new(), "Esc: focused");

    // `Esc` closing a popup, the help or a filter input clears nothing.
    for (name, pressed) in [
        ("a popup", GA.to_vec()),
        ("the help", vec![Char('?')]),
        ("a filter input", [vec![Char('/')], keys("T")].concat()),
    ] {
        let mut state = favorites(1..4);
        press(&mut state, &keys("sc"));
        press(&mut state, &pressed);
        press(&mut state, &[Esc]);
        assert_eq!(rows(&state), vec![0], "Esc closing {name}");
    }

    // `Esc` is layered: a kept filter goes first, the selection with the
    // next `Esc`. Rows 0 and 2 selected, the filter `3` keeps row 2 shown.
    let filtered = [vec![Char('/')], keys("3"), vec![Key::Enter]].concat();
    let mut state = favorites(1..5);
    press(&mut state, &keys("scjjsc"));
    press(&mut state, &filtered);
    press(&mut state, &[Esc]);
    assert_eq!(focused(&state).filter.text, "", "Esc: filter cleared");
    assert_eq!(rows(&state), vec![0, 2], "Esc on a kept filter: kept");
    press(&mut state, &[Esc]);
    assert_eq!(rows(&state), Vec::<usize>::new(), "second Esc: cleared");
    // The queue's filter too.
    let mut state = queue_of(&[7, 3, 9]);
    press(&mut state, &keys("sc"));
    press(&mut state, &filtered);
    press(&mut state, &[Esc]);
    assert_eq!(entries(&state), vec![7], "queue: Esc on a kept filter");
    press(&mut state, &[Esc]);
    assert_eq!(entries(&state), Vec::<u64>::new(), "queue: second Esc");
    // Motion mode stays on through the filter's `Esc`.
    let mut state = favorites(1..5);
    press(&mut state, &filtered);
    press(&mut state, &keys("sm"));
    press(&mut state, &[Esc]);
    assert!(focused(&state).selection.motion(), "motion: still on");
    press(&mut state, &[Esc]);
    assert!(!focused(&state).selection.motion(), "motion: ended");
    assert_eq!(rows(&state), Vec::<usize>::new(), "motion: cleared");

    // Focus changes keep each window's selection.
    let mut state = library();
    press(&mut state, &keys("sc"));
    press(&mut state, &[Tab, Tab, Tab, BackTab, BackTab]);
    press(&mut state, &keys("jsc"));
    assert_eq!(rows_of(&state, 0), vec![1]);
    assert_eq!(rows_of(&state, 1), vec![1]);

    // A page change clears every window of the page left, for good.
    let mut state = library();
    press(&mut state, &keys("sc"));
    press(&mut state, &[Tab]);
    press(&mut state, &keys("sc"));
    press(&mut state, &[Char('z')]);
    press(&mut state, &[Key::Backspace]);
    assert_eq!(rows_of(&state, 0), Vec::<usize>::new(), "page change");
    assert_eq!(rows_of(&state, 1), Vec::<usize>::new(), "page change");
    // The queue's too.
    let mut state = queue_of(&[7, 3]);
    press(&mut state, &keys("sc"));
    open(&mut state, &GL, library_data());
    press(&mut state, &[Key::Backspace]);
    assert_eq!(entries(&state), Vec::<u64>::new(), "queue page left");

    // A successful action clears; a failed one keeps the selection.
    let mut state = favorites(1..4);
    press(&mut state, &keys("s2j"));
    let sent = press(&mut state, &keys("saa"));
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(rows(&state), Vec::<usize>::new(), "sent: cleared");
    let mut state = favorites(1..4);
    state.confirm_removals = false;
    press(&mut state, &keys("s2j"));
    let effects = press(&mut state, &keys("ds"));
    let asked = requests(&effects);
    assert_eq!(asked.len(), 2, "{effects:?}");
    for (id, _) in &asked {
        reply(&mut state, *id, Err("Network error".into()));
    }
    assert_eq!(rows(&state), vec![0, 1], "failed: kept");
    for (id, _) in requests(&press(&mut state, &keys("ds"))) {
        reply(&mut state, id, Ok(LibraryResponse::Done));
    }
    assert_eq!(rows(&state), Vec::<usize>::new(), "removed: cleared");

    // Disconnected: nothing is sent, so nothing clears.
    let mut state = favorites(1..4);
    press(&mut state, &keys("s2j"));
    update(&mut state, Action::Disconnected { shut_down: false });
    assert_eq!(press(&mut state, &keys("sap")), vec![]);
    assert_eq!(rows(&state), vec![0, 1], "disconnected: kept");

    // A reloaded window loses its selection.
    let mut state = favorites(1..4);
    state.confirm_removals = false;
    press(&mut state, &keys("jsc"));
    // `d d` on row 0 (not the selection); its reply refetches the page.
    press(&mut state, &[Char('g'), Char('g')]);
    let (id, _) = requests(&press(&mut state, &keys("dd")))[0].clone();
    assert_eq!(rows(&state), vec![1], "d d leaves the selection");
    let refetch = reply(&mut state, id, Ok(LibraryResponse::Done));
    let (page, _) = requests(&refetch)[0].clone();
    reply(
        &mut state,
        page,
        Ok(LibraryResponse::Page(PageData::FavoriteTracks {
            tracks: list(tracks(2..4), 0, 2),
        })),
    );
    assert_eq!(rows(&state), Vec::<usize>::new(), "reloaded");

    // A queue entry that leaves the queue leaves the selection.
    let mut state = queue_of(&[7, 3, 9]);
    press(&mut state, &keys("s3j"));
    apply(&mut state, &[3, 9, 4], Some(3));
    assert_eq!(entries(&state), vec![3, 9]);
}

/// AC5 (bugs): a failed write's rows stay selected through the reload the
/// other writes ask for, whichever comes first, found by what they are;
/// an answer arriving after its page was left touches no selection.
#[test]
fn ac5_failed_rows_kept_through_reload() {
    let ok = || Ok(LibraryResponse::Done);
    let failed = || Err("Network error".to_owned());
    let page = |ids: &[u64], total: u32| {
        Ok(LibraryResponse::Page(PageData::FavoriteTracks {
            tracks: list(tracks(ids.iter().copied()), 0, total),
        }))
    };
    // T1, T2 and T3 selected and removed; T2's write fails.
    let start = || {
        let mut state = favorites(1..6);
        state.confirm_removals = false;
        press(&mut state, &keys("s3j"));
        let writes: Vec<u64> = requests(&press(&mut state, &keys("ds")))
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        assert_eq!(writes.len(), 3, "{writes:?}");
        (state, writes)
    };

    // The reload arrives between the answers.
    let (mut state, w) = start();
    let reload = requests(&reply(&mut state, w[0], ok()));
    reply(&mut state, reload[0].0, page(&[2, 3, 4, 5], 4));
    reply(&mut state, w[1], failed());
    let reload = requests(&reply(&mut state, w[2], ok()));
    assert_eq!(selected_ids(&state), vec![2], "reload first");
    reply(&mut state, reload[0].0, page(&[2, 4, 5], 3));
    assert_eq!(selected_ids(&state), vec![2], "reload first, then again");

    // The reload arrives after the last answer.
    let (mut state, w) = start();
    reply(&mut state, w[0], ok());
    reply(&mut state, w[1], failed());
    let reload = requests(&reply(&mut state, w[2], ok()));
    assert_eq!(selected_ids(&state), vec![2], "answers first");
    reply(&mut state, reload[0].0, page(&[2, 4, 5], 3));
    assert_eq!(selected_ids(&state), vec![2], "then the reload");
    assert_eq!(rows(&state), vec![0]);

    // Found only once its row loads again (a later page).
    let (mut state, w) = start();
    reply(&mut state, w[0], ok());
    reply(&mut state, w[1], failed());
    let reload = requests(&reply(&mut state, w[2], ok()));
    // Pages of two rows: the reload brings T4 and T5 of three.
    state.page_size = 2;
    let mut asked = requests(&reply(&mut state, reload[0].0, page(&[4, 5], 3)));
    assert_eq!(rows(&state), Vec::<usize>::new(), "not loaded yet");
    asked.extend(requests(&press(&mut state, &keys("G"))));
    let (more, _) = asked
        .into_iter()
        .find(|(_, r)| matches!(r, LibraryRequest::More { .. }))
        .expect("the next page is asked for");
    reply(
        &mut state,
        more,
        Ok(LibraryResponse::Items(ListItems::Tracks(list(
            tracks([2]),
            2,
            3,
        )))),
    );
    assert_eq!(selected_ids(&state), vec![2], "loaded later");

    // Changed by hand, the selection is the user's: a reload loses it.
    let (mut state, w) = start();
    reply(&mut state, w[0], ok());
    reply(&mut state, w[1], failed());
    let reload = requests(&reply(&mut state, w[2], ok()));
    reply(&mut state, reload[0].0, page(&[2, 4, 5], 3));
    assert_eq!(selected_ids(&state), vec![2], "before the change");
    // T5 selected too; `d d` on T4 then reloads the list.
    press(&mut state, &keys("Gsck"));
    let (id, _) = requests(&press(&mut state, &keys("dd")))[0].clone();
    let reload = requests(&reply(&mut state, id, ok()));
    reply(&mut state, reload[0].0, page(&[2, 5], 2));
    assert_eq!(rows(&state), Vec::<usize>::new(), "changed by hand");

    // `Esc` drops what waits.
    let (mut state, w) = start();
    reply(&mut state, w[0], ok());
    reply(&mut state, w[1], failed());
    let reload = requests(&reply(&mut state, w[2], ok()));
    reply(&mut state, reload[0].0, page(&[2, 4, 5], 3));
    press(&mut state, &[Key::Esc]);
    // `d d` on T5 reloads the list.
    press(&mut state, &keys("G"));
    let (id, _) = requests(&press(&mut state, &keys("dd")))[0].clone();
    let reload = requests(&reply(&mut state, id, ok()));
    reply(&mut state, reload[0].0, page(&[2, 4], 2));
    assert_eq!(rows(&state), Vec::<usize>::new(), "Esc");

    // A changed playlist (`412`): the rows found again in the new order.
    let mut state = playlist_page(true);
    state.confirm_removals = false;
    // T6 and T9 (rows 1 and 3 of 4, 6, 8, 9).
    press(&mut state, &keys("jscjjsc"));
    let w = requests(&press(&mut state, &keys("ds")));
    assert_eq!(w.len(), 1, "{w:?}");
    let reload = requests(&reply(&mut state, w[0].0, Err(PLAYLIST_CHANGED.into())));
    assert_eq!(selected_ids(&state), vec![6, 9], "412: kept");
    reply(
        &mut state,
        reload[0].0,
        Ok(LibraryResponse::Page(PageData::Playlist {
            playlist: playlist("p1", "Mine", true),
            etag: Some("e2".into()),
            tracks: list(tracks([9, 4, 6, 8]), 0, 4),
        })),
    );
    assert_eq!(rows(&state), vec![0, 2], "412: reloaded");
    assert_eq!(selected_ids(&state), vec![9, 6], "412: reloaded");

    // A late answer leaves the page now at its place alone.
    let mut state = favorites(1..5);
    state.confirm_removals = false;
    press(&mut state, &keys("s2j"));
    let w = requests(&press(&mut state, &keys("ds")));
    press(&mut state, &[Key::Backspace]);
    open(
        &mut state,
        &GY,
        PageData::FavoriteTracks {
            tracks: list(tracks(1..5), 0, 4),
        },
    );
    press(&mut state, &keys("jjsc"));
    for (id, _) in &w {
        reply(&mut state, *id, ok());
    }
    assert_eq!(rows(&state), vec![2], "late answers");
}

// --- AC7 -----------------------------------------------------------------------

/// AC7: `s a` with nothing selected opens nothing; with a selection the
/// popup is titled `N selected` and lists the actions that apply to every
/// selected row, never a navigation action.
#[test]
fn ac7_selection_actions_listed() {
    use Key::Tab;
    let play = vec!["Play", "Play next", "Add to queue"];
    let with = |more: &[&'static str]| [&play[..], more].concat();
    let track_rows = with(&["Add to playlist…", "Add to Collected Tracks"]);
    // (name, state, keys selecting the rows, title, labels)
    type Case = (
        &'static str,
        fn() -> State,
        Vec<Key>,
        &'static str,
        Vec<&'static str>,
    );
    let cases: Vec<Case> = vec![
        (
            "an album's tracks",
            album_page,
            keys("s2j"),
            "2 selected",
            track_rows.clone(),
        ),
        (
            "an own playlist",
            || playlist_page(true),
            keys("s3j"),
            "3 selected",
            [&track_rows[..], &["Remove from this playlist"]].concat(),
        ),
        (
            "a followed playlist",
            || playlist_page(false),
            keys("s2j"),
            "2 selected",
            track_rows.clone(),
        ),
        (
            "the queue",
            || queue_of(&[1, 2, 3]),
            keys("s2j"),
            "2 selected",
            [&track_rows[..], &["Remove from queue"]].concat(),
        ),
        (
            "favorite tracks",
            || favorites(1..4),
            keys("s2j"),
            "2 selected",
            with(&["Add to playlist…", "Remove from Collected Tracks"]),
        ),
        (
            "library albums",
            library,
            [vec![Tab], keys("s2j")].concat(),
            "2 selected",
            with(&["Remove from collection"]),
        ),
        (
            "library artists",
            library,
            [vec![Tab, Tab], keys("s2j")].concat(),
            "2 selected",
            vec!["Remove from collection"],
        ),
        (
            "library playlists, followed only",
            library,
            keys("jsc"),
            "1 selected",
            with(&["Remove from collection"]),
        ),
        (
            "library playlists, own and followed",
            library,
            keys("s2j"),
            "2 selected",
            play.clone(),
        ),
        (
            "search tracks",
            || searched(0),
            keys("s2j"),
            "2 selected",
            track_rows.clone(),
        ),
        (
            "search albums",
            || searched(1),
            keys("s2j"),
            "2 selected",
            with(&["Add to collection"]),
        ),
        (
            "search artists",
            || searched(2),
            keys("s2j"),
            "2 selected",
            vec!["Add to collection"],
        ),
        (
            "search playlists",
            || searched(3),
            keys("s2j"),
            "2 selected",
            with(&["Add to collection"]),
        ),
        (
            "a mix",
            mix_page,
            keys("s2j"),
            "2 selected",
            track_rows.clone(),
        ),
    ];
    for (name, setup, select, title, labels) in cases {
        let mut state = setup();
        // Nothing selected: nothing opens.
        assert_eq!(press(&mut state, &keys("sa")), vec![], "{name}");
        assert_eq!(state.popup, None, "{name}: opened with nothing selected");
        press(&mut state, &select);
        assert_eq!(press(&mut state, &keys("sa")), vec![], "{name}");
        assert_eq!(
            popup(&state),
            Some((title.to_owned(), labels)),
            "{name}: the popup"
        );
    }
}

// --- AC8 -----------------------------------------------------------------------

/// AC8: what the actions send: `Open` with the selected items in list
/// order and the table's `at`, then the selection clears; `Enter` on a row
/// does what its key does; *Add to playlist…* opens the picker with the
/// tracks, the selection clearing once added and staying on `Esc`; *Add
/// to favorites* sends one `AddFavorite` per row not known to be one.
#[test]
fn ac8_selection_actions_send() {
    use Key::{Char, Enter, Esc, Tab};
    // Rows 0 and 2 of the album's tracks (1, 3).
    let select = keys("scjjsc");
    // (name, keys after `s a`, what is sent)
    let cases: Vec<(&str, Vec<Key>, Vec<Out>)> = vec![
        ("p", keys("p"), load_tracks(&[1, 3])),
        ("N", keys("N"), add_tracks(&[1, 3], InsertAt::Next)),
        ("a", keys("a"), add_tracks(&[1, 3], InsertAt::End)),
        ("Enter on Play", vec![Enter], load_tracks(&[1, 3])),
        (
            "Enter on Play next",
            vec![Char('j'), Enter],
            add_tracks(&[1, 3], InsertAt::Next),
        ),
        (
            "Enter on Add to queue",
            vec![Char('j'), Char('j'), Enter],
            add_tracks(&[1, 3], InsertAt::End),
        ),
        (
            "Add to Collected Tracks",
            vec![Char('G'), Enter],
            vec![
                Out::Library(LibraryRequest::AddFavorite(FavoriteKind::Track, "1".into())),
                Out::Library(LibraryRequest::AddFavorite(FavoriteKind::Track, "3".into())),
            ],
        ),
    ];
    for (name, after, sent) in cases {
        let mut state = album_page();
        press(&mut state, &select);
        press(&mut state, &keys("sa"));
        let effects = press(&mut state, &after);
        assert_eq!(outs(&effects), sent, "{name}");
        assert_eq!(state.popup, None, "{name}: the popup stayed");
        if name == "Add to Collected Tracks" {
            // Cleared once the writes succeed.
            assert_eq!(rows(&state), vec![0, 2], "{name}: before the replies");
            for (id, _) in requests(&effects) {
                reply(&mut state, id, Ok(LibraryResponse::Done));
            }
        }
        assert_eq!(rows(&state), Vec::<usize>::new(), "{name}: cleared");
    }

    // The library's albums: *Play* sends the albums.
    let mut state = library();
    press(&mut state, &[Tab]);
    press(&mut state, &keys("s2jsa"));
    assert_eq!(
        outs(&press(&mut state, &keys("p"))),
        open_items(vec![Item::Album(10), Item::Album(11)], None)
    );

    // The queue: its entries' tracks, in the queue's order.
    let mut state = queue_of(&[7, 3, 9]);
    press(&mut state, &keys("Gscggsc"));
    press(&mut state, &keys("sa"));
    assert_eq!(
        outs(&press(&mut state, &keys("N"))),
        add_tracks(&[107, 109], InsertAt::Next)
    );

    // Bug #105: the tracks go as they are loaded, so one the player could
    // not resolve (gone from Tidal) fails nothing: no `Open`, no track ID.
    let gone = |state: &mut State| {
        let window = &mut state.history.last_mut().unwrap().windows[0];
        let Rows::Tracks(tracks) = &mut window.rows else {
            panic!("the album's tracks");
        };
        tracks[2].streamable = false;
        tracks.clone()
    };
    for (key, at) in [
        ("p", None),
        ("N", Some(InsertAt::Next)),
        ("a", Some(InsertAt::End)),
    ] {
        let mut state = album_page();
        let loaded = gone(&mut state);
        let picked = vec![loaded[0].clone(), loaded[2].clone()];
        press(&mut state, &select);
        let sent = outs(&press(&mut state, &keys(&format!("sa{key}"))));
        let expected = match at {
            None => Command::LoadQueue {
                tracks: picked,
                start: 0,
            },
            Some(at) => Command::AddToQueue { tracks: picked, at },
        };
        assert_eq!(sent, vec![Out::Send(expected)], "gone track, {key}");
    }

    // Nothing current (an empty queue, a queue that ended, no snapshot
    // yet): `AddToQueue` alone, the idle player is not started (as 0028's
    // pinned row).
    type Idle = (&'static str, fn(&mut State));
    let idle: [Idle; 3] = [
        ("empty queue", |s| apply(s, &[], None)),
        ("ended queue", |s| apply(s, &[1, 2, 3], None)),
        ("no snapshot", |s| s.player = None),
    ];
    for (name, make) in idle {
        for at in [InsertAt::Next, InsertAt::End] {
            let mut state = album_page();
            make(&mut state);
            press(&mut state, &select);
            let key = if at == InsertAt::Next { "N" } else { "a" };
            assert_eq!(
                outs(&press(&mut state, &keys(&format!("sa{key}")))),
                add_tracks(&[1, 3], at),
                "{name}, {key}"
            );
        }
        let mut state = album_page();
        make(&mut state);
        press(&mut state, &select);
        assert_eq!(
            outs(&press(&mut state, &keys("sap"))),
            load_tracks(&[1, 3]),
            "{name}, p"
        );
    }

    // *Add to playlist…*: the picker with the tracks in order.
    let picker = || {
        let mut state = album_page();
        press(&mut state, &select);
        press(&mut state, &keys("sa"));
        to_label(&mut state, "Add to playlist…");
        let effects = press(&mut state, &[Enter]);
        let (id, request) = requests(&effects)[0].clone();
        assert_eq!(
            request,
            LibraryRequest::More {
                list: ListRef::Playlists,
                offset: 0,
                limit: 50,
            }
        );
        match &state.popup {
            Some(Popup::AddToPlaylist { tracks: source, .. }) => {
                assert_eq!(*source, TrackSource::Tracks(tracks([1, 3])))
            }
            other => panic!("no picker: {other:?}"),
        }
        reply(
            &mut state,
            id,
            Ok(LibraryResponse::Items(ListItems::Playlists(list(
                vec![playlist("p9", "Nine", true)],
                0,
                1,
            )))),
        );
        state
    };
    // `Esc` keeps the selection.
    let mut state = picker();
    press(&mut state, &[Esc]);
    assert_eq!(state.popup, None);
    assert_eq!(rows(&state), vec![0, 2], "picker cancelled: kept");
    // Added: cleared once the write succeeds.
    let mut state = picker();
    let effects = press(&mut state, &[Char('j'), Enter]);
    let (id, request) = requests(&effects)[0].clone();
    assert_eq!(
        request,
        LibraryRequest::AddToPlaylist {
            uuid: "p9".into(),
            tracks: vec![TrackId(1), TrackId(3)],
            allow_duplicates: false,
        }
    );
    assert_eq!(rows(&state), vec![0, 2], "before the reply");
    reply(&mut state, id, Ok(LibraryResponse::Done));
    assert_eq!(rows(&state), Vec::<usize>::new(), "added: cleared");
    // Failed: kept.
    let mut state = picker();
    let effects = press(&mut state, &[Char('j'), Enter]);
    let (id, _) = requests(&effects)[0].clone();
    reply(&mut state, id, Err("Network error".into()));
    assert_eq!(rows(&state), vec![0, 2], "failed: kept");

    // *Add to favorites* on the queue: one per entry, in the queue's order.
    let mut state = queue_of(&[7, 3]);
    press(&mut state, &keys("s2jsa"));
    to_label(&mut state, "Add to Collected Tracks");
    assert_eq!(
        outs(&press(&mut state, &[Enter])),
        vec![
            Out::Library(LibraryRequest::AddFavorite(
                FavoriteKind::Track,
                "107".into()
            )),
            Out::Library(LibraryRequest::AddFavorite(
                FavoriteKind::Track,
                "103".into()
            )),
        ]
    );
}

// --- AC9 -----------------------------------------------------------------------

/// AC9: with rows selected, `Enter`, `a`, `d d` and an `[[actions]]`
/// binding act on the row under the cursor exactly as without a
/// selection, and leave the selection as it was.
#[test]
fn ac9_cursor_keys_ignore_selection() {
    use Key::{Char, Enter};
    let mx = Key::Alt(BaseKey::Char('x'));
    let bound = |mut state: State| {
        let file = KeymapFile {
            keymaps: vec![],
            actions: vec![ActionEntry {
                action: "AddToQueue".into(),
                key_sequence: "M-x".into(),
                target: Target::SelectedItem,
            }],
        };
        apply_keymap(&mut state, build(&file).unwrap());
        state
    };
    let selection = |state: &State, queue: bool| {
        if queue {
            format!("{:?}", entries(state))
        } else {
            format!("{:?}", rows(state))
        }
    };
    let cases: Vec<(&str, Vec<Key>)> = vec![
        ("Enter", vec![Enter]),
        ("a", vec![Char('a')]),
        ("d d", keys("dd")),
        ("an [[actions]] binding", vec![mx]),
    ];
    // (window, setup, the selection `j j s 2 j k k` makes)
    type Setup = (&'static str, fn() -> State, &'static str);
    let windows: [Setup; 2] = [
        ("favorite tracks", || favorites(1..5), "[2, 3]"),
        ("the queue", || queue_of(&[1, 2, 3, 4]), "[3, 4]"),
    ];
    for (name, pressed) in cases {
        for (window, setup, selected) in windows {
            let context = format!("{name} on {window}");
            let queue = window == "the queue";
            // The cursor on row 1 either way.
            let mut without = bound(setup());
            press(&mut without, &[Char('j')]);
            let expected = press(&mut without, &pressed);
            let mut with = bound(setup());
            press(&mut with, &keys("jjs2jkk"));
            assert_eq!(selection(&with, queue), selected, "{context}: setup");
            assert_eq!(press(&mut with, &pressed), expected, "{context}");
            assert_eq!(with.popup, without.popup, "{context}: popup");
            assert_eq!(selection(&with, queue), selected, "{context}: kept");
        }
    }
}

/// Spec 0024 AC10: a link cannot be selected: `s c` on it, a count of rows
/// and a motion range skip the links, and the rows between stay selected.
#[test]
fn ac10_links_not_selected() {
    let link = |n: u64| PageLink {
        title: format!("L{n}"),
        target: BrowseRef::Page(format!("pages/l{n}")),
    };
    let mixed = ListItems::Mixed(list(
        vec![
            MixedRow::Album(album(10)),
            MixedRow::Track(track(1)),
            MixedRow::Album(album(11)),
        ],
        0,
        3,
    ));
    let data = |rows: ListItems| PageData::Browse {
        title: "Browse".into(),
        sections: vec![BrowseSection {
            title: "S".into(),
            rows,
            more: BrowseMore::None,
        }],
    };
    let links = || ListItems::Links(list(vec![link(1), link(2), link(3)], 0, 3));
    let marked = |state: &State| -> Vec<usize> {
        window_rows(&state.page().windows[0]).into_iter().collect()
    };
    let gb = [Key::Char('g'), Key::Char('b')];

    // Only links: nothing is selected, however it is asked.
    for (name, typed) in [
        ("s c", keys("sc")),
        ("s 3 j", keys("s3j")),
        ("motion", keys("smjjsm")),
    ] {
        let mut state = State::default();
        open(&mut state, &gb, data(links()));
        press(&mut state, &typed);
        assert_eq!(marked(&state), Vec::<usize>::new(), "{name}");
        assert_eq!(press(&mut state, &keys("sa")), vec![], "{name}: sa");
        assert_eq!(state.popup, None, "{name}: sa");
    }

    // Links among rows (a mixed section cannot hold links, so a row of
    // each kind): rows that can be selected are, links never.
    let mut state = State::default();
    open(&mut state, &gb, data(mixed));
    press(&mut state, &keys("s3j"));
    assert_eq!(marked(&state), vec![0, 1, 2]);
}

// --- spec 0028: Collected Tracks ----------------------------------------------

/// 0028 AC6: the pinned *Collected Tracks* row cannot be selected: `s c`
/// on it does nothing, a count or a motion range over it selects the
/// playlists only, and `s a` and `d s` never act on it.
#[test]
fn ac6_collected_tracks_row_not_selectable() {
    // The library with the cursor on the pinned row.
    let pinned = || {
        let mut state = queue_of(&[1, 2, 3]);
        open(&mut state, &GL, library_data());
        state
    };
    let covered = |state: &State| rows_of(state, 0);
    // (name, keys, the rows selected in the Playlists)
    let cases: Vec<(&str, Vec<Key>, Vec<usize>)> = vec![
        ("s c", keys("sc"), vec![]),
        ("s 3 j", keys("s3j"), vec![1, 2]),
        ("s 2 j", keys("s2j"), vec![1]),
        ("motion", keys("smjjsm"), vec![1, 2]),
        ("motion, only the row", keys("smsm"), vec![]),
        ("s 2 k from the first playlist", keys("jjs2k"), vec![1, 2]),
    ];
    for (name, typed, want) in cases {
        let mut state = pinned();
        press(&mut state, &typed);
        assert_eq!(covered(&state), want, "{name}");
    }
    // `s a` with only the pinned row covered opens nothing; with a
    // playlist too, the popup is for that playlist.
    let mut state = pinned();
    press(&mut state, &keys("sc"));
    assert_eq!(press(&mut state, &keys("sa")), vec![]);
    assert_eq!(state.popup, None, "s a on the row alone");
    assert_eq!(press(&mut state, &keys("ds")), vec![]);
    assert_eq!(state.popup, None, "d s on the row alone");
    let mut state = pinned();
    press(&mut state, &keys("s2j"));
    press(&mut state, &keys("sa"));
    assert_eq!(popup(&state).map(|p| p.0), Some("1 selected".to_owned()));
    // `d s` lists the playlists only.
    let mut state = pinned();
    press(&mut state, &keys("s3j"));
    press(&mut state, &keys("ds"));
    let Some(Popup::Confirm { on_yes, .. }) = &state.popup else {
        panic!("no question: {:?}", state.popup);
    };
    let titles: Vec<String> = super::super::popup::target_lines(on_yes)
        .into_iter()
        .map(|l| l.text)
        .collect();
    assert!(
        !titles.iter().any(|t| t == "Collected Tracks"),
        "{titles:?}"
    );
    assert!(titles.contains(&"Mine".to_owned()), "{titles:?}");
}

/// 0028 AC8: the selection's labels and result clauses: a selection of
/// tracks says *Collected Tracks*, anything else the collection, several
/// kinds each their own.
#[test]
fn ac8_selection_collection_clauses() {
    use Key::Char;
    // Added: (name, state, keys, the label, the message)
    type Setup = fn() -> State;
    let mixed = || {
        let mut state = State::default();
        open(
            &mut state,
            &[Char('g'), Char('b')],
            PageData::Browse {
                title: "Browse".into(),
                sections: vec![BrowseSection {
                    title: "S".into(),
                    rows: ListItems::Mixed(list(
                        vec![
                            MixedRow::Album(album(10)),
                            MixedRow::Track(track(1)),
                            MixedRow::Album(album(11)),
                        ],
                        0,
                        3,
                    )),
                    more: BrowseMore::None,
                }],
            },
        );
        state
    };
    let added: Vec<(&str, Setup, &str, &str)> = vec![
        (
            "tracks",
            || searched(0),
            "Add to Collected Tracks",
            "Added 3 tracks to Collected Tracks",
        ),
        (
            "albums",
            || searched(1),
            "Add to collection",
            "Added 2 albums to collection",
        ),
        (
            "artists",
            || searched(2),
            "Add to collection",
            "Added 2 artists to collection",
        ),
        (
            "tracks with albums",
            mixed,
            "Add to collection",
            "Added 1 track to Collected Tracks, 2 albums to collection",
        ),
    ];
    for (name, setup, label, message) in added {
        let mut state = setup();
        press(&mut state, &keys("s3j"));
        press(&mut state, &keys("sa"));
        let labels = popup(&state).expect("the popup").1;
        assert!(labels.contains(&label), "{name}: {labels:?}");
        assert!(
            !labels.iter().any(|l| l.contains("favorite")),
            "{name}: {labels:?}"
        );
        to_label(&mut state, label);
        let effects = press(&mut state, &[Key::Enter]);
        for (id, _) in requests(&effects) {
            reply(&mut state, id, Ok(LibraryResponse::Done));
        }
        assert_eq!(state.message(), Some(message), "{name}");
    }

    // Removed: favorite tracks, the library's albums.
    let removed: Vec<(&str, Setup, Vec<Key>, &str, &str)> = vec![
        (
            "tracks",
            || favorites(1..5),
            keys("s3j"),
            "Remove from Collected Tracks",
            "Removed 3 tracks from Collected Tracks",
        ),
        (
            "albums",
            library,
            [vec![Key::Tab], keys("s3j")].concat(),
            "Remove from collection",
            "Removed 3 albums from collection",
        ),
    ];
    for (name, setup, select, label, message) in removed {
        let mut state = setup();
        press(&mut state, &select);
        press(&mut state, &keys("sa"));
        let labels = popup(&state).expect("the popup").1;
        assert!(labels.contains(&label), "{name}: {labels:?}");
        press(&mut state, &[Key::Esc]);
        press(&mut state, &keys("ds"));
        let effects = press(&mut state, &[Char('y')]);
        for (id, _) in requests(&effects) {
            reply(&mut state, id, Ok(LibraryResponse::Done));
        }
        assert_eq!(state.message(), Some(message), "{name}");
    }
}
