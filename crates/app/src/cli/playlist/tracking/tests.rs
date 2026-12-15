//! Spec 0033: the artist-tracking commands against the fake player.

#![expect(
    clippy::type_complexity,
    clippy::single_range_in_vec_init,
    reason = "table rows are tuples of what a case sets and expects; `adds` takes ranges of track IDs"
)]

use std::time::Duration;

use tidal_player_core::library::{Candidate, LibraryRequest, PageRequest, Updates};
use tidal_player_core::tracking::{self, Date, Tracked, Tracking};
use tidal_player_core::{AlbumRef, ArtistRef, TrackId};

use super::super::tests::{
    MINE, NEW, OTHER, Player, planned, run_it, run_plan, run_timed, summary,
};
use super::super::{Plan, Timing, UsageError};
use super::*;

const A: u64 = 5003258;
const B: u64 = 9320271;
const C: u64 = 777;
const NINJA: &str = "TryHardNinja";
const NICO: &str = "Nico Collins";
const NO_BLOCK: &str = "Mine does not track artists\n";

fn date(text: &str) -> Date {
    Date::parse(text).expect("a date")
}

fn tracked(id: u64, name: &str, since: Option<&str>) -> Tracked {
    Tracked {
        artist: ArtistRef {
            id,
            name: name.into(),
        },
        since: since.map(date),
    }
}

/// The description of `user` text and a block of `(id, name, since)`.
fn block(user: &str, artists: &[(u64, &str, Option<&str>)]) -> String {
    let artists = artists.iter().map(|(i, n, s)| tracked(*i, n, *s)).collect();
    tracking::render(user, &Tracking { artists }).expect("fits")
}

/// "Words" tracking Ninja since 2026-12-08 and Nico never.
fn base() -> String {
    block("Words", &[(A, NINJA, Some("2026-12-08")), (B, NICO, None)])
}

/// The notice line of a block.
fn notice() -> String {
    block("", &[(A, "x", None)])
        .lines()
        .next()
        .unwrap()
        .to_owned()
}

fn with_description(description: &str) -> Player {
    let mine = tidal_player_core::library::PlaylistSummary {
        description: Some(description.into()),
        ..summary(MINE, "Mine", true)
    };
    let mut player = Player::default().with(mine, &[]);
    player.artists.insert(A, NINJA.into());
    player.artists.insert(B, NICO.into());
    player.artists.insert(C, "Third".into());
    player
}

fn page_playlist() -> LibraryRequest {
    LibraryRequest::Page(PageRequest::Playlist(MINE.into()))
}

fn page_artist(id: u64) -> LibraryRequest {
    LibraryRequest::Page(PageRequest::Artist(id))
}

fn set_description(description: String) -> LibraryRequest {
    LibraryRequest::EditPlaylist {
        uuid: MINE.into(),
        title: None,
        description: Some(description),
    }
}

fn track_plan(change: TrackChange) -> Plan {
    Plan::Track {
        uuid: MINE.into(),
        change,
    }
}

fn update_plan(artists: &[u64], mode: UpdateMode, from_start: bool) -> Plan {
    Plan::Update {
        uuid: MINE.into(),
        artists: artists.to_vec(),
        mode,
        from_start,
    }
}

fn new_plan(title: &str, description: &str, public: bool, track: &[u64]) -> Plan {
    Plan::New {
        title: title.into(),
        description: description.into(),
        public,
        track: track.to_vec(),
    }
}

fn artist(id: u64, name: &str) -> ArtistRef {
    ArtistRef {
        id,
        name: name.into(),
    }
}

fn candidate(id: u64, title: &str, released: &str, artists: &[(u64, &str)]) -> Candidate {
    let mut track = super::super::tests::track(id);
    track.title = title.into();
    track.artists = artists.iter().map(|(i, n)| artist(*i, n)).collect();
    Candidate {
        track,
        released: date(released),
    }
}

fn plain(n: u64) -> Candidate {
    candidate(n, &format!("T{n}"), "2026-11-01", &[(A, NINJA)])
}

fn answer(candidates: Vec<Candidate>, failed: Vec<ArtistRef>) -> Result<Updates, String> {
    Ok(Updates {
        fetched: date("2026-12-16"),
        range_start: Some(date("2026-12-08")),
        candidates,
        failed,
    })
}

fn ask(artists: &[(u64, &str, Option<&str>)]) -> LibraryRequest {
    LibraryRequest::ArtistUpdates {
        uuid: MINE.into(),
        artists: artists.iter().map(|(i, n, s)| tracked(*i, n, *s)).collect(),
    }
}

fn adds(uuid: &str, batches: &[std::ops::Range<u64>]) -> Vec<LibraryRequest> {
    batches
        .iter()
        .map(|ids| LibraryRequest::AddToPlaylist {
            uuid: uuid.into(),
            tracks: ids.clone().map(TrackId).collect(),
            allow_duplicates: true,
        })
        .collect()
}

fn args(parts: &[&str]) -> Result<Plan, UsageError> {
    let line = std::iter::once("playlist").chain(parts.iter().copied());
    #[derive(clap::Parser)]
    struct Args {
        #[command(subcommand)]
        command: super::super::PlaylistCommand,
    }
    let parsed = <Args as clap::Parser>::try_parse_from(line).expect("clap parses");
    super::super::plan(&parsed.command)
}

