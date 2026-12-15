//! Spec 0032 AC5–AC12: the tracking actions, the *Tracked artists* popup,
//! *Track in playlist…*, *Update contents*, the *New tracks* page, the
//! confirm, *Stop tracking*, the marks and the description. Key → action →
//! state, with the player's answers faked.

use std::time::Duration;

use crate::item::Item;
use crate::library::{
    Candidate, LibraryRequest, LibraryResponse, ListItems, ListPage, ListRef, PageData,
    PlaylistSummary, Updates,
};
use crate::protocol::Command;
use crate::track::{AlbumRef, ArtistRef, Track, TrackId};
use crate::tracking::{Date, Tracked, Tracking, render};

use super::super::popup::{self, MenuAction, Popup};
use super::super::{Action, Connection, Effect, Header, Key, Load, PageKind, State, update};

// --- fixtures ----------------------------------------------------------------

fn day(text: &str) -> Date {
    Date::parse(text).unwrap()
}

fn artist(id: u64, name: &str) -> ArtistRef {
    ArtistRef {
        id,
        name: name.into(),
    }
}

fn track(id: u64, artist_id: u64) -> Track {
    Track {
        id: TrackId(id),
        title: format!("Song {id}"),
        version: None,
        artists: vec![artist(artist_id, &format!("Artist {artist_id}"))],
        album: Some(AlbumRef {
            id: 500 + id,
            title: format!("Album {id}"),
            cover: None,
        }),
        duration: Some(Duration::from_secs(180)),
        streamable: true,
        isrc: None,
    }
}

fn candidate(id: u64, released: &str) -> Candidate {
    Candidate {
        track: track(id, 1),
        released: day(released),
    }
}

fn tracked(id: u64, name: &str, since: &str) -> Tracked {
    Tracked {
        artist: artist(id, name),
        since: Some(day(since)),
    }
}

fn description(user: &str, since: Option<&str>, artists: &[(u64, &str)]) -> String {
    render(
        user,
        &Tracking {
            artists: artists
                .iter()
                .map(|(i, n)| Tracked {
                    artist: artist(*i, n),
                    since: since.map(day),
                })
                .collect(),
        },
    )
    .unwrap()
}

/// A block with its own since on every artist.
fn description_dated(user: &str, artists: &[(u64, Option<&str>, &str)]) -> String {
    render(
        user,
        &Tracking {
            artists: artists
                .iter()
                .map(|(i, since, n)| Tracked {
                    artist: artist(*i, n),
                    since: since.map(day),
                })
                .collect(),
        },
    )
    .unwrap()
}

/// The length of a name that makes a one-artist block exactly fill the
/// 4000 characters, so one more artist passes the limit.
fn filling() -> usize {
    4000 - description("", None, &[(1, "")]).chars().count()
}

fn playlist(own: bool, description: Option<String>) -> PlaylistSummary {
    PlaylistSummary {
        uuid: "p1".into(),
        title: "Weekly".into(),
        tracks: Some(12),
        duration: None,
        own,
        description,
        public: false,
    }
}

/// An own playlist tracking two artists since `2026-11-01`.
fn tracking_playlist() -> PlaylistSummary {
    playlist(
        true,
        Some(description(
            "Mine",
            Some("2026-11-01"),
            &[(1, "Ann"), (2, "Bo")],
        )),
    )
}

fn labels(actions: &[MenuAction]) -> Vec<String> {
    actions.iter().map(MenuAction::label).collect()
}

fn key_char(state: &mut State, c: char) -> Vec<Effect> {
    update(state, Action::Key(Key::Char(c)))
}

fn press(state: &mut State, keys: &[Key]) -> Vec<Effect> {
    keys.iter()
        .flat_map(|k| update(state, Action::Key(*k)))
        .collect()
}

