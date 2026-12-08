//! Spec 0006 AC9–AC16: the client model's pages, windows, scrolling
//! loads, playing and queueing, popups, playlist editing, `Esc` and the
//! disconnected state.

use std::time::Duration;

use crate::item::{Item, Link};
use crate::library::{
    AlbumKind, AlbumSummary, BrowseMore, BrowseRef, BrowseSection, CreditedTrack, FavoriteKind,
    LibraryRequest, LibraryResponse, ListItems, ListPage, ListRef, MixSummary, MixedRow, PageData,
    PageLink, PageRequest, PlaylistSummary, RadioSeed, RoleCategory,
};
use crate::protocol::RepeatMode;
use crate::protocol::{self, Command, InsertAt, PlaybackState, PlayerSnapshot, QueueEntry};
use crate::track::{AlbumRef, ArtistRef, EntryId, Track, TrackId};

use super::super::keymap::{ActionEntry, ActionKind, KeymapFile, Target, build};
use super::super::{
    Action, BaseKey, Confirmed, DISCONNECTED, Effect, Key, Load, MenuAction, PLAYLIST_CHANGED,
    PageKind, Popup, Row, SHUT_DOWN, State, TrackSource, Window, apply_keymap, update,
};

// --- fixtures ----------------------------------------------------------------

const GL: [Key; 2] = [Key::Char('g'), Key::Char('l')];
const GY: [Key; 2] = [Key::Char('g'), Key::Char('y')];
const GA: [Key; 2] = [Key::Char('g'), Key::Char('a')];
const GO: [Key; 2] = [Key::Char('g'), Key::Char('o')];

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
        artists: vec![artist(20), artist(21)],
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