/// AC1: the plans of the new forms; an artist is a bare number or a link,
/// and one given twice is one.
#[test]
fn ac1_parse() {
    let ninja_link = "https://tidal.com/artist/5003258";
    let nico_link = "https://tidal.com/browse/artist/9320271";
    let rows: Vec<(Vec<&str>, Plan)> = vec![
        (
            vec![
                "new", "Road", "--track", "5003258", "--track", ninja_link, "--track", "9320271",
            ],
            new_plan("Road", "", false, &[A, B]),
        ),
        (
            vec!["track", MINE],
            track_plan(TrackChange::State { json: false }),
        ),
        (
            vec!["track", MINE, "--json"],
            track_plan(TrackChange::State { json: true }),
        ),
        (
            vec!["track", MINE, "5003258", nico_link, "5003258"],
            track_plan(TrackChange::Add(vec![A, B])),
        ),
        (
            vec!["track", MINE, "--remove", "5003258", ninja_link],
            track_plan(TrackChange::Remove(vec![A])),
        ),
        (
            vec!["track", MINE, "--stop"],
            track_plan(TrackChange::Stop { yes: false }),
        ),
        (
            vec!["track", MINE, "--stop", "--yes"],
            track_plan(TrackChange::Stop { yes: true }),
        ),
        (
            vec!["update", MINE, "--list"],
            update_plan(&[], UpdateMode::List { json: false }, false),
        ),
        (
            vec!["update", MINE, "--list", "--json", "--from-start"],
            update_plan(&[], UpdateMode::List { json: true }, true),
        ),
        (
            vec!["update", MINE, "5003258", ninja_link, "9320271", "--all"],
            update_plan(&[A, B], UpdateMode::All, false),
        ),
        (
            vec!["update", MINE, "--all", "--from-start"],
            update_plan(&[], UpdateMode::All, true),
        ),
        (
            vec!["update", MINE, "--skip", "--from-start"],
            update_plan(&[], UpdateMode::Skip, true),
        ),
    ];
    for (parts, want) in rows {
        assert_eq!(args(&parts), Ok(want), "{parts:?}");
    }
    assert_eq!(
        planned(&["delete", MINE, "--yes"]),
        Plan::Delete {
            uuid: MINE.into(),
            yes: true,
        }
    );
}

/// AC1: refused with nothing sent.
#[test]
fn ac1_refused() {
    let mode = UsageError::UpdateMode;
    let rows: Vec<(Vec<&str>, UsageError)> = vec![
        (
            vec!["new", "Road", "--track", "x"],
            UsageError::NotAnArtist("x".into()),
        ),
        (
            vec!["track", MINE, "https://tidal.com/browse/track/1"],
            UsageError::NotAnArtist("https://tidal.com/browse/track/1".into()),
        ),
        (
            vec!["track", MINE, "https://tidal.com/browse/mix/0123"],
            UsageError::NotAnArtist("https://tidal.com/browse/mix/0123".into()),
        ),
        (
            vec!["track", MINE, "https://example.com/artist/5003258"],
            UsageError::NotAnArtist("https://example.com/artist/5003258".into()),
        ),
        (
            vec!["update", MINE, "x", "--all"],
            UsageError::NotAnArtist("x".into()),
        ),
        (
            vec!["track", "5003258", "x"],
            UsageError::NotAPlaylist("5003258".into()),
        ),
        (
            vec!["track", MINE, "5003258", "--remove", "9320271"],
            UsageError::ArtistsWithRemove,
        ),
        (
            vec!["track", MINE, "5003258", "--stop"],
            UsageError::ArtistsWithStop,
        ),
        (
            vec!["track", MINE, "--remove", "5003258", "--stop"],
            UsageError::RemoveWithStop,
        ),
        (vec!["track", MINE, "--remove"], UsageError::RemoveNoArtist),
        (
            vec!["track", MINE, "5003258", "--json"],
            UsageError::JsonWithChange,
        ),
        (
            vec!["track", MINE, "--remove", "5003258", "--json"],
            UsageError::JsonWithChange,
        ),
        (
            vec!["track", MINE, "--stop", "--json"],
            UsageError::JsonWithChange,
        ),
        (vec!["track", MINE, "--yes"], UsageError::YesWithoutStop),
        (
            vec!["track", MINE, "5003258", "--yes"],
            UsageError::YesWithoutStop,
        ),
        (vec!["update", MINE], mode.clone()),
        (vec!["update", MINE, "5003258"], mode.clone()),
        (vec!["update", MINE, "--from-start"], mode.clone()),
        (vec!["update", MINE, "--all", "--skip"], mode.clone()),
        (vec!["update", MINE, "--all", "--list"], mode.clone()),
        (vec!["update", MINE, "--skip", "--list"], mode.clone()),
        (
            vec!["update", MINE, "--all", "--json"],
            UsageError::JsonNeedsList,
        ),
        (
            vec!["update", MINE, "--skip", "--json"],
            UsageError::JsonNeedsList,
        ),
    ];
    for (parts, want) in rows {
        assert_eq!(args(&parts), Err(want), "{parts:?}");
    }
    assert_eq!(
        UsageError::UpdateMode.to_string(),
        "Give --all to add the new tracks, --skip to skip them or --list to list them"
    );
    assert_eq!(
        UsageError::NotAnArtist("x".into()).to_string(),
        "Not an artist: x"
    );
}

/// AC2: the pages first, then one `CreatePlaylist` with the block at
/// `never`; refusals send nothing.
#[test]
fn ac2_new_tracking() {
    let at_never = |user: &str| block(user, &[(A, NINJA, None), (B, NICO, None)]);
    let many: Vec<u64> = (1..=51).collect();
    let rows: Vec<(&str, Plan, Vec<LibraryRequest>, u8, String, String)> = vec![
        (
            "two artists and a description",
            new_plan("Road", "Words", false, &[A, B]),
            vec![
                page_artist(A),
                page_artist(B),
                LibraryRequest::CreatePlaylist {
                    title: "Road".into(),
                    description: at_never("Words"),
                },
            ],
            0,
            format!("{NEW}\n"),
            String::new(),
        ),
        (
            "no description",
            new_plan("Road", "", false, &[B]),
            vec![
                page_artist(B),
                LibraryRequest::CreatePlaylist {
                    title: "Road".into(),
                    description: block("", &[(B, NICO, None)]),
                },
            ],
            0,
            format!("{NEW}\n"),
            String::new(),
        ),
        (
            "public",
            new_plan("Road", "", true, &[B]),
            vec![
                page_artist(B),
                LibraryRequest::CreatePlaylist {
                    title: "Road".into(),
                    description: block("", &[(B, NICO, None)]),
                },
                LibraryRequest::SetPlaylistPublic {
                    uuid: NEW.into(),
                    public: true,
                },
            ],
            0,
            format!("{NEW}\n"),
            String::new(),
        ),
        (
            "an artist that cannot be read",
            new_plan("Road", "", false, &[A, 123]),
            vec![page_artist(A), page_artist(123)],
            1,
            String::new(),
            "Artist 123 was not found\n".into(),
        ),
        (
            "51 artists",
            new_plan("Road", "", false, &many),
            vec![],
            1,
            String::new(),
            "Too many artists to track in Road (at most 50)\n".into(),
        ),
        (
            "a description over 4000 characters",
            new_plan("Road", &"x".repeat(4000), false, &[A]),
            vec![],
            1,
            String::new(),
            "The description of Road would be too long\n".into(),
        ),
    ];
    for (what, plan, sent, code, out, err) in rows {
        let mut player = with_description("");
        let got = run_plan(&mut player, &plan, None, false);
        assert_eq!(player.sent, sent, "{what}");
        assert_eq!(got, (code, out, err), "{what}");
    }
}