fn typed(state: &mut State, text: &str) -> Vec<Effect> {
    text.chars().flat_map(|c| key_char(state, c)).collect()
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

/// The one library request in `effects`.
fn only(effects: &[Effect]) -> (u64, LibraryRequest) {
    let found = requests(effects);
    assert_eq!(found.len(), 1, "{effects:?}");
    found.into_iter().next().unwrap()
}

fn reply(state: &mut State, id: u64, result: Result<LibraryResponse, String>) -> Vec<Effect> {
    update(state, Action::LibraryReply { id, result })
}

fn popup_label_cursor(actions: &[MenuAction], label: &str) -> usize {
    actions
        .iter()
        .position(|a| a.label() == label)
        .unwrap_or_else(|| panic!("no {label} in {:?}", labels(actions)))
}

/// Opens the actions popup of `actions` and runs `label`.
fn run(state: &mut State, actions: Vec<MenuAction>, label: &str) -> Vec<Effect> {
    let cursor = popup_label_cursor(&actions, label);
    state.popup = Some(Popup::Actions {
        title: "row".into(),
        actions,
        cursor,
    });
    press(state, &[Key::Enter])
}

fn items<T>(items: Vec<T>) -> ListPage<T> {
    ListPage {
        total: items.len() as u32,
        items,
        offset: 0,
        hidden: 0,
        positions: Vec::new(),
        added: Vec::new(),
    }
}

fn message(state: &State) -> Option<&str> {
    state.message.as_deref()
}

fn description_sent(request: &LibraryRequest) -> String {
    match request {
        LibraryRequest::EditPlaylist {
            description: Some(d),
            ..
        } => d.clone(),
        other => panic!("not an EditPlaylist with a description: {other:?}"),
    }
}

/// A state with the library page on top of the queue.
fn on_library() -> State {
    let mut state = State::default();
    state
        .history
        .push(super::super::Page::new(PageKind::Library));
    state
}

// --- AC5 ----------------------------------------------------------------------

#[test]
fn ac5_tracking_actions() {
    let broken = playlist(
        true,
        Some("Text\n\n[tidal-player] New tracks by the artists below are added by tidal-player. Edit them there, not here.\nsince: someday".into()),
    );
    let table: Vec<(&str, Vec<MenuAction>, Vec<&str>)> = vec![
        (
            "own, not tracking",
            popup::playlist_actions(&playlist(true, None)),
            vec![
                "Open",
                "Add to queue",
                "Play next",
                "Rename…",
                "Edit description…",
                "Make public",
                "Track artists…",
                "Delete playlist",
                "Copy link",
            ],
        ),
        (
            "own, tracking",
            popup::playlist_actions(&tracking_playlist()),
            vec![
                "Open",
                "Add to queue",
                "Play next",
                "Rename…",
                "Edit description…",
                "Make public",
                "Update contents…",
                "Update contents from the start…",
                "Edit tracked artists…",
                "Stop tracking",
                "Delete playlist",
                "Copy link",
            ],
        ),
        (
            "own, broken block",
            popup::playlist_actions(&broken),
            vec![
                "Open",
                "Add to queue",
                "Play next",
                "Rename…",
                "Edit description…",
                "Make public",
                "Track artists…",
                "Delete playlist",
                "Copy link",
            ],
        ),
        (
            "followed, block in its text",
            popup::playlist_actions(&playlist(false, tracking_playlist().description)),
            vec![
                "Open",
                "Add to queue",
                "Play next",
                "Add to collection",
                "Remove from collection",
                "Copy link",
            ],
        ),
        (
            "an artist",
            popup::artist_actions(&artist(1, "Ann")),
            vec![
                "Open",
                "Go to radio",
                "Track in playlist…",
                "Add to collection",
                "Remove from collection",
                "Copy link",
            ],
        ),
    ];
    for (name, actions, expected) in table {
        assert_eq!(labels(&actions), expected, "{name}");
    }
    // *Collected Tracks* offers none.
    let collected = labels(&popup::collected_actions());
    for tracking in [
        "Track artists…",
        "Update contents…",
        "Update contents from the start…",
        "Edit tracked artists…",
        "Stop tracking",
    ] {
        assert!(!collected.iter().any(|l| l == tracking), "{collected:?}");
    }
}

// --- AC6 ----------------------------------------------------------------------

/// *Edit tracked artists…* on the tracking playlist, the favorites answered
/// (Bo, Cy, Di; Bo is tracked already).
fn open_checklist(state: &mut State, playlist: &PlaylistSummary, label: &str) {
    let effects = run(state, popup::playlist_actions(playlist), label);
    let (id, request) = only(&effects);
    assert!(
        matches!(
            request,
            LibraryRequest::More {
                list: ListRef::FavoriteArtists,
                offset: 0,
                ..
            }
        ),
        "{request:?}"
    );
    let favorites = vec![artist(2, "Bo"), artist(3, "Cy"), artist(4, "Di")];
    reply(
        state,
        id,
        Ok(LibraryResponse::Items(ListItems::Artists(items(favorites)))),
    );
}

fn checklist(state: &State) -> Vec<String> {
    let Some(Popup::TrackedArtists(picker)) = &state.popup else {
        panic!("no checklist: {:?}", state.popup);
    };
    picker
        .visible()
        .iter()
        .map(|a| {
            format!(
                "[{}] {}",
                if picker.is_checked(a) { 'x' } else { ' ' },
                a.name
            )
        })
        .collect()
}

#[test]
fn ac6_tracked_artists_popup() {
    // Rows: the tracked artists (checked, the block's order), then the
    // favorites that are not tracked.
    let mut state = on_library();
    open_checklist(&mut state, &tracking_playlist(), "Edit tracked artists…");
    assert_eq!(checklist(&state), ["[x] Ann", "[x] Bo", "[ ] Cy", "[ ] Di"]);

    // `space` toggles the row under the cursor; `Enter` writes once, in
    // the popup's order with the old `since:`.
    key_char(&mut state, ' ');
    press(&mut state, &[Key::Down, Key::Down]);
    key_char(&mut state, ' ');
    assert_eq!(checklist(&state), ["[ ] Ann", "[x] Bo", "[x] Cy", "[ ] Di"]);
    let effects = press(&mut state, &[Key::Enter]);
    let (_, request) = only(&effects);
    let LibraryRequest::EditPlaylist { uuid, title, .. } = &request else {
        panic!("{request:?}");
    };
    assert_eq!((uuid.as_str(), title), ("p1", &None));
    assert_eq!(
        description_sent(&request),
        // Bo keeps its day; Cy, added by the save, starts at `never`.
        description_dated("Mine", &[(2, Some("2026-11-01"), "Bo"), (3, None, "Cy")])
    );
    assert!(state.popup.is_none());

    // Nothing changed: nothing is sent, and the popup closes.
    let mut state = on_library();
    open_checklist(&mut state, &tracking_playlist(), "Edit tracked artists…");
    assert_eq!(press(&mut state, &[Key::Enter]), vec![]);
    assert!(state.popup.is_none());

    // Esc sends nothing.
    let mut state = on_library();
    open_checklist(&mut state, &tracking_playlist(), "Edit tracked artists…");
    key_char(&mut state, ' ');
    assert_eq!(press(&mut state, &[Key::Esc]), vec![]);
    assert!(state.popup.is_none());

    // Nothing checked asks *Stop tracking*'s question.
    let mut state = on_library();
    open_checklist(&mut state, &tracking_playlist(), "Edit tracked artists…");
    press(&mut state, &[Key::Char(' '), Key::Down, Key::Char(' ')]);
    assert_eq!(press(&mut state, &[Key::Enter]), vec![]);
    let Some(Popup::Confirm { question, .. }) = &state.popup else {
        panic!("{:?}", state.popup);
    };
    assert_eq!(
        question,
        "Stop tracking artists in Weekly? Its update date is forgotten. (y/n)"
    );

    // *Track artists…* on a playlist that is not tracking: `never`
    // (and the user's text kept).
    let mut state = on_library();
    let plain = playlist(true, Some("Just words".into()));
    open_checklist(&mut state, &plain, "Track artists…");
    assert_eq!(checklist(&state), ["[ ] Bo", "[ ] Cy", "[ ] Di"]);
    press(&mut state, &[Key::Down, Key::Char(' ')]);
    let (_, request) = only(&press(&mut state, &[Key::Enter]));
    assert_eq!(
        description_sent(&request),
        description("Just words", None, &[(3, "Cy")])
    );
    assert_eq!(message(&state), None);

    // Nothing checked on a playlist that was not tracking sends nothing.
    let mut state = on_library();
    open_checklist(&mut state, &plain, "Track artists…");
    assert_eq!(press(&mut state, &[Key::Enter]), vec![]);

    // The filter narrows the rows (`/`), without losing the checks.
    let mut state = on_library();
    open_checklist(&mut state, &tracking_playlist(), "Edit tracked artists…");
    key_char(&mut state, '/');
    typed(&mut state, "c");
    assert_eq!(checklist(&state), ["[ ] Cy"]);
    press(&mut state, &[Key::Enter]);
    assert_eq!(checklist(&state), ["[ ] Cy"]);
    key_char(&mut state, ' ');
    // `Esc` while typing clears the filter and leaves the popup open.
    key_char(&mut state, '/');
    press(&mut state, &[Key::Esc]);
    assert_eq!(checklist(&state), ["[x] Ann", "[x] Bo", "[x] Cy", "[ ] Di"]);

    // More than 50 artists: nothing is sent, the message says so, and the
    // checklist stays to uncheck some.
    let fifty: Vec<(u64, String)> = (1..=50).map(|i| (i, format!("A{i}"))).collect();
    let refs: Vec<(u64, &str)> = fifty.iter().map(|(i, n)| (*i, n.as_str())).collect();
    let full = playlist(true, Some(description("", None, &refs)));
    let mut state = on_library();
    let effects = run(
        &mut state,
        popup::playlist_actions(&full),
        "Edit tracked artists…",
    );
    let (id, _) = only(&effects);
    reply(
        &mut state,
        id,
        Ok(LibraryResponse::Items(ListItems::Artists(items(vec![
            artist(99, "Extra"),
        ])))),
    );
    // Check the favorite (the 51st row).
    press(&mut state, &[Key::Char('G'), Key::Char(' ')]);
    assert_eq!(press(&mut state, &[Key::Enter]), vec![]);
    assert_eq!(
        message(&state),
        Some("Too many artists to track in Weekly (at most 50)")
    );
    assert!(matches!(state.popup, Some(Popup::TrackedArtists(_))));

    // A description that would pass 4000 characters.
    let long_name = "N".repeat(filling());
    let heavy = playlist(true, Some(description("", None, &[(1, &long_name)])));
    let mut state = on_library();
    let effects = run(
        &mut state,
        popup::playlist_actions(&heavy),
        "Edit tracked artists…",
    );
    let (id, _) = only(&effects);
    reply(
        &mut state,
        id,
        Ok(LibraryResponse::Items(ListItems::Artists(items(vec![
            artist(2, "Bo"),
        ])))),
    );
    press(&mut state, &[Key::Down, Key::Char(' ')]);
    assert_eq!(press(&mut state, &[Key::Enter]), vec![]);
    assert_eq!(
        message(&state),
        Some("The description of Weekly would be too long")
    );

    // Favorites that fail to load: the tracked artists only, the failure shown.
    let mut state = on_library();
    let effects = run(
        &mut state,
        popup::playlist_actions(&tracking_playlist()),
        "Edit tracked artists…",
    );
    let (id, _) = only(&effects);
    reply(&mut state, id, Err("Tidal said no".into()));
    assert_eq!(checklist(&state), ["[x] Ann", "[x] Bo"]);
    let Some(Popup::TrackedArtists(picker)) = &state.popup else {
        panic!();
    };
    assert_eq!(picker.status(), Some(("Tidal said no".to_owned(), true)));
}

// --- AC7 ----------------------------------------------------------------------

/// *Track in playlist…* on artist Cy, the picker's playlists answered: a
/// plain one, a tracking one (Ann, Bo) and one already tracking Cy.
fn open_picker(state: &mut State) {
    let plain = PlaylistSummary {
        uuid: "plain".into(),
        title: "Plain".into(),
        description: Some("Words".into()),
        ..playlist(true, None)
    };
    let tracking = PlaylistSummary {
        uuid: "trk".into(),
        title: "Tracked".into(),
        ..tracking_playlist()
    };
    let has_cy = PlaylistSummary {
        uuid: "cy".into(),
        title: "HasCy".into(),
        description: Some(description("", None, &[(3, "Cy")])),
        ..playlist(true, None)
    };
    let followed = PlaylistSummary {
        uuid: "fol".into(),
        title: "Followed".into(),
        ..playlist(false, None)
    };
    let effects = run(
        state,
        popup::artist_actions(&artist(3, "Cy")),
        "Track in playlist…",
    );
    let (id, request) = only(&effects);
    assert!(
        matches!(
            request,
            LibraryRequest::More {
                list: ListRef::Playlists,
                ..
            }
        ),
        "{request:?}"
    );
    reply(
        state,
        id,
        Ok(LibraryResponse::Items(ListItems::Playlists(items(vec![
            plain, tracking, has_cy, followed,
        ])))),
    );
}

#[test]
fn ac7_track_in_playlist() {
    // The picker's title, and its rows: *New playlist…* first, own playlists.
    let mut state = on_library();
    open_picker(&mut state);
    let Some(Popup::AddToPlaylist { tracks, .. }) = &state.popup else {
        panic!("{:?}", state.popup);
    };
    assert_eq!(tracks.picker_title(), "Track Cy in");
    assert_eq!(
        state
            .popup
            .as_ref()
            .unwrap()
            .own_playlists()
            .iter()
            .map(|p| p.title.as_str())
            .collect::<Vec<_>>(),
        ["Plain", "Tracked", "HasCy"]
    );

    // A playlist that is not tracking starts, `since: never`.
    press(&mut state, &[Key::Down]);
    let (_, request) = only(&press(&mut state, &[Key::Enter]));
    assert_eq!(
        description_sent(&request),
        description("Words", None, &[(3, "Cy")])
    );
    // (The picker's rows are a Window; the message comes with the write.)

    // A tracking one gets the artist appended at `never`, the others' kept.
    let mut state = on_library();
    open_picker(&mut state);
    press(&mut state, &[Key::Down, Key::Down]);
    let (id, request) = only(&press(&mut state, &[Key::Enter]));
    assert_eq!(
        description_sent(&request),
        description_dated(
            "Mine",
            &[
                (1, Some("2026-11-01"), "Ann"),
                (2, Some("2026-11-01"), "Bo"),
                (3, None, "Cy")
            ]
        )
    );
    reply(&mut state, id, Ok(LibraryResponse::Done));
    assert_eq!(message(&state), Some("Tracking Cy in Tracked"));

    // Already tracked: nothing is sent.
    let mut state = on_library();
    open_picker(&mut state);
    press(&mut state, &[Key::Down, Key::Down, Key::Down]);
    assert_eq!(press(&mut state, &[Key::Enter]), vec![]);
    assert_eq!(message(&state), Some("HasCy already tracks Cy"));

    // *New playlist…*: the artist's name is the name; the description is
    // the typed text above the block.
    let mut state = on_library();
    open_picker(&mut state);
    press(&mut state, &[Key::Enter]);
    let Some(Popup::NewPlaylist { name, .. }) = &state.popup else {
        panic!("{:?}", state.popup);
    };
    assert_eq!(name, "Cy");
    press(&mut state, &[Key::Enter]);
    typed(&mut state, "my words");
    let (_, request) = only(&press(&mut state, &[Key::Enter]));
    assert_eq!(
        request,
        LibraryRequest::CreatePlaylist {
            title: "Cy".into(),
            description: description("my words", None, &[(3, "Cy")]),
        }
    );
    // Created: tracking is in the description, no track is added.
    let id = state.writes.last().unwrap().0;
    let created = playlist(true, None);
    let effects = reply(&mut state, id, Ok(LibraryResponse::Created(created)));
    assert!(
        !requests(&effects)
            .iter()
            .any(|(_, r)| matches!(r, LibraryRequest::AddToPlaylist { .. })),
        "{effects:?}"
    );

    // The limits are AC6's.
    let long = playlist(
        true,
        Some(description("", None, &[(1, &"N".repeat(filling()))])),
    );
    let mut state = on_library();
    open_picker(&mut state);
    if let Some(Popup::AddToPlaylist { playlists, .. }) = state.popup.as_mut()
        && let super::super::Rows::Playlists(rows) = &mut playlists.rows
    {
        rows[0] = PlaylistSummary {
            uuid: "long".into(),
            title: "Long".into(),
            ..long
        };
    }
    press(&mut state, &[Key::Down]);
    assert_eq!(press(&mut state, &[Key::Enter]), vec![]);
    assert_eq!(
        message(&state),
        Some("The description of Long would be too long")
    );
}

// --- AC8 ----------------------------------------------------------------------

fn updates(candidates: Vec<Candidate>, failed: Vec<ArtistRef>) -> LibraryResponse {
    LibraryResponse::Updates(Updates {
        fetched: day("2026-12-08"),
        range_start: Some(day("2026-11-01")),
        candidates,
        failed,
    })
}

/// *Update contents* on the tracking playlist: the request's ID.
fn start_update(state: &mut State) -> u64 {
    let mut effects = run(
        state,
        popup::playlist_actions(&tracking_playlist()),
        "Update contents…",
    );
    // Two artists: the popup opens, and `Enter` on *All artists* asks.
    if state.popup.is_some() {
        effects = press(state, &[Key::Enter]);
    }
    let (id, request) = only(&effects);
    assert_eq!(
        request,
        LibraryRequest::ArtistUpdates {
            uuid: "p1".into(),
            artists: vec![
                tracked(1, "Ann", "2026-11-01"),
                tracked(2, "Bo", "2026-11-01")
            ],
        }
    );
    id
}

#[test]
fn ac8_update_contents() {
    let mut state = on_library();
    let before = state.history.len();
    let id = start_update(&mut state);
    assert_eq!(message(&state), Some("Looking for new tracks for Weekly…"));
    assert_eq!(state.history.len(), before, "the page stays where it is");

    // A second one while it runs is refused, with its message.
    let mut effects = run(
        &mut state,
        popup::playlist_actions(&tracking_playlist()),
        "Update contents…",
    );
    if state.popup.is_some() {
        effects = press(&mut state, &[Key::Enter]);
    }
    assert_eq!(effects, vec![]);
    assert_eq!(
        message(&state),
        Some("Already looking for new tracks for Weekly")
    );

    // Candidates open the page.
    reply(
        &mut state,
        id,
        Ok(updates(
            vec![candidate(10, "2026-11-28"), candidate(11, "2026-11-20")],
            vec![],
        )),
    );
    assert_eq!(state.page().kind, PageKind::NewTracks("p1".into()));
    assert_eq!(state.history.len(), before + 1);
    assert_eq!(message(&state), None);

    // With some failures the page opens and the message names them.
    let mut state = on_library();
    let id = start_update(&mut state);
    reply(
        &mut state,
        id,
        Ok(updates(
            vec![candidate(10, "2026-11-28")],
            vec![artist(2, "Bo")],
        )),
    );
    assert_eq!(state.page().kind, PageKind::NewTracks("p1".into()));
    assert_eq!(message(&state), Some("Could not load Bo"));

    // No page: none, none with failures, all failed, the player's failure.
    let table: Vec<(&str, Result<LibraryResponse, String>, &str)> = vec![
        (
            "none",
            Ok(updates(vec![], vec![])),
            "No new tracks for Weekly since 2026-11-01",
        ),
        (
            "none, one failed",
            Ok(updates(vec![], vec![artist(2, "Bo")])),
            "No new tracks for Weekly; could not load Bo",
        ),
        (
            "all failed",
            Ok(updates(vec![], vec![artist(1, "Ann"), artist(2, "Bo")])),
            "Could not load Ann, Bo",
        ),
        (
            "the playlist failed",
            Err("Could not load the playlist".into()),
            "Could not load the playlist",
        ),
    ];
    for (name, answer, expected) in table {
        let mut state = on_library();
        let before = state.history.len();
        let id = start_update(&mut state);
        reply(&mut state, id, answer);
        assert_eq!(message(&state), Some(expected), "{name}");
        assert_eq!(state.history.len(), before, "{name}: no page");
        // It is over: a new one can start.
        start_update(&mut state);
    }

    // A connection that drops forgets the update: its page never opens.
    let mut state = on_library();
    let id = start_update(&mut state);
    update(&mut state, Action::Disconnected { shut_down: false });
    assert!(matches!(state.connection, Connection::Disconnected { .. }));
    let before = state.history.len();
    reply(
        &mut state,
        id,
        Ok(updates(vec![candidate(10, "2026-11-28")], vec![])),
    );
    assert_eq!(state.history.len(), before);
}

// --- AC9 ----------------------------------------------------------------------

/// The *New tracks* page with three candidates, on the library.
fn new_tracks() -> State {
    let mut state = on_library();
    let id = start_update(&mut state);
    reply(
        &mut state,
        id,
        Ok(updates(
            vec![
                candidate(10, "2026-11-28"),
                candidate(11, "2026-11-20"),
                candidate(12, "2026-11-05"),
            ],
            vec![],
        )),
    );
    state
}

fn shown(state: &State) -> Vec<u64> {
    state.page().windows[0]
        .tracks()
        .iter()
        .map(|t| t.id.0)
        .collect()
}

#[test]
fn ac9_new_tracks_page() {
    let mut state = new_tracks();
    assert_eq!(
        state.page().title(),
        "New tracks for Weekly · 3 tracks · since 2026-11-01"
    );
    let window = &state.page().windows[0];
    assert_eq!(window.rows.released(0), Some(day("2026-11-28")));
    assert_eq!(window.rows.released(2), Some(day("2026-11-05")));
    assert_eq!(shown(&state), [10, 11, 12]);

    // `Enter` plays the shown tracks from the selected one; `Z` queues.
    press(&mut state, &[Key::Down]);
    let effects = press(&mut state, &[Key::Enter]);
    let [Effect::Send(Command::LoadQueue { tracks, start })] = effects.as_slice() else {
        panic!("{effects:?}");
    };
    assert_eq!((tracks.len(), *start), (3, 1));
    let effects = press(&mut state, &[Key::Char('Z')]);
    assert!(
        matches!(
            effects.as_slice(),
            [Effect::Send(Command::Open { items, .. })] if *items == vec![Item::Track(TrackId(11))]
        ),
        "{effects:?}"
    );

    // The actions popup acts as on any track.
    press(&mut state, &[Key::Char('g'), Key::Char('a')]);
    let Some(Popup::Actions { actions, .. }) = &state.popup else {
        panic!("{:?}", state.popup);
    };
    assert!(labels(actions).contains(&"Add to playlist…".to_owned()));
    press(&mut state, &[Key::Esc]);

    // The filter narrows the rows; the title's count follows the sorts.
    key_char(&mut state, '/');
    typed(&mut state, "Song 12");
    assert_eq!(shown(&state), [12]);
    press(&mut state, &[Key::Esc, Key::Esc]);
    assert_eq!(shown(&state), [10, 11, 12]);

    // The track sorts: by title reversed.
    press(&mut state, &[Key::Char('S'), Key::Char('t')]);
    press(&mut state, &[Key::Char('S'), Key::Char('r')]);
    assert_eq!(shown(&state), [12, 11, 10]);

    // The selection: `s c` marks the row under the cursor.
    press(&mut state, &[Key::Char('s'), Key::Char('c')]);
    assert_eq!(
        super::super::select::window_marks(&state.page().windows[0]).count,
        1
    );

    // Leaving sends nothing; coming back finds the rows as they were.
    let effects = press(&mut state, &[Key::Char('g'), Key::Char('y')]);
    assert!(
        !requests(&effects).iter().any(|(_, r)| matches!(
            r,
            LibraryRequest::AddToPlaylist { .. } | LibraryRequest::EditPlaylist { .. }
        )),
        "{effects:?}"
    );
    assert_eq!(state.page().kind, PageKind::FavoriteTracks);
    let effects = press(&mut state, &[Key::Backspace]);
    assert_eq!(effects, vec![]);
    assert_eq!(state.page().kind, PageKind::NewTracks("p1".into()));
    assert_eq!(shown(&state), [12, 11, 10]);
    assert_eq!(state.page().load, Load::Idle);

    // A new *Update contents* of the same playlist replaces the page.
    let count = |state: &State| {
        state
            .history
            .iter()
            .filter(|p| p.kind == PageKind::NewTracks("p1".into()))
            .count()
    };
    assert_eq!(count(&state), 1);
    let id = start_update(&mut state);
    reply(
        &mut state,
        id,
        Ok(updates(vec![candidate(20, "2026-12-01")], vec![])),
    );
    assert_eq!(count(&state), 1);
    assert_eq!(shown(&state), [20]);
}

// --- AC10 ---------------------------------------------------------------------

/// The playlist page's answer for the header read again: the description
/// as Tidal holds it now.
fn header(description: Option<String>) -> LibraryResponse {
    LibraryResponse::Page(PageData::Playlist {
        playlist: PlaylistSummary {
            description,
            ..playlist(true, None)
        },
        etag: None,
        tracks: items(vec![]),
    })
}

#[test]
fn ac10_confirm_update() {
    // With a selection: the selected tracks in shown order, at once.
    let mut state = new_tracks();
    press(
        &mut state,
        &[
            Key::Char('s'),
            Key::Char('c'),
            Key::Down,
            Key::Down,
            Key::Char('s'),
            Key::Char('c'),
        ],
    );
    let effects = press(&mut state, &[Key::Char('u')]);
    let (id, request) = only(&effects);
    assert_eq!(
        request,
        LibraryRequest::AddToPlaylist {
            uuid: "p1".into(),
            tracks: vec![TrackId(10), TrackId(12)],
            allow_duplicates: false,
        }
    );
    // `u` again while it runs does nothing.
    assert_eq!(press(&mut state, &[Key::Char('u')]), vec![]);

    // After `Done`, the header is read again...
    let effects = reply(&mut state, id, Ok(LibraryResponse::Done));
    let (header_id, request) = only(&effects);
    assert_eq!(
        request,
        LibraryRequest::Page(crate::library::PageRequest::Playlist("p1".into()))
    );
    // ... and the block rewritten from what it holds now, the read
    // artists' sinces moved to the fetched day.
    let now = description(
        "Edited elsewhere",
        Some("2026-11-01"),
        &[(1, "Ann"), (2, "Bo"), (5, "Eve")],
    );
    let effects = reply(&mut state, header_id, Ok(header(Some(now))));
    let (edit_id, request) = only(&effects);
    assert_eq!(
        description_sent(&request),
        // Eve was added meanwhile: she keeps hers (spec 0034).
        description_dated(
            "Edited elsewhere",
            &[
                (1, Some("2026-12-08"), "Ann"),
                (2, Some("2026-12-08"), "Bo"),
                (5, Some("2026-11-01"), "Eve")
            ]
        )
    );
    let before = state.history.len();
    let effects = reply(&mut state, edit_id, Ok(LibraryResponse::Done));
    assert_eq!(message(&state), Some("Added 2 tracks to Weekly"));
    // The page closes and is dropped from history; the playlist's pages
    // are fetched again.
    assert_eq!(state.history.len(), before - 1);
    assert!(
        !state
            .history
            .iter()
            .any(|p| matches!(p.kind, PageKind::NewTracks(_)))
    );
    assert!(
        requests(&effects).iter().any(|(_, r)| matches!(
            r,
            LibraryRequest::Page(crate::library::PageRequest::Library)
        )),
        "{effects:?}"
    );

    // Without a selection: asks with the shown count.
    let mut state = new_tracks();
    key_char(&mut state, '/');
    typed(&mut state, "Song 1");
    press(&mut state, &[Key::Enter]);
    assert_eq!(shown(&state), [10, 11, 12]);
    key_char(&mut state, '/');
    typed(&mut state, "0");
    press(&mut state, &[Key::Enter]);
    assert_eq!(shown(&state), [10]);
    assert_eq!(press(&mut state, &[Key::Char('u')]), vec![]);
    let Some(Popup::Confirm { question, .. }) = &state.popup else {
        panic!("{:?}", state.popup);
    };
    assert_eq!(
        question,
        "Add all 1 tracks to Weekly, skip them all, or cancel? (a/s/n)"
    );
    // `n` sends nothing.
    assert_eq!(press(&mut state, &[Key::Char('n')]), vec![]);
    assert!(state.popup.is_none());
    // `a` sends all the rows shown.
    press(&mut state, &[Key::Char('u')]);
    let effects = press(&mut state, &[Key::Char('a')]);
    let (_, request) = only(&effects);
    assert_eq!(
        request,
        LibraryRequest::AddToPlaylist {
            uuid: "p1".into(),
            tracks: vec![TrackId(10)],
            allow_duplicates: false,
        }
    );

    // A failed add sends no `EditPlaylist` and leaves the page as it was.
    let mut state = new_tracks();
    press(&mut state, &[Key::Char('u'), Key::Char('a')]);
    let id = state.writes.last().unwrap().0;
    let effects = reply(&mut state, id, Err("Tidal said no".into()));
    assert_eq!(effects, vec![]);
    assert_eq!(message(&state), Some("Tidal said no"));
    assert_eq!(state.page().kind, PageKind::NewTracks("p1".into()));
    assert_eq!(shown(&state), [10, 11, 12]);

    // A failed `EditPlaylist` says the date was not saved.
    let mut state = new_tracks();
    press(&mut state, &[Key::Char('u'), Key::Char('a')]);
    let id = state.writes.last().unwrap().0;
    let effects = reply(&mut state, id, Ok(LibraryResponse::Done));
    let (header_id, _) = only(&effects);
    let effects = reply(
        &mut state,
        header_id,
        Ok(header(Some(description(
            "",
            Some("2026-11-01"),
            &[(1, "Ann")],
        )))),
    );
    let (edit_id, _) = only(&effects);
    reply(&mut state, edit_id, Err("boom".into()));
    assert_eq!(
        message(&state),
        Some("Added 3 tracks to Weekly, but its update date was not saved")
    );

    // A block that is gone writes nothing.
    let mut state = new_tracks();
    press(&mut state, &[Key::Char('u'), Key::Char('a')]);
    let id = state.writes.last().unwrap().0;
    let effects = reply(&mut state, id, Ok(LibraryResponse::Done));
    let (header_id, _) = only(&effects);
    let effects = reply(&mut state, header_id, Ok(header(Some("plain".into()))));
    assert!(
        !requests(&effects)
            .iter()
            .any(|(_, r)| matches!(r, LibraryRequest::EditPlaylist { .. })),
        "{effects:?}"
    );
    assert_eq!(
        message(&state),
        Some("Added 3 tracks to Weekly; it no longer tracks artists")
    );

    // `u` anywhere else does nothing.
    let mut state = on_library();
    assert_eq!(press(&mut state, &[Key::Char('u')]), vec![]);
    assert!(state.popup.is_none());
    let mut state = State::default();
    assert_eq!(press(&mut state, &[Key::Char('u')]), vec![]);
}

// --- AC11 ---------------------------------------------------------------------

#[test]
fn ac11_stop_tracking() {
    // Asks with the text above; `y` writes the user's text alone.
    let mut state = on_library();
    let effects = run(
        &mut state,
        popup::playlist_actions(&tracking_playlist()),
        "Stop tracking",
    );
    assert_eq!(effects, vec![]);
    let Some(Popup::Confirm { question, .. }) = &state.popup else {
        panic!("{:?}", state.popup);
    };
    assert_eq!(
        question,
        "Stop tracking artists in Weekly? Its update date is forgotten. (y/n)"
    );
    let effects = press(&mut state, &[Key::Char('y')]);
    let (id, request) = only(&effects);
    assert_eq!(
        request,
        LibraryRequest::EditPlaylist {
            uuid: "p1".into(),
            title: None,
            description: Some("Mine".into()),
        }
    );
    reply(&mut state, id, Ok(LibraryResponse::Done));
    assert_eq!(message(&state), Some("Weekly no longer tracks artists"));

    // `n` and `Esc` send nothing.
    for no in [Key::Char('n'), Key::Esc] {
        let mut state = on_library();
        run(
            &mut state,
            popup::playlist_actions(&tracking_playlist()),
            "Stop tracking",
        );
        assert_eq!(press(&mut state, &[no]), vec![]);
        assert!(state.popup.is_none());
    }

    // With `confirm_removals` off it acts at once.
    let mut state = on_library();
    state.confirm_removals = false;
    let effects = run(
        &mut state,
        popup::playlist_actions(&tracking_playlist()),
        "Stop tracking",
    );
    let (_, request) = only(&effects);
    assert_eq!(description_sent(&request), "Mine");
    assert!(state.popup.is_none());
}

// --- 0034 AC8–AC11 ---------------------------------------------------------------

/// An own playlist tracking Ann (since 2026-12-08), Bo (`never`) and Cy
/// (since 2026-11-01).
fn ranged_playlist() -> PlaylistSummary {
    playlist(
        true,
        Some(description_dated(
            "Mine",
            &[
                (1, Some("2026-12-08"), "Ann"),
                (2, None, "Bo"),
                (3, Some("2026-11-01"), "Cy"),
            ],
        )),
    )
}

fn ranged_sinces(ids: &[u64]) -> Vec<Tracked> {
    let all = [
        (1, "Ann", Some("2026-12-08")),
        (2, "Bo", None),
        (3, "Cy", Some("2026-11-01")),
    ];
    ids.iter()
        .map(|id| {
            let (i, name, since) = all.iter().find(|a| a.0 == *id).unwrap();
            Tracked {
                artist: artist(*i, name),
                since: since.map(day),
            }
        })
        .collect()
}

/// The Update popup's title and rows: `label` and the right side.
fn update_rows(state: &State) -> (String, Vec<(String, String)>) {
    let Some(Popup::Update(picker)) = &state.popup else {
        panic!("no Update popup: {:?}", state.popup);
    };
    (
        picker.title(),
        picker
            .visible()
            .into_iter()
            .map(|row| (picker.label(row), picker.since_text(row)))
            .collect(),
    )
}

fn rows_of(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
    pairs
        .iter()
        .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
        .collect()
}

/// The `ArtistUpdates` request in `effects`: the artists asked.
fn update_asked(effects: &[Effect]) -> Vec<Tracked> {
    match only(effects).1 {
        LibraryRequest::ArtistUpdates { uuid, artists } => {
            assert_eq!(uuid, "p1");
            artists
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn ac8_update_popup() {
    let playlist = ranged_playlist();

    // Title, rows (*All artists* first), each artist's since on the right.
    let mut state = on_library();
    let effects = run(
        &mut state,
        popup::playlist_actions(&playlist),
        "Update contents…",
    );
    assert_eq!(effects, vec![], "the popup sends nothing yet");
    let (title, rows) = update_rows(&state);
    assert_eq!(title, "Update Weekly");
    assert_eq!(
        rows,
        rows_of(&[
            ("All artists", ""),
            ("[ ] Ann", "since 2026-12-08"),
            ("[ ] Bo", "never"),
            ("[ ] Cy", "since 2026-11-01"),
        ])
    );

    // `space` checks an artist, not *All artists*.
    key_char(&mut state, ' ');
    assert!(
        update_rows(&state)
            .1
            .iter()
            .all(|r| !r.0.starts_with("[x]"))
    );
    press(&mut state, &[Key::Down]);
    key_char(&mut state, ' ');
    press(&mut state, &[Key::Down, Key::Down]);
    key_char(&mut state, ' ');
    key_char(&mut state, ' ');
    key_char(&mut state, ' ');
    let labels: Vec<String> = update_rows(&state).1.into_iter().map(|r| r.0).collect();
    assert_eq!(labels, ["All artists", "[x] Ann", "[ ] Bo", "[x] Cy"]);

    // `Enter` with artists checked updates them, in the block's order,
    // each with its since; the cursor's row plays no part.
    let effects = press(&mut state, &[Key::Enter]);
    assert_eq!(update_asked(&effects), ranged_sinces(&[1, 3]));
    assert!(state.popup.is_none());
    assert_eq!(message(&state), Some("Looking for new tracks for Weekly…"));

    // With none checked, the row under the cursor: an artist...
    let mut state = on_library();
    run(
        &mut state,
        popup::playlist_actions(&playlist),
        "Update contents…",
    );
    press(&mut state, &[Key::Down, Key::Down]);
    let effects = press(&mut state, &[Key::Enter]);
    assert_eq!(update_asked(&effects), ranged_sinces(&[2]));
    assert!(state.popup.is_none());

    // ... or every artist on *All artists*.
    let mut state = on_library();
    run(
        &mut state,
        popup::playlist_actions(&playlist),
        "Update contents…",
    );
    let effects = press(&mut state, &[Key::Enter]);
    assert_eq!(update_asked(&effects), ranged_sinces(&[1, 2, 3]));

    // `Esc` closes and sends nothing.
    let mut state = on_library();
    run(
        &mut state,
        popup::playlist_actions(&playlist),
        "Update contents…",
    );
    press(&mut state, &[Key::Down]);
    key_char(&mut state, ' ');
    assert_eq!(press(&mut state, &[Key::Esc]), vec![]);
    assert!(state.popup.is_none());
    assert_eq!(message(&state), None);

    // `/` filters (*All artists* stays); `Esc` while typing clears the
    // filter and keeps the popup; `Enter` stops typing.
    let mut state = on_library();
    run(
        &mut state,
        popup::playlist_actions(&playlist),
        "Update contents…",
    );
    key_char(&mut state, '/');
    typed(&mut state, "c");
    let labels: Vec<String> = update_rows(&state).1.into_iter().map(|r| r.0).collect();
    assert_eq!(labels, ["All artists", "[ ] Cy"]);
    press(&mut state, &[Key::Esc]);
    assert_eq!(update_rows(&state).1.len(), 4);
    key_char(&mut state, '/');
    typed(&mut state, "c");
    press(&mut state, &[Key::Enter, Key::Down]);
    let effects = press(&mut state, &[Key::Enter]);
    assert_eq!(update_asked(&effects), ranged_sinces(&[3]));

    // From the start: the title and the right side say so, every chosen
    // artist is sent at `never`, and nothing is written to the block.
    let mut state = on_library();
    run(
        &mut state,
        popup::playlist_actions(&playlist),
        "Update contents from the start…",
    );
    let (title, rows) = update_rows(&state);
    assert_eq!(title, "Update Weekly from the start");
    assert_eq!(
        rows,
        rows_of(&[
            ("All artists", ""),
            ("[ ] Ann", "from the start"),
            ("[ ] Bo", "from the start"),
            ("[ ] Cy", "from the start"),
        ])
    );
    let effects = press(&mut state, &[Key::Enter]);
    let asked = update_asked(&effects);
    assert!(effects.iter().all(|e| !matches!(
        e,
        Effect::Library {
            request: LibraryRequest::EditPlaylist { .. },
            ..
        }
    )));
    assert_eq!(
        asked
            .iter()
            .map(|t| (t.artist.id, t.since))
            .collect::<Vec<_>>(),
        [(1, None), (2, None), (3, None)]
    );
    let mut state = on_library();
    run(
        &mut state,
        popup::playlist_actions(&playlist),
        "Update contents from the start…",
    );
    press(&mut state, &[Key::Down, Key::Enter]);
    // (the cursor moved to Ann; Enter updates her alone)
    assert!(state.popup.is_none());

    // One tracked artist: no popup, the request at once.
    let one = playlist_of(&[(1, Some("2026-12-08"), "Ann")]);
    let mut state = on_library();
    let effects = run(
        &mut state,
        popup::playlist_actions(&one),
        "Update contents…",
    );
    assert!(state.popup.is_none());
    assert_eq!(update_asked(&effects), ranged_sinces(&[1]));
    let mut state = on_library();
    let effects = run(
        &mut state,
        popup::playlist_actions(&one),
        "Update contents from the start…",
    );
    assert!(state.popup.is_none());
    let asked = update_asked(&effects);
    assert_eq!(
        asked
            .iter()
            .map(|t| (t.artist.id, t.since))
            .collect::<Vec<_>>(),
        [(1, None)]
    );

    // An update that runs is refused with its message, from the popup too.
    let mut state = on_library();
    run(
        &mut state,
        popup::playlist_actions(&playlist),
        "Update contents…",
    );
    press(&mut state, &[Key::Enter]);
    run(
        &mut state,
        popup::playlist_actions(&playlist),
        "Update contents…",
    );
    let effects = if state.popup.is_some() {
        press(&mut state, &[Key::Enter])
    } else {
        vec![]
    };
    assert_eq!(effects, vec![]);
    assert_eq!(
        message(&state),
        Some("Already looking for new tracks for Weekly")
    );
}

fn playlist_of(artists: &[(u64, Option<&str>, &str)]) -> PlaylistSummary {
    playlist(true, Some(description_dated("Mine", artists)))
}

#[test]
fn ac9_actions_and_new_artists() {
    // An own tracking playlist: the four actions, in 0032's place.
    let actions = labels(&popup::playlist_actions(&ranged_playlist()));
    assert_eq!(
        actions,
        [
            "Open",
            "Add to queue",
            "Play next",
            "Rename…",
            "Edit description…",
            "Make public",
            "Update contents…",
            "Update contents from the start…",
            "Edit tracked artists…",
            "Stop tracking",
            "Delete playlist",
            "Copy link",
        ]
    );
    // One that does not track, and a followed one, offer none of them.
    for plain in [
        playlist(true, None),
        playlist(false, ranged_playlist().description),
    ] {
        let actions = labels(&popup::playlist_actions(&plain));
        assert!(
            !actions.iter().any(|l| l.starts_with("Update")),
            "{actions:?}"
        );
    }

    // *Track artists…*, *Edit tracked artists…*: `never` for the added,
    // the sinces of the others kept (Cy is added, Ann kept, Bo dropped).
    let mut state = on_library();
    open_checklist(&mut state, &ranged_playlist(), "Edit tracked artists…");
    // Rows: Ann, Bo, Cy (tracked), Di.
    press(
        &mut state,
        &[Key::Down, Key::Char(' '), Key::Down, Key::Down],
    );
    key_char(&mut state, ' ');
    let (_, request) = only(&press(&mut state, &[Key::Enter]));
    assert_eq!(
        description_sent(&request),
        description_dated(
            "Mine",
            &[
                (1, Some("2026-12-08"), "Ann"),
                (3, Some("2026-11-01"), "Cy"),
                (4, None, "Di")
            ]
        )
    );

    let mut state = on_library();
    let plain = playlist(true, Some("Just words".into()));
    open_checklist(&mut state, &plain, "Track artists…");
    press(&mut state, &[Key::Char(' ')]);
    let (_, request) = only(&press(&mut state, &[Key::Enter]));
    assert_eq!(
        description_sent(&request),
        description_dated("Just words", &[(2, None, "Bo")])
    );

    // *Track in playlist…* appends at `never`, the others kept; its
    // *New playlist…* writes `never` too.
    let mut state = on_library();
    open_picker(&mut state);
    press(&mut state, &[Key::Down, Key::Down]);
    let (_, request) = only(&press(&mut state, &[Key::Enter]));
    assert_eq!(
        description_sent(&request),
        description_dated(
            "Mine",
            &[
                (1, Some("2026-11-01"), "Ann"),
                (2, Some("2026-11-01"), "Bo"),
                (3, None, "Cy")
            ]
        )
    );
    let mut state = on_library();
    open_picker(&mut state);
    press(&mut state, &[Key::Enter, Key::Enter]);
    let (_, request) = only(&press(&mut state, &[Key::Enter]));
    assert_eq!(
        request,
        LibraryRequest::CreatePlaylist {
            title: "Cy".into(),
            description: description_dated("", &[(3, None, "Cy")]),
        }
    );
}

/// A *New tracks* page of an update that read Ann and Bo, the answer
/// `range_start` and `failed` as given.
fn new_tracks_with(range_start: Option<&str>, failed: Vec<ArtistRef>) -> State {
    let mut state = on_library();
    let id = start_update(&mut state);
    reply(
        &mut state,
        id,
        Ok(LibraryResponse::Updates(Updates {
            fetched: day("2026-12-08"),
            range_start: range_start.map(day),
            candidates: vec![
                candidate(10, "2026-11-28"),
                candidate(11, "2026-11-20"),
                candidate(12, "2026-11-05"),
            ],
            failed,
        })),
    );
    state
}

/// `u` on `state`'s page, then `key` to the question; the one request.
fn answer_question(state: &mut State, key: char) -> Vec<Effect> {
    press(state, &[Key::Char('u')]);
    key_char(state, key)
}

/// The header read of a confirm that went on to `Page`: replies with
/// `description` and returns the `EditPlaylist`'s ID and request.
fn read_header(
    state: &mut State,
    effects: &[Effect],
    description: String,
) -> (u64, LibraryRequest) {
    let (id, request) = only(effects);
    assert_eq!(
        request,
        LibraryRequest::Page(crate::library::PageRequest::Playlist("p1".into()))
    );
    only(&reply(state, id, Ok(header(Some(description)))))
}

#[test]
fn ac10_confirm_or_skip() {
    // The question carries the shown count.
    let mut state = new_tracks();
    assert_eq!(press(&mut state, &[Key::Char('u')]), vec![]);
    let Some(Popup::Confirm { question, .. }) = &state.popup else {
        panic!("{:?}", state.popup);
    };
    assert_eq!(
        question,
        "Add all 3 tracks to Weekly, skip them all, or cancel? (a/s/n)"
    );
    // `n` and `Esc` send nothing and the page stays.
    for key in [Key::Char('n'), Key::Esc] {
        assert_eq!(press(&mut state, &[key]), vec![], "{key:?}");
        assert!(state.popup.is_none());
        assert_eq!(state.page().kind, PageKind::NewTracks("p1".into()));
        press(&mut state, &[Key::Char('u')]);
    }
    // `y` is not an answer here.
    assert_eq!(press(&mut state, &[Key::Char('y')]), vec![]);
    assert!(matches!(state.popup, Some(Popup::Confirm { .. })));

    // After a filter, `N` is the rows shown.
    let mut state = new_tracks();
    key_char(&mut state, '/');
    typed(&mut state, "Song 10");
    press(&mut state, &[Key::Enter]);
    press(&mut state, &[Key::Char('u')]);
    let Some(Popup::Confirm { question, .. }) = &state.popup else {
        panic!("{:?}", state.popup);
    };
    assert_eq!(
        question,
        "Add all 1 tracks to Weekly, skip them all, or cancel? (a/s/n)"
    );

    // The block as it is when the header is read again: Ann and Bo were
    // asked, Bo failed; Eve was added meanwhile; Dan was removed.
    let now = || {
        description_dated(
            "Edited elsewhere",
            &[
                (1, Some("2026-11-01"), "Ann"),
                (2, None, "Bo"),
                (5, Some("2026-10-01"), "Eve"),
            ],
        )
    };
    let moved = || {
        description_dated(
            "Edited elsewhere",
            &[
                (1, Some("2026-12-08"), "Ann"),
                (2, None, "Bo"),
                (5, Some("2026-10-01"), "Eve"),
            ],
        )
    };

    // `a` adds all, then rewrites the block: only read artists move.
    let mut state = new_tracks_with(Some("2026-11-01"), vec![artist(2, "Bo")]);
    let effects = answer_question(&mut state, 'a');
    let (id, request) = only(&effects);
    assert_eq!(
        request,
        LibraryRequest::AddToPlaylist {
            uuid: "p1".into(),
            tracks: vec![TrackId(10), TrackId(11), TrackId(12)],
            allow_duplicates: false,
        }
    );
    let effects = reply(&mut state, id, Ok(LibraryResponse::Done));
    let (edit_id, request) = read_header(&mut state, &effects, now());
    assert_eq!(description_sent(&request), moved());
    let before = state.history.len();
    let effects = reply(&mut state, edit_id, Ok(LibraryResponse::Done));
    assert_eq!(message(&state), Some("Added 3 tracks to Weekly"));
    assert_eq!(state.history.len(), before - 1);
    assert!(
        !state
            .history
            .iter()
            .any(|p| matches!(p.kind, PageKind::NewTracks(_)))
    );
    assert!(!requests(&effects).is_empty());

    // `s` adds nothing and sends one `EditPlaylist` (after the header).
    let mut state = new_tracks_with(Some("2026-11-01"), vec![artist(2, "Bo")]);
    let effects = answer_question(&mut state, 's');
    assert!(
        !requests(&effects)
            .iter()
            .any(|(_, r)| matches!(r, LibraryRequest::AddToPlaylist { .. })),
        "{effects:?}"
    );
    let (edit_id, request) = read_header(&mut state, &effects, now());
    assert_eq!(description_sent(&request), moved());
    let before = state.history.len();
    reply(&mut state, edit_id, Ok(LibraryResponse::Done));
    assert_eq!(message(&state), Some("Skipped 3 tracks for Weekly"));
    assert_eq!(state.history.len(), before - 1);
    assert!(
        !state
            .history
            .iter()
            .any(|p| matches!(p.kind, PageKind::NewTracks(_)))
    );

    // `s` under a filter counts the rows shown.
    let mut state = new_tracks();
    key_char(&mut state, '/');
    typed(&mut state, "Song 10");
    press(&mut state, &[Key::Enter]);
    let effects = answer_question(&mut state, 's');
    let (edit_id, _) = read_header(&mut state, &effects, now());
    reply(&mut state, edit_id, Ok(LibraryResponse::Done));
    assert_eq!(message(&state), Some("Skipped 1 track for Weekly"));

    // The failures after a skip.
    let mut state = new_tracks();
    let effects = answer_question(&mut state, 's');
    let (edit_id, _) = read_header(&mut state, &effects, now());
    reply(&mut state, edit_id, Err("boom".into()));
    assert_eq!(
        message(&state),
        Some("The update date of Weekly was not saved")
    );
    let mut state = new_tracks();
    let effects = answer_question(&mut state, 's');
    let (id, _) = only(&effects);
    let effects = reply(&mut state, id, Err("boom".into()));
    assert!(
        !requests(&effects)
            .iter()
            .any(|(_, r)| matches!(r, LibraryRequest::EditPlaylist { .. })),
        "{effects:?}"
    );
    assert_eq!(
        message(&state),
        Some("The update date of Weekly was not saved")
    );
    let mut state = new_tracks();
    let effects = answer_question(&mut state, 's');
    let (id, _) = only(&effects);
    let effects = reply(&mut state, id, Ok(header(Some("plain".into()))));
    assert!(
        !requests(&effects)
            .iter()
            .any(|(_, r)| matches!(r, LibraryRequest::EditPlaylist { .. })),
        "{effects:?}"
    );
    assert_eq!(
        message(&state),
        Some("Skipped 3 tracks for Weekly; it no longer tracks artists")
    );

    // The add's own failures keep 0032's messages.
    let mut state = new_tracks();
    let effects = answer_question(&mut state, 'a');
    let (id, _) = only(&effects);
    let effects = reply(&mut state, id, Ok(LibraryResponse::Done));
    let (edit_id, _) = read_header(&mut state, &effects, now());
    reply(&mut state, edit_id, Err("boom".into()));
    assert_eq!(
        message(&state),
        Some("Added 3 tracks to Weekly, but its update date was not saved")
    );

    // With a selection `u` adds at once, as 0032: no question.
    let mut state = new_tracks();
    press(&mut state, &[Key::Char('s'), Key::Char('c')]);
    let effects = press(&mut state, &[Key::Char('u')]);
    assert!(state.popup.is_none());
    assert!(matches!(
        only(&effects).1,
        LibraryRequest::AddToPlaylist { .. }
    ));
}

#[test]
fn ac11_range_texts() {
    let none = |range_start: Option<&str>, failed: Vec<ArtistRef>| {
        LibraryResponse::Updates(Updates {
            fetched: day("2026-12-08"),
            range_start: range_start.map(day),
            candidates: vec![],
            failed,
        })
    };
    // The answer's messages.
    let table: Vec<(&str, LibraryResponse, &str)> = vec![
        (
            "a date",
            none(Some("2026-11-01"), vec![]),
            "No new tracks for Weekly since 2026-11-01",
        ),
        (
            "unbounded",
            none(None, vec![]),
            "No new tracks for Weekly in all releases",
        ),
        (
            "mixed artists: the earliest date",
            none(Some("2026-10-15"), vec![]),
            "No new tracks for Weekly since 2026-10-15",
        ),
        (
            "none, one failed",
            none(None, vec![artist(2, "Bo")]),
            "No new tracks for Weekly; could not load Bo",
        ),
    ];
    for (name, answer, expected) in table {
        let mut state = on_library();
        let id = start_update(&mut state);
        reply(&mut state, id, Ok(answer));
        assert_eq!(message(&state), Some(expected), "{name}");
    }

    // The page's title.
    let titles = [
        (Some("2026-11-01"), "since 2026-11-01"),
        (Some("2026-10-15"), "since 2026-10-15"),
        (None, "all releases"),
    ];
    for (range_start, tail) in titles {
        let state = new_tracks_with(range_start, vec![]);
        assert_eq!(
            state.page().title(),
            format!("New tracks for Weekly · 3 tracks · {tail}")
        );
    }
}

// --- AC12 ---------------------------------------------------------------------

#[test]
fn ac12_marks_and_description() {
    let tracking = tracking_playlist();
    let plain = playlist(true, Some("Words".into()));
    let followed = playlist(false, tracking.description.clone());
    let broken_text = "Words\n\n[tidal-player] New tracks by the artists below are added by tidal-player. Edit them there, not here.\nsince: nope";
    let broken = playlist(true, Some(broken_text.into()));

    // The mark: own and tracking only.
    let marked = |p: &PlaylistSummary| super::of_playlist(p).is_some();
    assert_eq!(
        [&tracking, &plain, &followed, &broken].map(marked),
        [true, false, false, false]
    );

    // The page title's part: one to three names, then a count.
    let named = |artists: &[(u64, &str)]| {
        super::title_part(&playlist(true, Some(description("", None, artists))))
    };
    assert_eq!(named(&[(1, "Ann")]).as_deref(), Some("tracking Ann"));
    assert_eq!(
        named(&[(1, "Ann"), (2, "Bo"), (3, "Cy")]).as_deref(),
        Some("tracking Ann, Bo, Cy")
    );
    assert_eq!(
        named(&[(1, "A"), (2, "B"), (3, "C"), (4, "D")]).as_deref(),
        Some("tracking 4 artists")
    );
    assert_eq!(super::title_part(&plain), None);
    let mut state = on_library();
    let mut page = super::super::Page::new(PageKind::Playlist("p1".into()));
    page.header = Some(Header::Playlist {
        playlist: tracking.clone(),
        etag: None,
    });
    page.windows[0].total = Some(12);
    state.history.push(page);
    assert_eq!(
        state.page().title(),
        "Weekly · 12 tracks · tracking Ann, Bo"
    );

    // The description row: the user's text only; none when empty; the
    // whole text when the block is broken; a followed one's as it is.
    let bare = playlist(true, Some(description("", None, &[(1, "Ann")])));
    assert_eq!(super::shown_description(&tracking).as_deref(), Some("Mine"));
    assert_eq!(super::shown_description(&bare), None);
    assert_eq!(
        super::shown_description(&broken).as_deref(),
        Some(broken_text)
    );
    assert_eq!(
        super::shown_description(&followed).as_deref(),
        tracking.description.as_deref()
    );
    assert_eq!(super::shown_description(&playlist(true, None)), None);

    // *Edit description…* opens with the user's text and saves it with the
    // block kept.
    let mut state = on_library();
    run(
        &mut state,
        popup::playlist_actions(&tracking),
        "Edit description…",
    );
    let Some(Popup::EditPlaylist { text, .. }) = &state.popup else {
        panic!("{:?}", state.popup);
    };
    assert_eq!(text, "Mine");
    typed(&mut state, " more");
    let (_, request) = only(&press(&mut state, &[Key::Enter]));
    assert_eq!(
        description_sent(&request),
        description("Mine more", Some("2026-11-01"), &[(1, "Ann"), (2, "Bo")])
    );
    // A playlist that is not tracking edits its text as before.
    let mut state = on_library();
    run(
        &mut state,
        popup::playlist_actions(&plain),
        "Edit description…",
    );
    typed(&mut state, "!");
    let (_, request) = only(&press(&mut state, &[Key::Enter]));
    assert_eq!(description_sent(&request), "Words!");
}

/// 0034 AC7: the progress of the update with that ID is shown in the
/// message row; another ID, and one that has been answered, change nothing.
#[test]
fn ac7_progress_message() {
    let mut state = on_library();
    let id = start_update(&mut state);
    let progress = |state: &mut State, id: u64, done: u32, total: u32| {
        update(state, Action::LibraryProgress { id, done, total })
    };
    assert_eq!(progress(&mut state, id, 3, 12), vec![]);
    assert_eq!(
        message(&state),
        Some("Looking for new tracks for Weekly… 3/12 releases")
    );
    // The next report replaces it.
    progress(&mut state, id, 12, 12);
    assert_eq!(
        message(&state),
        Some("Looking for new tracks for Weekly… 12/12 releases")
    );
    // Another request's progress is ignored.
    state.message = Some("Something else".into());
    progress(&mut state, id + 100, 1, 2);
    assert_eq!(message(&state), Some("Something else"));
    // So is a late one, after the answer.
    reply(&mut state, id, Ok(updates(vec![], vec![])));
    let answered = state.message.clone();
    progress(&mut state, id, 5, 12);
    assert_eq!(state.message, answered);
}