fn playlists(range: std::ops::Range<u32>) -> Vec<PlaylistSummary> {
    range
        .map(|i| playlist(&format!("p{i}"), &format!("P{i}"), true))
        .collect()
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

fn fav_data(tracks: Vec<Track>, total: u32) -> PageData {
    PageData::FavoriteTracks {
        tracks: list(tracks, 0, total),
    }
}

fn playlist_data(uuid: &str, title: &str, own: bool, ids: &[u64]) -> PageData {
    PageData::Playlist {
        playlist: playlist(uuid, title, own),
        etag: Some("e1".into()),
        tracks: list(tracks(ids.iter().copied()), 0, ids.len() as u32),
    }
}

fn artist_data(id: u64) -> PageData {
    PageData::Artist {
        artist: artist(id),
        top_tracks: list(tracks(1..4), 0, 3),
        albums: list(vec![album(10)], 0, 1),
        appears_on: list(vec![album(11)], 0, 1),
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

fn with_queue(ids: &[u64], current: Option<u64>) -> State {
    let mut state = State::default();
    update(
        &mut state,
        Action::Player(protocol::Event::Player(snapshot(ids, current))),
    );
    state
}

fn press(state: &mut State, keys: &[Key]) -> Vec<Effect> {
    keys.iter()
        .flat_map(|k| update(state, Action::Key(*k)))
        .collect()
}

fn typed(text: &str) -> Vec<Key> {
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

/// The one library request among `effects`, and nothing else.
fn one_request(effects: &[Effect]) -> (u64, LibraryRequest) {
    let got = requests(effects);
    assert_eq!(
        (got.len(), effects.len()),
        (1, 1),
        "one request expected: {effects:?}"
    );
    got[0].clone()
}

/// What the effects ask for, without request IDs.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Out {
    Quit,
    Send(Command),
    Library(LibraryRequest),
    Devices,
    Logs,
    Export,
    /// Spec 0030: the TUI's clipboard.
    Clipboard,
}

fn outs(effects: &[Effect]) -> Vec<Out> {
    effects
        .iter()
        .map(|e| match e {
            Effect::Quit | Effect::Envy(_) => Out::Quit,
            Effect::Send(c) => Out::Send(c.clone()),
            Effect::Library { request, .. } => Out::Library(request.clone()),
            Effect::Devices { .. } => Out::Devices,
            Effect::Logs { .. } => Out::Logs,
            Effect::ExportLogs { .. } => Out::Export,
            Effect::Copy(_) | Effect::ReadClipboard => Out::Clipboard,
        })
        .collect()
}

fn reply(state: &mut State, id: u64, response: LibraryResponse) -> Vec<Effect> {
    update(
        state,
        Action::LibraryReply {
            id,
            result: Ok(response),
        },
    )
}

fn fail(state: &mut State, id: u64, message: &str) -> Vec<Effect> {
    update(
        state,
        Action::LibraryReply {
            id,
            result: Err(message.into()),
        },
    )
}

/// Presses `keys`, which must ask for one page, and answers it.
fn open(state: &mut State, keys: &[Key], data: PageData) -> Vec<Effect> {
    let effects = press(state, keys);
    let (id, request) = one_request(&effects);
    assert!(matches!(request, LibraryRequest::Page(_)), "{request:?}");
    reply(state, id, LibraryResponse::Page(data))
}

fn more(list: ListRef, offset: u32, limit: u32) -> LibraryRequest {
    LibraryRequest::More {
        list,
        offset,
        limit,
    }
}

fn items_tracks(tracks: Vec<Track>, offset: u32, total: u32) -> LibraryResponse {
    LibraryResponse::Items(ListItems::Tracks(list(tracks, offset, total)))
}

fn window(state: &State, index: usize) -> &Window {
    &state.page().windows[index]
}

fn kinds(state: &State) -> Vec<PageKind> {
    state.history.iter().map(|p| p.kind.clone()).collect()
}

fn send(command: Command) -> Vec<Out> {
    vec![Out::Send(command)]
}

fn open_items(item: Item, at: InsertAt) -> Command {
    Command::Open {
        items: vec![item],
        at: Some(at),
    }
}

/// The library page, loaded, on top of the queue, the cursor on the first
/// playlist (row 1: row 0 is the pinned *Collected Tracks*, spec 0028).
fn library() -> State {
    let mut state = State::default();
    open(&mut state, &GL, library_data());
    press(&mut state, &[Key::Char('j')]);
    state
}

/// The labels of the open actions popup.
fn labels(state: &State) -> Vec<String> {
    match &state.popup {
        Some(Popup::Actions { actions, .. }) => actions.iter().map(MenuAction::label).collect(),
        other => panic!("no actions popup: {other:?}"),
    }
}

/// Opens the actions popup with `keys` and runs the action labelled
/// `label`.
fn run_action(state: &mut State, keys: &[Key], label: &str) -> Vec<Effect> {
    assert_eq!(press(state, keys), vec![], "opening the popup");
    let index = labels(state)
        .iter()
        .position(|l| l == label)
        .unwrap_or_else(|| panic!("no {label:?} in {:?}", labels(state)));
    let moves = vec![Key::Char('j'); index];
    assert_eq!(press(state, &moves), vec![]);
    let effects = press(state, &[Key::Enter]);
    assert!(
        !matches!(state.popup, Some(Popup::Actions { .. })),
        "{label}: the actions popup stayed open"
    );
    effects
}

// --- AC9 ------------------------------------------------------------------------

/// AC9: `z`, `g l`, `g y` and `Enter` on album/playlist/artist rows push
/// the page and ask for it with a fresh ID (the queue asks nothing);
/// opening the top page again does nothing; `Backspace`/`C-q` pop to the
/// page under, kept as it was, with no request; the queue is never popped;
/// the 51st push drops the oldest page above the queue.
#[test]
fn ac9_history() {
    use Key::{BackTab, Backspace, Char, Ctrl, Enter, Tab};
    // The queue is the page at start; `z` on it does nothing.
    let mut state = State::default();
    assert_eq!(kinds(&state), vec![PageKind::Queue]);
    assert_eq!(press(&mut state, &[Char('z')]), vec![]);
    assert_eq!(kinds(&state), vec![PageKind::Queue]);

    // (keys from a loaded library page, the page pushed, its request, the
    // keys that open it again)
    type Case = (Vec<Key>, PageKind, Option<PageRequest>, Vec<Key>);
    let cases: Vec<Case> = vec![
        (
            GY.to_vec(),
            PageKind::FavoriteTracks,
            Some(PageRequest::FavoriteTracks),
            GY.to_vec(),
        ),
        (vec![Char('z')], PageKind::Queue, None, vec![Char('z')]),
        (
            vec![Enter],
            PageKind::Playlist("p1".into()),
            Some(PageRequest::Playlist("p1".into())),
            vec![],
        ),
        (
            vec![Tab, Enter],
            PageKind::Album(10),
            Some(PageRequest::Album(10)),
            vec![],
        ),
        (
            vec![BackTab, Enter],
            PageKind::Artist(20),
            Some(PageRequest::Artist(20)),
            vec![],
        ),
        (
            vec![Tab, Tab, Char('j'), Enter],
            PageKind::Artist(21),
            Some(PageRequest::Artist(21)),
            vec![],
        ),
    ];
    for (keys, kind, request, again) in cases {
        let mut state = library();
        let effects = press(&mut state, &keys);
        assert_eq!(state.page().kind, kind, "{keys:?}");
        assert_eq!(state.history.len(), 3, "{keys:?}");
        match request {
            Some(request) => {
                let (id, got) = one_request(&effects);
                assert_eq!(got, LibraryRequest::Page(request), "{keys:?}");
                assert_eq!(state.page().load, Load::Loading { id }, "{keys:?}");
            }
            None => assert_eq!(effects, vec![], "{keys:?}"),
        }
        if !again.is_empty() {
            assert_eq!(press(&mut state, &again), vec![], "{keys:?} again");
            assert_eq!(state.history.len(), 3, "{keys:?} again");
        }
    }

    // Each request has a fresh ID.
    let mut state = State::default();
    let ids: Vec<u64> = [GL, GY, GL]
        .iter()
        .map(|keys| one_request(&press(&mut state, keys)).0)
        .collect();
    assert!(ids[0] < ids[1] && ids[1] < ids[2], "{ids:?}");

    // Back: the page under shows its rows, cursors and focus as they were,
    // without a request.
    let mut state = library();
    press(&mut state, &[Tab, Char('j'), Char('j')]);
    let kept = state.page().clone();
    assert_eq!((kept.focus, kept.windows[1].cursor), (1, 2));
    assert_eq!(requests(&press(&mut state, &[Enter])).len(), 1);
    assert_eq!(state.page().kind, PageKind::Album(12));
    assert_eq!(press(&mut state, &[Backspace]), vec![]);
    assert_eq!(state.page(), &kept);
    press(&mut state, &GY);
    assert_eq!(press(&mut state, &[Ctrl('q')]), vec![]);
    assert_eq!(state.page(), &kept);
    // The queue at the bottom is never popped.
    assert_eq!(
        press(&mut state, &[Backspace, Backspace, Ctrl('q')]),
        vec![]
    );
    assert_eq!(kinds(&state), vec![PageKind::Queue]);

    // At most 50 pages above the queue: the 51st push drops the oldest.
    let mut state = State::default();
    for i in 0..51 {
        press(&mut state, if i % 2 == 0 { &GL } else { &GY });
    }
    assert_eq!(state.history.len(), 51);
    assert_eq!(state.history[0].kind, PageKind::Queue);
    assert_eq!(state.history[1].kind, PageKind::FavoriteTracks);
    assert_eq!(state.page().kind, PageKind::Library);
}

/// AC9: a reply applies to the page or window that asked with its ID,
/// also below the top; one with an unknown or answered ID is dropped.
#[test]
fn ac9_reply_by_id() {
    // The library asked (a), then the favorite tracks on top of it (b).
    let setup = || {
        let mut state = State::default();
        let a = one_request(&press(&mut state, &GL)).0;
        let b = one_request(&press(&mut state, &GY)).0;
        (state, a, b)
    };
    enum Who {
        Library,
        Top,
        Unknown,
    }
    type Check = fn(&State);
    let cases: Vec<(&str, Who, Result<LibraryResponse, String>, Check)> = vec![
        (
            "the library's page lands below the top",
            Who::Library,
            Ok(LibraryResponse::Page(library_data())),
            |s| {
                assert_eq!(s.history[1].load, Load::Idle);
                // The pinned row and the three playlists.
                assert_eq!(s.history[1].windows[0].rows.len(), 4);
                assert!(matches!(s.page().load, Load::Loading { .. }));
                assert!(s.page().windows[0].rows.is_empty());
            },
        ),
        (
            "the top's page lands on the top",
            Who::Top,
            Ok(LibraryResponse::Page(fav_data(tracks(1..4), 3))),
            |s| {
                assert_eq!(s.page().load, Load::Idle);
                assert_eq!(s.page().windows[0].rows.len(), 3);
                assert!(matches!(s.history[1].load, Load::Loading { .. }));
            },
        ),
        (
            "an error fails that page only",
            Who::Library,
            Err("Could not reach Tidal: timed out".into()),
            |s| {
                assert_eq!(
                    s.history[1].load,
                    Load::Failed(
                        "Could not load the library: Could not reach Tidal: timed out".into()
                    )
                );
                assert!(matches!(s.page().load, Load::Loading { .. }));
            },
        ),
        (
            "the Collected Tracks' error",
            Who::Top,
            Err("Tidal answered 429: try again in a moment".into()),
            |s| {
                assert_eq!(
                    s.page().load,
                    Load::Failed(
                        "Could not load Collected Tracks: Tidal answered 429: try again in a moment"
                            .into()
                    )
                )
            },
        ),
        (
            "an unknown ID is dropped",
            Who::Unknown,
            Ok(LibraryResponse::Page(library_data())),
            |s| {
                assert!(matches!(s.history[1].load, Load::Loading { .. }));
                assert!(matches!(s.page().load, Load::Loading { .. }));
                assert!(s.history[1].windows[0].rows.is_empty());
            },
        ),
    ];
    for (name, who, result, check) in cases {
        let (mut state, a, b) = setup();
        let id = match who {
            Who::Library => a,
            Who::Top => b,
            Who::Unknown => a + b + 100,
        };
        assert_eq!(
            update(&mut state, Action::LibraryReply { id, result }),
            vec![],
            "{name}"
        );
        check(&state);
    }

    // An album's error is shown as the player words it.
    let mut state = library();
    let (id, _) = one_request(&press(&mut state, &[Key::Tab, Key::Enter]));
    assert_eq!(fail(&mut state, id, "Album 10 was not found"), vec![]);
    assert_eq!(
        state.page().load,
        Load::Failed("Album 10 was not found".into())
    );

    // A second reply with an answered ID is dropped.
    let (mut state, a, _) = setup();
    reply(&mut state, a, LibraryResponse::Page(library_data()));
    let before = state.clone();
    reply(
        &mut state,
        a,
        LibraryResponse::Page(PageData::Library {
            playlists: list(vec![], 0, 0),
            albums: list(vec![], 0, 0),
            artists: list(vec![], 0, 0),
            collected_tracks: Some(362),
        }),
    );
    assert_eq!(state, before);

    // A window's `More` reply lands on that window only, below the top.
    let mut state = State::default();
    open(
        &mut state,
        &GL,
        PageData::Library {
            playlists: list(playlists(0..50), 0, 120),
            albums: list(vec![album(10)], 0, 1),
            artists: list(vec![artist(20)], 0, 1),
            collected_tracks: Some(362),
        },
    );
    let (id, _) = one_request(&press(&mut state, &[Key::Char('G')]));
    press(&mut state, &GY);
    reply(
        &mut state,
        id,
        LibraryResponse::Items(ListItems::Playlists(list(playlists(50..100), 50, 120))),
    );
    let library = &state.history[1];
    // The pinned row and 100 playlists.
    assert_eq!(library.windows[0].rows.len(), 101);
    assert_eq!(library.windows[0].load, Load::Idle);
    assert_eq!(library.windows[1].rows.len(), 1);
    assert!(state.page().windows[0].rows.is_empty());
}

// --- AC10 -----------------------------------------------------------------------

/// AC10: a cursor move within one window height of the last loaded row
/// asks for the next page once; rows are appended skipping known IDs; a
/// short page does not stop later loads; a failed page shows its message
/// and the next move asks again; `G` goes to the last loaded row; *All
/// tracks* asks when first focused; the role filter.
#[test]
fn ac10_scroll_loads() {
    use Key::{Char, Enter, Esc, Tab};
    let more_tracks = |offset| more(ListRef::FavoriteTracks, offset, 100);
    let mut state = State {
        list_height: 5,
        ..State::default()
    };
    open(&mut state, &GY, fav_data(tracks(0..100), 362));
    // Down to row 93: more than a window height above row 99.
    for _ in 0..93 {
        assert_eq!(press(&mut state, &[Char('j')]), vec![]);
    }
    // Row 94 is within 5 rows of row 99: the next page, once.
    let (id, request) = one_request(&press(&mut state, &[Char('j')]));
    assert_eq!(request, more_tracks(100));
    assert_eq!(window(&state, 0).load, Load::Loading { id });
    assert_eq!(press(&mut state, &[Char('j')]), vec![], "asked twice");
    // Appended, skipping the IDs already loaded (98 and 99 again).
    assert_eq!(
        reply(&mut state, id, items_tracks(tracks(98..200), 100, 362)),
        vec![]
    );
    let ids: Vec<u64> = window(&state, 0).tracks().iter().map(|t| t.id.0).collect();
    assert_eq!(ids, (0..200).collect::<Vec<_>>());
    // `G` goes to the last loaded row, and so asks for the next page.
    let (id, request) = one_request(&press(&mut state, &[Char('G')]));
    assert_eq!(window(&state, 0).cursor, 199);
    assert_eq!(request, more_tracks(200));
    // A short page (90 of 100) before the total does not stop the loads.
    reply(&mut state, id, items_tracks(tracks(200..290), 200, 362));
    let (id, request) = one_request(&press(&mut state, &[Char('G')]));
    assert_eq!(request, more_tracks(300));
    // A failed page keeps the rows and shows its message; the next move
    // near the end asks again.
    let message = "Tidal answered 429: try again in a moment";
    assert_eq!(fail(&mut state, id, message), vec![]);
    assert_eq!(window(&state, 0).load, Load::Failed(message.into()));
    assert_eq!(window(&state, 0).rows.len(), 290);
    let (id, request) = one_request(&press(&mut state, &[Char('k')]));
    assert_eq!(request, more_tracks(300));
    // The last page: nothing more to ask.
    reply(&mut state, id, items_tracks(tracks(300..362), 300, 362));
    assert!(window(&state, 0).complete());
    assert_eq!(
        press(&mut state, &[Char('G'), Char('k'), Char('j')]),
        vec![]
    );
    // 290..300 never came (the short page): 352 rows.
    assert_eq!(window(&state, 0).cursor, 351);

    // The page size and each endpoint's largest page:
    // (page size, keys, first page, the request `G` makes)
    let fav = |n: u64, total| fav_data(tracks(0..n), total);
    let lib = |n: u32, total| PageData::Library {
        playlists: list(playlists(0..n), 0, total),
        albums: list(vec![], 0, 0),
        artists: list(vec![], 0, 0),
        collected_tracks: Some(362),
    };
    let cases: Vec<(u32, [Key; 2], PageData, Option<LibraryRequest>)> = vec![
        (100, GY, fav(100, 362), Some(more_tracks(100))),
        (
            30,
            GY,
            fav(30, 362),
            Some(more(ListRef::FavoriteTracks, 30, 30)),
        ),
        (100, GY, fav(100, 100), None),
        (
            100,
            GL,
            lib(50, 120),
            Some(more(ListRef::Playlists, 50, 50)),
        ),
        (20, GL, lib(20, 120), Some(more(ListRef::Playlists, 20, 20))),
    ];
    for (page_size, keys, data, want) in cases {
        let mut state = State {
            page_size,
            ..State::default()
        };
        open(&mut state, &keys, data);
        let got = requests(&press(&mut state, &[Char('G')]));
        assert_eq!(
            got.into_iter().map(|(_, r)| r).collect::<Vec<_>>(),
            want.into_iter().collect::<Vec<_>>(),
            "page size {page_size}, {keys:?}"
        );
    }

    // *All tracks* asks for its first page when first focused, once.
    let mut state = library();
    press(&mut state, &[Tab, Tab]);
    let effects = open(&mut state, &[Enter], artist_data(20));
    assert_eq!(effects, vec![], "credits asked with the page");
    assert_eq!(press(&mut state, &[Tab, Tab]), vec![]);
    let (id, request) = one_request(&press(&mut state, &[Char(']')]));
    assert_eq!(request, more(ListRef::Credits(20), 0, 50));
    // Rows: even IDs performer, odd songwriter, 7 producer.
    let credits: Vec<CreditedTrack> = (0..50)
        .map(|i| CreditedTrack {
            track: track(i),
            roles: vec![match i {
                7 => RoleCategory::Producer,
                i if i % 2 == 0 => RoleCategory::Performer,
                _ => RoleCategory::Songwriter,
            }],
        })
        .collect();
    let page = ListPage {
        items: credits,
        offset: 0,
        total: 548,
        hidden: 37,
        positions: Vec::new(),
        added: Vec::new(),
    };
    reply(
        &mut state,
        id,
        LibraryResponse::Items(ListItems::Credits(page)),
    );
    assert_eq!(state.page().focus, 3);
    assert_eq!(window(&state, 3).title(), "All tracks (548 · 37 hidden)");
    // `f` opens the filter, all checked; `Esc` cancels it.
    assert_eq!(press(&mut state, &[Char('f')]), vec![]);
    assert_eq!(
        state.popup,
        Some(Popup::Roles {
            checked: [true; 4],
            cursor: 0
        })
    );
    assert_eq!(press(&mut state, &[Char(' '), Esc]), vec![]);
    assert_eq!(state.popup, None);
    assert_eq!(window(&state, 3).roles, [true; 4]);
    assert_eq!(window(&state, 3).len(), 50);
    // Performer and Songwriter off: only the producer row is left, near
    // the cursor, so the next page is asked for.
    let effects = press(
        &mut state,
        &[Char('f'), Char(' '), Char('j'), Char(' '), Enter],
    );
    assert_eq!(state.popup, None);
    assert_eq!(window(&state, 3).roles, [false, false, true, true]);
    assert_eq!(window(&state, 3).len(), 1);
    assert_eq!(
        window(&state, 3)
            .selected()
            .and_then(|r| r.track())
            .map(|t| t.id),
        Some(TrackId(7))
    );
    assert_eq!(
        window(&state, 3).title(),
        "All tracks (548 · Producer, Engineer · 37 hidden)"
    );
    let (_, request) = one_request(&effects);
    assert_eq!(request, more(ListRef::Credits(20), 50, 50));
    // `f` is the filter's key in *All tracks* only.
    assert_eq!(press(&mut state, &[Char('['), Char('f')]), vec![]);
    assert_eq!(state.popup, None);
}

// --- AC11 -----------------------------------------------------------------------

/// AC11 (0006 Bugs): the artist page has two panes of two tabs; `Tab`/
/// `BackTab` cycle the panes (landing on each pane's active tab), `[`/`]`
/// cycle the focused pane's tabs, wrapping, and ask *All tracks*' first
/// page when it first shows; on the library they do nothing.
#[test]
fn ac11_artist_panes_and_tabs() {
    use Key::{BackTab, Char, Enter, Tab};
    let mut state = library();
    // Window indices: 0 Top tracks, 1 Albums, 2 Appears on, 3 All tracks.
    open(&mut state, &[Tab, Tab, Enter], artist_data(20));
    assert_eq!(state.page().focus, 0);
    // (key, focused window after it, asks All tracks' first page)
    let steps: Vec<(Key, usize, bool)> = vec![
        (Tab, 1, false),
        (Tab, 0, false),
        (BackTab, 1, false),
        (BackTab, 0, false),
        (Char(']'), 3, true),
        (Tab, 1, false),
        (Char(']'), 2, false),
        (Char(']'), 1, false),
        (Char('['), 2, false),
        (Char('['), 1, false),
        (Tab, 3, false),
        (Char('['), 0, false),
        (Char(']'), 3, false),
        (Char(']'), 0, false),
        (BackTab, 1, false),
        (BackTab, 0, false),
    ];
    for (key, focus, asks) in steps {
        let effects = press(&mut state, &[key]);
        assert_eq!(state.page().focus, focus, "{key:?}");
        if asks {
            let (_, request) = one_request(&effects);
            assert_eq!(request, more(ListRef::Credits(20), 0, 50), "{key:?}");
        } else {
            assert_eq!(effects, vec![], "{key:?}");
        }
    }
    // On the library `[` and `]` do nothing.
    let mut library = library();
    assert_eq!(press(&mut library, &[Char('['), Char(']')]), vec![]);
    assert_eq!(library.page().focus, 0);
}

/// AC11: `Tab`/`BackTab` cycle the focus, wrapping; cursor keys move the
/// focused window's cursor only, clamped; cursors survive leaving the
/// page; a loading, failed or empty window ignores them.
#[test]
fn ac11_windows_and_cursors() {
    use Key::{BackTab, Backspace, Char, Ctrl, Down, Enter, PageDown, PageUp, Tab, Up};
    // Three rows in every window: the pinned row and two playlists.
    let mut data = library_data();
    if let PageData::Library { playlists, .. } = &mut data {
        playlists.items.truncate(2);
        playlists.total = 2;
    }
    let mut state = State::default();
    open(&mut state, &GL, data);
    for (key, focus) in [
        (Tab, 1),
        (Tab, 2),
        (Tab, 0),
        (BackTab, 2),
        (BackTab, 1),
        (BackTab, 0),
    ] {
        assert_eq!(press(&mut state, &[key]), vec![], "{key:?}");
        assert_eq!(state.page().focus, focus, "{key:?}");
    }

    state.list_height = 2;
    let cursors = |s: &State| {
        s.page()
            .windows
            .iter()
            .map(|w| w.cursor)
            .collect::<Vec<_>>()
    };
    // (keys, every window's cursor after them), in sequence
    let steps: Vec<(Vec<Key>, [usize; 3])> = vec![
        (vec![Char('j')], [1, 0, 0]),
        (vec![Down], [2, 0, 0]),
        (vec![Char('j')], [2, 0, 0]),
        (vec![Char('k')], [1, 0, 0]),
        (vec![Up], [0, 0, 0]),
        (vec![Up], [0, 0, 0]),
        (vec![Char('G')], [2, 0, 0]),
        (vec![Char('g'), Char('g')], [0, 0, 0]),
        (vec![PageDown], [2, 0, 0]),
        (vec![PageUp], [0, 0, 0]),
        (vec![Ctrl('f')], [2, 0, 0]),
        (vec![Ctrl('b')], [0, 0, 0]),
        (vec![Tab, Char('j')], [0, 1, 0]),
        (vec![Tab, Char('G')], [0, 1, 2]),
    ];
    for (keys, want) in steps {
        assert_eq!(press(&mut state, &keys), vec![], "{keys:?}");
        assert_eq!(cursors(&state), want, "{keys:?}");
    }
    // Leaving the page and coming back keeps cursors and focus.
    press(&mut state, &[Enter]);
    assert_eq!(state.page().kind, PageKind::Artist(22));
    press(&mut state, &[Backspace]);
    assert_eq!(cursors(&state), [0, 1, 2]);
    assert_eq!(state.page().focus, 2);

    // A loading, failed or empty window ignores the cursor keys; a page
    // with one window keeps its focus.
    let keys = [Char('j'), Char('G'), PageDown, Down, Tab];
    let mut loading = State::default();
    let (id, _) = one_request(&press(&mut loading, &GY));
    assert_eq!(press(&mut loading, &keys), vec![]);
    assert_eq!((window(&loading, 0).cursor, loading.page().focus), (0, 0));
    fail(&mut loading, id, "Could not reach Tidal: down");
    assert_eq!(press(&mut loading, &keys), vec![]);
    assert_eq!(window(&loading, 0).cursor, 0);
    let mut empty = State::default();
    open(&mut empty, &GY, fav_data(vec![], 0));
    assert_eq!(press(&mut empty, &keys), vec![]);
    assert_eq!(window(&empty, 0).cursor, 0);
    assert_eq!(window(&empty, 0).empty_message(), "No collected tracks yet");
}

// --- AC12 -----------------------------------------------------------------------

/// AC12: every row of "Playing and queueing from a page".
#[test]
fn ac12_play_and_queue() {
    use Key::{Char, Ctrl, Enter, Esc, Tab};
    // `Enter` on track i of a whole list: the list in page order, never
    // sorted, from i.
    let order = [5, 3, 9, 1, 7];
    for start in 0..order.len() {
        let mut state = State::default();
        open(&mut state, &GY, fav_data(tracks(order), 5));
        press(&mut state, &vec![Char('j'); start]);
        assert_eq!(
            outs(&press(&mut state, &[Enter])),
            send(Command::LoadQueue {
                tracks: tracks(order),
                start
            }),
            "start {start}"
        );
    }

    // A partly loaded list: the rest first, then one `LoadQueue`.
    let mut state = State::default();
    open(&mut state, &GY, fav_data(tracks(0..100), 250));
    press(&mut state, &[Char('j'), Char('j'), Char('j')]);
    let (id, request) = one_request(&press(&mut state, &[Enter]));
    assert_eq!(request, more(ListRef::FavoriteTracks, 100, 100));
    assert_eq!(state.message(), Some("Loading 100 of 250…"));
    let effects = reply(&mut state, id, items_tracks(tracks(100..200), 100, 250));
    let (id, request) = one_request(&effects);
    assert_eq!(request, more(ListRef::FavoriteTracks, 200, 100));
    assert_eq!(state.message(), Some("Loading 200 of 250…"));
    let effects = reply(&mut state, id, items_tracks(tracks(200..250), 200, 250));
    assert_eq!(
        outs(&effects),
        send(Command::LoadQueue {
            tracks: tracks(0..250),
            start: 3
        })
    );
    assert_eq!(state.whole_list, None);
    assert_eq!(state.message(), None);
    assert_eq!(press(&mut state, &[Char('k')]), vec![], "sent twice");

    // `Esc` while loading cancels: nothing is sent.
    let mut state = State::default();
    open(&mut state, &GY, fav_data(tracks(0..100), 250));
    let (id, _) = one_request(&press(&mut state, &[Enter]));
    assert_eq!(press(&mut state, &[Esc]), vec![]);
    assert_eq!((state.whole_list.clone(), state.message()), (None, None));
    let effects = reply(&mut state, id, items_tracks(tracks(100..200), 100, 250));
    assert!(
        !outs(&effects).iter().any(|o| matches!(o, Out::Send(_))),
        "{effects:?}"
    );

    // Above 40 000 tracks: refused, nothing asked or sent.
    let mut state = State::default();
    open(&mut state, &GY, fav_data(tracks(0..100), 40_001));
    assert_eq!(press(&mut state, &[Enter]), vec![]);
    assert_eq!(
        state.message(),
        Some("Too many tracks to queue at once (40 001)")
    );
    assert_eq!(state.whole_list, None);

    // `Z`/`C-z`: (page, keys, what is sent)
    let fav = || {
        let mut state = State::default();
        open(&mut state, &GY, fav_data(tracks([4, 6]), 2));
        state
    };
    type Case = (fn() -> State, Vec<Key>, Vec<Out>);
    let cases: Vec<Case> = vec![
        (
            fav,
            vec![Char('Z')],
            send(open_items(Item::Track(TrackId(4)), InsertAt::End)),
        ),
        (
            fav,
            vec![Char('j'), Ctrl('z')],
            send(open_items(Item::Track(TrackId(6)), InsertAt::End)),
        ),
        (
            library,
            vec![Char('Z')],
            send(open_items(Item::Playlist("p1".into()), InsertAt::End)),
        ),
        (
            library,
            vec![Tab, Ctrl('z')],
            send(open_items(Item::Album(10), InsertAt::End)),
        ),
        (library, vec![Tab, Tab, Char('Z')], vec![]),
        (library, vec![Tab, Tab, Ctrl('z')], vec![]),
        (fav, vec![Char('d'), Char('d')], vec![]),
    ];
    for (setup, keys, want) in cases {
        let mut state = setup();
        assert_eq!(outs(&press(&mut state, &keys)), want, "{keys:?}");
    }

    // The queue: `d d` asks, and `y` removes the entry under the cursor,
    // by ID (spec 0019); `Enter` plays it (0004).
    let mut state = with_queue(&[7, 3, 9], Some(3));
    assert_eq!(press(&mut state, &[Char('d'), Char('d')]), vec![]);
    assert_eq!(
        outs(&press(&mut state, &[Char('y')])),
        send(Command::RemoveFromQueue(EntryId(3)))
    );
    assert_eq!(
        press(&mut state, &[Char('j'), Char('d'), Char('d')]),
        vec![]
    );
    assert_eq!(
        outs(&press(&mut state, &[Char('y')])),
        send(Command::RemoveFromQueue(EntryId(9)))
    );
    assert_eq!(
        outs(&press(&mut state, &[Enter])),
        send(Command::PlayEntry(EntryId(9)))
    );
    // `d d` on an empty queue does nothing.
    let mut empty = State::default();
    assert_eq!(press(&mut empty, &[Char('d'), Char('d')]), vec![]);
    assert_eq!(empty.popup, None);
}

// --- AC13 -----------------------------------------------------------------------

/// Favorite tracks: track 1 with two artists, track 2 without an album.
fn fav_page() -> State {
    let mut one = track(1);
    one.artists.push(artist(21));
    let mut two = track(2);
    two.album = None;
    let mut state = State::default();
    open(&mut state, &GY, fav_data(vec![one, two], 2));
    state
}

/// The playlist page of p1 (`own`), tracks 4 and 6, ETag `e1`.
fn playlist_page(own: bool) -> State {
    let mut state = library();
    open(
        &mut state,
        &[Key::Enter],
        playlist_data("p1", "Mine", own, &[4, 6]),
    );
    state
}

/// AC13: the actions per item kind and order; `Enter` runs one and
/// closes the popup; `Esc` closes it; while open no other key acts.
#[test]
fn ac13_actions_popup() {
    use Key::{Char, Ctrl, Esc, Tab};
    use MenuAction as M;
    let fav_track = |id| M::AddFavorite(FavoriteKind::Track, id);
    let unfav_track = |id| M::RemoveFavorite(FavoriteKind::Track, id);
    let mut one = track(1);
    one.artists.push(artist(21));
    let mut two = track(2);
    two.album = None;
    let copy = |item| M::CopyLink(Link::Item(item));
    let browse_track = |t: &Track| {
        let id = t.id.to_string();
        let mut actions: Vec<M> = t.album.iter().map(|a| M::GoToAlbum(a.id)).collect();
        actions.extend(t.artists.iter().cloned().map(M::GoToArtist));
        actions.push(M::GoToRadio(PageKind::TrackRadio(t.id.0)));
        actions.extend([
            M::AddToQueue(Item::Track(t.id)),
            M::PlayNext(Item::Track(t.id)),
            fav_track(id.clone()),
            unfav_track(id),
            M::AddToPlaylist(TrackSource::Tracks(vec![t.clone()])),
            // Spec 0030: *Copy link* last.
            copy(Item::Track(t.id)),
        ]);
        actions
    };
    let mut own_playlist_track = browse_track(&track(6));
    own_playlist_track.insert(
        own_playlist_track.len() - 1,
        M::RemoveFromPlaylist {
            uuid: "p1".into(),
            title: "Mine".into(),
            index: 1,
            etag: Some("e1".into()),
        },
    );
    let entry = track(103);
    let queue_entry = vec![
        M::GoToAlbum(10),
        M::GoToArtist(artist(20)),
        M::GoToRadio(PageKind::TrackRadio(103)),
        M::PlayNext(Item::Track(TrackId(103))),
        M::RemoveFromQueue(EntryId(3)),
        fav_track("103".into()),
        unfav_track("103".into()),
        M::AddToPlaylist(TrackSource::Tracks(vec![entry.clone()])),
        copy(Item::Track(TrackId(103))),
    ];
    let mut playing = queue_entry.clone();
    playing.remove(3);
    let album_row = vec![
        M::Open(PageKind::Album(10)),
        M::GoToArtist(artist(20)),
        M::GoToArtist(artist(21)),
        M::AddToQueue(Item::Album(10)),
        M::PlayNext(Item::Album(10)),
        M::AddFavorite(FavoriteKind::Album, "10".into()),
        M::RemoveFavorite(FavoriteKind::Album, "10".into()),
        M::AddToPlaylist(TrackSource::Album(10)),
        copy(Item::Album(10)),
    ];
    let p1 = Item::Playlist("p1".into());
    let p2 = Item::Playlist("p2".into());
    let queue = || with_queue(&[7, 3, 9], Some(3));
    let fav_playing = || {
        let mut state = fav_page();
        update(
            &mut state,
            Action::Player(protocol::Event::Player(snapshot(&[7, 3, 9], Some(3)))),
        );
        state
    };

    // (name, page, keys, the popup's title and actions)
    type Case = (
        &'static str,
        fn() -> State,
        Vec<Key>,
        Option<(String, Vec<M>)>,
    );
    let cases: Vec<Case> = vec![
        (
            "track with two artists",
            fav_page,
            GA.to_vec(),
            Some(("T1".into(), browse_track(&one))),
        ),
        (
            "C-Space",
            fav_page,
            vec![Ctrl(' ')],
            Some(("T1".into(), browse_track(&one))),
        ),
        (
            "track without an album",
            fav_page,
            vec![Char('j'), Char('g'), Char('a')],
            Some(("T2".into(), browse_track(&two))),
        ),
        (
            "own playlist's track",
            || playlist_page(true),
            vec![Char('j'), Ctrl(' ')],
            Some(("T6".into(), own_playlist_track)),
        ),
        (
            "followed playlist's track",
            || playlist_page(false),
            vec![Char('j'), Ctrl(' ')],
            Some(("T6".into(), browse_track(&track(6)))),
        ),
        (
            "album",
            library,
            vec![Tab, Ctrl(' ')],
            Some(("Al10".into(), album_row)),
        ),
        (
            "own playlist",
            library,
            vec![Ctrl(' ')],
            Some((
                "Mine".into(),
                vec![
                    M::Open(PageKind::Playlist("p1".into())),
                    M::AddToQueue(p1.clone()),
                    M::PlayNext(p1),
                    M::RenamePlaylist {
                        uuid: "p1".into(),
                        title: "Mine".into(),
                    },
                    M::EditDescription {
                        uuid: "p1".into(),
                        title: "Mine".into(),
                        description: String::new(),
                    },
                    M::SetPublic {
                        uuid: "p1".into(),
                        title: "Mine".into(),
                        public: true,
                    },
                    // Spec 0032: a playlist that is not tracking.
                    M::TrackArtists(crate::ui::tracking::TrackedPlaylist {
                        uuid: "p1".into(),
                        title: "Mine".into(),
                        description: String::new(),
                    }),
                    M::DeletePlaylist {
                        uuid: "p1".into(),
                        title: "Mine".into(),
                    },
                    copy(Item::Playlist("p1".into())),
                ],
            )),
        ),
        (
            "followed playlist",
            library,
            vec![Char('j'), Ctrl(' ')],
            Some((
                "Theirs".into(),
                vec![
                    M::Open(PageKind::Playlist("p2".into())),
                    M::AddToQueue(p2.clone()),
                    M::PlayNext(p2),
                    M::AddFavorite(FavoriteKind::Playlist, "p2".into()),
                    M::RemoveFavorite(FavoriteKind::Playlist, "p2".into()),
                    copy(Item::Playlist("p2".into())),
                ],
            )),
        ),
        (
            "artist",
            library,
            vec![Tab, Tab, Ctrl(' ')],
            Some((
                "Ar20".into(),
                vec![
                    M::Open(PageKind::Artist(20)),
                    M::GoToRadio(PageKind::ArtistRadio(20)),
                    M::TrackInPlaylist(ArtistRef {
                        id: 20,
                        name: "Ar20".into(),
                    }),
                    M::AddFavorite(FavoriteKind::Artist, "20".into()),
                    M::RemoveFavorite(FavoriteKind::Artist, "20".into()),
                    M::CopyLink(Link::Artist(20)),
                ],
            )),
        ),
        (
            "queue entry",
            queue,
            GA.to_vec(),
            Some(("T103".into(), queue_entry)),
        ),
        (
            "the playing track, from a page",
            fav_playing,
            vec![Char('a')],
            Some(("T103".into(), playing)),
        ),
        ("nothing playing", fav_page, vec![Char('a')], None),
    ];
    for (name, setup, keys, want) in cases {
        let mut state = setup();
        assert_eq!(press(&mut state, &keys), vec![], "{name}");
        let got = state.popup.clone().map(|popup| match popup {
            Popup::Actions {
                title,
                actions,
                cursor,
            } => {
                assert_eq!(cursor, 0, "{name}");
                (title, actions)
            }
            other => panic!("{name}: {other:?}"),
        });
        assert_eq!(got, want, "{name}");
    }

    // `Enter` runs the action and closes the popup:
    // (page, keys that open the popup, label, what is asked, the page on top)
    type Run = (fn() -> State, Vec<Key>, &'static str, Vec<Out>, PageKind);
    let runs: Vec<Run> = vec![
        (
            fav_page,
            GA.to_vec(),
            "Go to album",
            vec![Out::Library(LibraryRequest::Page(PageRequest::Album(10)))],
            PageKind::Album(10),
        ),
        (
            fav_page,
            GA.to_vec(),
            "Go to artist: Ar21",
            vec![Out::Library(LibraryRequest::Page(PageRequest::Artist(21)))],
            PageKind::Artist(21),
        ),
        (
            fav_page,
            GA.to_vec(),
            "Add to queue",
            send(open_items(Item::Track(TrackId(1)), InsertAt::End)),
            PageKind::FavoriteTracks,
        ),
        (
            fav_page,
            GA.to_vec(),
            "Play next",
            send(open_items(Item::Track(TrackId(1)), InsertAt::Next)),
            PageKind::FavoriteTracks,
        ),
        (
            fav_page,
            GA.to_vec(),
            "Add to Collected Tracks",
            vec![Out::Library(LibraryRequest::AddFavorite(
                FavoriteKind::Track,
                "1".into(),
            ))],
            PageKind::FavoriteTracks,
        ),
        (
            fav_page,
            GA.to_vec(),
            "Remove from Collected Tracks",
            vec![Out::Library(LibraryRequest::RemoveFavorite(
                FavoriteKind::Track,
                "1".into(),
            ))],
            PageKind::FavoriteTracks,
        ),
        (
            library,
            vec![Tab, Ctrl(' ')],
            "Add to collection",
            vec![Out::Library(LibraryRequest::AddFavorite(
                FavoriteKind::Album,
                "10".into(),
            ))],
            PageKind::Library,
        ),
        (
            library,
            vec![Tab, Tab, Ctrl(' ')],
            "Open",
            vec![Out::Library(LibraryRequest::Page(PageRequest::Artist(20)))],
            PageKind::Artist(20),
        ),
        (
            library,
            vec![Ctrl(' ')],
            "Play next",
            send(open_items(Item::Playlist("p1".into()), InsertAt::Next)),
            PageKind::Library,
        ),
        (
            queue,
            GA.to_vec(),
            "Remove from queue",
            send(Command::RemoveFromQueue(EntryId(3))),
            PageKind::Queue,
        ),
    ];
    for (setup, keys, label, want, top) in runs {
        let mut state = setup();
        let got = run_action(&mut state, &keys, label);
        // The removals ask first (spec 0019).
        let got = if matches!(state.popup, Some(Popup::Confirm { .. })) {
            assert_eq!(got, vec![], "{label}: asks first");
            press(&mut state, &[Char('y')])
        } else {
            got
        };
        assert_eq!(outs(&got), want, "{label}");
        assert_eq!(state.popup, None, "{label}");
        assert_eq!(state.page().kind, top, "{label}");
    }

    // `j`/`k` move, clamped; `Esc` closes with no effect; while open no
    // other key acts.
    let mut state = fav_page();
    press(&mut state, &GA);
    let cursor = |s: &State| match &s.popup {
        Some(Popup::Actions { cursor, .. }) => *cursor,
        other => panic!("{other:?}"),
    };
    assert_eq!(press(&mut state, &[Char('k')]), vec![]);
    assert_eq!(cursor(&state), 0);
    press(&mut state, &[Char('j'); 20]);
    // Ten entries, *Copy link* the last (spec 0030).
    assert_eq!(cursor(&state), 9);
    let before = state.clone();
    assert_eq!(
        press(
            &mut state,
            &[Char(' '), Char('n'), Char('q'), Char('z'), Tab, Ctrl('c')]
        ),
        vec![]
    );
    assert_eq!(state, before);
    assert_eq!(press(&mut state, &[Esc]), vec![]);
    assert_eq!(state.popup, None);
    assert_eq!(state.page().kind, PageKind::FavoriteTracks);
}

// --- AC14 -----------------------------------------------------------------------

/// Queue, Library, playlist Mine (p1, own, tracks 4 and 6, ETag e1),
/// favorite tracks 1 and 6 on top.
fn editing() -> State {
    let mut state = playlist_page(true);
    open(&mut state, &GY, fav_data(tracks([1, 6]), 2));
    state
}

/// Runs *Add to playlist…* from `keys`, answers the playlists with Mine
/// (own), Theirs (followed) and Other (own), and checks the list.
fn add_to_playlist(state: &mut State, keys: &[Key]) {
    let effects = run_action(state, keys, "Add to playlist…");
    let (id, request) = one_request(&effects);
    assert_eq!(request, more(ListRef::Playlists, 0, 50));
    let answer = list(
        vec![
            playlist("p1", "Mine", true),
            playlist("p2", "Theirs", false),
            playlist("p3", "Other", true),
        ],
        0,
        3,
    );
    assert_eq!(
        reply(
            state,
            id,
            LibraryResponse::Items(ListItems::Playlists(answer))
        ),
        vec![]
    );
    let popup = state.popup.as_ref().expect("the playlists popup");
    let titles: Vec<&str> = popup
        .own_playlists()
        .iter()
        .map(|p| p.title.as_str())
        .collect();
    assert_eq!(titles, ["Mine", "Other"]);
}

/// Answers the one request among `effects` with `response`.
fn answer(state: &mut State, effects: &[Effect], response: LibraryResponse) -> Vec<Effect> {
    let (id, _) = one_request(effects);
    reply(state, id, response)
}

fn page(request: PageRequest) -> Out {
    Out::Library(LibraryRequest::Page(request))
}

fn add(uuid: &str, ids: &[u64], allow_duplicates: bool) -> Out {
    Out::Library(LibraryRequest::AddToPlaylist {
        uuid: uuid.into(),
        tracks: ids.iter().copied().map(TrackId).collect(),
        allow_duplicates,
    })
}

/// AC14: playlist editing and favorites in the model: requests, questions,
/// messages and re-fetches.
#[test]
fn ac14_playlist_editing() {
    use Key::{Backspace, Char, Ctrl, Enter, Esc, Tab};
    type Scenario = (&'static str, fn());
    let scenarios: Vec<Scenario> = vec![
        ("add a track to an own playlist", || {
            let mut state = editing();
            add_to_playlist(&mut state, &GA);
            let effects = press(&mut state, &[Char('j'), Enter]);
            assert_eq!(outs(&effects), vec![add("p1", &[1], false)]);
            assert_eq!(state.popup, None);
            // Success: the message, and the playlist's page fetched again.
            let effects = answer(&mut state, &effects, LibraryResponse::Done);
            assert_eq!(state.message(), Some("Added 1 track to Mine"));
            assert_eq!(
                outs(&effects),
                vec![page(PageRequest::Playlist("p1".into()))]
            );
            assert!(matches!(state.history[2].load, Load::Loading { .. }));
        }),
        ("a duplicate asks first", || {
            let mut state = editing();
            add_to_playlist(&mut state, &[Char('j'), Char('g'), Char('a')]);
            assert_eq!(press(&mut state, &[Char('j'), Enter]), vec![]);
            assert_eq!(
                state.popup,
                Some(Popup::Confirm {
                    question: "Already in Mine: add again? (y/n)".into(),
                    on_yes: Confirmed::AddToPlaylist {
                        uuid: "p1".into(),
                        title: "Mine".into(),
                        tracks: tracks([6]),
                    },
                    scroll: 0,
                })
            );
            // Other keys do nothing; `n` sends nothing.
            assert_eq!(
                press(&mut state, &[Char('x'), Char('q'), Char('n')]),
                vec![]
            );
            assert_eq!(state.popup, None);
            // `y` adds it again.
            add_to_playlist(&mut state, &[Char('g'), Char('a')]);
            press(&mut state, &[Char('j'), Enter]);
            assert_eq!(
                outs(&press(&mut state, &[Char('y')])),
                vec![add("p1", &[6], true)]
            );
            assert_eq!(state.popup, None);
        }),
        ("a new playlist", || {
            let mut state = editing();
            add_to_playlist(&mut state, &GA);
            assert_eq!(press(&mut state, &[Enter]), vec![]);
            assert!(matches!(state.popup, Some(Popup::NewPlaylist { .. })));
            press(&mut state, &typed("Roadd"));
            press(&mut state, &[Backspace]);
            press(&mut state, &[Enter]);
            let effects = press(&mut state, &[Enter]);
            assert_eq!(
                outs(&effects),
                vec![Out::Library(LibraryRequest::CreatePlaylist {
                    title: "Road".into(),
                    description: String::new(),
                })]
            );
            assert_eq!(state.popup, None);
            let created = LibraryResponse::Created(playlist("p9", "Road", true));
            let effects = answer(&mut state, &effects, created);
            assert_eq!(state.message(), Some("Created Road"));
            let got = outs(&effects);
            assert_eq!(got.len(), 2, "{got:?}");
            assert!(got.contains(&add("p9", &[1], false)), "{got:?}");
            assert!(got.contains(&page(PageRequest::Library)), "{got:?}");
            // An empty name: nothing.
            add_to_playlist(&mut state, &GA);
            assert_eq!(press(&mut state, &[Enter, Char(' '), Enter]), vec![]);
            assert_eq!(state.popup, None);
            // `Esc` closes the name prompt.
            add_to_playlist(&mut state, &GA);
            assert_eq!(press(&mut state, &[Enter, Char('x'), Esc]), vec![]);
            assert_eq!(state.popup, None);
        }),
        ("an album's tracks, fetched whole first", || {
            let mut state = library();
            add_to_playlist(&mut state, &[Tab, Ctrl(' ')]);
            let effects = press(&mut state, &[Char('j'), Enter]);
            let (id, request) = one_request(&effects);
            assert_eq!(request, more(ListRef::AlbumTracks(10), 0, 100));
            let effects = reply(&mut state, id, items_tracks(tracks(1..4), 0, 3));
            assert_eq!(outs(&effects), vec![add("p1", &[1, 2, 3], false)]);
            answer(&mut state, &effects, LibraryResponse::Done);
            assert_eq!(state.message(), Some("Added 3 tracks to Mine"));
        }),
        ("remove from an own playlist", || {
            let mut state = playlist_page(true);
            let asked = run_action(
                &mut state,
                &[Char('j'), Ctrl(' ')],
                "Remove from this playlist",
            );
            assert_eq!(asked, vec![], "asks first (spec 0019)");
            let effects = press(&mut state, &[Char('y')]);
            assert_eq!(
                outs(&effects),
                vec![Out::Library(LibraryRequest::RemoveFromPlaylist {
                    uuid: "p1".into(),
                    indices: vec![1],
                    etag: "e1".into(),
                })]
            );
            let effects = answer(&mut state, &effects, LibraryResponse::Done);
            assert_eq!(state.message(), Some("Removed from Mine"));
            assert_eq!(
                outs(&effects),
                vec![page(PageRequest::Playlist("p1".into()))]
            );
        }),
        ("a removal refused because the playlist changed", || {
            let mut state = playlist_page(true);
            let asked = run_action(&mut state, &[Ctrl(' ')], "Remove from this playlist");
            assert_eq!(asked, vec![], "asks first (spec 0019)");
            let effects = press(&mut state, &[Char('y')]);
            let (id, _) = one_request(&effects);
            let effects = fail(&mut state, id, PLAYLIST_CHANGED);
            assert_eq!(state.message(), Some(PLAYLIST_CHANGED));
            assert_eq!(
                outs(&effects),
                vec![page(PageRequest::Playlist("p1".into()))]
            );
        }),
        ("delete an own playlist", || {
            let mut state = library();
            assert_eq!(
                run_action(&mut state, &[Ctrl(' ')], "Delete playlist"),
                vec![]
            );
            assert_eq!(
                state.popup,
                Some(Popup::Confirm {
                    question: "Delete Mine? (y/n)".into(),
                    on_yes: Confirmed::DeletePlaylist {
                        uuid: "p1".into(),
                        title: "Mine".into(),
                    },
                    scroll: 0,
                })
            );
            let effects = press(&mut state, &[Char('y')]);
            assert_eq!(
                outs(&effects),
                vec![Out::Library(LibraryRequest::DeletePlaylist {
                    uuid: "p1".into()
                })]
            );
            let effects = answer(&mut state, &effects, LibraryResponse::Done);
            assert_eq!(state.message(), Some("Deleted Mine"));
            assert_eq!(outs(&effects), vec![page(PageRequest::Library)]);
        }),
        ("favorites: messages and re-fetches", || {
            let mut state = editing();
            let effects = run_action(&mut state, &GA, "Add to Collected Tracks");
            let effects = answer(&mut state, &effects, LibraryResponse::Done);
            assert_eq!(state.message(), Some("Added to Collected Tracks"));
            // The library is in the history: its pinned count follows
            // (spec 0028 AC9).
            assert_eq!(
                outs(&effects),
                vec![
                    page(PageRequest::FavoriteTracks),
                    page(PageRequest::Library)
                ]
            );
            let mut state = library();
            let asked = run_action(&mut state, &[Tab, Ctrl(' ')], "Remove from collection");
            assert_eq!(asked, vec![], "asks first (spec 0019)");
            let effects = press(&mut state, &[Char('y')]);
            let effects = answer(&mut state, &effects, LibraryResponse::Done);
            assert_eq!(state.message(), Some("Removed from collection"));
            assert_eq!(outs(&effects), vec![page(PageRequest::Library)]);
        }),
        ("an error sets the message and changes nothing", || {
            let mut state = editing();
            let effects = run_action(&mut state, &GA, "Add to Collected Tracks");
            let (id, _) = one_request(&effects);
            let before = state.history.clone();
            assert_eq!(fail(&mut state, id, "Could not reach Tidal: down"), vec![]);
            assert_eq!(state.message(), Some("Could not reach Tidal: down"));
            assert_eq!(state.history, before);
        }),
    ];
    for (name, scenario) in scenarios {
        eprintln!("ac14: {name}");
        scenario();
    }
}

// --- AC15 -----------------------------------------------------------------------

/// AC15: `Esc` with nothing open emits nothing and changes nothing; `q`
/// and `C-c` quit; `Esc` closes a popup or the prompt and cancels a
/// whole-list load.
#[test]
fn ac15_esc_and_quit() {
    use Key::{Char, Ctrl, Enter, Esc};
    let pages: Vec<fn() -> State> = vec![State::default, || with_queue(&[1, 2], Some(1)), library];
    for setup in pages {
        let mut state = setup();
        let before = state.clone();
        assert_eq!(press(&mut state, &[Esc]), vec![]);
        assert_eq!(state, before);
        assert_eq!(press(&mut state.clone(), &[Char('q')]), vec![Effect::Quit]);
        assert_eq!(press(&mut state.clone(), &[Ctrl('c')]), vec![Effect::Quit]);
    }
    // (state, keys that open something, what is open)
    let mut state = library();
    press(&mut state, &[Ctrl(' ')]);
    assert!(state.popup.is_some());
    assert_eq!(press(&mut state, &[Esc]), vec![]);
    assert_eq!(state.popup, None);
    press(&mut state, &[Char('o')]);
    assert!(state.prompt.is_some());
    assert_eq!(press(&mut state, &[Esc]), vec![]);
    assert_eq!(state.prompt, None);
    let mut state = State::default();
    open(&mut state, &GY, fav_data(tracks(0..100), 250));
    assert_eq!(requests(&press(&mut state, &[Enter])).len(), 1);
    assert!(state.whole_list.is_some());
    assert_eq!(press(&mut state, &[Esc]), vec![]);
    assert_eq!(state.whole_list, None);
}

// --- AC16 -----------------------------------------------------------------------

/// AC16: while disconnected nothing is asked or sent, pages open failed,
/// pending loads fail, history and cursors work; the first `Welcome` after
/// re-fetches the top page if it failed that way; a session-expired error
/// shows in the page and the page can be opened again once restored.
#[test]
fn ac16_disconnected_and_login() {
    use Key::{Backspace, Char, Ctrl, Enter};
    let welcome = || Action::Welcome {
        snapshot: snapshot(&[1], Some(1)),
        login_required: false,
    };
    for (shut_down, message) in [(false, DISCONNECTED), (true, SHUT_DOWN)] {
        // A pending page load and a pending `More` fail with the message.
        let mut state = State {
            list_height: 1,
            ..State::default()
        };
        open(&mut state, &GY, fav_data(tracks(0..3), 300));
        let (more_id, _) = one_request(&press(&mut state, &[Char('j')]));
        let (page_id, _) = one_request(&press(&mut state, &GL));
        assert_eq!(
            update(&mut state, Action::Disconnected { shut_down }),
            vec![]
        );
        assert_eq!(state.page().load, Load::Failed(message.into()), "{message}");
        assert_eq!(
            state.history[1].windows[0].load,
            Load::Failed(message.into())
        );
        // Their late replies are dropped.
        reply(&mut state, page_id, LibraryResponse::Page(library_data()));
        reply(&mut state, more_id, items_tracks(tracks(3..6), 3, 300));
        assert_eq!(state.page().load, Load::Failed(message.into()));
        assert_eq!(state.history[1].windows[0].rows.len(), 3);

        // Opening a new page: failed, no request.
        assert_eq!(press(&mut state, &GY), vec![]);
        assert_eq!(state.page().kind, PageKind::FavoriteTracks);
        assert_eq!(state.page().load, Load::Failed(message.into()));
        // History and cursors work.
        assert_eq!(press(&mut state, &[Backspace, Backspace]), vec![]);
        assert_eq!(state.page().kind, PageKind::FavoriteTracks);
        assert_eq!(state.page().load, Load::Idle);
        assert_eq!(
            press(&mut state, &[Char('j'), Char('k'), Char('j')]),
            vec![]
        );
        assert_eq!(window(&state, 0).cursor, 2);
        // `Enter`, `Z` and the popup's actions emit nothing; `d d` asks
        // (spec 0019 AC10) and `y` sends nothing while disconnected.
        assert_eq!(press(&mut state, &[Enter, Char('Z'), Ctrl('z')]), vec![]);
        assert_eq!(press(&mut state, &[Char('d'), Char('d')]), vec![]);
        assert!(asked(&state).is_some(), "d d asks");
        assert_eq!(press(&mut state, &[Char('y')]), vec![]);
        assert!(state.writes.is_empty());
        for label in ["Add to queue", "Add to Collected Tracks", "Go to album"] {
            assert_eq!(run_action(&mut state, &GA, label), vec![], "{label}");
            if label == "Go to album" {
                assert_eq!(state.page().load, Load::Failed(message.into()));
                press(&mut state, &[Backspace]);
            }
        }

        // The first `Welcome` re-fetches the top page that failed that way.
        press(&mut state, &GL);
        let effects = update(&mut state, welcome());
        let (_, request) = one_request(&effects);
        assert_eq!(request, LibraryRequest::Page(PageRequest::Library));
        assert!(matches!(state.page().load, Load::Loading { .. }));
        // A page that did not fail is not fetched again.
        let mut state = library();
        update(&mut state, Action::Disconnected { shut_down });
        assert_eq!(update(&mut state, welcome()), vec![]);
        // Only the top: a failed page below it waits.
        let mut state = State::default();
        update(&mut state, Action::Disconnected { shut_down });
        press(&mut state, &GL);
        state.connection = super::super::Connection::Connected;
        open(&mut state, &GY, fav_data(tracks(0..1), 1));
        update(&mut state, Action::Disconnected { shut_down });
        assert_eq!(update(&mut state, welcome()), vec![]);
    }

    // Spec 0021: the lyrics page. Disconnected, it opens failed with no
    // request, a pending load fails, and the first `Welcome` fetches the
    // page again.
    for (shut_down, message) in [(false, DISCONNECTED), (true, SHUT_DOWN)] {
        let mut state = with_queue(&[1], Some(1));
        let (id, _) = one_request(&press(&mut state, &[Char('l')]));
        update(&mut state, Action::Disconnected { shut_down });
        assert_eq!(state.page().kind, PageKind::Lyrics);
        assert_eq!(state.page().load, Load::Failed(message.into()), "{message}");
        let late = LibraryResponse::Page(PageData::Lyrics {
            track: 101,
            lyrics: None,
        });
        reply(&mut state, id, late);
        assert_eq!(
            state.page().load,
            Load::Failed(message.into()),
            "late reply"
        );
        // Back, then open again: no request, failed.
        press(&mut state, &[Backspace]);
        assert_eq!(press(&mut state, &[Char('l')]), vec![], "{message}");
        assert_eq!(state.page().load, Load::Failed(message.into()), "{message}");
        let (_, request) = one_request(&update(&mut state, welcome()));
        assert_eq!(request, LibraryRequest::Page(PageRequest::Lyrics(101)));
        assert!(matches!(state.page().load, Load::Loading { .. }));
    }
    // Spec 0027: the logs page. Disconnected, it opens with no request
    // and the connection's message, a request in flight is dropped, and
    // the first `Welcome` asks for every line.
    for (shut_down, message) in [(false, DISCONNECTED), (true, SHUT_DOWN)] {
        let mut state = State::default();
        let sent = press(&mut state, &GO);
        assert_eq!(sent, vec![Effect::Logs { id: 1, after: None }]);
        update(&mut state, Action::Disconnected { shut_down });
        assert_eq!(state.page().kind, PageKind::Logs);
        assert_eq!(
            super::super::logs::content(&state).message().as_deref(),
            Some(message)
        );
        press(&mut state, &[Backspace]);
        assert_eq!(press(&mut state, &GO), vec![], "{message}");
        assert_eq!(
            super::super::logs::content(&state).message().as_deref(),
            Some(message)
        );
        let effects = update(&mut state, welcome());
        assert_eq!(effects, vec![Effect::Logs { id: 2, after: None }]);
    }

    // Session expired: the player's error shows in the lyrics page.
    let mut state = with_queue(&[1], Some(1));
    let (id, _) = one_request(&press(&mut state, &[Char('l')]));
    update(&mut state, Action::Player(protocol::Event::LoginRequired));
    fail(
        &mut state,
        id,
        "Session expired: run \"tidal-player login\"",
    );
    match &state.page().load {
        Load::Failed(m) => assert!(
            m.starts_with("Could not load the lyrics: ") && m.contains("Session expired"),
            "{m}"
        ),
        other => panic!("{other:?}"),
    }

    // Session expired: the player's error shows in the page; once
    // restored, opening the page again fetches it.
    let expired = "Session expired: run \"tidal-player login\"";
    let mut state = State::default();
    let (id, _) = one_request(&press(&mut state, &GY));
    update(&mut state, Action::Player(protocol::Event::LoginRequired));
    fail(&mut state, id, expired);
    match &state.page().load {
        Load::Failed(m) => assert!(m.contains(expired), "{m}"),
        other => panic!("{other:?}"),
    }
    update(&mut state, Action::Player(protocol::Event::LoginRestored));
    let (_, request) = one_request(&press(&mut state, &GY));
    assert_eq!(request, LibraryRequest::Page(PageRequest::FavoriteTracks));
    assert_eq!(state.history.len(), 2);
}

/// AC9: the TUI starts on the library over the queue; it is fetched on the
/// first `Welcome` (once), or on the next one after a disconnection.
#[test]
fn ac9_start_on_library() {
    let welcome = || Action::Welcome {
        snapshot: snapshot(&[1], Some(1)),
        login_required: false,
    };
    let mut state = State::default();
    assert_eq!(crate::ui::start_on_library(&mut state), vec![]);
    assert_eq!(state.history.len(), 2, "the library over the queue");
    assert_eq!(state.page().kind, PageKind::Library);
    assert!(
        matches!(state.page().load, Load::Loading { .. }),
        "Loading…"
    );
    let (id, request) = one_request(&update(&mut state, welcome()));
    assert_eq!(request, LibraryRequest::Page(PageRequest::Library));
    assert_eq!(state.page().load, Load::Loading { id });
    assert_eq!(update(&mut state, welcome()), vec![], "fetched once");

    // Disconnected before the first Welcome: fetched on the next one.
    let mut state = State::default();
    crate::ui::start_on_library(&mut state);
    update(&mut state, Action::Disconnected { shut_down: false });
    assert_eq!(state.page().load, Load::Failed(DISCONNECTED.into()));
    let (_, request) = one_request(&update(&mut state, welcome()));
    assert_eq!(request, LibraryRequest::Page(PageRequest::Library));

    // Backspace shows the queue.
    press(&mut state, &[Key::Backspace]);
    assert_eq!(state.page().kind, PageKind::Queue);
}

// --- spec 0011: mixes and radio ---------------------------------------------------

const GM: [Key; 2] = [Key::Char('g'), Key::Char('m')];

fn mix(n: u32) -> MixSummary {
    MixSummary {
        id: format!("m{n}"),
        title: format!("Mix {n}"),
        subtitle: Some(format!("Sub {n}")),
    }
}

fn mixes_data(n: u32) -> PageData {
    PageData::Mixes {
        mixes: list((1..=n).map(mix).collect(), 0, n),
    }
}

fn mix_data(n: u32, ids: &[u64]) -> PageData {
    PageData::Mix {
        mix: mix(n),
        tracks: list(tracks(ids.iter().copied()), 0, ids.len() as u32),
    }
}

fn radio_data(seed: RadioSeed, ids: &[u64]) -> PageData {
    PageData::Radio {
        seed,
        tracks: list(tracks(ids.iter().copied()), 0, ids.len() as u32),
    }
}

/// A state with a small page size and window, so that a list of six rows
/// would be loaded in pages if it were not whole.
fn small() -> State {
    State {
        page_size: 2,
        list_height: 1,
        ..State::default()
    }
}

const SIX: [u64; 6] = [1, 2, 3, 4, 5, 6];

/// The mixes page (six mixes) under the queue.
fn mixes_page() -> State {
    let mut state = small();
    open(&mut state, &GM, mixes_data(6));
    state
}

/// Mix 1's page (tracks 1 to 6) over the mixes page.
fn mix_page() -> State {
    let mut state = mixes_page();
    open(&mut state, &[Key::Enter], mix_data(1, &SIX));
    state
}

/// Track 1's radio page (tracks 1 to 6), opened with `r` on a favorite
/// track.
fn track_radio_page() -> State {
    let mut state = small();
    open(&mut state, &GY, fav_data(tracks(1..4), 3));
    open(
        &mut state,
        &[Key::Char('r')],
        radio_data(RadioSeed::Track(track(1)), &SIX),
    );
    state
}

/// Artist 20's radio page (tracks 1 to 6), opened with `r` on an artist
/// row of the library.
fn artist_radio_page() -> State {
    let mut state = small();
    open(&mut state, &GL, library_data());
    press(&mut state, &[Key::Tab, Key::Tab]);
    open(
        &mut state,
        &[Key::Char('r')],
        radio_data(RadioSeed::Artist(artist(20)), &SIX),
    );
    state
}

/// The favorite tracks page, with a queue whose entry 3 is playing.
fn fav_playing() -> State {
    let mut state = fav_page();
    update(
        &mut state,
        Action::Player(protocol::Event::Player(snapshot(&[7, 3, 9], Some(3)))),
    );
    state
}

/// AC6 (spec 0011): `g m` pushes the mixes page and asks for it (on top
/// already: nothing); `Enter` on a mix pushes its page; going back shows
/// kept rows with no request; scrolling to the end of any of the three
/// pages asks for no more, and `Enter` on a track queues at once.
#[test]
fn ac6_mixes_pages() {
    use Key::{Backspace, Char, Enter};
    let mut state = small();
    let (id, request) = one_request(&press(&mut state, &GM));
    assert_eq!(request, LibraryRequest::Page(PageRequest::Mixes));
    assert_eq!(kinds(&state), vec![PageKind::Queue, PageKind::Mixes]);
    assert_eq!(state.page().load, Load::Loading { id });
    reply(&mut state, id, LibraryResponse::Page(mixes_data(3)));
    assert_eq!(state.page().load, Load::Idle);
    assert_eq!(window(&state, 0).rows.len(), 3);
    assert_eq!(press(&mut state, &GM), vec![], "on top already");
    assert_eq!(state.history.len(), 2);

    // `Enter` on the second mix.
    press(&mut state, &[Char('j')]);
    let (_, request) = one_request(&press(&mut state, &[Enter]));
    assert_eq!(request, LibraryRequest::Page(PageRequest::Mix("m2".into())));
    assert_eq!(
        kinds(&state),
        vec![PageKind::Queue, PageKind::Mixes, PageKind::Mix("m2".into())]
    );
    assert!(matches!(state.page().load, Load::Loading { .. }));
    // Answered, then back: the mixes page as it was, nothing asked.
    let mix_id = match state.page().load {
        Load::Loading { id } => id,
        ref other => panic!("{other:?}"),
    };
    reply(&mut state, mix_id, LibraryResponse::Page(mix_data(2, &SIX)));
    assert_eq!(state.page().load, Load::Idle);
    assert_eq!(press(&mut state, &[Backspace]), vec![]);
    assert_eq!(state.page().kind, PageKind::Mixes);
    assert_eq!(state.page().load, Load::Idle);
    assert_eq!(window(&state, 0).rows.len(), 3);
    assert_eq!(window(&state, 0).cursor, 1);

    // `g m` from another page pushes it again.
    let mut state = library();
    let (_, request) = one_request(&press(&mut state, &GM));
    assert_eq!(request, LibraryRequest::Page(PageRequest::Mixes));
    assert_eq!(
        kinds(&state),
        vec![PageKind::Queue, PageKind::Library, PageKind::Mixes]
    );

    // Scrolling to the end of each page asks for no more; `Enter` on a
    // track queues the whole list at once.
    type Case = (&'static str, fn() -> State, bool);
    let cases: [Case; 4] = [
        ("mixes", mixes_page, false),
        ("mix", mix_page, true),
        ("track radio", track_radio_page, true),
        ("artist radio", artist_radio_page, true),
    ];
    for (name, setup, tracks_page) in cases {
        let mut state = setup();
        assert!(window(&state, 0).rows.len() >= 6, "{name}");
        assert_eq!(press(&mut state, &[Char('G')]), vec![], "{name}: G");
        assert_eq!(
            press(&mut state, &[Char('j'); 10]),
            vec![],
            "{name}: j at the end"
        );
        assert_eq!(window(&state, 0).load, Load::Idle, "{name}");
        assert_eq!(window(&state, 0).cursor, 5, "{name}");
        if tracks_page {
            assert_eq!(
                outs(&press(&mut state, &[Enter])),
                send(Command::LoadQueue {
                    tracks: tracks(SIX),
                    start: 5,
                }),
                "{name}: Enter"
            );
            assert_eq!(state.whole_list, None, "{name}");
        }
    }
}

/// AC7 (spec 0011): `Enter` on track *i* of a mix or radio page sends
/// `LoadQueue` of the whole list from *i*, with no `More` before it;
/// `Z`/`C-z` on a mix emit nothing; a mix's popup lists *Open* only.
#[test]
fn ac7_mix_rows() {
    use Key::{Char, Ctrl, Enter};
    type Case = (&'static str, fn() -> State);
    let pages: [Case; 3] = [
        ("mix", mix_page),
        ("track radio", track_radio_page),
        ("artist radio", artist_radio_page),
    ];
    for (name, setup) in pages {
        for i in [0usize, 2, 5] {
            let mut state = setup();
            let mut keys = vec![Char('j'); i];
            keys.push(Enter);
            assert_eq!(
                outs(&press(&mut state, &keys)),
                send(Command::LoadQueue {
                    tracks: tracks(SIX),
                    start: i,
                }),
                "{name}: track {i}"
            );
        }
    }

    // A mix row: not an item.
    let mut state = mixes_page();
    assert_eq!(press(&mut state, &[Char('Z'), Ctrl('z')]), vec![]);
    assert_eq!(state.history.len(), 2);
    assert_eq!(state.popup, None);
    assert_eq!(press(&mut state, &GA), vec![]);
    assert_eq!(
        labels(&state),
        vec!["Open".to_owned(), "Copy link".to_owned()]
    );
    assert_eq!(press(&mut state, &[Key::Esc]), vec![]);
    let effects = run_action(&mut state, &GA, "Open");
    assert_eq!(
        outs(&effects),
        vec![Out::Library(LibraryRequest::Page(PageRequest::Mix(
            "m1".into()
        )))]
    );
    assert_eq!(state.page().kind, PageKind::Mix("m1".into()));
}

/// AC8 (spec 0011): *Go to radio* is listed after the *Go to artist*
/// entries for a track (browse page, queue entry, playing track) and
/// after *Open* for an artist, and absent for albums, playlists and
/// mixes; running it, or `r` on a track or artist row, opens the radio
/// page; `r` elsewhere does nothing; the queue never changes.
#[test]
fn ac8_go_to_radio() {
    use Key::{Char, Ctrl, Tab};
    let queue = || with_queue(&[7, 3, 9], Some(3));
    let strs = |labels: &[&str]| labels.iter().map(|l| l.to_string()).collect::<Vec<_>>();

    // (name, state, keys, the first labels of the popup)
    type Listed = (&'static str, State, Vec<Key>, Vec<&'static str>);
    let listed: Vec<Listed> = vec![
        (
            "browse track",
            fav_page(),
            GA.to_vec(),
            vec![
                "Go to album",
                "Go to artist: Ar20",
                "Go to artist: Ar21",
                "Go to radio",
                "Add to queue",
            ],
        ),
        (
            "queue entry",
            queue(),
            GA.to_vec(),
            vec![
                "Go to album",
                "Go to artist: Ar20",
                "Go to radio",
                "Play next",
            ],
        ),
        (
            "playing track",
            fav_playing(),
            vec![Char('a')],
            vec![
                "Go to album",
                "Go to artist: Ar20",
                "Go to radio",
                "Remove from queue",
            ],
        ),
        (
            "artist",
            library(),
            vec![Tab, Tab, Ctrl(' ')],
            vec![
                "Open",
                "Go to radio",
                "Track in playlist…",
                "Add to collection",
            ],
        ),
    ];
    for (name, mut state, keys, want) in listed {
        assert_eq!(press(&mut state, &keys), vec![], "{name}");
        let got = labels(&state);
        assert_eq!(got[..want.len()], strs(&want)[..], "{name}: {got:?}");
    }
    // Not for albums, playlists and mixes.
    for (name, mut state, keys) in [
        ("album", library(), vec![Tab, Ctrl(' ')]),
        ("playlist", library(), vec![Ctrl(' ')]),
        ("mix", mixes_page(), GA.to_vec()),
    ] {
        press(&mut state, &keys);
        assert!(
            !labels(&state).iter().any(|l| l == "Go to radio"),
            "{name}: {:?}",
            labels(&state)
        );
    }

    // Running the entry, and `r`: (name, state, keys to the popup, the
    // radio page).
    let radio = |request: PageRequest, kind: PageKind| (request, kind);
    type Run = (&'static str, State, Vec<Key>, (PageRequest, PageKind));
    let runs: Vec<Run> = vec![
        (
            "browse track",
            fav_page(),
            GA.to_vec(),
            radio(PageRequest::TrackRadio(1), PageKind::TrackRadio(1)),
        ),
        (
            "queue entry",
            queue(),
            GA.to_vec(),
            radio(PageRequest::TrackRadio(103), PageKind::TrackRadio(103)),
        ),
        (
            "playing track",
            fav_playing(),
            vec![Char('a')],
            radio(PageRequest::TrackRadio(103), PageKind::TrackRadio(103)),
        ),
        (
            "artist",
            {
                let mut state = library();
                press(&mut state, &[Tab, Tab]);
                state
            },
            vec![Ctrl(' ')],
            radio(PageRequest::ArtistRadio(20), PageKind::ArtistRadio(20)),
        ),
    ];
    for (name, state, keys, (request, kind)) in runs {
        let before = state.queue().to_vec();
        let depth = state.history.len();
        let mut by_popup = state.clone();
        let effects = run_action(&mut by_popup, &keys, "Go to radio");
        assert_eq!(
            outs(&effects),
            vec![Out::Library(LibraryRequest::Page(request.clone()))],
            "{name}: popup"
        );
        assert_eq!(by_popup.page().kind, kind, "{name}: popup");
        assert_eq!(by_popup.history.len(), depth + 1, "{name}: popup");
        assert_eq!(by_popup.queue(), &before[..], "{name}: popup");

        // `r` on the selected row (not for the playing track).
        if keys != [Char('a')] {
            let mut by_key = state.clone();
            let effects = press(&mut by_key, &[Char('r')]);
            assert_eq!(
                outs(&effects),
                vec![Out::Library(LibraryRequest::Page(request))],
                "{name}: r"
            );
            assert_eq!(by_key.page().kind, kind, "{name}: r");
            assert_eq!(by_key.history.len(), depth + 1, "{name}: r");
            assert_eq!(by_key.queue(), &before[..], "{name}: r");
            assert!(matches!(by_key.page().load, Load::Loading { .. }));
        }
    }

    // `r` on rows with no radio, and on empty lists: nothing.
    let mut empty_favorites = State::default();
    open(&mut empty_favorites, &GY, fav_data(vec![], 0));
    for (name, mut state) in [
        ("album", {
            let mut state = library();
            press(&mut state, &[Tab]);
            state
        }),
        ("playlist", library()),
        ("mix", mixes_page()),
        ("empty list", empty_favorites),
        ("empty queue", State::default()),
    ] {
        let before = state.clone();
        assert_eq!(press(&mut state, &[Char('r')]), vec![], "{name}");
        assert_eq!(state, before, "{name}");
    }
}

/// AC10 (spec 0011): disconnected and session expired, 0006 AC16's rows
/// for the three new pages: failed with the connection's message and no
/// request, re-fetched on the next `Welcome` when on top.
#[test]
fn ac10_disconnected() {
    let welcome = || Action::Welcome {
        snapshot: snapshot(&[1], Some(1)),
        login_required: false,
    };
    // (name, a loaded state, the keys that open the page, its request)
    type Case = (&'static str, fn() -> State, Vec<Key>, PageRequest);
    let cases: Vec<Case> = vec![
        ("mixes", State::default, GM.to_vec(), PageRequest::Mixes),
        (
            "mix",
            mixes_page,
            vec![Key::Enter],
            PageRequest::Mix("m1".into()),
        ),
        (
            "track radio",
            fav_page,
            vec![Key::Char('r')],
            PageRequest::TrackRadio(1),
        ),
        (
            "artist radio",
            || {
                let mut state = library();
                press(&mut state, &[Key::Tab, Key::Tab]);
                state
            },
            vec![Key::Char('r')],
            PageRequest::ArtistRadio(20),
        ),
    ];
    for (shut_down, message) in [(false, DISCONNECTED), (true, SHUT_DOWN)] {
        for (name, setup, keys, request) in &cases {
            // Opened while disconnected: failed, nothing asked.
            let mut state = setup();
            let depth = state.history.len();
            update(&mut state, Action::Disconnected { shut_down });
            assert_eq!(press(&mut state, keys), vec![], "{name}");
            assert_eq!(state.history.len(), depth + 1, "{name}");
            assert_eq!(state.page().load, Load::Failed(message.into()), "{name}");
            // The first `Welcome` fetches the page on top again.
            let (id, got) = one_request(&update(&mut state, welcome()));
            assert_eq!(&got, &LibraryRequest::Page(request.clone()), "{name}");
            assert_eq!(state.page().load, Load::Loading { id }, "{name}");
            assert_eq!(update(&mut state, welcome()), vec![], "{name}: once");

            // Pending when the connection goes: failed, the late reply
            // dropped.
            let mut state = setup();
            let (id, got) = one_request(&press(&mut state, keys));
            assert_eq!(&got, &LibraryRequest::Page(request.clone()), "{name}");
            assert_eq!(
                update(&mut state, Action::Disconnected { shut_down }),
                vec![],
                "{name}"
            );
            assert_eq!(state.page().load, Load::Failed(message.into()), "{name}");
            reply(&mut state, id, LibraryResponse::Page(library_data()));
            assert_eq!(state.page().load, Load::Failed(message.into()), "{name}");
        }
    }

    // Session expired: the player's error shows in the page; once
    // restored, opening the page again fetches it.
    let expired = "Session expired: run \"tidal-player login\"";
    let mut state = State::default();
    let (id, _) = one_request(&press(&mut state, &GM));
    update(&mut state, Action::Player(protocol::Event::LoginRequired));
    fail(&mut state, id, expired);
    assert_eq!(
        state.page().load,
        Load::Failed(format!("Could not load the mixes: {expired}"))
    );
    update(&mut state, Action::Player(protocol::Event::LoginRestored));
    let (_, request) = one_request(&press(&mut state, &GM));
    assert_eq!(request, LibraryRequest::Page(PageRequest::Mixes));
    assert_eq!(state.history.len(), 2);
}

// --- spec 0014: the devices popup ---------------------------------------------

fn device(name: &str, description: &str) -> crate::protocol::DeviceEntry {
    crate::protocol::DeviceEntry {
        name: name.into(),
        description: description.into(),
    }
}

/// The player's list: `default`, `hw:0,0`, `hw:1,0`.
fn devices() -> Vec<crate::protocol::DeviceEntry> {
    vec![
        device("default", "shared, through the system mixer"),
        device("hw:0,0", "HDA Intel PCH: ALC892 Analog"),
        device("hw:1,0", "E30 II: USB Audio"),
    ]
}

/// A queue page on a player whose selected device is `selected`.
fn on_device(selected: &str) -> State {
    let mut state = State::default();
    update(
        &mut state,
        Action::Player(protocol::Event::Player(PlayerSnapshot {
            device: selected.into(),
            ..snapshot(&[1, 2], Some(1))
        })),
    );
    state
}

/// The `Devices` request among `effects`, the only effect.
fn devices_request(effects: &[Effect]) -> u64 {
    match effects {
        [Effect::Devices { id }] => *id,
        other => panic!("one Devices request expected: {other:?}"),
    }
}

fn devices_reply(
    state: &mut State,
    id: u64,
    result: Result<Vec<crate::protocol::DeviceEntry>, String>,
) -> Vec<Effect> {
    update(state, Action::DevicesReply { id, result })
}

/// `D`, answered with `list`: the open popup's request ID.
fn devices_open(state: &mut State, list: Vec<crate::protocol::DeviceEntry>) -> u64 {
    let id = devices_request(&press(state, &[Key::Char('D')]));
    assert_eq!(devices_reply(state, id, Ok(list)), vec![]);
    id
}

/// The open popup's rows as (name, description, selected), and its cursor.
fn device_view(state: &State) -> (Vec<(String, String, bool)>, usize) {
    let Some(Popup::Devices { list, cursor }) = &state.popup else {
        panic!("the devices popup is not open: {:?}", state.popup);
    };
    let selected = state.player.as_ref().map(|p| p.device.as_str());
    let rows = super::super::device_rows(list, selected)
        .into_iter()
        .map(|r| (r.name, r.description, r.selected))
        .collect();
    (rows, *cursor)
}

fn row(name: &str, description: &str, selected: bool) -> (String, String, bool) {
    (name.into(), description.into(), selected)
}

/// 0014 AC8: `D` opens the popup and asks for the list; the reply fills
/// it with the cursor on the selected device (shown first as `not found`
/// when the list lacks it); `Enter` sends `SetDevice` for another row and
/// closes, closes only on the selected one; `esc`/`q` close; `r` asks
/// again; a failed reply shows its message (table: key → effects, state).
#[test]
fn ac8_devices_popup() {
    use super::super::DeviceList;

    // `D`: the popup, loading, and one request.
    let mut state = on_device("default");
    let effects = press(&mut state, &[Key::Char('D')]);
    let id = devices_request(&effects);
    assert_eq!(
        state.popup,
        Some(Popup::Devices {
            list: DeviceList::Loading { id },
            cursor: 0
        })
    );
    assert_eq!(
        DeviceList::Loading { id }.status().as_deref(),
        Some("Loading devices…")
    );
    // Another request's answer is not this popup's.
    devices_reply(&mut state, id + 100, Ok(devices()));
    assert!(matches!(
        state.popup,
        Some(Popup::Devices {
            list: DeviceList::Loading { .. },
            ..
        })
    ));

    // The reply: the cursor on the selected device.
    for (selected, cursor) in [("default", 0), ("hw:0,0", 1), ("hw:1,0", 2)] {
        let mut state = on_device(selected);
        devices_open(&mut state, devices());
        let (rows, at) = device_view(&state);
        assert_eq!(at, cursor, "{selected}");
        let marks: Vec<bool> = rows.iter().map(|r| r.2).collect();
        let expected: Vec<bool> = (0..3).map(|i| i == cursor).collect();
        assert_eq!(marks, expected, "{selected}: ● on the selected device");
        assert_eq!(rows.len(), 3, "{selected}");
    }

    // The selected device missing from the list: first, `not found`.
    let mut state = on_device("plughw:1,0");
    devices_open(&mut state, devices());
    assert_eq!(
        device_view(&state),
        (
            vec![
                row("plughw:1,0", "not found", true),
                row("default", "shared, through the system mixer", false),
                row("hw:0,0", "HDA Intel PCH: ALC892 Analog", false),
                row("hw:1,0", "E30 II: USB Audio", false),
            ],
            0
        )
    );

    // Keys in the loaded popup, on `default` (row 0).
    type Check = fn(&State);
    let open = |state: &State| assert!(matches!(state.popup, Some(Popup::Devices { .. })));
    let closed = |state: &State| assert_eq!(state.popup, None);
    let rows: Vec<(&str, Vec<Key>, Vec<Out>, Check)> = vec![
        ("j", vec![Key::Char('j')], vec![], |s| {
            assert_eq!(device_view(s).1, 1)
        }),
        ("down down down", vec![Key::Down; 3], vec![], |s| {
            assert_eq!(device_view(s).1, 2, "clamped at the last row")
        }),
        ("j k", vec![Key::Char('j'), Key::Char('k')], vec![], |s| {
            assert_eq!(device_view(s).1, 0)
        }),
        ("up", vec![Key::Up], vec![], |s| {
            assert_eq!(device_view(s).1, 0)
        }),
        (
            "j enter",
            vec![Key::Char('j'), Key::Enter],
            vec![Out::Send(Command::SetDevice("hw:0,0".into()))],
            closed,
        ),
        (
            "G enter",
            vec![Key::Char('G'), Key::Enter],
            vec![Out::Send(Command::SetDevice("hw:1,0".into()))],
            closed,
        ),
        ("enter on the selected", vec![Key::Enter], vec![], closed),
        ("esc", vec![Key::Esc], vec![], closed),
        (
            "q closes, never quits",
            vec![Key::Char('q')],
            vec![],
            closed,
        ),
        ("r", vec![Key::Char('r')], vec![Out::Devices], |s| {
            assert!(matches!(
                s.popup,
                Some(Popup::Devices {
                    list: DeviceList::Loading { .. },
                    ..
                })
            ))
        }),
        ("D again", vec![Key::Char('D')], vec![], open),
        ("space", vec![Key::Char(' ')], vec![], open),
        ("n", vec![Key::Char('n')], vec![], open),
    ];
    for (name, keys, expected, check) in rows {
        let mut state = on_device("default");
        devices_open(&mut state, devices());
        let effects = press(&mut state, &keys);
        assert_eq!(outs(&effects), expected, "{name}");
        check(&state);
    }

    // `r`: a new request; its answer fills the popup, the first one's not.
    let mut state = on_device("hw:1,0");
    let first = devices_open(&mut state, vec![device("default", "")]);
    let again = devices_request(&press(&mut state, &[Key::Char('r')]));
    assert_ne!(again, first);
    devices_reply(&mut state, first, Ok(vec![]));
    assert!(matches!(
        state.popup,
        Some(Popup::Devices {
            list: DeviceList::Loading { .. },
            ..
        })
    ));
    devices_reply(&mut state, again, Ok(devices()));
    assert_eq!(device_view(&state).1, 2);

    // A failed reply: its message; `enter` does nothing, `r` asks again.
    let mut state = on_device("default");
    let id = devices_request(&press(&mut state, &[Key::Char('D')]));
    devices_reply(&mut state, id, Err("permission denied".into()));
    let Some(Popup::Devices { list, .. }) = &state.popup else {
        panic!("closed: {:?}", state.popup);
    };
    assert_eq!(list, &DeviceList::Failed("permission denied".into()));
    assert_eq!(
        list.status().as_deref(),
        Some("Cannot list devices: permission denied")
    );
    assert_eq!(device_view(&state).0, vec![], "no rows");
    assert_eq!(press(&mut state, &[Key::Enter]), vec![]);
    assert!(state.popup.is_some(), "enter on no row keeps it open");
    let id = devices_request(&press(&mut state, &[Key::Char('r')]));
    devices_reply(&mut state, id, Ok(devices()));
    assert_eq!(device_view(&state).0.len(), 3);

    // Disconnected: nothing is asked, the popup says why; a request in
    // flight fails with the connection's message.
    let mut state = on_device("default");
    update(&mut state, Action::Disconnected { shut_down: false });
    assert_eq!(press(&mut state, &[Key::Char('D')]), vec![]);
    assert_eq!(
        state.popup,
        Some(Popup::Devices {
            list: DeviceList::Failed(DISCONNECTED.into()),
            cursor: 0
        })
    );
    let mut state = on_device("default");
    devices_request(&press(&mut state, &[Key::Char('D')]));
    update(&mut state, Action::Disconnected { shut_down: true });
    assert_eq!(
        state.popup,
        Some(Popup::Devices {
            list: DeviceList::Failed(SHUT_DOWN.into()),
            cursor: 0
        })
    );

    // Over another popup `D` does nothing.
    let mut state = on_device("default");
    press(&mut state, &[Key::Char('a')]);
    assert!(matches!(state.popup, Some(Popup::Actions { .. })));
    assert_eq!(press(&mut state, &[Key::Char('D')]), vec![]);
    assert!(matches!(state.popup, Some(Popup::Actions { .. })));
}

// --- spec 0019: confirming removals ----------------------------------------------

const MX: Key = Key::Alt(BaseKey::Char('x'));

/// Binds `M-x` to the `[[actions]]` entry `kind` on the selected item.
fn bind(state: &mut State, kind: ActionKind) {
    let file = KeymapFile {
        keymaps: vec![],
        actions: vec![ActionEntry {
            action: kind.name().into(),
            key_sequence: "M-x".into(),
            target: Target::SelectedItem,
        }],
    };
    apply_keymap(state, build(&file).unwrap_or_else(|e| panic!("{e}")));
}

/// The open question's text.
fn asked(state: &State) -> Option<String> {
    match &state.popup {
        Some(Popup::Confirm { question, .. }) => Some(question.clone()),
        _ => None,
    }
}

/// AC1: *Remove from favorites*, from the actions popup or a
/// `DeleteFromLiked` binding, asks first and sends nothing; `y` sends the
/// request and remembers the write; `n` and `Esc` send nothing.
#[test]
fn ac1_confirm_remove_favorite() {
    use Key::{Char, Esc, Tab};
    // (kind, state, keys that select the row, question, request)
    type Case = (
        &'static str,
        fn() -> State,
        Vec<Key>,
        &'static str,
        LibraryRequest,
    );
    let cases: Vec<Case> = vec![
        (
            "track",
            fav_page,
            vec![],
            "Remove T1 from Collected Tracks? (y/n)",
            LibraryRequest::RemoveFavorite(FavoriteKind::Track, "1".into()),
        ),
        (
            "album",
            library,
            vec![Tab],
            "Remove Al10 from your collection? (y/n)",
            LibraryRequest::RemoveFavorite(FavoriteKind::Album, "10".into()),
        ),
        (
            "artist",
            library,
            vec![Tab, Tab],
            "Remove Ar20 from your collection? (y/n)",
            LibraryRequest::RemoveFavorite(FavoriteKind::Artist, "20".into()),
        ),
        (
            "followed playlist",
            library,
            vec![Char('j')],
            "Remove Theirs from your collection? (y/n)",
            LibraryRequest::RemoveFavorite(FavoriteKind::Playlist, "p2".into()),
        ),
    ];
    for (name, setup, select, question, request) in cases {
        for via_binding in [false, true] {
            for key in [Char('y'), Char('n'), Esc] {
                let context = format!("{name}, binding {via_binding}, {key:?}");
                let (label, removed) = if name == "track" {
                    (
                        "Remove from Collected Tracks",
                        "Removed from Collected Tracks",
                    )
                } else {
                    ("Remove from collection", "Removed from collection")
                };
                let mut state = setup();
                let effects = if via_binding {
                    bind(&mut state, ActionKind::DeleteFromLiked);
                    press(&mut state, &[select.clone(), vec![MX]].concat())
                } else {
                    let keys = [select.clone(), GA.to_vec()].concat();
                    run_action(&mut state, &keys, label)
                };
                assert_eq!(effects, vec![], "{context}: nothing before y");
                assert_eq!(asked(&state).as_deref(), Some(question), "{context}");
                assert!(state.writes.is_empty(), "{context}");
                let effects = press(&mut state, &[key]);
                assert_eq!(state.popup, None, "{context}");
                if key == Char('y') {
                    let (id, got) = one_request(&effects);
                    assert_eq!(got, request, "{context}");
                    assert_eq!(state.writes.len(), 1, "{context}");
                    reply(&mut state, id, LibraryResponse::Done);
                    assert_eq!(state.message(), Some(removed), "{context}");
                } else {
                    assert_eq!(effects, vec![], "{context}");
                    assert!(state.writes.is_empty(), "{context}");
                }
            }
        }
    }
}

/// Spec 0006 AC21: a row after a dropped video is removed by its position
/// on Tidal, not its row number.
#[test]
fn ac21_remove_after_a_video_sends_its_position() {
    let mut state = library();
    let data = PageData::Playlist {
        playlist: playlist("p1", "Mine", true),
        etag: Some("e1".into()),
        tracks: ListPage {
            positions: vec![0, 2],
            added: Vec::new(),
            ..list(tracks([4, 6]), 0, 3)
        },
    };
    open(&mut state, &[Key::Enter], data);
    run_action(
        &mut state,
        &[Key::Char('j'), Key::Ctrl(' ')],
        "Remove from this playlist",
    );
    assert_eq!(
        outs(&press(&mut state, &[Key::Char('y')])),
        vec![Out::Library(LibraryRequest::RemoveFromPlaylist {
            uuid: "p1".into(),
            indices: vec![2],
            etag: "e1".into(),
        })]
    );
}

/// AC2: *Remove from this playlist* asks first; `y` sends the position and
/// the ETag the page had when the question was asked, a reload in between
/// changing neither; `n` and `Esc` send nothing.
#[test]
fn ac2_confirm_remove_from_playlist() {
    use Key::{Char, Ctrl, Esc};
    let request = LibraryRequest::RemoveFromPlaylist {
        uuid: "p1".into(),
        indices: vec![1],
        etag: "e1".into(),
    };
    for via_binding in [false, true] {
        for key in [Char('y'), Char('n'), Esc] {
            let context = format!("binding {via_binding}, {key:?}");
            let mut state = playlist_page(true);
            let effects = if via_binding {
                bind(&mut state, ActionKind::DeleteFromPlaylist);
                press(&mut state, &[Char('j'), MX])
            } else {
                run_action(
                    &mut state,
                    &[Char('j'), Ctrl(' ')],
                    "Remove from this playlist",
                )
            };
            assert_eq!(effects, vec![], "{context}: nothing before y");
            assert_eq!(
                asked(&state).as_deref(),
                Some("Remove T6 from Mine? (y/n)"),
                "{context}"
            );
            let effects = press(&mut state, &[key]);
            assert_eq!(state.popup, None, "{context}");
            if key == Char('y') {
                assert_eq!(
                    outs(&effects),
                    vec![Out::Library(request.clone())],
                    "{context}"
                );
            } else {
                assert_eq!(effects, vec![], "{context}");
                assert!(state.writes.is_empty(), "{context}");
            }
        }
    }

    // The page is fetched again while the question is open: an earlier
    // removal is answered, and the page comes back with a new ETag. The
    // position and ETag are the ones of the row asked about.
    let mut state = playlist_page(true);
    run_action(&mut state, &[Ctrl(' ')], "Remove from this playlist");
    let first = press(&mut state, &[Char('y')]);
    let (first_id, _) = one_request(&first);
    let effects = run_action(
        &mut state,
        &[Char('j'), Ctrl(' ')],
        "Remove from this playlist",
    );
    assert_eq!(effects, vec![]);
    let effects = reply(&mut state, first_id, LibraryResponse::Done);
    let (page_id, _) = one_request(&effects);
    let reloaded = PageData::Playlist {
        playlist: playlist("p1", "Mine", true),
        etag: Some("e2".into()),
        tracks: list(tracks([9]), 0, 1),
    };
    reply(&mut state, page_id, LibraryResponse::Page(reloaded));
    assert_eq!(
        asked(&state).as_deref(),
        Some("Remove T6 from Mine? (y/n)"),
        "the question survives the reload"
    );
    assert_eq!(
        outs(&press(&mut state, &[Char('y')])),
        vec![Out::Library(request)]
    );
}

/// AC3: `RemoveFromQueue` (`d d`), the popup's *Remove from queue* and a
/// `RemoveFromQueue` binding ask first; `y` removes the entry asked about,
/// by ID, whatever the queue did meanwhile; `n`/`Esc` send nothing; an
/// empty queue asks nothing.
#[test]
fn ac3_confirm_remove_from_queue() {
    use Key::{Char, Esc};
    let queue = || with_queue(&[7, 3, 9], Some(3));
    let question = "Remove T103 from the queue? (y/n)";
    type Way = (&'static str, fn(&mut State) -> Vec<Effect>);
    let ways: Vec<Way> = vec![
        ("d d", |s| press(s, &[Char('d'), Char('d')])),
        ("popup", |s| run_action(s, &GA, "Remove from queue")),
        ("binding", |s| {
            bind(s, ActionKind::RemoveFromQueue);
            press(s, &[MX])
        }),
    ];
    for (way, ask) in ways {
        for key in [Char('y'), Char('n'), Esc] {
            let context = format!("{way}, {key:?}");
            let mut state = queue();
            assert_eq!(ask(&mut state), vec![], "{context}: nothing before y");
            assert_eq!(asked(&state).as_deref(), Some(question), "{context}");
            // The queue changes while the question is open: another entry
            // is current now and the cursor moves with it.
            update(
                &mut state,
                Action::Player(protocol::Event::Player(snapshot(&[9, 5, 3], Some(9)))),
            );
            let effects = press(&mut state, &[key]);
            assert_eq!(state.popup, None, "{context}");
            if key == Char('y') {
                assert_eq!(
                    outs(&effects),
                    send(Command::RemoveFromQueue(EntryId(3))),
                    "{context}"
                );
            } else {
                assert_eq!(effects, vec![], "{context}");
            }
        }
    }

    // The row under the cursor, not the playing one.
    let mut state = queue();
    press(&mut state, &[Char('j')]);
    assert_eq!(press(&mut state, &[Char('d'), Char('d')]), vec![]);
    assert_eq!(
        asked(&state).as_deref(),
        Some("Remove T109 from the queue? (y/n)")
    );
    assert_eq!(
        outs(&press(&mut state, &[Char('y')])),
        send(Command::RemoveFromQueue(EntryId(9)))
    );

    // An empty queue: nothing opens, whichever way.
    for ask in [
        |s: &mut State| press(s, &[Char('d'), Char('d')]),
        |s: &mut State| {
            bind(s, ActionKind::RemoveFromQueue);
            press(s, &[MX])
        },
    ] {
        let mut state = State::default();
        assert_eq!(ask(&mut state), vec![]);
        assert_eq!(state.popup, None);
    }
}

/// AC4: with `confirm_removals` off the three removals act at once;
/// *Delete playlist* and the duplicate question ask whatever the setting
/// is (table: setting x question).
#[test]
fn ac4_confirm_removals_off() {
    use Key::{Char, Ctrl, Enter};
    // (name, state, the step that asks or acts, asks when off)
    type Row = (
        &'static str,
        fn() -> State,
        fn(&mut State) -> Vec<Effect>,
        bool,
    );
    let rows: Vec<Row> = vec![
        (
            "remove from Collected Tracks",
            fav_page,
            |s| run_action(s, &GA, "Remove from Collected Tracks"),
            false,
        ),
        (
            "remove from Collected Tracks, bound",
            || {
                let mut state = fav_page();
                bind(&mut state, ActionKind::DeleteFromLiked);
                state
            },
            |s| press(s, &[MX]),
            false,
        ),
        (
            "remove from a playlist",
            || playlist_page(true),
            |s| run_action(s, &[Char('j'), Ctrl(' ')], "Remove from this playlist"),
            false,
        ),
        (
            "remove from the queue",
            || with_queue(&[7, 3, 9], Some(3)),
            |s| press(s, &[Char('d'), Char('d')]),
            false,
        ),
        (
            "remove from the queue, popup",
            || with_queue(&[7, 3, 9], Some(3)),
            |s| run_action(s, &GA, "Remove from queue"),
            false,
        ),
        (
            "delete a playlist",
            library,
            |s| run_action(s, &[Ctrl(' ')], "Delete playlist"),
            true,
        ),
        (
            "add a duplicate",
            editing,
            |s| {
                add_to_playlist(s, &[Char('j'), Char('g'), Char('a')]);
                press(s, &[Char('j'), Enter])
            },
            true,
        ),
    ];
    for confirm in [true, false] {
        for (name, setup, step, asks_when_off) in &rows {
            let context = format!("{name}, confirm_removals {confirm}");
            let mut state = setup();
            state.confirm_removals = confirm;
            let effects = step(&mut state);
            if confirm || *asks_when_off {
                assert_eq!(effects, vec![], "{context}: nothing before y");
                assert!(asked(&state).is_some(), "{context}: no question");
            } else {
                assert_eq!(state.popup, None, "{context}: asked");
                assert_eq!(effects.len(), 1, "{context}: {effects:?}");
            }
        }
    }
}

/// AC6: `d` alone does nothing and stays pending; `d d` asks.
#[test]
fn ac6_d_alone_does_nothing() {
    use Key::Char;
    let mut state = with_queue(&[7, 3, 9], Some(3));
    assert_eq!(press(&mut state, &[Char('d')]), vec![]);
    assert_eq!(state.popup, None);
    assert_eq!(state.pending, vec![Char('d')]);
    assert_eq!(press(&mut state, &[Char('d')]), vec![]);
    assert_eq!(
        asked(&state).as_deref(),
        Some("Remove T103 from the queue? (y/n)")
    );
}

// --- spec 0019 AC10: d d removes the row from its list ----------------------------

/// AC10: `RemoveSelectedItem` (`d d`) per window: the queue, an own
/// playlist's tracks, favorite tracks, the library's Albums, Artists and
/// Playlists (a followed one leaves the favorites, one of yours is
/// deleted, whatever `confirm_removals` says) ask and `y` sends the
/// removal; every other window and an empty one do nothing.
#[test]
fn ac10_remove_selected_item() {
    use Key::{Char, Tab};
    let dd = [Char('d'), Char('d')];
    // (name, state, keys that select the row, the question, what `y` sends)
    type Case = (&'static str, fn() -> State, Vec<Key>, &'static str, Out);
    let cases: Vec<Case> = vec![
        (
            "the queue",
            || with_queue(&[7, 3, 9], Some(3)),
            vec![],
            "Remove T103 from the queue? (y/n)",
            Out::Send(Command::RemoveFromQueue(EntryId(3))),
        ),
        (
            "an own playlist's tracks",
            || playlist_page(true),
            vec![Char('j')],
            "Remove T6 from Mine? (y/n)",
            Out::Library(LibraryRequest::RemoveFromPlaylist {
                uuid: "p1".into(),
                indices: vec![1],
                etag: "e1".into(),
            }),
        ),
        (
            "favorite tracks",
            fav_page,
            vec![],
            "Remove T1 from Collected Tracks? (y/n)",
            Out::Library(LibraryRequest::RemoveFavorite(
                FavoriteKind::Track,
                "1".into(),
            )),
        ),
        (
            "library albums",
            library,
            vec![Tab],
            "Remove Al10 from your collection? (y/n)",
            Out::Library(LibraryRequest::RemoveFavorite(
                FavoriteKind::Album,
                "10".into(),
            )),
        ),
        (
            "library artists",
            library,
            vec![Tab, Tab],
            "Remove Ar20 from your collection? (y/n)",
            Out::Library(LibraryRequest::RemoveFavorite(
                FavoriteKind::Artist,
                "20".into(),
            )),
        ),
        (
            "library, a followed playlist",
            library,
            vec![Char('j')],
            "Remove Theirs from your collection? (y/n)",
            Out::Library(LibraryRequest::RemoveFavorite(
                FavoriteKind::Playlist,
                "p2".into(),
            )),
        ),
        (
            "library, an own playlist",
            library,
            vec![],
            "Delete Mine? (y/n)",
            Out::Library(LibraryRequest::DeletePlaylist { uuid: "p1".into() }),
        ),
    ];
    for (name, setup, select, question, sent) in cases {
        for confirm in [true, false] {
            let context = format!("{name}, confirm_removals {confirm}");
            let mut state = setup();
            state.confirm_removals = confirm;
            press(&mut state, &select);
            // Deleting a playlist asks whatever the setting says.
            let asks = confirm || name == "library, an own playlist";
            let effects = press(&mut state, &dd);
            if asks {
                assert_eq!(effects, vec![], "{context}: nothing before y");
                assert_eq!(asked(&state).as_deref(), Some(question), "{context}");
                let effects = press(&mut state, &[Char('y')]);
                assert_eq!(outs(&effects), vec![sent.clone()], "{context}");
            } else {
                assert_eq!(state.popup, None, "{context}: asked");
                assert_eq!(outs(&effects), vec![sent.clone()], "{context}");
            }
        }
        // `n` sends nothing.
        let mut state = setup();
        press(&mut state, &select);
        press(&mut state, &dd);
        assert_eq!(press(&mut state, &[Char('n')]), vec![], "{name}: n");
    }

    // Lists that are not yours, and an empty one: nothing, and nothing
    // changes.
    let album_page = || {
        let mut state = library();
        open(
            &mut state,
            &[Tab, Key::Enter],
            PageData::Album {
                album: album(10),
                tracks: list(tracks(1..4), 0, 3),
            },
        );
        state
    };
    let artist_window = |window: usize| {
        let mut state = library();
        open(&mut state, &[Tab, Tab, Key::Enter], artist_data(20));
        state.history.last_mut().unwrap().focus = window;
        state
    };
    let nothing: Vec<(&str, State)> = vec![
        ("a followed playlist's tracks", playlist_page(false)),
        ("an album's tracks", album_page()),
        ("artist top tracks", artist_window(0)),
        ("artist albums", artist_window(1)),
        ("artist appears on", artist_window(2)),
        ("mixes", mixes_page()),
        ("a mix", mix_page()),
        ("a track radio", track_radio_page()),
        ("an artist radio", artist_radio_page()),
        ("empty favorite tracks", {
            let mut state = State::default();
            open(&mut state, &GY, fav_data(vec![], 0));
            state
        }),
        ("an empty queue", State::default()),
    ];
    for (name, mut state) in nothing {
        let before = state.clone();
        assert_eq!(press(&mut state, &dd), vec![], "{name}");
        assert_eq!(state.popup, None, "{name}");
        state.pending.clear();
        state.pending_g = false;
        assert_eq!(state, before, "{name}: state");
    }
}

// --- spec 0020 AC10/AC11: `d s` removes the selection -----------------------------

/// The open question's target list (headings and titles).
fn targets(state: &State) -> Vec<String> {
    match &state.popup {
        Some(Popup::Confirm { on_yes, .. }) => super::super::target_lines(on_yes)
            .into_iter()
            .map(|l| l.text)
            .collect(),
        other => panic!("no question: {other:?}"),
    }
}

fn selected_rows(state: &State) -> Vec<usize> {
    let page = state.page();
    super::super::select::window_rows(&page.windows[page.focus])
        .into_iter()
        .collect()
}

/// The library with three followed playlists (F1–F3) and own Mine.
fn library_followed() -> State {
    let mut state = State::default();
    open(
        &mut state,
        &GL,
        PageData::Library {
            playlists: list(
                vec![
                    playlist("f1", "F1", false),
                    playlist("f2", "F2", false),
                    playlist("f3", "F3", false),
                    playlist("p1", "Mine", true),
                ],
                0,
                4,
            ),
            albums: list(vec![album(10), album(11), album(12)], 0, 3),
            artists: list(vec![artist(20), artist(21), artist(22)], 0, 3),
            collected_tracks: Some(362),
        },
    );
    // On F1: row 0 is the pinned *Collected Tracks* (spec 0028).
    press(&mut state, &[Key::Char('j')]);
    state
}

/// Own playlist p1 Mine with tracks 4, 6, 8, 9 (ETag `e1`).
fn own_playlist_of_four() -> State {
    let mut state = library();
    open(
        &mut state,
        &[Key::Enter],
        playlist_data("p1", "Mine", true, &[4, 6, 8, 9]),
    );
    state
}

/// Spec 0020 AC10: `d s` with three rows selected, per window: the
/// question with 0019's several-items text and the three titles in list
/// order (hidden rows included); `y` sends the table's writes; `n` and
/// `Esc` send nothing and keep the selection; one target gives 0019's
/// one-item text; `confirm_removals = false` sends at once; other windows
/// and an empty selection do nothing.
#[test]
fn ac10_remove_selection() {
    use Key::{Char, Esc, Tab};
    let ds = typed("ds");
    let fav = |kind, id: &str| Out::Library(LibraryRequest::RemoveFavorite(kind, id.into()));
    // (name, state, keys selecting three rows, question, titles, sent, message)
    type Case = (
        &'static str,
        fn() -> State,
        Vec<Key>,
        &'static str,
        Vec<&'static str>,
        Vec<Out>,
        &'static str,
    );
    let cases: Vec<Case> = vec![
        (
            "the queue",
            || with_queue(&[7, 3, 9, 5], Some(3)),
            typed("ggs3j"),
            "Remove 3 tracks from the queue? (y/n)",
            vec!["T107", "T103", "T109"],
            vec![
                Out::Send(Command::RemoveFromQueue(EntryId(7))),
                Out::Send(Command::RemoveFromQueue(EntryId(3))),
                Out::Send(Command::RemoveFromQueue(EntryId(9))),
            ],
            "Removed 3 tracks from the queue",
        ),
        (
            "an own playlist's tracks",
            own_playlist_of_four,
            typed("scjjsjjsc"),
            "Remove 3 tracks from Mine? (y/n)",
            vec!["T4", "T8", "T9"],
            vec![Out::Library(LibraryRequest::RemoveFromPlaylist {
                uuid: "p1".into(),
                indices: vec![0, 2, 3],
                etag: "e1".into(),
            })],
            "Removed 3 tracks from Mine",
        ),
        (
            "favorite tracks",
            || {
                let mut state = State::default();
                open(&mut state, &GY, fav_data(tracks(1..5), 4));
                state
            },
            typed("js3j"),
            "Remove 3 tracks from Collected Tracks? (y/n)",
            vec!["T2", "T3", "T4"],
            vec![
                fav(FavoriteKind::Track, "2"),
                fav(FavoriteKind::Track, "3"),
                fav(FavoriteKind::Track, "4"),
            ],
            "Removed 3 tracks from Collected Tracks",
        ),
        (
            "library albums",
            library,
            [vec![Tab], typed("s3j")].concat(),
            "Remove 3 albums from your collection? (y/n)",
            vec!["Al10", "Al11", "Al12"],
            vec![
                fav(FavoriteKind::Album, "10"),
                fav(FavoriteKind::Album, "11"),
                fav(FavoriteKind::Album, "12"),
            ],
            "Removed 3 albums from collection",
        ),
        (
            "library artists",
            library,
            [vec![Tab, Tab], typed("s3j")].concat(),
            "Remove 3 artists from your collection? (y/n)",
            vec!["Ar20", "Ar21", "Ar22"],
            vec![
                fav(FavoriteKind::Artist, "20"),
                fav(FavoriteKind::Artist, "21"),
                fav(FavoriteKind::Artist, "22"),
            ],
            "Removed 3 artists from collection",
        ),
        (
            "followed playlists",
            library_followed,
            typed("s3j"),
            "Remove 3 playlists from your collection? (y/n)",
            vec!["F1", "F2", "F3"],
            vec![
                fav(FavoriteKind::Playlist, "f1"),
                fav(FavoriteKind::Playlist, "f2"),
                fav(FavoriteKind::Playlist, "f3"),
            ],
            "Removed 3 playlists from collection",
        ),
    ];
    for (name, setup, select, question, titles, sent, message) in cases {
        for confirm in [true, false] {
            let context = format!("{name}, confirm_removals {confirm}");
            let mut state = setup();
            state.confirm_removals = confirm;
            press(&mut state, &select);
            let effects = if confirm {
                assert_eq!(press(&mut state, &ds), vec![], "{context}: before y");
                assert_eq!(asked(&state).as_deref(), Some(question), "{context}");
                assert_eq!(targets(&state), titles, "{context}: titles");
                press(&mut state, &[Char('y')])
            } else {
                let effects = press(&mut state, &ds);
                assert_eq!(state.popup, None, "{context}: asked");
                effects
            };
            assert_eq!(outs(&effects), sent, "{context}: sent");
            for (id, _) in requests(&effects) {
                reply(&mut state, id, LibraryResponse::Done);
            }
            assert_eq!(state.message(), Some(message), "{context}: message");
        }
        // `n` and `Esc` send nothing and keep the selection.
        for answer in [Char('n'), Esc] {
            let mut state = setup();
            press(&mut state, &select);
            let before = if state.page().kind == PageKind::Queue {
                format!("{:?}", super::super::select::queue_entries(&state))
            } else {
                format!("{:?}", selected_rows(&state))
            };
            press(&mut state, &ds);
            assert_eq!(press(&mut state, &[answer]), vec![], "{name}: {answer:?}");
            assert_eq!(state.popup, None, "{name}: {answer:?}");
            let after = if state.page().kind == PageKind::Queue {
                format!("{:?}", super::super::select::queue_entries(&state))
            } else {
                format!("{:?}", selected_rows(&state))
            };
            assert_eq!(after, before, "{name}: {answer:?}: the selection");
        }
    }

    // The ETag the page had when asked, even after a reload in between.
    let mut state = own_playlist_of_four();
    press(&mut state, &typed("s2j"));
    press(&mut state, &ds);
    if let Some(super::super::Header::Playlist { etag, .. }) =
        &mut state.history.last_mut().unwrap().header
    {
        *etag = Some("e2".into());
    }
    assert_eq!(
        outs(&press(&mut state, &[Char('y')])),
        vec![Out::Library(LibraryRequest::RemoveFromPlaylist {
            uuid: "p1".into(),
            indices: vec![0, 1],
            etag: "e1".into(),
        })]
    );

    // Hidden rows are named and removed too.
    let mut state = State::default();
    open(&mut state, &GY, fav_data(tracks(1..5), 4));
    press(&mut state, &typed("s3j"));
    press(&mut state, &[Char('/')]);
    press(&mut state, &typed("T2"));
    press(&mut state, &[Key::Enter]);
    press(&mut state, &ds);
    assert_eq!(targets(&state), vec!["T1", "T2", "T3"]);

    // One target: 0019's one-item text, and its message.
    let mut state = State::default();
    open(&mut state, &GY, fav_data(tracks(1..5), 4));
    press(&mut state, &typed("jsc"));
    press(&mut state, &ds);
    assert_eq!(
        asked(&state).as_deref(),
        Some("Remove T2 from Collected Tracks? (y/n)")
    );
    assert_eq!(targets(&state), vec!["T2"]);
    let effects = press(&mut state, &[Char('y')]);
    reply(&mut state, requests(&effects)[0].0, LibraryResponse::Done);
    assert_eq!(state.message(), Some("Removed from Collected Tracks"));

    // A playlist that changed: 0006's message, the selection kept.
    let mut state = own_playlist_of_four();
    press(&mut state, &typed("s2j"));
    press(&mut state, &ds);
    let effects = press(&mut state, &[Char('y')]);
    fail(&mut state, requests(&effects)[0].0, PLAYLIST_CHANGED);
    assert_eq!(state.message(), Some(PLAYLIST_CHANGED));
    assert_eq!(selected_rows(&state), vec![0, 1]);

    // Other windows, and an empty selection: nothing.
    let album_page = || {
        let mut state = library();
        open(
            &mut state,
            &[Tab, Key::Enter],
            PageData::Album {
                album: album(10),
                tracks: list(tracks(1..4), 0, 3),
            },
        );
        state
    };
    let nothing: Vec<(&str, State, Vec<Key>)> = vec![
        ("an album's tracks", album_page(), typed("s2j")),
        (
            "a followed playlist's tracks",
            playlist_page(false),
            typed("s2j"),
        ),
        ("a mix", mix_page(), typed("s2j")),
        ("favorite tracks, nothing selected", fav_page(), vec![]),
        (
            "the queue, nothing selected",
            with_queue(&[1, 2], Some(1)),
            vec![],
        ),
    ];
    for (name, mut state, select) in nothing {
        press(&mut state, &select);
        let before = state.clone();
        assert_eq!(press(&mut state, &ds), vec![], "{name}");
        assert_eq!(state.popup, None, "{name}");
        state.pending.clear();
        state.pending_g = false;
        assert_eq!(state, before, "{name}: state");
    }
}

/// Spec 0020 AC11: `d s` in the library's Playlists with own and followed
/// playlists: one question for both, asked whatever `confirm_removals`
/// says; `y` deletes the own ones and unfollows the others; the message
/// counts both, and failed rows stay selected.
#[test]
fn ac11_remove_selected_playlists() {
    use Key::Char;
    // Mine (own), Theirs (followed), Other (own).
    let selected = || {
        let mut state = library();
        press(&mut state, &typed("s3j"));
        state
    };
    let sent = vec![
        Out::Library(LibraryRequest::DeletePlaylist { uuid: "p1".into() }),
        Out::Library(LibraryRequest::DeletePlaylist { uuid: "p3".into() }),
        Out::Library(LibraryRequest::RemoveFavorite(
            FavoriteKind::Playlist,
            "p2".into(),
        )),
    ];
    for confirm in [true, false] {
        let mut state = selected();
        state.confirm_removals = confirm;
        assert_eq!(press(&mut state, &typed("ds")), vec![], "{confirm}");
        assert_eq!(
            asked(&state).as_deref(),
            Some("Delete 2 playlists and remove 1 from your collection? (y/n)"),
            "{confirm}"
        );
        assert_eq!(
            targets(&state),
            vec![
                "Delete:",
                "Mine",
                "Other",
                "Remove from your collection:",
                "Theirs"
            ]
        );
        assert_eq!(outs(&press(&mut state, &[Char('y')])), sent, "{confirm}");
    }

    // All succeed: the message counts both, the selection clears.
    let mut state = selected();
    press(&mut state, &typed("ds"));
    let effects = press(&mut state, &[Char('y')]);
    for (id, _) in requests(&effects) {
        reply(&mut state, id, LibraryResponse::Done);
    }
    assert_eq!(
        state.message(),
        Some("Deleted 2 playlists and removed 1 from collection")
    );
    assert_eq!(selected_rows(&state), Vec::<usize>::new());

    // Some fail: how many, and the failed rows stay selected.
    let mut state = selected();
    press(&mut state, &typed("ds"));
    let asked_for = requests(&press(&mut state, &[Char('y')]));
    // Other's deletion (row 2) fails.
    reply(&mut state, asked_for[0].0, LibraryResponse::Done);
    fail(&mut state, asked_for[1].0, "Network error");
    reply(&mut state, asked_for[2].0, LibraryResponse::Done);
    assert_eq!(
        state.message(),
        Some("Deleted 1 playlist and removed 1 from collection; 1 failed")
    );
    assert_eq!(selected_rows(&state), vec![3]);

    // The followed one fails.
    let mut state = selected();
    press(&mut state, &typed("ds"));
    let asked_for = requests(&press(&mut state, &[Char('y')]));
    reply(&mut state, asked_for[0].0, LibraryResponse::Done);
    reply(&mut state, asked_for[1].0, LibraryResponse::Done);
    fail(&mut state, asked_for[2].0, "Network error");
    assert_eq!(state.message(), Some("Deleted 2 playlists; 1 failed"));
    assert_eq!(selected_rows(&state), vec![2]);

    // Only own playlists: `Delete N playlists?`, asked with the setting off.
    let mut state = library();
    state.confirm_removals = false;
    press(&mut state, &typed("scjjsc"));
    press(&mut state, &typed("ds"));
    assert_eq!(asked(&state).as_deref(), Some("Delete 2 playlists? (y/n)"));
    assert_eq!(targets(&state), vec!["Mine", "Other"]);
}

// --- spec 0022: editing playlists --------------------------------------------

use super::super::Rows;
use super::super::popup::{self, PlaylistField};

const CJ: Key = Key::Ctrl('j');
const CK: Key = Key::Ctrl('k');
const ACTIONS: Key = Key::Ctrl(' ');

fn moved(from: u32, to: u32, etag: &str) -> Out {
    Out::Library(LibraryRequest::MovePlaylistItem {
        uuid: "p1".into(),
        from,
        to,
        etag: etag.into(),
    })
}

fn moved_reply(etag: &str) -> LibraryResponse {
    LibraryResponse::Moved {
        etag: Some(etag.into()),
    }
}

fn row_ids(state: &State) -> Vec<u64> {
    match &state.page().focused().expect("a window").rows {
        Rows::Tracks(rows) => rows.iter().map(|t| t.id.0).collect(),
        other => panic!("not tracks: {other:?}"),
    }
}

fn positions(state: &State) -> Vec<u32> {
    state.page().focused().expect("a window").positions.clone()
}

fn cursor(state: &State) -> usize {
    state.page().focused().expect("a window").cursor
}

/// An own playlist of `ids` at `at` on Tidal, of `total` items in all.
fn own_playlist_at(ids: &[u64], at: Vec<u32>, total: u32) -> State {
    let mut state = library();
    let data = PageData::Playlist {
        playlist: playlist("p1", "Mine", true),
        etag: Some("e1".into()),
        tracks: ListPage {
            positions: at,
            added: Vec::new(),
            ..list(tracks(ids.iter().copied()), 0, total)
        },
    };
    open(&mut state, &[Key::Enter], data);
    state
}

/// The library, its first playlist being `first`.
fn library_with(first: PlaylistSummary) -> State {
    let mut state = State::default();
    let data = PageData::Library {
        playlists: list(vec![first], 0, 1),
        albums: list(vec![album(10)], 0, 1),
        artists: list(vec![artist(20)], 0, 1),
        collected_tracks: Some(362),
    };
    open(&mut state, &GL, data);
    // Row 0 is the pinned *Collected Tracks* (spec 0028).
    press(&mut state, &[Key::Char('j')]);
    state
}

/// AC5: `N` asks the name, then the description, then creates once.
#[test]
fn ac5_create_from_the_library() {
    for tabs in 0..3 {
        let mut state = library();
        press(&mut state, &vec![Key::Tab; tabs]);
        assert_eq!(press(&mut state, &[Key::Char('N')]), vec![], "tab {tabs}");
        assert!(matches!(
            state.popup,
            Some(Popup::NewPlaylist {
                description: None,
                ..
            })
        ));
        press(&mut state, &typed("  Road "));
        assert_eq!(press(&mut state, &[Key::Enter]), vec![], "name: no write");
        assert!(matches!(
            state.popup,
            Some(Popup::NewPlaylist {
                description: Some(_),
                ..
            })
        ));
        press(&mut state, &typed("Words"));
        let effects = press(&mut state, &[Key::Enter]);
        assert_eq!(
            outs(&effects),
            vec![Out::Library(LibraryRequest::CreatePlaylist {
                title: "Road".into(),
                description: "Words".into(),
            })]
        );
        assert_eq!(state.popup, None);
        let created = LibraryResponse::Created(playlist("p9", "Road", true));
        let effects = answer(&mut state, &effects, created);
        assert_eq!(state.message(), Some("Created Road"));
        assert_eq!(outs(&effects), vec![page(PageRequest::Library)], "no add");
    }
}

/// AC5: `Esc` at either prompt, or a blank name, sends nothing.
#[test]
fn ac5_create_cancelled_or_blank() {
    let rows: [(&str, Vec<Key>); 3] = [
        ("esc at the name", vec![Key::Esc]),
        (
            "esc at the description",
            vec![Key::Char('R'), Key::Enter, Key::Esc],
        ),
        ("a blank name", vec![Key::Char(' '), Key::Enter]),
    ];
    for (name, keys) in rows {
        let mut state = library();
        press(&mut state, &[Key::Char('N')]);
        assert!(state.popup.is_some(), "{name}: the prompt opened");
        assert_eq!(press(&mut state, &keys), vec![], "{name}");
        assert_eq!(state.popup, None, "{name}");
    }
}

/// AC5: *New playlist…* takes the same steps and adds its tracks after.
#[test]
fn ac5_new_playlist_asks_the_description() {
    let mut state = editing();
    add_to_playlist(&mut state, &GA);
    assert_eq!(press(&mut state, &[Key::Enter]), vec![]);
    press(&mut state, &typed("Road"));
    assert_eq!(press(&mut state, &[Key::Enter]), vec![]);
    press(&mut state, &typed("Words"));
    let effects = press(&mut state, &[Key::Enter]);
    assert_eq!(
        outs(&effects),
        vec![Out::Library(LibraryRequest::CreatePlaylist {
            title: "Road".into(),
            description: "Words".into(),
        })]
    );
    let created = LibraryResponse::Created(playlist("p9", "Road", true));
    let effects = answer(&mut state, &effects, created);
    assert!(outs(&effects).contains(&add("p9", &[1], false)));
}

/// AC5: `N` works on the library only.
#[test]
fn ac5_n_elsewhere_does_nothing() {
    let mut state = playlist_page(true);
    assert_eq!(press(&mut state, &[Key::Char('N')]), vec![]);
    assert_eq!(state.popup, None);
}

/// AC6: the actions of a playlist row, by kind.
#[test]
fn ac6_actions_of_a_playlist() {
    let own = |public| PlaylistSummary {
        public,
        ..playlist("p1", "Mine", true)
    };
    let labels = |p: &PlaylistSummary| -> Vec<String> {
        popup::playlist_actions(p)
            .iter()
            .map(MenuAction::label)
            .collect()
    };
    let edit = |public: &'static str| {
        vec![
            "Open",
            "Add to queue",
            "Play next",
            "Rename…",
            "Edit description…",
            public,
            "Track artists…",
            "Delete playlist",
            "Copy link",
        ]
    };
    assert_eq!(labels(&own(false)), edit("Make public"));
    assert_eq!(labels(&own(true)), edit("Make private"));
    assert_eq!(
        labels(&playlist("p2", "Theirs", false)),
        vec![
            "Open",
            "Add to queue",
            "Play next",
            "Add to collection",
            "Remove from collection",
            "Copy link"
        ]
    );
}

/// AC7: the prompts hold the current text; `Enter` sends the changed
/// field; a blank name or unchanged text sends nothing.
#[test]
fn ac7_edit_prompts() {
    use Key::{Backspace, Enter, Esc};
    let back = |n| vec![Backspace; n];
    let keys = |text: &str, last: Key| [typed(text), vec![last]].concat();
    let edit = |title: Option<&str>, description: Option<&str>| {
        vec![Out::Library(LibraryRequest::EditPlaylist {
            uuid: "p1".into(),
            title: title.map(Into::into),
            description: description.map(Into::into),
        })]
    };
    let rename = "Rename…";
    let describe = "Edit description…";
    // (name, action, the text it opens with, keys, what is sent)
    type Row<'a> = (&'a str, &'a str, &'a str, Vec<Key>, Vec<Out>);
    let rows: Vec<Row> = vec![
        (
            "a name",
            rename,
            "Mine",
            keys("2", Enter),
            edit(Some("Mine2"), None),
        ),
        ("trimmed", rename, "Mine", keys(" ", Enter), vec![]),
        ("unchanged", rename, "Mine", vec![Enter], vec![]),
        (
            "blank",
            rename,
            "Mine",
            [back(4), vec![Enter]].concat(),
            vec![],
        ),
        ("cancelled", rename, "Mine", keys("2", Esc), vec![]),
        (
            "a description",
            describe,
            "Old",
            keys("er", Enter),
            edit(None, Some("Older")),
        ),
        (
            "cleared",
            describe,
            "Old",
            [back(3), vec![Enter]].concat(),
            edit(None, Some("")),
        ),
        ("same description", describe, "Old", vec![Enter], vec![]),
        ("cancelled text", describe, "Old", keys("er", Esc), vec![]),
    ];
    for (name, action, text, keys, sent) in rows {
        let mut state = library_with(PlaylistSummary {
            description: Some("Old".into()),
            ..playlist("p1", "Mine", true)
        });
        assert_eq!(run_action(&mut state, &[ACTIONS], action), vec![], "{name}");
        let Some(Popup::EditPlaylist {
            text: held, field, ..
        }) = &state.popup
        else {
            panic!("{name}: no prompt: {:?}", state.popup);
        };
        assert_eq!(held, text, "{name}");
        let want = if action == rename {
            PlaylistField::Title
        } else {
            PlaylistField::Description
        };
        assert_eq!(*field, want, "{name}");
        assert_eq!(outs(&press(&mut state, &keys)), sent, "{name}");
        assert_eq!(state.popup, None, "{name}");
    }
}

/// AC7: public and private change at once, with no question.
#[test]
fn ac7_public_at_once() {
    for (public, label, message) in [
        (false, "Make public", "Mine is now public"),
        (true, "Make private", "Mine is now private"),
    ] {
        let mut state = library_with(PlaylistSummary {
            public,
            ..playlist("p1", "Mine", true)
        });
        let effects = run_action(&mut state, &[ACTIONS], label);
        assert_eq!(
            outs(&effects),
            vec![Out::Library(LibraryRequest::SetPlaylistPublic {
                uuid: "p1".into(),
                public: !public,
            })],
            "{label}"
        );
        assert_eq!(state.popup, None, "{label}");
        let effects = answer(&mut state, &effects, LibraryResponse::Done);
        assert_eq!(state.message(), Some(message));
        assert_eq!(outs(&effects), vec![page(PageRequest::Library)], "{label}");
    }
}

/// AC7: each success has its message, and the library and an open page of
/// the playlist are fetched again.
#[test]
fn ac7_success_messages_and_refetch() {
    let rows = [
        ("Rename…", typed("2"), "Renamed Mine2"),
        (
            "Edit description…",
            typed("Words"),
            "Saved the description of Mine",
        ),
    ];
    for (label, keys, message) in rows {
        let mut state = playlist_page(true);
        open(&mut state, &GL, library_data());
        press(&mut state, &[Key::Char('j')]);
        run_action(&mut state, &[ACTIONS], label);
        press(&mut state, &keys);
        let effects = press(&mut state, &[Key::Enter]);
        let effects = answer(&mut state, &effects, LibraryResponse::Done);
        assert_eq!(state.message(), Some(message));
        let sent = outs(&effects);
        assert!(sent.contains(&page(PageRequest::Library)), "{label}");
        assert!(
            sent.contains(&page(PageRequest::Playlist("p1".into()))),
            "{label}"
        );
    }
}

/// AC8: the row swaps with its neighbour and the cursor stays on it.
#[test]
fn ac8_move_swaps_and_keeps_the_cursor() {
    let mut state = own_playlist_of_four();
    let effects = press(&mut state, &[CJ]);
    assert_eq!(outs(&effects), vec![moved(0, 1, "e1")]);
    assert_eq!(row_ids(&state), vec![6, 4, 8, 9]);
    assert_eq!(cursor(&state), 1);
    assert_eq!(positions(&state), vec![0, 1, 2, 3]);

    answer(&mut state, &effects, moved_reply("e2"));
    let effects = press(&mut state, &[CK]);
    assert_eq!(outs(&effects), vec![moved(1, 0, "e2")]);
    assert_eq!(row_ids(&state), vec![4, 6, 8, 9]);
    assert_eq!(cursor(&state), 0);
}

/// AC8: a hidden video keeps its place on Tidal, so the request names the
/// neighbour's position, and the positions follow Tidal's order.
#[test]
fn ac8_move_over_videos_uses_positions() {
    // Rows at 0, 2, 3: a video at 1.
    let mut down = own_playlist_at(&[4, 6, 8], vec![0, 2, 3], 4);
    assert_eq!(outs(&press(&mut down, &[CJ])), vec![moved(0, 2, "e1")]);
    assert_eq!(row_ids(&down), vec![6, 4, 8]);
    assert_eq!(positions(&down), vec![1, 2, 3]);

    let mut up = own_playlist_at(&[4, 6, 8], vec![0, 2, 3], 4);
    press(&mut up, &[Key::Char('j')]);
    assert_eq!(outs(&press(&mut up, &[CK])), vec![moved(2, 0, "e1")]);
    assert_eq!(row_ids(&up), vec![6, 4, 8]);
    assert_eq!(positions(&up), vec![0, 1, 3]);
}

/// AC8: nothing to swap with at either end of the list.
#[test]
fn ac8_ends_of_the_list() {
    let mut state = own_playlist_of_four();
    assert_eq!(press(&mut state, &[CK]), vec![], "first row up");
    press(&mut state, &[Key::Char('G')]);
    assert_eq!(press(&mut state, &[CJ]), vec![], "last row down");
    assert_eq!(row_ids(&state), vec![4, 6, 8, 9]);

    let mut single = own_playlist_at(&[4], vec![], 1);
    assert_eq!(press(&mut single, &[CJ, CK]), vec![]);
}

/// AC8: the last loaded row of a longer list loads more, and stays.
#[test]
fn ac8_last_loaded_row_loads_more() {
    let mut state = own_playlist_at(&[4, 6], vec![], 200);
    let top = state.history.len() - 1;
    state.history[top].windows[0].cursor = 1;
    let effects = press(&mut state, &[CJ]);
    assert!(
        matches!(
            outs(&effects).as_slice(),
            [Out::Library(LibraryRequest::More { .. })]
        ),
        "{effects:?}"
    );
    assert_eq!(row_ids(&state), vec![4, 6]);
}

/// AC9: presses during a move only move the row; the answer sends the
/// rest in one request, with the answer's ETag.
#[test]
fn ac9_presses_merge_into_one_request() {
    let mut state = own_playlist_of_four();
    let first = press(&mut state, &[CJ]);
    assert_eq!(outs(&first), vec![moved(0, 1, "e1")]);
    assert_eq!(press(&mut state, &[CJ, CJ]), vec![], "no request yet");
    assert_eq!(row_ids(&state), vec![6, 8, 9, 4]);
    assert_eq!(cursor(&state), 3);
    let second = answer(&mut state, &first, moved_reply("e2"));
    assert_eq!(outs(&second), vec![moved(1, 3, "e2")]);
}

/// AC9: presses that end where Tidal has the track send nothing more.
#[test]
fn ac9_back_to_where_it_was_sends_nothing() {
    let mut state = own_playlist_of_four();
    let first = press(&mut state, &[CJ]);
    press(&mut state, &[CJ, CK]);
    assert_eq!(answer(&mut state, &first, moved_reply("e2")), vec![]);
    assert_eq!(row_ids(&state), vec![6, 4, 8, 9]);
}

/// AC9: while a move is on its way another track does not move.
#[test]
fn ac9_other_track_waits() {
    let mut state = own_playlist_of_four();
    let first = press(&mut state, &[CJ]);
    press(&mut state, &[Key::Char('j')]);
    assert_eq!(press(&mut state, &[CJ]), vec![]);
    assert_eq!(row_ids(&state), vec![6, 4, 8, 9]);
    assert_eq!(state.message(), None);
    answer(&mut state, &first, moved_reply("e2"));
    assert_eq!(outs(&press(&mut state, &[CJ])), vec![moved(2, 3, "e2")]);
}

/// AC9: leaving the page does not stop what was pressed.
#[test]
fn ac9_moves_continue_after_leaving() {
    let mut state = own_playlist_of_four();
    let first = press(&mut state, &[CJ]);
    press(&mut state, &[CJ]);
    press(&mut state, &[Key::Backspace]);
    assert_eq!(state.page().kind, PageKind::Library);
    let second = answer(&mut state, &first, moved_reply("e2"));
    assert_eq!(outs(&second), vec![moved(1, 2, "e2")]);
}

/// AC9: a settled move shows nothing, fetches nothing and keeps the ETag.
#[test]
fn ac9_settled_move_is_silent() {
    let mut state = own_playlist_of_four();
    let first = press(&mut state, &[CJ]);
    assert_eq!(answer(&mut state, &first, moved_reply("e2")), vec![]);
    assert_eq!(state.message(), None);
    assert_eq!(state.page().etag(), Some("e2"));
}

/// AC10: a failed move drops what was pressed, says why and reloads.
#[test]
fn ac10_failed_move_reloads() {
    for message in [PLAYLIST_CHANGED, "Could not reach Tidal: timeout"] {
        let mut state = own_playlist_of_four();
        let first = press(&mut state, &[CJ]);
        press(&mut state, &[CJ]);
        let (id, _) = one_request(&first);
        let effects = fail(&mut state, id, message);
        assert_eq!(state.message(), Some(message));
        assert_eq!(
            outs(&effects),
            vec![page(PageRequest::Playlist("p1".into()))],
            "{message}"
        );
    }
}

/// AC10: without an ETag the next move could not be sent: reload.
#[test]
fn ac10_no_etag_reloads() {
    let mut state = own_playlist_of_four();
    let first = press(&mut state, &[CJ]);
    let effects = answer(&mut state, &first, LibraryResponse::Moved { etag: None });
    assert_eq!(
        outs(&effects),
        vec![page(PageRequest::Playlist("p1".into()))]
    );
}

/// AC11: marks stay on their tracks.
#[test]
fn ac11_marks_follow_a_move() {
    use Key::Char;
    // (name, keys marking a row and placing the cursor, marks after `C-j`)
    let rows: [(&str, Vec<Key>, Vec<usize>); 2] = [
        ("the moved row", vec![Char('s'), Char('c')], vec![1]),
        (
            "the neighbour",
            vec![Char('j'), Char('s'), Char('c'), Char('k')],
            vec![0],
        ),
    ];
    for (name, keys, want) in rows {
        let mut state = own_playlist_of_four();
        press(&mut state, &keys);
        press(&mut state, &[CJ]);
        assert_eq!(selected_rows(&state), want, "{name}");
    }
}

/// AC11: refused under a kept filter and in motion mode.
#[test]
fn ac11_refused_with_a_filter_or_in_motion() {
    use Key::{Char, Enter};
    let rows: [(Vec<Key>, &str); 2] = [
        (
            vec![Char('/'), Char('T'), Enter],
            "Clear the filter to move tracks",
        ),
        (
            vec![Char('s'), Char('m')],
            "Leave motion mode to move tracks",
        ),
    ];
    for (keys, message) in rows {
        let mut state = own_playlist_of_four();
        press(&mut state, &keys);
        assert_eq!(press(&mut state, &[CJ]), vec![], "{message}");
        assert_eq!(state.message(), Some(message));
        assert_eq!(row_ids(&state), vec![4, 6, 8, 9], "{message}");
    }
}

/// AC11: only an own playlist's tracks move.
#[test]
fn ac11_not_an_own_playlist() {
    let mut followed = playlist_page(false);
    assert_eq!(press(&mut followed, &[CJ]), vec![]);
    assert_eq!(followed.message(), None);
    let mut other = library();
    assert_eq!(press(&mut other, &[CJ]), vec![]);
}

// --- spec 0024: browse ----------------------------------------------------------

const GB: [Key; 2] = [Key::Char('g'), Key::Char('b')];

fn link(title: &str, path: &str) -> PageLink {
    PageLink {
        title: title.into(),
        target: BrowseRef::Page(format!("pages/{path}")),
    }
}

fn links(items: Vec<PageLink>) -> ListItems {
    let total = items.len() as u32;
    ListItems::Links(list(items, 0, total))
}

fn section(title: &str, rows: ListItems, more: BrowseMore) -> BrowseSection {
    BrowseSection {
        title: title.into(),
        rows,
        more,
    }
}

fn browse_data(title: &str, sections: Vec<BrowseSection>) -> PageData {
    PageData::Browse {
        title: title.into(),
        sections,
    }
}

fn albums_items(ids: &[u64], offset: u32, total: u32) -> ListItems {
    ListItems::Albums(list(
        ids.iter().map(|&id| album(id)).collect(),
        offset,
        total,
    ))
}

/// The root page: *Discover* (*Home*, *Staff picks*, *For you*, *New*,
/// *Videos*), *Genres*, *Moods & Activities* (only *Videos*), *Decades*.
fn root_data() -> PageData {
    let home = PageLink {
        title: "Home".into(),
        target: BrowseRef::Home,
    };
    browse_data(
        "Browse",
        vec![
            section(
                "Discover",
                links(vec![
                    home,
                    link("Staff picks", "home"),
                    link("For you", "for_you"),
                    link("New", "explore_new_music"),
                    link("Videos", "videos"),
                ]),
                BrowseMore::None,
            ),
            section(
                "Genres",
                links(vec![
                    link("Hip-Hop", "genre_hiphop"),
                    link("Pop", "genre_pop"),
                ]),
                BrowseMore::None,
            ),
            section(
                "Moods & Activities",
                links(vec![link("Magazine", "tidal_magazine")]),
                BrowseMore::None,
            ),
            section(
                "Decades",
                links(vec![link("80s", "decades_80s")]),
                BrowseMore::None,
            ),
        ],
    )
}

fn root_page() -> State {
    let mut state = small();
    open(&mut state, &GB, root_data());
    state
}

fn tab_names(state: &State) -> Vec<String> {
    state.page().windows.iter().map(Window::tab_name).collect()
}

/// A genre page of three sections, whole: albums 10 and 11, a playlist, an
/// artist and a mix, tracks 1 to 3.
fn genre_data() -> PageData {
    browse_data(
        "Hip-Hop",
        vec![
            section(
                "New Albums",
                albums_items(&[10, 11], 0, 2),
                BrowseMore::None,
            ),
            section(
                "Playlists",
                ListItems::Playlists(list(vec![playlist("pl1", "Pl 1", false)], 0, 1)),
                BrowseMore::None,
            ),
            section(
                "Artists",
                ListItems::Artists(list(vec![artist(30)], 0, 1)),
                BrowseMore::None,
            ),
            section(
                "Mixes",
                ListItems::Mixes(list(vec![mix(1)], 0, 1)),
                BrowseMore::None,
            ),
            section(
                "Tracks",
                ListItems::Tracks(list(tracks(1..4), 0, 3)),
                BrowseMore::None,
            ),
        ],
    )
}

/// AC5: `g b` requests the root and shows its four sections as tabs,
/// *Discover* holding *Home*, *Staff picks*, *For you* and the links of
/// explore's untitled module.
#[test]
fn ac5_root_page() {
    let mut state = small();
    let (id, request) = one_request(&press(&mut state, &GB));
    assert_eq!(
        request,
        LibraryRequest::Page(PageRequest::Browse(BrowseRef::Root))
    );
    assert_eq!(
        kinds(&state),
        vec![PageKind::Queue, PageKind::Browse(BrowseRef::Root)]
    );
    assert_eq!(state.page().load, Load::Loading { id });
    reply(&mut state, id, LibraryResponse::Page(root_data()));
    assert_eq!(state.page().load, Load::Idle);
    assert_eq!(
        tab_names(&state),
        vec!["Discover", "Genres", "Moods & Activities", "Decades"]
    );
    assert_eq!(state.page().title(), "Browse");
    let titles: Vec<String> = (0..5)
        .map(|i| match window(&state, 0).row(i) {
            Some(Row::Link(link)) => link.title.clone(),
            other => panic!("not a link: {other:?}"),
        })
        .collect();
    assert_eq!(
        titles,
        vec!["Home", "Staff picks", "For you", "New", "Videos"]
    );
    assert_eq!(press(&mut state, &GB), vec![], "on top already");
    assert_eq!(state.history.len(), 2);
    // `Enter` on *Home* asks for the personal home.
    let (_, request) = one_request(&press(&mut state, &[Key::Enter]));
    assert_eq!(
        request,
        LibraryRequest::Page(PageRequest::Browse(BrowseRef::Home))
    );
}

/// AC9: `Enter` on a link pushes a browse page and requests it; `[` and
/// `]` wrap; `Enter` on an album, playlist, artist or mix opens that page;
/// `Backspace` restores the tab and cursor with no request; `g b` from
/// another page fetches the root.
#[test]
fn ac9_navigation() {
    use Key::{Backspace, Char, Enter};
    let mut state = root_page();
    // A genre: a link to its page.
    press(&mut state, &[Char(']')]);
    let (id, request) = one_request(&press(&mut state, &[Enter]));
    assert_eq!(
        request,
        LibraryRequest::Page(PageRequest::Browse(BrowseRef::Page(
            "pages/genre_hiphop".into()
        )))
    );
    assert_eq!(
        state.page().kind,
        PageKind::Browse(BrowseRef::Page("pages/genre_hiphop".into()))
    );
    reply(&mut state, id, LibraryResponse::Page(genre_data()));
    assert_eq!(state.page().title(), "Hip-Hop");

    // Tabs wrap in both directions.
    let focus = |state: &State| state.page().focus;
    let moves: [(Key, usize); 7] = [
        (Char(']'), 1),
        (Char(']'), 2),
        (Char(']'), 3),
        (Char(']'), 4),
        (Char(']'), 0),
        (Char('['), 4),
        (Char('['), 3),
    ];
    for (key, want) in moves {
        assert_eq!(press(&mut state, &[key]), vec![], "{key:?}");
        assert_eq!(focus(&state), want, "{key:?}");
    }

    // Each kind of row opens its page.
    let rows: [(usize, PageRequest); 4] = [
        (0, PageRequest::Album(10)),
        (1, PageRequest::Playlist("pl1".into())),
        (2, PageRequest::Artist(30)),
        (3, PageRequest::Mix("m1".into())),
    ];
    for (tab, want) in rows {
        let mut state = state.clone();
        let jumps = (tab + 5 - focus(&state)) % 5;
        press(&mut state, &vec![Char(']'); jumps]);
        let (_, request) = one_request(&press(&mut state, &[Enter]));
        assert_eq!(request, LibraryRequest::Page(want), "tab {tab}");
    }

    // Back: the tab and cursor as they were, nothing asked.
    press(&mut state, &[Char(']'), Char(']'), Char('j')]);
    let before = (
        state.page().focus,
        window(&state, state.page().focus).cursor,
    );
    let (id, _) = one_request(&press(&mut state, &[Enter]));
    assert!(matches!(state.page().kind, PageKind::Album(_)));
    reply(
        &mut state,
        id,
        LibraryResponse::Page(PageData::Album {
            album: album(10),
            tracks: list(tracks(1..3), 0, 2),
        }),
    );
    assert_eq!(press(&mut state, &[Backspace]), vec![]);
    assert_eq!(
        (
            state.page().focus,
            window(&state, state.page().focus).cursor
        ),
        before
    );

    // `g b` from another page fetches the root again.
    let mut state = library();
    let (_, request) = one_request(&press(&mut state, &GB));
    assert_eq!(
        request,
        LibraryRequest::Page(PageRequest::Browse(BrowseRef::Root))
    );
    assert_eq!(
        kinds(&state),
        vec![
            PageKind::Queue,
            PageKind::Library,
            PageKind::Browse(BrowseRef::Root)
        ]
    );
}

/// AC4 (UI half): a section with a `dataApiPath` asks for more as it
/// scrolls, from the offset after what the page held (rows left out
/// counted); a whole section, and one with every row, never asks.
#[test]
fn ac4_section_scroll() {
    use Key::Char;
    let path = "pages/data/abc?albumId=1";
    // 3 albums kept of 4 asked (one left out), 12 in all.
    let mut page = list(vec![album(10), album(11), album(12)], 0, 12);
    page.hidden = 1;
    let data = browse_data(
        "New",
        vec![section(
            "New Albums",
            ListItems::Albums(page),
            BrowseMore::Data(path.into()),
        )],
    );
    let mut state = small();
    open(&mut state, &GB, data);
    assert_eq!(window(&state, 0).next_offset, 4);
    assert_eq!(window(&state, 0).total, Some(12));
    assert_eq!(window(&state, 0).title(), "New Albums (12)");
    // Near the end of the loaded rows: the next page is asked.
    let (id, request) = one_request(&press(&mut state, &[Char('j')]));
    assert_eq!(request, more(ListRef::BrowseData(path.into()), 4, 2));
    reply(
        &mut state,
        id,
        LibraryResponse::Items(albums_items(&[13, 14], 4, 12)),
    );
    assert_eq!(window(&state, 0).rows.len(), 5);
    assert_eq!(window(&state, 0).next_offset, 6);

    // An empty answer of another kind (the API cannot tell the kind of
    // an empty page) ends the load, keeps the rows and is not asked again.
    let mut state = small();
    open(
        &mut state,
        &GB,
        browse_data(
            "New",
            vec![section(
                "Songs",
                ListItems::Tracks(list(tracks(1..4), 0, 12)),
                BrowseMore::Data(path.into()),
            )],
        ),
    );
    let (id, _) = one_request(&press(&mut state, &[Char('j')]));
    let empty = ListItems::Mixed(list(Vec::new(), 3, 12));
    reply(&mut state, id, LibraryResponse::Items(empty));
    assert_eq!(window(&state, 0).load, Load::Idle);
    assert_eq!(window(&state, 0).rows.len(), 3);
    for key in [Char('j'), Char('j'), Char('G')] {
        assert_eq!(press(&mut state, &[key]), vec![], "after the empty answer");
    }

    // A section without a path never asks; nor does one that is complete.
    let whole = |more: BrowseMore, total: u32| {
        let mut state = small();
        open(
            &mut state,
            &GB,
            browse_data(
                "New",
                vec![section("A", albums_items(&[10, 11, 12], 0, total), more)],
            ),
        );
        state
    };
    for (name, mut state) in [
        ("no path", whole(BrowseMore::None, 9)),
        ("complete", whole(BrowseMore::Data(path.into()), 3)),
    ] {
        for key in [Char('j'), Char('j'), Char('G')] {
            assert_eq!(press(&mut state, &[key]), vec![], "{name}");
        }
    }
}

/// A *Recently played*-like section: a preview of tracks 1 to 3 with a
/// `viewAll`.
fn view_all_section(title: &str, path: &str) -> BrowseSection {
    section(
        title,
        ListItems::Tracks(list(tracks(1..4), 0, 3)),
        BrowseMore::ViewAll(path.into()),
    )
}

fn mixed_items() -> ListItems {
    ListItems::Mixed(list(
        vec![
            MixedRow::Track(track(1)),
            MixedRow::Album(album(10)),
            MixedRow::Track(track(2)),
            MixedRow::Playlist(playlist("pl1", "Pl 1", false)),
            MixedRow::Artist(artist(30)),
            MixedRow::Mix(mix(1)),
            MixedRow::Track(track(3)),
        ],
        0,
        7,
    ))
}

/// AC7 (UI half): the first time a tab with a `viewAll` is shown it asks
/// once; the answer replaces the preview whatever its kinds, the cursor
/// stays, and the title ends in `…` until then; a failure keeps the
/// preview and goes to the message row.
#[test]
fn ac7_view_all_tab() {
    use Key::Char;
    let data = browse_data(
        "Home",
        vec![
            view_all_section("Recently", "home/pages/recent"),
            view_all_section("Picks", "home/pages/picks"),
            section(
                "Whole",
                ListItems::Tracks(list(tracks(1..3), 0, 2)),
                BrowseMore::None,
            ),
        ],
    );
    let mut state = small();
    let effects = open(&mut state, &GB, data);
    // The first tab is shown at once.
    let (id, request) = one_request(&effects);
    assert_eq!(
        request,
        more(ListRef::BrowseViewAll("home/pages/recent".into()), 0, 2)
    );
    // Only the tab being fetched says so: `…` also ends a cut title.
    assert_eq!(tab_names(&state), vec!["Recently…", "Picks", "Whole"]);
    assert_eq!(window(&state, 0).title(), "Recently… (3)");
    // Nothing more while it is on its way; the cursor moves meanwhile.
    assert_eq!(press(&mut state, &[Char('j')]), vec![]);
    assert_eq!(window(&state, 0).cursor, 1);
    reply(&mut state, id, LibraryResponse::Items(mixed_items()));
    assert!(
        window(&state, 0).rows.is_mixed(),
        "{:?}",
        window(&state, 0).rows
    );
    assert_eq!(window(&state, 0).rows.len(), 7);
    assert_eq!(window(&state, 0).cursor, 1);
    assert_eq!(window(&state, 0).title(), "Recently (7)");
    assert!(window(&state, 0).complete());
    // Moving asks for nothing more.
    assert_eq!(
        press(&mut state, &[Char('j'), Char('j'), Char('G')]),
        vec![]
    );

    // The second tab asks when first shown, and fails: preview kept.
    let (id, request) = one_request(&press(&mut state, &[Char(']')]));
    assert_eq!(
        request,
        more(ListRef::BrowseViewAll("home/pages/picks".into()), 0, 2)
    );
    fail(&mut state, id, "Tidal answered 400");
    assert_eq!(state.message(), Some("Tidal answered 400"));
    assert_eq!(window(&state, 1).rows.len(), 3);
    assert_eq!(tab_names(&state)[1], "Picks");
    // A tab already shown never asks again; nor does a whole one.
    assert_eq!(
        press(&mut state, &[Char('['), Char(']'), Char(']')]),
        vec![]
    );
    assert_eq!(press(&mut state, &[Char(']'), Char(']')]), vec![]);
}

/// AC10: `Enter` on a track of a mixed section queues only its tracks,
/// from that track; `Z` and the actions popup work on its rows; a link has
/// neither.
#[test]
fn ac10_rows_and_actions() {
    use Key::{Char, Enter};
    let mixed = || {
        let mut state = small();
        open(
            &mut state,
            &GB,
            browse_data(
                "Home",
                vec![section("Mixed", mixed_items(), BrowseMore::None)],
            ),
        );
        state
    };
    // The third row is track 2: the tracks are 1, 2 and 3, from the second.
    let mut state = mixed();
    press(&mut state, &[Char('j'), Char('j')]);
    assert_eq!(
        outs(&press(&mut state, &[Enter])),
        send(Command::LoadQueue {
            tracks: tracks([1, 2, 3]),
            start: 1,
        })
    );
    // A row of another kind opens its page, as anywhere.
    let mut state = mixed();
    press(&mut state, &[Char('j')]);
    let (_, request) = one_request(&press(&mut state, &[Enter]));
    assert_eq!(request, LibraryRequest::Page(PageRequest::Album(10)));

    // `Z` per row of the mixed section.
    let rows: [(usize, Option<Item>); 7] = [
        (0, Some(Item::Track(TrackId(1)))),
        (1, Some(Item::Album(10))),
        (3, Some(Item::Playlist("pl1".into()))),
        (4, None),
        (5, None),
        (6, Some(Item::Track(TrackId(3)))),
        (2, Some(Item::Track(TrackId(2)))),
    ];
    for (row, item) in rows {
        let mut state = mixed();
        press(&mut state, &vec![Char('j'); row]);
        let want = item.map_or(vec![], |item| send(open_items(item, InsertAt::End)));
        assert_eq!(outs(&press(&mut state, &[Char('Z')])), want, "row {row}");
    }
    // The actions popup of a track.
    let mut state = mixed();
    assert_eq!(press(&mut state, &GA), vec![]);
    assert!(
        labels(&state).iter().any(|l| l == "Add to queue"),
        "{:?}",
        labels(&state)
    );

    // A link: `Enter` opens, `Z` and the popup do nothing.
    let mut state = root_page();
    assert_eq!(press(&mut state, &[Char('Z')]), vec![]);
    assert_eq!(press(&mut state, &GA), vec![]);
    assert_eq!(state.popup, None);
    assert_eq!(press(&mut state, &[Char('d'), Char('d')]), vec![]);
    assert_eq!(state.popup, None);
}

/// AC16: a hidden page's link on a later page of a section is hidden too.
/// The next `offset` counts it, and a finished section counts what it
/// shows, not Tidal's total.
#[test]
fn ac16_hidden_links_on_later_pages() {
    use Key::Char;
    let path = "pages/data/moods";
    let first = list(
        vec![
            link("Sleep", "mood_sleep"),
            link("Videos", "videos"),
            link("Relax", "mood_relax"),
        ],
        0,
        6,
    );
    let data = browse_data(
        "Explore",
        vec![section(
            "Moods",
            ListItems::Links(first),
            BrowseMore::Data(path.into()),
        )],
    );
    let mut state = small();
    state.hide_browse_pages = vec!["videos".into(), "tidal_magazine".into()];
    open(&mut state, &GB, data);
    assert_eq!(window(&state, 0).rows.len(), 2);
    assert_eq!(window(&state, 0).next_offset, 3);

    let (id, request) = one_request(&press(&mut state, &[Char('j')]));
    assert_eq!(request, more(ListRef::BrowseData(path.into()), 3, 2));
    let second = list(
        vec![
            link("Focus", "mood_focus"),
            link("Magazine", "tidal_magazine"),
        ],
        3,
        6,
    );
    reply(
        &mut state,
        id,
        LibraryResponse::Items(ListItems::Links(second)),
    );
    assert_eq!(window(&state, 0).rows.len(), 3, "the magazine stays hidden");

    let (id, _) = one_request(&press(&mut state, &[Char('j')]));
    let third = list(vec![link("Happy", "m_happy")], 5, 6);
    reply(
        &mut state,
        id,
        LibraryResponse::Items(ListItems::Links(third)),
    );
    assert_eq!(window(&state, 0).rows.len(), 4);
    assert_eq!(window(&state, 0).title(), "Moods (4)");
}

/// AC16: links to a hidden page are not shown, on the root and on any
/// browse page; a section left with none is dropped; the name must match
/// exactly; `[]` shows them all.
#[test]
fn ac16_hidden_links() {
    let hidden = |names: &[&str]| names.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
    let titles = |state: &State, tab: usize| -> Vec<String> {
        (0..window(state, tab).len())
            .filter_map(|i| match window(state, tab).row(i) {
                Some(Row::Link(link)) => Some(link.title.clone()),
                _ => None,
            })
            .collect()
    };
    // (name, hidden pages, tabs, links of the first tab)
    type Case = (
        &'static str,
        Vec<String>,
        Vec<&'static str>,
        Vec<&'static str>,
    );
    let rows: [Case; 5] = [
        (
            "the default pair",
            hidden(&["videos", "tidal_magazine"]),
            vec!["Discover", "Genres", "Decades"],
            vec!["Home", "Staff picks", "For you", "New"],
        ),
        (
            "nothing hidden",
            hidden(&[]),
            vec!["Discover", "Genres", "Moods & Activities", "Decades"],
            vec!["Home", "Staff picks", "For you", "New", "Videos"],
        ),
        (
            "a name that matches no link",
            hidden(&["nothing_here"]),
            vec!["Discover", "Genres", "Moods & Activities", "Decades"],
            vec!["Home", "Staff picks", "For you", "New", "Videos"],
        ),
        (
            "exact match, case included",
            hidden(&["Videos", "video", "pages/videos"]),
            vec!["Discover", "Genres", "Moods & Activities", "Decades"],
            vec!["Home", "Staff picks", "For you", "New", "Videos"],
        ),
        (
            "a page reached some other way is no link",
            hidden(&["home"]),
            vec!["Discover", "Genres", "Moods & Activities", "Decades"],
            vec!["Home", "For you", "New", "Videos"],
        ),
    ];
    for (name, hide, tabs, first) in rows {
        let mut state = small();
        state.hide_browse_pages = hide.clone();
        open(&mut state, &GB, root_data());
        assert_eq!(tab_names(&state), tabs, "{name}");
        assert_eq!(titles(&state, 0), first, "{name}");
        // Any browse page: the same rule.
        let mut state = small();
        state.hide_browse_pages = hide;
        open(&mut state, &GB, root_data());
        let (id, _) = one_request(&press(&mut state, &[Key::Enter]));
        reply(&mut state, id, LibraryResponse::Page(root_data()));
        assert_eq!(tab_names(&state), tabs, "{name}: below the root");
    }
}

// --- spec 0028: Collected Tracks ------------------------------------------------

/// The library with the cursor on the pinned *Collected Tracks* row
/// (collected tracks: 362).
fn pinned() -> State {
    let mut state = State::default();
    open(&mut state, &GL, library_data());
    state
}

fn library_collected(count: Option<u32>, playlists_total: u32, rows: u32) -> PageData {
    PageData::Library {
        playlists: list(playlists(0..rows), 0, playlists_total),
        albums: list(vec![album(10)], 0, 1),
        artists: list(vec![artist(20)], 0, 1),
        collected_tracks: count,
    }
}

/// 0028 AC2: the library's Playlists start with the pinned row and its
/// count, then the playlists; the total, the next offset and `Loading
/// more…` count playlists only; a reload keeps the row first; no other
/// window or page has it.
#[test]
fn ac2_collected_tracks_row() {
    // (name, count) -> the first row and the playlists after it
    let cases = [
        ("a total", Some(362)),
        ("none", Some(0)),
        ("an older player", None),
    ];
    for (name, count) in cases {
        let mut state = State::default();
        open(&mut state, &GL, library_collected(count, 3, 3));
        let w = window(&state, 0);
        assert_eq!(w.row(0), Some(Row::Collected(count)), "{name}");
        let titles: Vec<String> = (1..w.len())
            .map(|i| match w.row(i) {
                Some(Row::Playlist(p)) => p.title.clone(),
                other => panic!("{name}: row {i}: {other:?}"),
            })
            .collect();
        assert_eq!(titles, ["P0", "P1", "P2"], "{name}");
        assert_eq!(w.len(), 4, "{name}");
        assert_eq!(w.total, Some(3), "{name}: playlists only");
        assert_eq!(w.title(), "Playlists (3)", "{name}");
        assert_eq!(w.cursor, 0, "{name}: the cursor starts on it");
        assert!(matches!(window(&state, 1).row(0), Some(Row::Album(_))));
        assert!(matches!(window(&state, 2).row(0), Some(Row::Artist(_))));
    }

    // Paging counts playlists: 50 loaded of 120, the next page from 50.
    let mut state = State::default();
    open(&mut state, &GL, library_collected(Some(362), 120, 50));
    assert_eq!(window(&state, 0).rows.len(), 51);
    assert_eq!(window(&state, 0).next_offset, 50);
    let (id, request) = one_request(&press(&mut state, &[Key::Char('G')]));
    assert_eq!(request, more(ListRef::Playlists, 50, 50));
    assert_eq!(window(&state, 0).load, Load::Loading { id });
    reply(
        &mut state,
        id,
        LibraryResponse::Items(ListItems::Playlists(list(playlists(50..100), 50, 120))),
    );
    let w = window(&state, 0);
    assert_eq!((w.rows.len(), w.next_offset), (101, 100));
    assert_eq!(w.row(0), Some(Row::Collected(Some(362))));
    assert_eq!(w.total, Some(120));
    assert!(!w.complete());

    // A reload keeps it first, with the new count.
    let mut state = library();
    let effects = run_action(&mut state, &[Key::Tab, Key::Ctrl(' ')], "Add to collection");
    let effects = answer(&mut state, &effects, LibraryResponse::Done);
    let (id, request) = one_request(&effects);
    assert_eq!(request, LibraryRequest::Page(PageRequest::Library));
    reply(
        &mut state,
        id,
        LibraryResponse::Page(library_collected(Some(363), 3, 3)),
    );
    assert_eq!(
        window(&state, 0).row(0),
        Some(Row::Collected(Some(363))),
        "a reload"
    );
    assert_eq!(window(&state, 0).rows.len(), 4);

    // No other page has the row.
    let mut state = State::default();
    open(&mut state, &GY, fav_data(tracks(1..4), 3));
    assert!(matches!(window(&state, 0).row(0), Some(Row::Track(_))));
}

/// 0028 AC3: `Enter` on the pinned row opens the Collected Tracks page, as
/// `g y` does; `g y` with that page on top does nothing.
#[test]
fn ac3_collected_tracks_row_opens_page() {
    let mut state = pinned();
    let (id, request) = one_request(&press(&mut state, &[Key::Enter]));
    assert_eq!(request, LibraryRequest::Page(PageRequest::FavoriteTracks));
    assert_eq!(
        kinds(&state),
        vec![PageKind::Queue, PageKind::Library, PageKind::FavoriteTracks]
    );
    reply(
        &mut state,
        id,
        LibraryResponse::Page(fav_data(tracks(1..4), 3)),
    );
    assert_eq!(press(&mut state, &GY), vec![]);
    assert_eq!(kinds(&state).len(), 3, "g y on top does nothing");
    // `g y` from the library pushes the same page.
    let mut state = pinned();
    let (_, request) = one_request(&press(&mut state, &GY));
    assert_eq!(request, LibraryRequest::Page(PageRequest::FavoriteTracks));
    assert_eq!(state.page().kind, PageKind::FavoriteTracks);
}

/// 0028 AC4: `Z`, `C-z` and the popup's *Add to queue*, *Play next* and
/// *Add to playlist…* on the pinned row load every favorite track, then
/// send one command; `Esc` cancels, above 40 000 is refused, none says so.
#[test]
fn ac4_collected_tracks_row_whole_list() {
    use Key::{Char, Ctrl, Esc};
    type Start = fn(&mut State) -> Vec<Effect>;
    // (name, how it starts, what is sent for the tracks)
    let open_at = |at: InsertAt| {
        move |tracks: std::ops::Range<u64>| {
            // The loaded tracks themselves, not their IDs (0028 Bugs).
            send(Command::AddToQueue {
                tracks: self::tracks(tracks),
                at,
            })
        }
    };
    type Sent = Box<dyn Fn(std::ops::Range<u64>) -> Vec<Out>>;
    let cases: Vec<(&str, Start, Sent)> = vec![
        (
            "Z",
            |s| press(s, &[Char('Z')]),
            Box::new(open_at(InsertAt::End)),
        ),
        (
            "C-z",
            |s| press(s, &[Ctrl('z')]),
            Box::new(open_at(InsertAt::End)),
        ),
        (
            "Add to queue",
            |s| run_action(s, &GA, "Add to queue"),
            Box::new(open_at(InsertAt::End)),
        ),
        (
            "Play next",
            |s| run_action(s, &GA, "Play next"),
            Box::new(open_at(InsertAt::Next)),
        ),
        (
            "Add to playlist…",
            |s| {
                add_to_playlist(s, &GA);
                press(s, &[Char('j'), Key::Enter])
            },
            Box::new(|tracks| {
                let ids: Vec<u64> = tracks.collect();
                vec![add("p1", &ids, false)]
            }),
        ),
    ];
    let first = more(ListRef::FavoriteTracks, 0, 100);
    for (name, start, sent) in &cases {
        // Whole: three pages, then one command in list order.
        let mut state = pinned();
        let (id, request) = one_request(&start(&mut state));
        assert_eq!(request, first, "{name}");
        assert_eq!(state.message(), Some("Loading…"), "{name}");
        let effects = reply(&mut state, id, items_tracks(tracks(0..100), 0, 250));
        let (id, request) = one_request(&effects);
        assert_eq!(request, more(ListRef::FavoriteTracks, 100, 100), "{name}");
        assert_eq!(state.message(), Some("Loading 100 of 250…"), "{name}");
        let effects = reply(&mut state, id, items_tracks(tracks(100..200), 100, 250));
        let (id, request) = one_request(&effects);
        assert_eq!(request, more(ListRef::FavoriteTracks, 200, 100), "{name}");
        assert_eq!(state.message(), Some("Loading 200 of 250…"), "{name}");
        let effects = reply(&mut state, id, items_tracks(tracks(200..250), 200, 250));
        assert_eq!(outs(&effects), sent(0..250), "{name}");
        assert_eq!((state.whole_list.clone(), state.message()), (None, None));
        assert_eq!(kinds(&state).len(), 2, "{name}: no page opened");

        // `Esc` cancels: nothing is sent, the late answer is dropped.
        let mut state = pinned();
        let (id, _) = one_request(&start(&mut state));
        assert_eq!(press(&mut state, &[Esc]), vec![], "{name}");
        assert_eq!((state.whole_list.clone(), state.message()), (None, None));
        let effects = reply(&mut state, id, items_tracks(tracks(0..100), 0, 250));
        assert_eq!(effects, vec![], "{name}: after Esc");

        // Above 40 000: refused with 0006's message, nothing more asked.
        let mut state = pinned();
        let (id, _) = one_request(&start(&mut state));
        let effects = reply(&mut state, id, items_tracks(tracks(0..100), 0, 40_001));
        assert_eq!(effects, vec![], "{name}: refused");
        assert_eq!(
            state.message(),
            Some("Too many tracks to queue at once (40 001)"),
            "{name}"
        );
        assert_eq!(state.whole_list, None, "{name}");

        // None: nothing is sent.
        let mut state = pinned();
        let (id, _) = one_request(&start(&mut state));
        let effects = reply(&mut state, id, items_tracks(vec![], 0, 0));
        assert_eq!(effects, vec![], "{name}: empty");
        assert_eq!(state.message(), Some("Collected Tracks is empty"), "{name}");
        assert_eq!(state.whole_list, None, "{name}");
    }

    // *Add to playlist…* keeps 0006's duplicate check: track 4 is in the
    // loaded copy of Mine.
    let mut state = playlist_page(true);
    open(&mut state, &GL, library_data());
    add_to_playlist(&mut state, &GA);
    let (id, _) = one_request(&press(&mut state, &[Char('j'), Key::Enter]));
    let effects = reply(&mut state, id, items_tracks(tracks(1..8), 0, 7));
    assert_eq!(effects, vec![]);
    assert_eq!(
        state.popup,
        Some(Popup::Confirm {
            question: "Already in Mine: add again? (y/n)".into(),
            on_yes: Confirmed::AddToPlaylist {
                uuid: "p1".into(),
                title: "Mine".into(),
                tracks: tracks(1..8),
            },
            scroll: 0,
        })
    );

    // Disconnected: nothing is asked or sent.
    let mut state = pinned();
    update(&mut state, Action::Disconnected { shut_down: false });
    assert_eq!(press(&mut state, &[Char('Z')]), vec![]);
    assert_eq!(state.whole_list, None);
}

/// 0028 AC5: the actions popup on the pinned row, and the keys that do
/// nothing on it.
#[test]
fn ac5_collected_tracks_row_actions() {
    use Key::{Char, Esc};
    let mut state = pinned();
    assert_eq!(press(&mut state, &GA), vec![]);
    assert_eq!(
        labels(&state),
        ["Open", "Add to queue", "Play next", "Add to playlist…"]
    );
    press(&mut state, &[Esc]);
    // *Open* opens the page.
    let effects = run_action(&mut state, &GA, "Open");
    assert_eq!(
        outs(&effects),
        vec![page(PageRequest::FavoriteTracks)],
        "Open"
    );

    // `r`, *Go to radio* and `d d`: nothing, no popup.
    let before = pinned();
    let mut state = before.clone();
    assert_eq!(press(&mut state, &[Char('r')]), vec![]);
    assert_eq!(press(&mut state, &[Char('d'), Char('d')]), vec![]);
    assert_eq!(state, before);
    // Bound `[[actions]]` find no such entry on the row either.
    for kind in [
        ActionKind::GoToRadio,
        ActionKind::DeleteFromLiked,
        ActionKind::AddToLiked,
        ActionKind::DeletePlaylist,
    ] {
        let mut state = before.clone();
        bind(&mut state, kind);
        assert_eq!(press(&mut state, &[MX]), vec![], "{kind:?}");
        assert_eq!(state.history, before.history, "{kind:?}");
        assert_eq!(state.popup, None, "{kind:?}");
    }
    // The bound *Add to queue* and *Play next* load the tracks.
    for kind in [ActionKind::AddToQueue, ActionKind::PlayNext] {
        let mut state = before.clone();
        bind(&mut state, kind);
        let (_, request) = one_request(&press(&mut state, &[MX]));
        assert_eq!(request, more(ListRef::FavoriteTracks, 0, 100), "{kind:?}");
    }
}

/// 0028 AC8: the Collected Tracks page's texts, the library's empty lists
/// and the favorite messages and questions per kind.
#[test]
fn ac8_collected_tracks_texts() {
    use Key::{Char, Tab};
    // The title row, the window name and title, the empty message.
    let mut state = State::default();
    open(&mut state, &GY, fav_data(tracks(1..4), 362));
    assert_eq!(state.page().title(), "Collected Tracks · 362 tracks");
    assert_eq!(window(&state, 0).kind.name(), "Collected Tracks");
    assert_eq!(window(&state, 0).title(), "Collected Tracks (362)");
    let mut empty = State::default();
    open(&mut empty, &GY, fav_data(vec![], 0));
    assert_eq!(window(&empty, 0).empty_message(), "No collected tracks yet");
    // The failure.
    let mut state = State::default();
    let (id, _) = one_request(&press(&mut state, &GY));
    fail(&mut state, id, "Could not reach Tidal: down");
    assert_eq!(
        state.page().load,
        Load::Failed("Could not load Collected Tracks: Could not reach Tidal: down".into())
    );
    // The library's empty Albums and Artists.
    let mut state = State::default();
    open(
        &mut state,
        &GL,
        PageData::Library {
            playlists: list(vec![], 0, 0),
            albums: list(vec![], 0, 0),
            artists: list(vec![], 0, 0),
            collected_tracks: Some(0),
        },
    );
    assert_eq!(
        window(&state, 1).empty_message(),
        "No albums in your collection yet"
    );
    assert_eq!(
        window(&state, 2).empty_message(),
        "No artists in your collection yet"
    );

    // Per kind: the popup labels, the messages, the questions.
    type Setup = fn() -> State;
    // (kind, setup, keys to the row, add label, added, remove label,
    // removed, question)
    type Kind = (&'static str, Setup, Vec<Key>, [&'static str; 5]);
    let kinds: Vec<Kind> = vec![
        (
            "track",
            fav_page,
            vec![],
            [
                "Add to Collected Tracks",
                "Added to Collected Tracks",
                "Remove from Collected Tracks",
                "Removed from Collected Tracks",
                "Remove T1 from Collected Tracks? (y/n)",
            ],
        ),
        (
            "album",
            library,
            vec![Tab],
            [
                "Add to collection",
                "Added to collection",
                "Remove from collection",
                "Removed from collection",
                "Remove Al10 from your collection? (y/n)",
            ],
        ),
        (
            "artist",
            library,
            vec![Tab, Tab],
            [
                "Add to collection",
                "Added to collection",
                "Remove from collection",
                "Removed from collection",
                "Remove Ar20 from your collection? (y/n)",
            ],
        ),
        (
            "playlist",
            library,
            vec![Char('j')],
            [
                "Add to collection",
                "Added to collection",
                "Remove from collection",
                "Removed from collection",
                "Remove Theirs from your collection? (y/n)",
            ],
        ),
    ];
    for (kind, setup, to_row, [add_label, added, remove_label, removed, question]) in kinds {
        let keys = [to_row.clone(), GA.to_vec()].concat();
        let mut state = setup();
        let effects = run_action(&mut state, &keys, add_label);
        answer(&mut state, &effects, LibraryResponse::Done);
        assert_eq!(state.message(), Some(added), "{kind}");
        let mut state = setup();
        assert_eq!(run_action(&mut state, &keys, remove_label), vec![]);
        assert_eq!(asked(&state).as_deref(), Some(question), "{kind}");
        let effects = press(&mut state, &[Char('y')]);
        answer(&mut state, &effects, LibraryResponse::Done);
        assert_eq!(state.message(), Some(removed), "{kind}");
        for text in [add_label, added, remove_label, removed, question] {
            assert!(!text.contains("favorite"), "{kind}: {text}");
        }
    }
}

/// 0028 AC9: a successful change of a track's favorite fetches the
/// library page again when it is in the history, else only the Collected
/// Tracks page.
#[test]
fn ac9_track_favorite_refetches_library() {
    use Key::Char;
    // The Collected Tracks page opened from the library, or by `g y`
    // alone.
    let with_library = || {
        let mut state = library();
        open(&mut state, &GY, fav_data(tracks([1, 2]), 2));
        state
    };
    let without_library = fav_page;
    let both = vec![
        page(PageRequest::FavoriteTracks),
        page(PageRequest::Library),
    ];
    type Setup = fn() -> State;
    let cases: Vec<(&str, Setup, &str, Vec<Out>)> = vec![
        (
            "add, library in the history",
            with_library,
            "Add to Collected Tracks",
            both.clone(),
        ),
        (
            "remove, library in the history",
            with_library,
            "Remove from Collected Tracks",
            both,
        ),
        (
            "add, no library",
            without_library,
            "Add to Collected Tracks",
            vec![page(PageRequest::FavoriteTracks)],
        ),
        (
            "remove, no library",
            without_library,
            "Remove from Collected Tracks",
            vec![page(PageRequest::FavoriteTracks)],
        ),
    ];
    for (name, setup, label, want) in cases {
        let mut state = setup();
        let mut effects = run_action(&mut state, &GA, label);
        if label.starts_with("Remove") {
            effects = press(&mut state, &[Char('y')]);
        }
        let effects = answer(&mut state, &effects, LibraryResponse::Done);
        assert_eq!(outs(&effects), want, "{name}");
    }

    // A selection's writes: the library is fetched again too.
    let mut state = with_library();
    press(&mut state, &typed("s2jds"));
    let effects = press(&mut state, &[Char('y')]);
    let writes = requests(&effects);
    assert!(!writes.is_empty(), "{effects:?}");
    let mut fetched = Vec::new();
    for (id, _) in writes {
        fetched.extend(outs(&reply(&mut state, id, LibraryResponse::Done)));
    }
    assert!(fetched.contains(&page(PageRequest::Library)), "{fetched:?}");
    assert!(
        fetched.contains(&page(PageRequest::FavoriteTracks)),
        "{fetched:?}"
    );
}
