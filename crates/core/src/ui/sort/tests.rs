//! Spec 0031 AC1–AC7: sorting a window in the client model: the order,
//! the added dates, the track and library sort keys, loading the whole
//! list first, the rows and actions of a sorted window, and how long a
//! sort lasts.

use std::time::Duration;

use crate::library::{
    AlbumKind, AlbumSummary, CreditedTrack, LibraryRequest, LibraryResponse, ListItems, ListPage,
    ListRef, MixSummary, PageData, PageRequest, PlaylistSummary, RoleCategory,
};
use crate::protocol::{
    self, Command, InsertAt, PlaybackState, PlayerSnapshot, QueueEntry, RepeatMode,
};
use crate::track::{AlbumRef, ArtistRef, EntryId, Track, TrackId};

use super::super::{
    Action, Effect, Header, Key, Load, Page, PageKind, Popup, Prompt, Row, Rows, SearchFocus,
    State, Window, update,
};
use super::{CLEAR_SORT_TO_MOVE, NO_ADDED_DATES, Sort, SortKey, order};

// --- fixtures ----------------------------------------------------------------

const ST: [Key; 2] = [Key::Char('S'), Key::Char('t')];
const SA: [Key; 2] = [Key::Char('S'), Key::Char('a')];
const SAA: [Key; 2] = [Key::Char('S'), Key::Char('A')];
const SD: [Key; 2] = [Key::Char('S'), Key::Char('d')];
const SDD: [Key; 2] = [Key::Char('S'), Key::Char('D')];
const SR: [Key; 2] = [Key::Char('S'), Key::Char('r')];
const SLA: [Key; 3] = [Key::Char('S'), Key::Char('l'), Key::Char('a')];
const SLR: [Key; 3] = [Key::Char('S'), Key::Char('l'), Key::Char('r')];
const GG: [Key; 2] = [Key::Char('g'), Key::Char('g')];
const J: Key = Key::Char('j');

fn artist(id: u64, name: &str) -> ArtistRef {
    ArtistRef {
        id,
        name: name.into(),
    }
}

fn track(
    id: u64,
    title: &str,
    version: Option<&str>,
    artists: &[&str],
    album: Option<&str>,
    secs: Option<u64>,
) -> Track {
    Track {
        id: TrackId(id),
        title: title.into(),
        version: version.map(Into::into),
        artists: artists
            .iter()
            .enumerate()
            .map(|(i, name)| artist(100 + id * 10 + i as u64, name))
            .collect(),
        album: album.map(|title| AlbumRef {
            id: 200 + id,
            title: title.into(),
            cover: None,
        }),
        duration: secs.map(Duration::from_secs),
        streamable: true,
        isrc: None,
    }
}

/// Five tracks, in Tidal's order (IDs 1–5): `beta`, `Alpha (Live)`,
/// `alpha`, `Ásgeir`, `Zola`.
fn five() -> Vec<Track> {
    vec![
        track(1, "beta", None, &["Zed"], Some("Album B"), Some(200)),
        track(
            2,
            "Alpha",
            Some("Live"),
            &["abba"],
            Some("album a"),
            Some(100),
        ),
        track(3, "alpha", None, &["ABBA"], None, None),
        track(4, "Ásgeir", None, &["Ásgeir"], Some("Zola"), Some(300)),
        track(5, "Zola", None, &[], Some("Album B"), Some(100)),
    ]
}

/// The added dates of [`five`].
fn dates() -> Vec<Option<i64>> {
    vec![Some(300), Some(100), None, Some(200), Some(300)]
}

/// The titles of [`five`] at `indices`.
fn titled(indices: &[usize]) -> Vec<String> {
    let tracks = five();
    indices.iter().map(|&i| tracks[i].title.clone()).collect()
}

// The orders of [`five`] by each key (AC1's table).
const TIDAL: [usize; 5] = [0, 1, 2, 3, 4];
const TIDAL_REVERSED: [usize; 5] = [4, 3, 2, 1, 0];
const BY_TITLE: [usize; 5] = [2, 1, 0, 4, 3];
const BY_ARTISTS: [usize; 5] = [4, 1, 2, 0, 3];
const BY_ALBUM: [usize; 5] = [2, 1, 0, 4, 3];
const BY_DURATION: [usize; 5] = [1, 4, 0, 3, 2];
const BY_ADDED: [usize; 5] = [0, 4, 3, 1, 2];