/// AC3: the state, as lines and as JSON; a playlist not tracking exits 1.
#[test]
fn ac3_state() {
    let lines = format!("{A}\t2026-12-08\t{NINJA}\n{B}\tnever\t{NICO}\n");
    let json = serde_json::json!({"artists": [
        {"id": A, "name": NINJA, "since": "2026-12-08"},
        {"id": B, "name": NICO, "since": null},
    ]});
    let broken = format!("Words\n\n{}\nartist: nope", notice());
    let old_form = format!(
        "Words\n\n{}\nsince: 2026-12-01\nartist: {A} {NINJA}",
        notice()
    );
    let rows: Vec<(&str, String, bool, bool, u8, &str, &str)> = vec![
        ("lines", base(), true, false, 0, &lines, ""),
        ("json", base(), true, true, 0, "", ""),
        ("no block", "Words".into(), true, false, 1, "", NO_BLOCK),
        (
            "empty description",
            String::new(),
            true,
            false,
            1,
            "",
            NO_BLOCK,
        ),
        ("a broken block", broken, true, false, 1, "", NO_BLOCK),
        ("0032's form", old_form, true, true, 1, "", NO_BLOCK),
        (
            "followed",
            base(),
            false,
            false,
            1,
            "",
            "Mine is not your playlist\n",
        ),
    ];
    for (what, description, own, as_json, code, out, err) in rows {
        let mine = tidal_player_core::library::PlaylistSummary {
            description: Some(description),
            ..summary(MINE, "Mine", own)
        };
        let mut player = Player::default().with(mine, &[]);
        let plan = track_plan(TrackChange::State { json: as_json });
        let got = run_plan(&mut player, &plan, None, false);
        assert_eq!(player.sent, vec![page_playlist()], "{what}");
        if what == "json" {
            assert_eq!(got.0, 0);
            let value: serde_json::Value = serde_json::from_str(&got.1).expect("JSON");
            assert_eq!(value, json);
            assert_eq!(got.2, "");
        } else {
            assert_eq!(got, (code, out.to_owned(), err.to_owned()), "{what}");
        }
    }
    // Tabs and line breaks of a name are spaces in the lines.
    let mut player = with_description("");
    let mine = tidal_player_core::library::PlaylistSummary {
        description: Some(format!("{}\nartist: {A} never Tab\tName", notice())),
        ..summary(MINE, "Mine", true)
    };
    player = player.with(mine, &[]);
    let plan = track_plan(TrackChange::State { json: false });
    let (_, out, _) = run_plan(&mut player, &plan, None, false);
    assert_eq!(out, format!("{A}\tnever\tTab Name\n"));
}

/// AC4: adding artists: one `EditPlaylist` with the description only.
#[test]
fn ac4_add_artists() {
    let fifty: Vec<(u64, String, Option<&str>)> = (1000..1050)
        .map(|i| (i, format!("Artist {i}"), None))
        .collect();
    let fifty_block = {
        let artists = fifty.iter().map(|(i, n, s)| tracked(*i, n, *s)).collect();
        tracking::render("", &Tracking { artists }).unwrap()
    };
    let old_form = format!("Words\n\n{}\nsince: 2026-12-01\nartist: {C} Old", notice());
    let broken = format!("Words\n\n{}\nartist: nope", notice());
    let rows: Vec<(&str, String, Vec<u64>, Vec<LibraryRequest>, &str)> = vec![
        (
            "not tracking",
            "Words".into(),
            vec![A, B],
            vec![
                page_playlist(),
                page_artist(A),
                page_artist(B),
                set_description(block("Words", &[(A, NINJA, None), (B, NICO, None)])),
            ],
            "",
        ),
        (
            "tracking: appended at never, the others keep theirs",
            block("Words", &[(A, NINJA, Some("2026-12-08"))]),
            vec![B],
            vec![
                page_playlist(),
                page_artist(B),
                set_description(block(
                    "Words",
                    &[(A, NINJA, Some("2026-12-08")), (B, NICO, None)],
                )),
            ],
            "",
        ),
        (
            "one already tracked",
            block("Words", &[(A, NINJA, Some("2026-12-08"))]),
            vec![A, B],
            vec![
                page_playlist(),
                page_artist(B),
                set_description(block(
                    "Words",
                    &[(A, NINJA, Some("2026-12-08")), (B, NICO, None)],
                )),
            ],
            "Mine already tracks TryHardNinja\n",
        ),
        (
            "all already tracked",
            base(),
            vec![A, B],
            vec![page_playlist()],
            "Mine already tracks TryHardNinja\nMine already tracks Nico Collins\n",
        ),
        (
            "a broken block is replaced",
            broken,
            vec![A],
            vec![
                page_playlist(),
                page_artist(A),
                set_description(block("Words", &[(A, NINJA, None)])),
            ],
            "",
        ),
        (
            "0032's form is replaced, its artists dropped",
            old_form,
            vec![A],
            vec![
                page_playlist(),
                page_artist(A),
                set_description(block("Words", &[(A, NINJA, None)])),
            ],
            "",
        ),
        (
            "an artist that cannot be read",
            "Words".into(),
            vec![A, 123],
            vec![page_playlist(), page_artist(A), page_artist(123)],
            "Artist 123 was not found\n",
        ),
        (
            "a description that would pass 4000 characters",
            "x".repeat(3950),
            vec![A],
            vec![page_playlist(), page_artist(A)],
            "The description of Mine would be too long\n",
        ),
        (
            "past 50 artists",
            fifty_block,
            vec![A],
            vec![page_playlist()],
            "Too many artists to track in Mine (at most 50)\n",
        ),
    ];
    for (what, description, artists, sent, err) in rows {
        let mut player = with_description(&description);
        let plan = track_plan(TrackChange::Add(artists));
        let (code, out, got) = run_plan(&mut player, &plan, None, false);
        assert_eq!(player.sent, sent, "{what}");
        let refused = ["Too many", "Artist", "The description"]
            .iter()
            .any(|start| err.starts_with(start));
        assert_eq!((code, out.as_str()), (u8::from(refused), ""), "{what}");
        assert_eq!(got, err, "{what}");
    }
}