fn reversed(order: [usize; 5]) -> Vec<usize> {
    order.iter().rev().copied().collect()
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

fn dated(items: Vec<Track>, offset: u32, total: u32, added: Vec<Option<i64>>) -> ListPage<Track> {
    ListPage {
        added,
        ..list(items, offset, total)
    }
}

/// [`five`] as credits: Performer on rows 0, 2 and 4, Producer on the
/// others.
fn credits(tracks: Vec<Track>) -> Vec<CreditedTrack> {
    tracks
        .into_iter()
        .enumerate()
        .map(|(i, track)| CreditedTrack {
            track,
            roles: vec![if i % 2 == 0 {
                RoleCategory::Performer
            } else {
                RoleCategory::Producer
            }],
        })
        .collect()
}

fn album(id: u64, title: &str, artist_name: &str) -> AlbumSummary {
    AlbumSummary {
        id,
        title: title.into(),
        artists: vec![artist(id + 50, artist_name)],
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

fn snapshot(tracks: Vec<Track>) -> PlayerSnapshot {
    PlayerSnapshot {
        queue: tracks
            .into_iter()
            .enumerate()
            .map(|(i, track)| QueueEntry {
                id: EntryId(i as u64 + 1),
                suggested: false,
                track,
            })
            .collect(),
        current: Some(EntryId(1)),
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

/// A state with a queue of two tracks.
fn base() -> State {
    let mut state = State::default();
    update(
        &mut state,
        Action::Player(protocol::Event::Player(snapshot(five()[..2].to_vec()))),
    );
    state
}

fn press(state: &mut State, keys: &[Key]) -> Vec<Effect> {
    keys.iter()
        .flat_map(|k| update(state, Action::Key(*k)))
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

fn requests(effects: &[Effect]) -> Vec<(u64, LibraryRequest)> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Library { id, request } => Some((*id, request.clone())),
            _ => None,
        })
        .collect()
}

fn sends(effects: &[Effect]) -> Vec<Command> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Send(command) => Some(command.clone()),
            _ => None,
        })
        .collect()
}

/// A page of `kind` with `items` (asked with `limit`) in window `focus`,
/// which has the focus.
fn page_with(kind: PageKind, focus: usize, items: ListItems, limit: u32) -> Page {
    let mut page = Page::new(kind);
    page.focus = focus;
    if let Some(search) = page.search.as_mut() {
        search.focus = SearchFocus::Windows;
    }
    page.windows[focus].append(items, limit);
    page
}

/// `page` on top of [`base`].
fn on(page: Page) -> State {
    let mut state = base();
    state.history.push(page);
    state
}

fn tracks_page(kind: PageKind, focus: usize) -> Page {
    page_with(kind, focus, ListItems::Tracks(list(five(), 0, 5)), 100)
}

/// Collected Tracks holding [`five`] with their dates, complete.
fn favorites() -> State {
    on(page_with(
        PageKind::FavoriteTracks,
        0,
        ListItems::Tracks(dated(five(), 0, 5, dates())),
        100,
    ))
}

/// An own playlist's page holding [`five`] at positions 0, 1, 3, 4, 5 (a
/// video at 2), with dates.
fn own_playlist() -> State {
    let mut page = page_with(
        PageKind::Playlist("p1".into()),
        0,
        ListItems::Tracks(ListPage {
            positions: vec![0, 1, 3, 4, 5],
            ..dated(five(), 0, 6, dates())
        }),
        100,
    );
    page.header = Some(Header::Playlist {
        playlist: playlist("p1", "Mine", true),
        etag: Some("e1".into()),
    });
    on(page)
}

/// The artist page, *All tracks* focused, holding [`five`] as credits.
fn all_tracks() -> State {
    let mut page = Page::new(PageKind::Artist(9));
    page.focus = 3;
    page.windows[3].append(ListItems::Credits(list(credits(five()), 0, 5)), 100);
    on(page)
}

fn mix() -> State {
    on(tracks_page(PageKind::Mix("m".into()), 0))
}

/// Every track window kind holding [`five`], focused.
fn track_windows() -> Vec<(&'static str, State)> {
    vec![
        ("collected tracks", favorites()),
        ("album", on(tracks_page(PageKind::Album(7), 0))),
        ("own playlist", own_playlist()),
        ("top tracks", on(tracks_page(PageKind::Artist(9), 0))),
        ("all tracks", all_tracks()),
        (
            "search tracks",
            on(tracks_page(PageKind::Search("q".into()), 0)),
        ),
        ("mix", mix()),
        ("track radio", on(tracks_page(PageKind::TrackRadio(1), 0))),
        ("artist radio", on(tracks_page(PageKind::ArtistRadio(9), 0))),
    ]
}

fn window(state: &State) -> &Window {
    &state.page().windows[state.page().focus]
}

/// The titles of the rows the focused window shows, in order.
fn shown(state: &State) -> Vec<String> {
    let w = window(state);
    (0..w.len())
        .filter_map(|i| w.row(i)?.track().map(|t| t.title.clone()))
        .collect()
}

fn selected_title(state: &State) -> Option<String> {
    state.page().selected()?.track().map(|t| t.title.clone())
}

fn sorted(key: SortKey) -> Option<Sort> {
    Some(Sort {
        key: Some(key),
        reversed: false,
    })
}

fn sorted_reversed(key: Option<SortKey>) -> Option<Sort> {
    Some(Sort {
        key,
        reversed: true,
    })
}