/// AC5: removing and stopping.
#[test]
fn ac5_remove_and_stop() {
    let three = block(
        "Words",
        &[
            (A, NINJA, Some("2026-12-08")),
            (B, NICO, None),
            (C, "Third", Some("2026-11-01")),
        ],
    );
    let one = block("Words", &[(A, NINJA, Some("2026-12-08"))]);
    let question = "Stop tracking artists in Mine? Its update dates are forgotten. (y/n) ";
    // (what, description, change, terminal input, sent, code, stderr)
    let rows: Vec<(
        &str,
        String,
        TrackChange,
        Option<&str>,
        Vec<LibraryRequest>,
        u8,
        String,
    )> = vec![
        (
            "remove keeps order and since",
            three.clone(),
            TrackChange::Remove(vec![B]),
            None,
            vec![
                page_playlist(),
                set_description(block(
                    "Words",
                    &[
                        (A, NINJA, Some("2026-12-08")),
                        (C, "Third", Some("2026-11-01")),
                    ],
                )),
            ],
            0,
            String::new(),
        ),
        (
            "an ID not tracked is noted",
            three.clone(),
            TrackChange::Remove(vec![123, B, C]),
            None,
            vec![page_playlist(), set_description(one.clone())],
            0,
            "Mine does not track artist 123\n".into(),
        ),
        (
            "only IDs not tracked writes nothing",
            three.clone(),
            TrackChange::Remove(vec![123]),
            None,
            vec![page_playlist()],
            0,
            "Mine does not track artist 123\n".into(),
        ),
        (
            "removing all asks, y",
            base(),
            TrackChange::Remove(vec![A, B]),
            Some("y\n"),
            vec![page_playlist(), set_description("Words".into())],
            0,
            question.into(),
        ),
        (
            "removing all asks, n",
            base(),
            TrackChange::Remove(vec![A, B]),
            Some("n\n"),
            vec![page_playlist()],
            0,
            question.into(),
        ),
        (
            "removing all without a terminal",
            base(),
            TrackChange::Remove(vec![A, B]),
            None,
            vec![page_playlist()],
            1,
            "Use --stop --yes to stop tracking without a terminal\n".into(),
        ),
        (
            "remove on a playlist not tracking",
            "Words".into(),
            TrackChange::Remove(vec![A]),
            None,
            vec![page_playlist()],
            1,
            NO_BLOCK.into(),
        ),
        (
            "stop with --yes",
            base(),
            TrackChange::Stop { yes: true },
            None,
            vec![page_playlist(), set_description("Words".into())],
            0,
            String::new(),
        ),
        (
            "stop, y",
            base(),
            TrackChange::Stop { yes: false },
            Some("y\n"),
            vec![page_playlist(), set_description("Words".into())],
            0,
            question.into(),
        ),
        (
            "stop, anything else",
            base(),
            TrackChange::Stop { yes: false },
            Some("yes please\n"),
            vec![page_playlist()],
            0,
            question.into(),
        ),
        (
            "stop with no terminal and no --yes sends nothing at all",
            base(),
            TrackChange::Stop { yes: false },
            None,
            vec![],
            2,
            "Use --yes to stop tracking without a terminal\n".into(),
        ),
        (
            "stop on a playlist not tracking",
            "Words".into(),
            TrackChange::Stop { yes: true },
            None,
            vec![page_playlist()],
            0,
            NO_BLOCK.into(),
        ),
    ];
    for (what, description, change, typed, sent, code, err) in rows {
        let mut player = with_description(&description);
        let got = run_plan(&mut player, &track_plan(change), typed, false);
        assert_eq!(player.sent, sent, "{what}");
        assert_eq!(got, (code, String::new(), err), "{what}");
    }
}

/// Two candidates: the first by two artists, with a version and an album.
fn two() -> Vec<Candidate> {
    let mut first = candidate(
        512345678,
        "Fight Song",
        "2026-11-28",
        &[(A, NINJA), (B, NICO)],
    );
    first.track.version = Some("Remix".into());
    first.track.album = Some(AlbumRef {
        id: 1,
        title: "Fights".into(),
        cover: None,
    });
    first.track.isrc = Some("QZ1".into());
    let second = candidate(498765432, "Night\tShift", "2026-11-14", &[(A, NINJA)]);
    vec![first, second]
}

fn ready(description: &str, updates: Result<Updates, String>) -> Player {
    let mut player = with_description(description);
    player.updates = Some(updates);
    player
}

fn run_update(player: &mut Player, plan: Plan) -> (u8, String, String) {
    run_plan(player, &plan, None, false)
}

/// AC6: `update --list` and the request.
#[test]
fn ac6_list() {
    let both = [(A, NINJA, Some("2026-12-08")), (B, NICO, None)];
    let lines = "2026-11-28\t512345678\tTryHardNinja, Nico Collins\tFight Song (Remix)\n\
                 2026-11-14\t498765432\tTryHardNinja\tNight Shift\n";
    let json = serde_json::json!([
        {"id": 512345678, "title": "Fight Song", "version": "Remix",
         "artists": [{"id": A, "name": NINJA}, {"id": B, "name": NICO}],
         "album": "Fights", "released": "2026-11-28", "isrc": "QZ1"},
        {"id": 498765432, "title": "Night\tShift", "version": null,
         "artists": [{"id": A, "name": NINJA}],
         "album": null, "released": "2026-11-14", "isrc": null},
    ]);
    let all_range = |mut u: Updates| {
        u.range_start = None;
        Ok(u)
    };
    let summary_since = "2 new tracks for Mine since 2026-12-08\n";
    // (what, artists, from_start, json, answer, request artists, code, out, err)
    let rows: Vec<(
        &str,
        Vec<u64>,
        bool,
        bool,
        Result<Updates, String>,
        Vec<(u64, &str, Option<&str>)>,
        u8,
        String,
        String,
    )> = vec![
        (
            "all artists, lines",
            vec![],
            false,
            false,
            answer(two(), vec![]),
            both.to_vec(),
            0,
            lines.into(),
            summary_since.into(),
        ),
        (
            "one artist",
            vec![B],
            false,
            false,
            answer(two(), vec![]),
            vec![(B, NICO, None)],
            0,
            lines.into(),
            summary_since.into(),
        ),
        (
            "given artists in the block's order",
            vec![B, A],
            false,
            false,
            answer(two(), vec![]),
            both.to_vec(),
            0,
            lines.into(),
            summary_since.into(),
        ),
        (
            "from the start",
            vec![],
            true,
            false,
            answer(two(), vec![]),
            vec![(A, NINJA, None), (B, NICO, None)],
            0,
            lines.into(),
            summary_since.into(),
        ),
        (
            "given artists from the start",
            vec![A],
            true,
            false,
            answer(two(), vec![]),
            vec![(A, NINJA, None)],
            0,
            lines.into(),
            summary_since.into(),
        ),
        (
            "json",
            vec![],
            false,
            true,
            answer(two(), vec![]),
            both.to_vec(),
            0,
            format!("{json}\n"),
            summary_since.into(),
        ),
        (
            "all releases",
            vec![],
            false,
            false,
            all_range(answer(two(), vec![]).unwrap()),
            both.to_vec(),
            0,
            lines.into(),
            "2 new tracks for Mine in all releases\n".into(),
        ),
        (
            "one track",
            vec![],
            false,
            false,
            answer(vec![plain(1)], vec![]),
            both.to_vec(),
            0,
            "2026-11-01\t1\tTryHardNinja\tT1\n".into(),
            "1 new track for Mine since 2026-12-08\n".into(),
        ),
        (
            "none",
            vec![],
            false,
            false,
            answer(vec![], vec![]),
            both.to_vec(),
            0,
            String::new(),
            "No new tracks for Mine since 2026-12-08\n".into(),
        ),
        (
            "none, json",
            vec![],
            false,
            true,
            answer(vec![], vec![]),
            both.to_vec(),
            0,
            "[]\n".into(),
            "No new tracks for Mine since 2026-12-08\n".into(),
        ),
    ];
    for (what, artists, from_start, as_json, reply, want, code, out, err) in rows {
        let mut player = ready(&base(), reply);
        let plan = update_plan(&artists, UpdateMode::List { json: as_json }, from_start);
        let got = run_update(&mut player, plan);
        assert_eq!(player.sent, vec![page_playlist(), ask(&want)], "{what}");
        assert!(player.writes_sent().is_empty(), "{what}");
        if as_json && !out.is_empty() && out != "[]\n" {
            let value: serde_json::Value = serde_json::from_str(&got.1).expect("JSON");
            assert_eq!(value, json, "{what}");
            assert_eq!((got.0, got.2), (code, err), "{what}");
        } else {
            assert_eq!(got, (code, out, err), "{what}");
        }
    }

    // Refused before any update is sent.
    let rows: Vec<(&str, String, bool, Vec<u64>, &str)> = vec![
        (
            "not tracked",
            base(),
            true,
            vec![123],
            "Mine does not track artist 123\n",
        ),
        (
            "a tracked one and one not",
            base(),
            true,
            vec![A, 123],
            "Mine does not track artist 123\n",
        ),
        ("not tracking", "Words".into(), true, vec![], NO_BLOCK),
        (
            "followed",
            base(),
            false,
            vec![],
            "Mine is not your playlist\n",
        ),
    ];
    for (what, description, own, artists, err) in rows {
        let mine = tidal_player_core::library::PlaylistSummary {
            description: Some(description),
            ..summary(MINE, "Mine", own)
        };
        let mut player = Player::default().with(mine, &[]);
        player.updates = Some(answer(two(), vec![]));
        let plan = update_plan(&artists, UpdateMode::List { json: false }, false);
        let got = run_update(&mut player, plan);
        assert_eq!(player.sent, vec![page_playlist()], "{what}");
        assert_eq!(got, (1, String::new(), err.to_owned()), "{what}");
    }
}

/// What `--all` and `--skip` write: the block after `advanced`.
fn moved(user: &str, artists: &[(u64, &str, Option<&str>)]) -> LibraryRequest {
    set_description(block(user, artists))
}

const TODAY: Option<&str> = Some("2026-12-16");

/// Both artists at `since`.
fn both(since: Option<&str>) -> Vec<(u64, &str, Option<&str>)> {
    vec![(A, NINJA, since), (B, NICO, since)]
}