/// The library's first pages: playlists `b`, `A`, `c` (after the pinned
/// row); albums `x` by `B`, `X` by `a`, `w` by `z`; artists `b`, `A`.
fn library_data(totals: [u32; 3]) -> PageData {
    PageData::Library {
        playlists: list(
            vec![
                playlist("pb", "b", true),
                playlist("pa", "A", false),
                playlist("pc", "c", true),
            ],
            0,
            totals[0],
        ),
        albums: list(
            vec![album(1, "x", "B"), album(2, "X", "a"), album(3, "w", "z")],
            0,
            totals[1],
        ),
        artists: list(vec![artist(1, "b"), artist(2, "A")], 0, totals[2]),
        collected_tracks: Some(5),
    }
}

/// The library page holding [`library_data`] fetched with pages of
/// `size`, window `focus` focused.
fn library(focus: usize, totals: [u32; 3], size: u32) -> State {
    let mut page = Page::new(PageKind::Library);
    page.focus = focus;
    page.apply(library_data(totals), size);
    on(page)
}

/// The titles or names each library window shows.
fn library_shown(state: &State) -> Vec<Vec<String>> {
    state
        .page()
        .windows
        .iter()
        .map(|w| {
            (0..w.len())
                .map(|i| match w.row(i) {
                    Some(Row::Playlist(p)) => p.title.clone(),
                    Some(Row::Collected(_)) => "Collected Tracks".into(),
                    Some(Row::Album(a)) => a.title.clone(),
                    Some(Row::Artist(a)) => a.name.clone(),
                    other => panic!("not a library row: {other:?}"),
                })
                .collect()
        })
        .collect()
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

// --- AC1 ---------------------------------------------------------------------

/// AC1: each key over track rows, case folded, stable, reversed exactly,
/// Tidal's order reversed, credit rows by their track; the library by
/// name, the pinned row first.
#[test]
fn ac1_order() {
    use SortKey as K;
    let tracks = Rows::Tracks(five());
    let credit_rows = Rows::Credits(credits(five()));
    let added = dates();
    // (name, rows, key, reversed, order)
    type Case<'a> = (&'a str, &'a Rows, Option<SortKey>, bool, Vec<usize>);
    let rows: Vec<Case> = vec![
        ("Tidal's order", &tracks, None, false, TIDAL.to_vec()),
        (
            "Tidal's order reversed",
            &tracks,
            None,
            true,
            TIDAL_REVERSED.to_vec(),
        ),
        // `alpha` = `Alpha`, then the version (none first); `Á` after `Z`.
        ("title", &tracks, Some(K::Title), false, BY_TITLE.to_vec()),
        (
            "title reversed",
            &tracks,
            Some(K::Title),
            true,
            reversed(BY_TITLE),
        ),
        // `abba` = `ABBA` and the titles are equal: Tidal's order kept;
        // no artists sort first.
        (
            "artists",
            &tracks,
            Some(K::Artists),
            false,
            BY_ARTISTS.to_vec(),
        ),
        (
            "artists reversed",
            &tracks,
            Some(K::Artists),
            true,
            reversed(BY_ARTISTS),
        ),
        // No album first; `Album B` twice keeps Tidal's order.
        ("album", &tracks, Some(K::Album), false, BY_ALBUM.to_vec()),
        (
            "album reversed",
            &tracks,
            Some(K::Album),
            true,
            reversed(BY_ALBUM),
        ),
        // Shortest first, no duration last.
        (
            "duration",
            &tracks,
            Some(K::Duration),
            false,
            BY_DURATION.to_vec(),
        ),
        (
            "duration reversed",
            &tracks,
            Some(K::Duration),
            true,
            reversed(BY_DURATION),
        ),
        // Newest first, no date last.
        (
            "added date",
            &tracks,
            Some(K::AddedDate),
            false,
            BY_ADDED.to_vec(),
        ),
        (
            "added date reversed",
            &tracks,
            Some(K::AddedDate),
            true,
            reversed(BY_ADDED),
        ),
        (
            "credits by title",
            &credit_rows,
            Some(K::Title),
            false,
            BY_TITLE.to_vec(),
        ),
        (
            "credits by duration",
            &credit_rows,
            Some(K::Duration),
            false,
            BY_DURATION.to_vec(),
        ),
    ];
    for (name, rows, key, reversed, want) in rows {
        assert_eq!(order(rows, &added, key, reversed), want, "{name}");
    }
    assert_eq!(
        order(&tracks, &[], Some(K::AddedDate), false),
        TIDAL.to_vec(),
        "no dates at all"
    );

    // The library by name: the pinned row stays first.
    let state = library(0, [3, 3, 2], 100);
    let windows = &state.page().windows;
    let name = |w: &Window| order(&w.rows, &w.added, Some(K::Name), false);
    assert_eq!(name(&windows[0]), vec![0, 2, 1, 3], "playlists");
    // `x` = `X` by title, then `a` before `B`.
    assert_eq!(name(&windows[1]), vec![2, 1, 0], "albums");
    assert_eq!(name(&windows[2]), vec![1, 0], "artists");
}

// --- AC2 ---------------------------------------------------------------------

/// AC2: `S D` on a window without added dates sends nothing, changes
/// nothing and says so; with dates (Collected Tracks, a playlist) it
/// sorts.
#[test]
fn ac2_no_added_dates() {
    for (name, mut state) in track_windows() {
        let dated = matches!(name, "collected tracks" | "own playlist");
        let effects = press(&mut state, &SDD);
        assert!(effects.is_empty(), "{name}: {effects:?}");
        if dated {
            assert_eq!(window(&state).sort, sorted(SortKey::AddedDate), "{name}");
            assert_eq!(shown(&state), titled(&BY_ADDED), "{name}");
            assert_eq!(state.message(), None, "{name}");
        } else {
            assert_eq!(window(&state).sort, None, "{name}");
            assert_eq!(shown(&state), titled(&TIDAL), "{name}");
            assert_eq!(state.message(), Some(NO_ADDED_DATES), "{name}");
        }
    }
}

// --- AC3 ---------------------------------------------------------------------

/// AC3: each track sort on each track window; the active key again
/// returns to Tidal's order; another key replaces the sort ascending; `S
/// r` flips a sort and reverses Tidal's order; nothing happens where they
/// do not act.
#[test]
fn ac3_track_sort_keys() {
    // (keys, sort, order shown)
    let cases: Vec<(Vec<Key>, Option<Sort>, Vec<usize>)> = vec![
        (ST.to_vec(), sorted(SortKey::Title), BY_TITLE.to_vec()),
        (SA.to_vec(), sorted(SortKey::Artists), BY_ARTISTS.to_vec()),
        (SAA.to_vec(), sorted(SortKey::Album), BY_ALBUM.to_vec()),
        (SD.to_vec(), sorted(SortKey::Duration), BY_DURATION.to_vec()),
        (SR.to_vec(), sorted_reversed(None), TIDAL_REVERSED.to_vec()),
        ([SR, SR].concat(), None, TIDAL.to_vec()),
        ([ST, ST].concat(), None, TIDAL.to_vec()),
        (
            [ST, SR].concat(),
            sorted_reversed(Some(SortKey::Title)),
            reversed(BY_TITLE),
        ),
        (
            [ST, SR, SR].concat(),
            sorted(SortKey::Title),
            BY_TITLE.to_vec(),
        ),
        ([ST, SR, ST].concat(), None, TIDAL.to_vec()),
        (
            [ST, SD].concat(),
            sorted(SortKey::Duration),
            BY_DURATION.to_vec(),
        ),
        (
            [ST, SR, SD].concat(),
            sorted(SortKey::Duration),
            BY_DURATION.to_vec(),
        ),
        ([SR, ST].concat(), sorted(SortKey::Title), BY_TITLE.to_vec()),
    ];
    for (name, state) in track_windows() {
        for (keys, sort, want) in &cases {
            let mut state = state.clone();
            let effects = press(&mut state, keys);
            assert!(effects.is_empty(), "{name} {keys:?}: {effects:?}");
            assert_eq!(window(&state).sort, *sort, "{name} {keys:?}");
            assert_eq!(shown(&state), titled(want), "{name} {keys:?}");
        }
    }

    // Nowhere else: windows of albums, playlists, artists, mixes; the
    // queue; a loading or failed page; a popup, the prompt, a filter
    // being typed, the search input.
    let albums = page_with(
        PageKind::Artist(9),
        1,
        ListItems::Albums(list(vec![album(2, "b", "x"), album(1, "a", "y")], 0, 2)),
        100,
    );
    let mix_summary = |id: &str, title: &str| MixSummary {
        id: id.into(),
        title: title.into(),
        subtitle: None,
    };
    let mixes = page_with(
        PageKind::Mixes,
        0,
        ListItems::Mixes(list(
            vec![mix_summary("m2", "b"), mix_summary("m1", "a")],
            0,
            2,
        )),
        100,
    );
    let with = |tune: &dyn Fn(&mut State)| {
        let mut state = favorites();
        tune(&mut state);
        state
    };
    let input = {
        let mut page = tracks_page(PageKind::Search("q".into()), 0);
        page.search.as_mut().unwrap().focus = SearchFocus::Input;
        on(page)
    };
    let nowhere: Vec<(&str, State)> = vec![
        ("library playlists", library(0, [3, 3, 2], 100)),
        ("library albums", library(1, [3, 3, 2], 100)),
        ("library artists", library(2, [3, 3, 2], 100)),
        ("artist albums", on(albums)),
        ("mixes", on(mixes)),
        ("queue", base()),
        (
            "loading page",
            with(&|s| s.history.last_mut().unwrap().load = Load::Loading { id: 99 }),
        ),
        (
            "failed page",
            with(&|s| s.history.last_mut().unwrap().load = Load::Failed("no".into())),
        ),
        (
            "popup",
            with(&|s| {
                s.popup = Some(Popup::Roles {
                    checked: [true; 4],
                    cursor: 0,
                })
            }),
        ),
        (
            "prompt",
            with(&|s| {
                s.prompt = Some(Prompt {
                    at: InsertAt::End,
                    text: String::new(),
                })
            }),
        ),
        (
            "typing a filter",
            with(&|s| {
                press(s, &[Key::Char('/')]);
            }),
        ),
        ("search input", input),
    ];
    for (name, state) in nowhere {
        for keys in [&ST[..], &SA, &SAA, &SD, &SDD, &SR] {
            let mut state = state.clone();
            let effects = press(&mut state, keys);
            assert!(
                requests(&effects).is_empty(),
                "{name} {keys:?}: {effects:?}"
            );
            let sorts: Vec<Option<Sort>> = state
                .history
                .iter()
                .flat_map(|p| p.windows.iter().map(|w| w.sort))
                .collect();
            assert!(
                sorts.iter().all(Option::is_none),
                "{name} {keys:?}: {sorts:?}"
            );
            assert_ne!(state.message(), Some(NO_ADDED_DATES), "{name} {keys:?}");
        }
    }
}

// --- AC4 ---------------------------------------------------------------------

/// AC4: `S l a` sorts the library's three windows by name from any of
/// them, the pinned row first; `S l r` returns them to Tidal's order;
/// neither acts elsewhere; the track sorts and `S r` do nothing in the
/// library.
#[test]
fn ac4_library_sort() {
    let tidal = vec![
        strings(&["Collected Tracks", "b", "A", "c"]),
        strings(&["x", "X", "w"]),
        strings(&["b", "A"]),
    ];
    let by_name = vec![
        strings(&["Collected Tracks", "A", "b", "c"]),
        strings(&["w", "X", "x"]),
        strings(&["A", "b"]),
    ];
    let name = sorted(SortKey::Name);
    for focus in 0..3 {
        let mut state = library(focus, [3, 3, 2], 100);
        assert_eq!(library_shown(&state), tidal, "focus {focus}");
        let effects = press(&mut state, &SLA);
        assert!(effects.is_empty(), "focus {focus}: {effects:?}");
        assert_eq!(library_shown(&state), by_name, "focus {focus}");
        let sorts: Vec<_> = state.page().windows.iter().map(|w| w.sort).collect();
        assert_eq!(sorts, vec![name; 3], "focus {focus}");
        assert_eq!(state.library_sort, name, "focus {focus}");
        // The track sorts and `S r` leave it.
        for keys in [&ST[..], &SA, &SAA, &SD, &SDD, &SR] {
            press(&mut state, keys);
            assert_eq!(library_shown(&state), by_name, "focus {focus} {keys:?}");
        }
        press(&mut state, &SLR);
        assert_eq!(library_shown(&state), tidal, "focus {focus}: by recent");
        assert_eq!(state.library_sort, None, "focus {focus}: by recent");
        // `S l a` again keeps the sort by name.
        press(&mut state, &[SLA, SLA].concat());
        assert_eq!(library_shown(&state), by_name, "focus {focus}: twice");
    }
    // Nowhere else.
    for (name, mut state) in track_windows() {
        let effects = press(&mut state, &SLA);
        assert!(effects.is_empty(), "{name}: {effects:?}");
        assert_eq!(window(&state).sort, None, "{name}");
        assert_eq!(state.library_sort, None, "{name}");
    }
}

// --- AC5 ---------------------------------------------------------------------

/// Collected Tracks with the first `loaded` of [`five`], pages of 2.
fn partial_favorites(loaded: usize) -> State {
    let mut state = on(page_with(
        PageKind::FavoriteTracks,
        0,
        ListItems::Tracks(dated(
            five()[..loaded].to_vec(),
            0,
            5,
            dates()[..loaded].to_vec(),
        )),
        2,
    ));
    state.page_size = 2;
    state
}

fn more_favorites(offset: u32) -> LibraryRequest {
    LibraryRequest::More {
        list: ListRef::FavoriteTracks,
        offset,
        limit: 2,
    }
}

/// [`five`]'s rows `from..to` as a page of Collected Tracks.
fn favorites_items(from: usize, to: usize) -> LibraryResponse {
    LibraryResponse::Items(ListItems::Tracks(dated(
        five()[from..to].to_vec(),
        from as u32,
        5,
        dates()[from..to].to_vec(),
    )))
}

/// AC5: a sort on an incomplete list loads the rest first, then sorts;
/// `Esc` cancels and nothing is sorted; a failure sorts nothing and is
/// shown; a complete or whole list sorts at once; the library sort loads
/// only its incomplete windows.
#[test]
fn ac5_whole_list_first() {
    // Load, then sort.
    let mut state = partial_favorites(2);
    let effects = press(&mut state, &ST);
    let asked = requests(&effects);
    assert_eq!(asked.len(), 1, "{effects:?}");
    assert_eq!(asked[0].1, more_favorites(2));
    assert!(state.whole_list.is_some());
    assert_eq!(state.message(), Some("Loading 2 of 5…"));
    assert_eq!(window(&state).sort, None, "not sorted while loading");
    // Only `Esc` and `q` act meanwhile: another sort key is ignored.
    assert!(press(&mut state, &SD).is_empty());
    let effects = reply(&mut state, asked[0].0, favorites_items(2, 4));
    let asked = requests(&effects);
    assert_eq!(asked.len(), 1, "{effects:?}");
    assert_eq!(asked[0].1, more_favorites(4));
    assert_eq!(state.message(), Some("Loading 4 of 5…"));
    let effects = reply(&mut state, asked[0].0, favorites_items(4, 5));
    assert!(effects.is_empty(), "{effects:?}");
    assert!(state.whole_list.is_none());
    assert_eq!(state.message(), None);
    assert_eq!(window(&state).sort, sorted(SortKey::Title));
    assert_eq!(shown(&state), titled(&BY_TITLE));

    // `S r` on an incomplete list loads it too.
    let mut state = partial_favorites(4);
    let asked = requests(&press(&mut state, &SR));
    assert_eq!(asked.len(), 1);
    reply(&mut state, asked[0].0, favorites_items(4, 5));
    assert_eq!(shown(&state), titled(&TIDAL_REVERSED));

    // `Esc` cancels: nothing sorted, the late page still lands.
    let mut state = partial_favorites(2);
    let asked = requests(&press(&mut state, &ST));
    press(&mut state, &[Key::Esc]);
    assert!(state.whole_list.is_none());
    assert_eq!(state.message(), None);
    reply(&mut state, asked[0].0, favorites_items(2, 4));
    assert_eq!(window(&state).sort, None, "cancelled");
    assert_eq!(shown(&state), titled(&[0, 1, 2, 3]));

    // A failure: nothing sorted, the failure shown.
    let mut state = partial_favorites(2);
    let asked = requests(&press(&mut state, &ST));
    update(
        &mut state,
        Action::LibraryReply {
            id: asked[0].0,
            result: Err("Tidal is down".into()),
        },
    );
    assert!(state.whole_list.is_none());
    assert_eq!(state.message(), Some("Tidal is down"));
    assert_eq!(window(&state).sort, None, "failed");

    // Complete and whole lists sort at once, asking nothing.
    for (name, mut state) in [("complete", favorites()), ("whole", mix())] {
        let effects = press(&mut state, &ST);
        assert!(effects.is_empty(), "{name}: {effects:?}");
        assert!(state.whole_list.is_none(), "{name}");
        assert_eq!(shown(&state), titled(&BY_TITLE), "{name}");
    }

    // The library, pages of 3: playlists (5) and artists (4) incomplete,
    // albums (3) complete and never asked.
    let mut state = library(1, [5, 3, 4], 3);
    state.page_size = 3;
    let effects = press(&mut state, &SLA);
    let asked = requests(&effects);
    assert_eq!(asked.len(), 1, "{effects:?}");
    assert_eq!(
        asked[0].1,
        LibraryRequest::More {
            list: ListRef::Playlists,
            offset: 3,
            limit: 3,
        }
    );
    let effects = reply(
        &mut state,
        asked[0].0,
        LibraryResponse::Items(ListItems::Playlists(list(
            vec![playlist("pe", "e", true), playlist("pd", "D", false)],
            3,
            5,
        ))),
    );
    let asked = requests(&effects);
    assert_eq!(asked.len(), 1, "{effects:?}");
    assert_eq!(
        asked[0].1,
        LibraryRequest::More {
            list: ListRef::FavoriteArtists,
            offset: 3,
            limit: 3,
        }
    );
    assert_eq!(state.page().windows[0].sort, None, "not sorted yet");
    let effects = reply(
        &mut state,
        asked[0].0,
        LibraryResponse::Items(ListItems::Artists(list(vec![artist(3, "a")], 3, 4))),
    );
    assert!(effects.is_empty(), "{effects:?}");
    assert!(state.whole_list.is_none());
    assert_eq!(
        library_shown(&state),
        vec![
            strings(&["Collected Tracks", "A", "b", "c", "D", "e"]),
            strings(&["w", "X", "x"]),
            // `A` = `a`: Tidal's order kept.
            strings(&["A", "a", "b"]),
        ]
    );
}

// --- AC6 ---------------------------------------------------------------------

/// AC6: in a sorted window the cursor keeps its row; the filters apply to
/// the sorted rows; `Enter` queues the rows shown; `Z` on the pinned row
/// sends Tidal's order; the selection keeps its rows and is played in the
/// order shown; motion mode ranges over the rows shown; moves are
/// refused; a removal sends the row's playlist position.
#[test]
fn ac6_rows_and_actions() {
    let tracks = five();
    let s = Key::Char('s');

    // The cursor keeps its row.
    let mut state = favorites();
    press(&mut state, &[Key::Char('G')]);
    assert_eq!(selected_title(&state).as_deref(), Some("Zola"));
    press(&mut state, &ST);
    assert_eq!(selected_title(&state).as_deref(), Some("Zola"));
    assert_eq!(window(&state).cursor, 3);
    press(&mut state, &SD);
    assert_eq!(selected_title(&state).as_deref(), Some("Zola"));
    assert_eq!(window(&state).cursor, 1);

    // The text filter applies to the sorted rows.
    let mut state = favorites();
    press(
        &mut state,
        &[
            Key::Char('/'),
            Key::Char('a'),
            Key::Char('l'),
            Key::Char('p'),
            Key::Enter,
        ],
    );
    press(&mut state, &ST);
    assert_eq!(shown(&state), strings(&["alpha", "Alpha"]));
    press(&mut state, &SR);
    assert_eq!(shown(&state), strings(&["Alpha", "alpha"]));
    // The role filter (*All tracks*: Performer on `beta`, `alpha`, `Zola`).
    let mut state = all_tracks();
    press(&mut state, &ST);
    let top = state.history.len() - 1;
    state.history[top].windows[3].set_roles([true, false, false, false]);
    assert_eq!(shown(&state), strings(&["alpha", "beta", "Zola"]));

    // `Enter` queues the rows as shown, from the selected one.
    let mut state = favorites();
    press(&mut state, &ST);
    press(&mut state, &[GG[0], GG[1], J, J]);
    let effects = press(&mut state, &[Key::Enter]);
    let by_title: Vec<Track> = BY_TITLE.iter().map(|&i| tracks[i].clone()).collect();
    assert_eq!(
        sends(&effects),
        vec![Command::LoadQueue {
            tracks: by_title,
            start: 2,
        }]
    );

    // `Z` on the pinned row: the collection in Tidal's order, whatever
    // the Collected Tracks page's sort.
    let mut state = favorites();
    press(&mut state, &ST);
    let mut library_page = Page::new(PageKind::Library);
    library_page.apply(library_data([3, 3, 2]), 100);
    state.history.push(library_page);
    let asked = requests(&press(&mut state, &[Key::Char('Z')]));
    assert_eq!(asked.len(), 1);
    let effects = reply(
        &mut state,
        asked[0].0,
        LibraryResponse::Items(ListItems::Tracks(dated(five(), 0, 5, dates()))),
    );
    assert_eq!(
        sends(&effects),
        vec![Command::AddToQueue {
            tracks: five(),
            at: InsertAt::End,
        }]
    );

    // The selection keeps its rows through a sort, and plays in the order
    // shown (`Alpha` before `beta`).
    let mut state = favorites();
    press(&mut state, &[s, Key::Char('c'), J, s, Key::Char('c')]);
    let before = window(&state).selection.rows().clone();
    press(&mut state, &ST);
    assert_eq!(window(&state).selection.rows(), &before);
    let effects = press(&mut state, &[s, Key::Char('a'), Key::Char('p')]);
    assert_eq!(
        sends(&effects),
        vec![Command::LoadQueue {
            tracks: vec![tracks[1].clone(), tracks[0].clone()],
            start: 0,
        }]
    );

    // Motion mode ranges over the rows shown: `alpha` (row 2) to `Zola`
    // (row 4) takes `Alpha` and `beta`, not `Ásgeir`.
    let mut state = favorites();
    press(&mut state, &ST);
    press(&mut state, &GG);
    press(&mut state, &[s, Key::Char('m'), J, J, J, s, Key::Char('m')]);
    let rows: Vec<usize> = window(&state).selection.rows().iter().copied().collect();
    assert_eq!(rows, vec![0, 1, 2, 4]);

    // Moves are refused.
    for key in [Key::Ctrl('k'), Key::Ctrl('j')] {
        let mut state = own_playlist();
        press(&mut state, &ST);
        press(&mut state, &[J]);
        let effects = press(&mut state, &[key]);
        assert!(effects.is_empty(), "{key:?}: {effects:?}");
        assert_eq!(state.message(), Some(CLEAR_SORT_TO_MOVE), "{key:?}");
        assert_eq!(shown(&state), titled(&BY_TITLE), "{key:?}");
    }

    // A removal sends the row's playlist position (`alpha`, row 2, at 3).
    let mut state = own_playlist();
    press(&mut state, &ST);
    press(&mut state, &GG);
    let effects = press(
        &mut state,
        &[Key::Char('d'), Key::Char('d'), Key::Char('y')],
    );
    let asked: Vec<LibraryRequest> = requests(&effects).into_iter().map(|(_, r)| r).collect();
    assert_eq!(
        asked,
        vec![LibraryRequest::RemoveFromPlaylist {
            uuid: "p1".into(),
            indices: vec![3],
            etag: "e1".into(),
        }]
    );
}

// --- AC7 ---------------------------------------------------------------------

/// AC7: history keeps a window's sort; a refetch keeps it, sorts the new
/// rows (loading the rest) and keeps the cursor's row; a new page has
/// none; a new search clears the search page's; the library's lasts for
/// the run.
#[test]
fn ac7_lifetime() {
    // Back through the history.
    let mut state = favorites();
    press(&mut state, &ST);
    press(&mut state, &[Key::Char('g'), Key::Char('l')]);
    press(&mut state, &[Key::Backspace]);
    assert_eq!(state.page().kind, PageKind::FavoriteTracks);
    assert_eq!(window(&state).sort, sorted(SortKey::Title), "back");
    assert_eq!(shown(&state), titled(&BY_TITLE), "back");

    // A refetch: a favorite removed, the page fetched again.
    let mut state = favorites();
    state.page_size = 2;
    press(&mut state, &ST);
    press(&mut state, &GG);
    // `alpha` removed, then the cursor on `beta`.
    let effects = press(
        &mut state,
        &[Key::Char('d'), Key::Char('d'), Key::Char('y')],
    );
    let asked = requests(&effects);
    assert_eq!(asked.len(), 1, "{effects:?}");
    press(&mut state, &[J, J]);
    assert_eq!(selected_title(&state).as_deref(), Some("beta"));
    let effects = reply(&mut state, asked[0].0, LibraryResponse::Done);
    let asked = requests(&effects);
    assert_eq!(asked.len(), 1, "{effects:?}");
    assert_eq!(
        asked[0].1,
        LibraryRequest::Page(PageRequest::FavoriteTracks)
    );
    let keep = [0, 1, 3, 4];
    let without: Vec<Track> = keep.iter().map(|&i| tracks_of(i)).collect();
    let without_dates: Vec<Option<i64>> = keep.iter().map(|&i| dates()[i]).collect();
    let effects = reply(
        &mut state,
        asked[0].0,
        LibraryResponse::Page(PageData::FavoriteTracks {
            tracks: dated(without[..2].to_vec(), 0, 4, without_dates[..2].to_vec()),
        }),
    );
    assert_eq!(window(&state).sort, sorted(SortKey::Title), "refetch");
    // The rest is asked for at once, to sort the whole list.
    let asked = requests(&effects);
    assert_eq!(asked.len(), 1, "{effects:?}");
    assert_eq!(asked[0].1, more_favorites(2));
    reply(
        &mut state,
        asked[0].0,
        LibraryResponse::Items(ListItems::Tracks(dated(
            without[2..].to_vec(),
            2,
            4,
            without_dates[2..].to_vec(),
        ))),
    );
    assert_eq!(shown(&state), strings(&["Alpha", "beta", "Zola", "Ásgeir"]));
    assert_eq!(
        selected_title(&state).as_deref(),
        Some("beta"),
        "the cursor's row"
    );

    // A new page has none.
    let mut state = favorites();
    press(&mut state, &ST);
    press(&mut state, &[Key::Char('g'), Key::Char('l')]);
    assert!(
        state.page().windows.iter().all(|w| w.sort.is_none()),
        "a new library page"
    );

    // A new search clears the search page's.
    let mut state = on(tracks_page(PageKind::Search("q".into()), 0));
    press(&mut state, &ST);
    assert_eq!(window(&state).sort, sorted(SortKey::Title));
    press(
        &mut state,
        &[Key::Char('g'), Key::Char('s'), Key::Char('x'), Key::Enter],
    );
    assert_eq!(state.page().kind, PageKind::Search("x".into()));
    assert!(
        state.page().windows.iter().all(|w| w.sort.is_none()),
        "a new search"
    );

    // The library's sort lasts for the run.
    let mut state = library(0, [3, 3, 2], 100);
    press(&mut state, &SLA);
    press(&mut state, &[Key::Char('g'), Key::Char('y')]);
    let effects = press(&mut state, &[Key::Char('g'), Key::Char('l')]);
    let asked = requests(&effects);
    assert_eq!(asked.len(), 1, "{effects:?}");
    assert_eq!(state.page().kind, PageKind::Library);
    reply(
        &mut state,
        asked[0].0,
        LibraryResponse::Page(library_data([3, 3, 2])),
    );
    assert_eq!(
        library_shown(&state),
        vec![
            strings(&["Collected Tracks", "A", "b", "c"]),
            strings(&["w", "X", "x"]),
            strings(&["A", "b"]),
        ],
        "reopened"
    );
}

fn tracks_of(index: usize) -> Track {
    five()[index].clone()
}