/// AC7: `update --all`.
#[test]
fn ac7_update_all() {
    let before = [(A, NINJA, Some("2026-12-08")), (B, NICO, None)];
    let many: Vec<Candidate> = (1..=250).map(plain).collect();
    // (what, candidates, artists, edited meanwhile, fail_write,
    //  sent after the update, code, stdout, stderr)
    let rows: Vec<(
        &str,
        Vec<Candidate>,
        Vec<u64>,
        Option<String>,
        Option<(usize, String)>,
        Vec<LibraryRequest>,
        u8,
        &str,
        &str,
    )> = vec![
        (
            "batches of 100, then the block through advanced",
            many,
            vec![],
            None,
            None,
            [
                adds(MINE, &[1..101, 101..201, 201..251]),
                vec![page_playlist(), moved("Words", &both(TODAY))],
            ]
            .concat(),
            0,
            "Added 250 tracks to Mine\n",
            "",
        ),
        (
            "one track",
            vec![plain(7)],
            vec![],
            None,
            None,
            [
                adds(MINE, &[7..8]),
                vec![page_playlist(), moved("Words", &both(TODAY))],
            ]
            .concat(),
            0,
            "Added 1 track to Mine\n",
            "",
        ),
        (
            "an artist not chosen keeps its date",
            vec![plain(7)],
            vec![B],
            None,
            None,
            [
                adds(MINE, &[7..8]),
                vec![
                    page_playlist(),
                    moved("Words", &[(A, NINJA, Some("2026-12-08")), (B, NICO, TODAY)]),
                ],
            ]
            .concat(),
            0,
            "Added 1 track to Mine\n",
            "",
        ),
        (
            "edited meanwhile: one added, one removed, the text changed",
            vec![plain(7)],
            vec![],
            Some(block(
                "New words",
                &[(A, NINJA, Some("2026-12-08")), (C, "Third", None)],
            )),
            None,
            [
                adds(MINE, &[7..8]),
                vec![
                    page_playlist(),
                    moved("New words", &[(A, NINJA, TODAY), (C, "Third", None)]),
                ],
            ]
            .concat(),
            0,
            "Added 1 track to Mine\n",
            "",
        ),
        (
            "none: nothing written",
            vec![],
            vec![],
            None,
            None,
            vec![],
            0,
            "",
            "No new tracks for Mine since 2026-12-08\n",
        ),
        (
            "the block gone by the second read",
            vec![plain(7), plain(8)],
            vec![],
            Some("Words".into()),
            None,
            [adds(MINE, &[7..9]), vec![page_playlist()]].concat(),
            0,
            "",
            "Added 2 tracks to Mine; it no longer tracks artists\n",
        ),
        (
            "an add that fails",
            vec![plain(7)],
            vec![],
            None,
            Some((0, "boom".into())),
            adds(MINE, &[7..8]),
            1,
            "",
            "Added 0 of 1 tracks to Mine: boom\n",
        ),
        (
            "the EditPlaylist failing",
            vec![plain(7)],
            vec![],
            None,
            Some((1, "no".into())),
            [
                adds(MINE, &[7..8]),
                vec![page_playlist(), moved("Words", &both(TODAY))],
            ]
            .concat(),
            1,
            "",
            "Added 1 track to Mine, but its update date was not saved\n",
        ),
    ];
    for (what, candidates, artists, edited, fail, after, code, out, err) in rows {
        let mut player = ready(&base(), answer(candidates, vec![]));
        player.fail_write = fail;
        player.edited_meanwhile = edited.map(|d| (MINE.to_owned(), Some(d)));
        let got = run_update(&mut player, update_plan(&artists, UpdateMode::All, false));
        let asked: Vec<(u64, &str, Option<&str>)> = if artists == [B] {
            vec![(B, NICO, None)]
        } else {
            before.to_vec()
        };
        let mut sent = vec![page_playlist(), ask(&asked)];
        sent.extend(after);
        assert_eq!(player.sent, sent, "{what}");
        assert_eq!(got, (code, out.to_owned(), err.to_owned()), "{what}");
    }
}

/// AC8: `update --skip`.
#[test]
fn ac8_update_skip() {
    let ask_both = ask(&[(A, NINJA, Some("2026-12-08")), (B, NICO, None)]);
    // (what, candidates, edited meanwhile, fail_write, sent after, code,
    //  stdout, stderr)
    let rows: Vec<(
        &str,
        Vec<Candidate>,
        Option<String>,
        Option<(usize, String)>,
        Vec<LibraryRequest>,
        u8,
        &str,
        &str,
    )> = vec![
        (
            "moves the dates, adds nothing",
            (1..=7).map(plain).collect(),
            None,
            None,
            vec![page_playlist(), moved("Words", &both(TODAY))],
            0,
            "Skipped 7 tracks for Mine\n",
            "",
        ),
        (
            "one track",
            vec![plain(1)],
            None,
            None,
            vec![page_playlist(), moved("Words", &both(TODAY))],
            0,
            "Skipped 1 track for Mine\n",
            "",
        ),
        (
            "none: nothing written",
            vec![],
            None,
            None,
            vec![],
            0,
            "",
            "No new tracks for Mine since 2026-12-08\n",
        ),
        (
            "the block gone",
            vec![plain(1), plain(2)],
            Some("Words".into()),
            None,
            vec![page_playlist()],
            0,
            "",
            "Skipped 2 tracks for Mine; it no longer tracks artists\n",
        ),
        (
            "the EditPlaylist failing",
            vec![plain(1)],
            None,
            Some((0, "no".into())),
            vec![page_playlist(), moved("Words", &both(TODAY))],
            1,
            "",
            "The update date of Mine was not saved\n",
        ),
    ];
    for (what, candidates, edited, fail, after, code, out, err) in rows {
        let mut player = ready(&base(), answer(candidates, vec![]));
        player.fail_write = fail;
        player.edited_meanwhile = edited.map(|d| (MINE.to_owned(), Some(d)));
        let got = run_update(&mut player, update_plan(&[], UpdateMode::Skip, false));
        let mut sent = vec![page_playlist(), ask_both.clone()];
        sent.extend(after);
        assert_eq!(player.sent, sent, "{what}");
        assert!(
            !player
                .sent
                .iter()
                .any(|r| matches!(r, LibraryRequest::AddToPlaylist { .. })),
            "{what}"
        );
        assert_eq!(got, (code, out.to_owned(), err.to_owned()), "{what}");
    }
}

/// AC9: one artist failing does not stop the others.
#[test]
fn ac9_failed_artists() {
    let nico = vec![artist(B, NICO)];
    let kept = "Could not load Nico Collins; their update dates were kept\n";
    let ask_both = ask(&[(A, NINJA, Some("2026-12-08")), (B, NICO, None)]);
    let moved_a = moved("Words", &[(A, NINJA, TODAY), (B, NICO, None)]);
    // (what, mode, answer, sent after the update, code, stdout, stderr)
    let rows: Vec<(
        &str,
        UpdateMode,
        Result<Updates, String>,
        Vec<LibraryRequest>,
        u8,
        &str,
        &str,
    )> = vec![
        (
            "--all adds the others' tracks and moves their dates",
            UpdateMode::All,
            answer(vec![plain(1), plain(2)], nico.clone()),
            [adds(MINE, &[1..3]), vec![page_playlist(), moved_a.clone()]].concat(),
            1,
            "Added 2 tracks to Mine\n",
            kept,
        ),
        (
            "--skip moves the others' dates",
            UpdateMode::Skip,
            answer(vec![plain(1)], nico.clone()),
            vec![page_playlist(), moved_a],
            1,
            "Skipped 1 track for Mine\n",
            kept,
        ),
        (
            "--all with none found",
            UpdateMode::All,
            answer(vec![], nico.clone()),
            vec![],
            1,
            "",
            "No new tracks for Mine since 2026-12-08; could not load Nico Collins\n",
        ),
        (
            "--skip with none found",
            UpdateMode::Skip,
            answer(vec![], nico.clone()),
            vec![],
            1,
            "",
            "No new tracks for Mine since 2026-12-08; could not load Nico Collins\n",
        ),
        (
            "--list prints the candidates and the names",
            UpdateMode::List { json: false },
            answer(vec![plain(1)], nico.clone()),
            vec![],
            1,
            "2026-11-01\t1\tTryHardNinja\tT1\n",
            "1 new track for Mine since 2026-12-08\nCould not load Nico Collins\n",
        ),
        (
            "every chosen artist failing is the player's error",
            UpdateMode::All,
            Err("Could not read the artists".into()),
            vec![],
            1,
            "",
            "Could not read the artists\n",
        ),
    ];
    for (what, mode, reply, after, code, out, err) in rows {
        let mut player = ready(&base(), reply);
        let got = run_update(&mut player, update_plan(&[], mode, false));
        let mut sent = vec![page_playlist(), ask_both.clone()];
        sent.extend(after);
        assert_eq!(player.sent, sent, "{what}");
        assert_eq!(got, (code, out.to_owned(), err.to_owned()), "{what}");
    }
    // Two failed artists are listed with a comma.
    let both = vec![artist(A, NINJA), artist(B, NICO)];
    let mut player = ready(&base(), answer(vec![], both));
    let (_, _, err) = run_update(&mut player, update_plan(&[], UpdateMode::All, false));
    assert_eq!(
        err,
        "No new tracks for Mine since 2026-12-08; could not load TryHardNinja, Nico Collins\n"
    );
}

const IDLE: Duration = Duration::from_millis(1000);
const REPLY: Duration = Duration::from_millis(300);

fn within(got: Option<Duration>, low: Duration, high: Duration) -> bool {
    got.is_some_and(|t| t >= low && t <= high)
}

fn show(text: &str) -> String {
    format!("\r{text}\x1b[K")
}

const CLEAR: &str = "\r\x1b[K";

/// AC10: how long the update waits, and what it shows meanwhile.
#[test]
fn ac10_wait_and_progress() {
    assert_eq!(UPDATE_IDLE, Duration::from_secs(120));
    let timing = Timing {
        reply: REPLY,
        idle: IDLE,
    };
    let list = update_plan(&[], UpdateMode::List { json: false }, false);
    let ms = Duration::from_millis;
    let near_idle = |t: Option<Duration>| within(t, ms(900), IDLE);
    let near_left = |t: Option<Duration>| within(t, ms(1), ms(500));

    // The header waits `reply`, the update `idle`.
    let mut player = ready(&base(), answer(vec![], vec![]));
    run_timed(&mut player, &list, None, false, timing);
    assert!(
        within(player.timeouts[0], ms(1), REPLY),
        "{:?}",
        player.timeouts
    );
    assert!(near_idle(player.timeouts[1]), "{:?}", player.timeouts);

    // A report with the update's id gives it `idle` again.
    let mut player = ready(&base(), answer(vec![], vec![]));
    player.progress = vec![(ms(600), None, 1, 10)];
    run_timed(&mut player, &list, None, false, timing);
    assert!(near_idle(player.timeouts[1]), "{:?}", player.timeouts);
    assert!(near_idle(player.timeouts[2]), "{:?}", player.timeouts);

    // A report with another id does not.
    let mut player = ready(&base(), answer(vec![], vec![]));
    player.progress = vec![(ms(600), Some(999), 1, 10)];
    run_timed(&mut player, &list, None, false, timing);
    assert!(near_idle(player.timeouts[1]), "{:?}", player.timeouts);
    assert!(near_left(player.timeouts[2]), "{:?}", player.timeouts);

    // What follows the update waits `reply` again.
    let mut player = ready(&base(), answer(vec![plain(1)], vec![]));
    run_timed(
        &mut player,
        &update_plan(&[], UpdateMode::All, false),
        None,
        false,
        timing,
    );
    assert!(
        within(*player.timeouts.last().unwrap(), ms(1), REPLY),
        "{:?}",
        player.timeouts
    );

    // Silence: given up, nothing written.
    let mut player = ready(&base(), answer(vec![plain(1)], vec![]));
    player.silent_update = true;
    let got = run_timed(
        &mut player,
        &update_plan(&[], UpdateMode::All, false),
        None,
        false,
        timing,
    );
    assert_eq!(
        got,
        (1, String::new(), "The player did not answer\n".into())
    );
    assert!(player.writes_sent().is_empty());

    // On a terminal: the first line, each report's line in place, cleared
    // before the outcome; another id's report is not shown.
    let mut player = ready(&base(), answer(vec![], vec![]));
    player.progress = vec![
        (Duration::ZERO, None, 1, 10),
        (Duration::ZERO, Some(999), 5, 6),
        (Duration::ZERO, None, 12, 208),
    ];
    let (code, out, err) = run_timed(&mut player, &list, None, true, timing);
    assert_eq!((code, out.as_str()), (0, ""));
    let want = [
        show("Looking for new tracks for Mine…"),
        show("Looking for new tracks for Mine… 1/10 releases"),
        show("Looking for new tracks for Mine… 12/208 releases"),
        CLEAR.to_owned(),
        "No new tracks for Mine since 2026-12-08\n".to_owned(),
    ]
    .concat();
    assert_eq!(err, want);

    // Cleared before an error too.
    let mut player = ready(&base(), answer(vec![], vec![]));
    player.silent_update = true;
    let (code, _, err) = run_timed(&mut player, &list, None, true, timing);
    let want = [
        show("Looking for new tracks for Mine…"),
        CLEAR.to_owned(),
        "The player did not answer\n".to_owned(),
    ]
    .concat();
    assert_eq!((code, err), (1, want));

    // Without a terminal: the outcome alone.
    let mut player = ready(&base(), answer(vec![], vec![]));
    player.progress = vec![(Duration::ZERO, None, 1, 10)];
    let (_, _, err) = run_timed(&mut player, &list, None, false, timing);
    assert_eq!(err, "No new tracks for Mine since 2026-12-08\n");
}

/// AC11: 0023's `edit`, `fork` and `list --json` on a tracking playlist.
#[test]
fn ac11_tracking_aware() {
    let edit = |text: &str| Plan::Edit {
        uuid: MINE.into(),
        title: None,
        description: Some(text.into()),
        public: None,
    };
    let state = serde_json::json!({"artists": [
        {"id": A, "name": NINJA, "since": "2026-12-08"},
        {"id": B, "name": NICO, "since": null},
    ]});

    // edit --description keeps the block; "" clears the user's text only.
    let rows: Vec<(&str, String, Plan, Vec<LibraryRequest>, u8, &str)> = vec![
        (
            "keeps the block",
            base(),
            edit("New words"),
            vec![
                page_playlist(),
                moved(
                    "New words",
                    &[(A, NINJA, Some("2026-12-08")), (B, NICO, None)],
                ),
            ],
            0,
            "",
        ),
        (
            "an empty text clears the user's text only",
            base(),
            edit(""),
            vec![
                page_playlist(),
                moved("", &[(A, NINJA, Some("2026-12-08")), (B, NICO, None)]),
            ],
            0,
            "",
        ),
        (
            "over 4000 characters",
            base(),
            edit(&"x".repeat(4000)),
            vec![page_playlist()],
            1,
            "The description of Mine would be too long\n",
        ),
        (
            "not tracking: the whole description is replaced",
            "Words".into(),
            edit("New words"),
            vec![page_playlist(), set_description("New words".into())],
            0,
            "",
        ),
        (
            "a broken block: the whole description is replaced",
            format!("Words\n\n{}\nartist: nope", notice()),
            edit("New words"),
            vec![page_playlist(), set_description("New words".into())],
            0,
            "",
        ),
    ];
    for (what, description, plan, sent, code, err) in rows {
        let mut player = with_description(&description);
        let got = run_plan(&mut player, &plan, None, false);
        assert_eq!(player.sent, sent, "{what}");
        assert_eq!(got, (code, String::new(), err.to_owned()), "{what}");
    }

    // fork copies the user's text only.
    let rows = [
        ("tracking", base(), "Words"),
        ("not tracking", "Words".to_owned(), "Words"),
        (
            "a broken block",
            format!("Words\n\n{}\nartist: nope", notice()),
            "Words",
        ),
        (
            "0032's form",
            format!("Words\n\n{}\nsince: 2026-12-01\nartist: 777 Old", notice()),
            "Words",
        ),
    ];
    for (what, description, copied) in rows {
        let mut player = with_description(&description);
        let plan = Plan::Fork {
            uuid: MINE.into(),
            name: None,
        };
        let (code, out, _) = run_plan(&mut player, &plan, None, false);
        assert_eq!((code, out), (0, format!("{NEW}\n")), "{what}");
        assert!(
            player.sent.contains(&LibraryRequest::CreatePlaylist {
                title: "Mine (copy)".into(),
                description: copied.into(),
            }),
            "{what}: {:?}",
            player.sent
        );
    }

    // list --json: the state, or null for no block, a broken one and a
    // followed playlist.
    let mut player = Player::default();
    let rows = [
        (MINE, true, base()),
        (OTHER, true, "Words".to_owned()),
        (
            "44444444-4444-4444-8444-444444444444",
            true,
            format!("W\n\n{}\nartist: x", notice()),
        ),
        ("55555555-5555-4555-8555-555555555555", false, base()),
    ];
    for (uuid, own, description) in &rows {
        let playlist = tidal_player_core::library::PlaylistSummary {
            description: Some(description.clone()),
            ..summary(uuid, "P", *own)
        };
        player = player.with(playlist, &[]);
    }
    let (code, out, _) = run_it(&mut player, &["list", "--json"]);
    assert_eq!(code, 0);
    let got: serde_json::Value = serde_json::from_str(&out).expect("JSON");
    let tracking: Vec<&serde_json::Value> = got
        .as_array()
        .unwrap()
        .iter()
        .map(|p| &p["tracking"])
        .collect();
    let null = serde_json::Value::Null;
    assert_eq!(tracking, vec![&state, &null, &null, &null]);
    assert_eq!(got[0]["description"], serde_json::json!(base()));
    // The tab-separated lines do not change.
    let (_, lines, _) = run_it(&mut player, &["list"]);
    assert!(
        lines.starts_with(&format!("{MINE}\town\t0\tP\n")),
        "{lines}"
    );
}
