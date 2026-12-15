//! Specs 0032 and 0034, fetching an artist-tracking update over HTTP: AC4,
//! its ranges, `429` and progress. No real
//! network: a `wiremock` server answers with lists built from the shapes in
//! `fixtures/tracking/`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Value, json};
use tidal_player_api::auth::{
    AuthConfig, Authenticator, ManualClock, MemoryStore, Session, SessionStore,
};
use tidal_player_api::library::{LibraryClient, PaceConfig, Progress};
use tidal_player_core::ArtistRef;
use tidal_player_core::library::{DEFAULT_HIDDEN_VERSIONS, LibraryRequest, LibraryResponse};
use tidal_player_core::tracking::{Date, Tracked};
use wiremock::matchers::{method, path, path_regex, query_param, query_param_is_missing};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

const ALBUM_ITEM: &str = include_str!("fixtures/tracking/album_list_item.json");
const ALBUM_TRACK: &str = include_str!("fixtures/tracking/album_track.json");
const PLAYLIST_ITEM: &str = include_str!("fixtures/tracking/playlist_item.json");
const ARTIST_404: &str = include_str!("fixtures/library/error_artist_not_found_2001.json");
const PLAYLIST_404: &str = include_str!("fixtures/metadata/error_playlist_not_found_2001.json");
const ALBUM_404: &str = include_str!("fixtures/metadata/error_album_not_found_2001.json");
const SERVER_500: &str = include_str!("fixtures/metadata/error_server_500.json");

const UUID: &str = "00000000-0000-4000-8000-0000000000a1";
const A: u64 = 3001;
const B: u64 = 3002;
/// 2027-01-14 00:00 UTC; the clock below is a day later.
const DAY_BEFORE_TODAY: i64 = 1_799_884_800;

fn t0() -> SystemTime {
    // 2027-01-15 08:00 UTC: "today" for every update below.
    SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000)
}

fn session() -> Session {
    Session {
        access_token: "FAKE-ACCESS".into(),
        refresh_token: "FAKE-REFRESH".into(),
        expires_at: t0() + Duration::from_secs(3600),
        user_id: 1,
        country_code: "FI".into(),
    }
}

fn words() -> Vec<String> {
    DEFAULT_HIDDEN_VERSIONS
        .iter()
        .map(|w| (*w).to_owned())
        .collect()
}

fn date(text: &str) -> Date {
    Date::parse(text).expect("a date")
}

/// `n` days before 2027-01-14.
fn days_before(n: i64) -> String {
    Date::from_unix_secs(DAY_BEFORE_TODAY - n * 86_400).to_string()
}

fn fixture(text: &str) -> Value {
    serde_json::from_str(text).expect("a fixture is JSON")
}

fn artist_json(id: u64) -> Value {
    json!({"id": id, "name": format!("Artist {id}"), "type": "MAIN", "picture": null})
}

/// A release of a list: `date` is its `releaseDate`, `stream` its
/// `streamStartDate` (`None`: as `date`).
fn release(id: u64, date: Option<&str>, stream: Option<&str>) -> Value {
    let mut item = fixture(ALBUM_ITEM);
    item["id"] = json!(id);
    item["title"] = json!(format!("Release {id}"));
    match date {
        Some(d) => {
            item["releaseDate"] = json!(d);
            item["streamStartDate"] = json!(format!("{d}T00:00:00.000+0000"));
        }
        None => {
            item.as_object_mut().unwrap().remove("releaseDate");
        }
    }
    if let Some(s) = stream {
        item["streamStartDate"] = json!(s);
    }
    item
}

fn new_on(id: u64, date: &str) -> Value {
    release(id, Some(date), None)
}

/// A track of an album, by the artists `by`.
fn track(id: u64, isrc: &str, by: &[u64]) -> Value {
    let mut t = fixture(ALBUM_TRACK);
    t["id"] = json!(id);
    t["title"] = json!(format!("Track {id}"));
    t["isrc"] = json!(isrc);
    t["artist"] = artist_json(by[0]);
    t["artists"] = Value::Array(by.iter().map(|a| artist_json(*a)).collect());
    t
}

/// A playlist's entry for a track.
fn playlist_track(id: u64, isrc: &str) -> Value {
    let mut e = fixture(PLAYLIST_ITEM);
    e["item"]["id"] = json!(id);
    e["item"]["title"] = json!(format!("Playlist Track {id}"));
    e["item"]["isrc"] = json!(isrc);
    e
}

/// `n` releases newest first, one day apart from 2027-01-14, ids from `base`.
fn dated(base: u64, n: u64) -> Vec<Value> {
    (0..n)
        .map(|i| new_on(base + i, &days_before(i as i64)))
        .collect()
}

/// `(artist, answered at, delay)` of each list request.
type Trace = Arc<Mutex<Vec<(u64, Instant, Duration)>>>;

/// A paged list: `limit` and `offset` of the request slice `items`; the
/// total is all of them. With a trace it records when each request was
/// answered, and answers `delay` later.
struct Paged {
    items: Vec<Value>,
    delay: Duration,
    trace: Option<(u64, Trace)>,
}

impl Paged {
    fn of(items: Vec<Value>) -> Self {
        Self {
            items,
            delay: Duration::ZERO,
            trace: None,
        }
    }
}

impl Respond for Paged {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let query: HashMap<String, String> = request
            .url
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        let limit: usize = query["limit"].parse().unwrap();
        let offset: usize = query["offset"].parse().unwrap();
        if let Some((artist, trace)) = &self.trace {
            trace
                .lock()
                .unwrap()
                .push((*artist, Instant::now(), self.delay));
        }
        let slice: Vec<Value> = self
            .items
            .iter()
            .skip(offset)
            .take(limit)
            .cloned()
            .collect();
        ResponseTemplate::new(200)
            .set_delay(self.delay)
            .set_body_json(json!({
                "limit": limit,
                "offset": offset,
                "totalNumberOfItems": self.items.len(),
                "items": slice,
            }))
    }
}

fn error(status: u16, body: &str) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_raw(body.to_owned(), "application/json")
}

/// How one request of the world is answered.
enum Answer {
    Items(Vec<Value>),
    Fails(u16, &'static str),
}

/// What Tidal holds for a case.
struct World {
    /// Each artist's three lists (plain, `EPSANDSINGLES`, `COMPILATIONS`).
    artists: Vec<(u64, [Answer; 3])>,
    /// Each album's tracks.
    albums: Vec<(u64, Answer)>,
    /// Every other album answers no tracks.
    other_albums_empty: bool,
    playlist: Answer,
}

impl World {
    fn new(artists: Vec<(u64, [Vec<Value>; 3])>) -> Self {
        Self {
            artists: artists
                .into_iter()
                .map(|(id, [a, b, c])| (id, [Answer::Items(a), Answer::Items(b), Answer::Items(c)]))
                .collect(),
            albums: Vec::new(),
            other_albums_empty: false,
            playlist: Answer::Items(Vec::new()),
        }
    }

    fn tracks(mut self, album: u64, tracks: Vec<Value>) -> Self {
        self.albums.push((album, Answer::Items(tracks)));
        self
    }

    async fn mount(self, server: &MockServer) {
        const FILTERS: [Option<&str>; 3] = [None, Some("EPSANDSINGLES"), Some("COMPILATIONS")];
        for (id, lists) in self.artists {
            for (filter, answer) in FILTERS.into_iter().zip(lists) {
                let mock = Mock::given(method("GET")).and(path(format!("/v1/artists/{id}/albums")));
                let mock = match filter {
                    Some(f) => mock.and(query_param("filter", f)),
                    None => mock.and(query_param_is_missing("filter")),
                };
                match answer {
                    Answer::Items(items) => mock.respond_with(Paged::of(items)),
                    Answer::Fails(status, body) => mock.respond_with(error(status, body)),
                }
                .mount(server)
                .await;
            }
        }
        for (id, answer) in self.albums {
            let mock = Mock::given(method("GET")).and(path(format!("/v1/albums/{id}/tracks")));
            match answer {
                Answer::Items(items) => mock.respond_with(Paged::of(items)),
                Answer::Fails(status, body) => mock.respond_with(error(status, body)),
            }
            .mount(server)
            .await;
        }
        if self.other_albums_empty {
            Mock::given(method("GET"))
                .and(path_regex(r"^/v1/albums/\d+/tracks$"))
                .respond_with(Paged::of(Vec::new()))
                .mount(server)
                .await;
        }
        let mock = Mock::given(method("GET")).and(path(format!("/v1/playlists/{UUID}/items")));
        match self.playlist {
            Answer::Items(items) => mock.respond_with(Paged::of(items)),
            Answer::Fails(status, body) => mock.respond_with(error(status, body)),
        }
        .mount(server)
        .await;
    }
}

async fn client_for(server: &MockServer) -> LibraryClient {
    let store = Arc::new(MemoryStore::default());
    store.save(&session()).unwrap();
    let config = AuthConfig::with_bases(
        format!("{}/oauth2", server.uri()),
        format!("{}/v1", server.uri()),
    );
    let clock = Arc::new(ManualClock::new(t0()));
    let auth = Authenticator::new(config, store, session(), clock).unwrap();
    LibraryClient::new(Arc::new(auth)).with_pacing(fast())
}

/// No pacing worth waiting for: the pacer's own table is its unit test.
fn fast() -> PaceConfig {
    PaceConfig {
        in_flight: 64,
        spacing: Duration::ZERO,
        retry_cap: Duration::from_secs(30),
        backoff: vec![Duration::from_millis(1); 3],
    }
}

/// Every artist at the same `since`.
fn tracked(ids: &[u64], since: Option<Date>) -> Vec<Tracked> {
    refs(ids)
        .into_iter()
        .map(|artist| Tracked { artist, since })
        .collect()
}

fn refs(ids: &[u64]) -> Vec<ArtistRef> {
    ids.iter()
        .map(|id| ArtistRef {
            id: *id,
            name: format!("Artist {id}"),
        })
        .collect()
}

/// Every request the server received, one line each, sorted: the path
/// (without `/v1`), and for the lists and the playlist the filter, offset
/// and limit.
async fn asked(server: &MockServer) -> Vec<String> {
    let mut lines: Vec<String> = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .map(|r| {
            let p = r.url.path().trim_start_matches("/v1").to_owned();
            let q: HashMap<String, String> = r
                .url
                .query_pairs()
                .map(|(k, v)| (k.into_owned(), v.into_owned()))
                .collect();
            let get = |k: &str| q.get(k).cloned().unwrap_or_else(|| "-".into());
            if p.ends_with("/albums") {
                format!(
                    "{p} filter={} offset={} limit={}",
                    get("filter"),
                    get("offset"),
                    get("limit")
                )
            } else if p.ends_with("/items") {
                format!("{p} offset={} limit={}", get("offset"), get("limit"))
            } else {
                p
            }
        })
        .collect();
    lines.sort();
    lines
}

fn list_line(artist: u64, filter: &str, offset: u32) -> String {
    format!("/artists/{artist}/albums filter={filter} offset={offset} limit=50")
}

/// The first page of an artist's three lists.
fn first_pages(artist: u64) -> Vec<String> {
    ["-", "EPSANDSINGLES", "COMPILATIONS"]
        .iter()
        .map(|f| list_line(artist, f, 0))
        .collect()
}

fn tracks_line(album: u64) -> String {
    format!("/albums/{album}/tracks")
}

fn playlist_line(offset: u32) -> String {
    format!("/playlists/{UUID}/items offset={offset} limit=100")
}

/// What a row expects of the answer: the range, the candidates as `(track,
/// release day, isrc)` in order, the failed artists.
struct Want {
    range_start: &'static str,
    candidates: Vec<(u64, String, &'static str)>,
    failed: Vec<u64>,
}

struct Case {
    name: &'static str,
    world: World,
    since: Option<&'static str>,
    first_months: u32,
    artists: Vec<u64>,
    /// `Ok`: the answer; `Err`: the error's message.
    want: Result<Want, &'static str>,
    /// Every request the update makes, or `None` when a failure makes it
    /// depend on timing.
    asked: Option<Vec<String>>,
    /// Requests that must be among `asked` when it is `None`.
    among: Vec<String>,
}

fn ok(
    range_start: &'static str,
    candidates: Vec<(u64, &str, &'static str)>,
    failed: &[u64],
) -> Result<Want, &'static str> {
    Ok(Want {
        range_start,
        candidates: candidates
            .into_iter()
            .map(|(id, day, isrc)| (id, day.to_owned(), isrc))
            .collect(),
        failed: failed.to_vec(),
    })
}

fn cases() -> Vec<Case> {
    let mut cases = Vec::new();

    // Only the new releases' tracks are asked (decision 15, "Releases"): the
    // range starts 2026-10-15 (three months before 2027-01-15); a release on
    // that day is new, one a day earlier is not; one with no `releaseDate`
    // or announced for later is not either.
    let mut world = World::new(vec![(
        A,
        [
            vec![
                new_on(9101, "2027-01-10"),
                new_on(9102, "2026-10-15"),
                new_on(9103, "2026-10-14"),
            ],
            vec![
                new_on(9111, "2026-12-20"),
                release(9112, None, None),
                release(
                    9113,
                    Some("2026-12-01"),
                    Some("2027-02-01T00:00:00.000+0000"),
                ),
                new_on(9114, "2026-06-01"),
            ],
            vec![new_on(9121, "2026-11-05"), new_on(9122, "2026-11-01")],
        ],
    )])
    .tracks(
        9101,
        vec![
            track(91011, "ISRC91011", &[A]),
            track(91012, "ISRC91012", &[A]),
        ],
    )
    .tracks(9102, vec![track(91021, "ISRC91021", &[A])])
    .tracks(9111, vec![track(91111, "ISRC91111", &[A, B])])
    // A compilation the artist appears on: only the track with the artist.
    .tracks(
        9121,
        vec![
            track(91211, "ISRC91211", &[B, A]),
            track(91212, "ISRC91212", &[B]),
        ],
    )
    .tracks(9122, vec![track(91221, "ISRC91221", &[B])]);
    world.playlist = Answer::Items(Vec::new());
    cases.push(Case {
        name: "only new releases' tracks are asked",
        world,
        since: None,
        first_months: 3,
        artists: vec![A],
        want: ok(
            "2026-10-15",
            vec![
                (91011, "2027-01-10", "ISRC91011"),
                (91012, "2027-01-10", "ISRC91012"),
                (91111, "2026-12-20", "ISRC91111"),
                (91211, "2026-11-05", "ISRC91211"),
                (91021, "2026-10-15", "ISRC91021"),
            ],
            &[],
        ),
        asked: Some(
            [
                first_pages(A),
                [9101, 9102, 9111, 9121, 9122].map(tracks_line).to_vec(),
                vec![playlist_line(0)],
            ]
            .concat(),
        ),
        among: vec![],
    });

    // The range: `since` is its first day, as written.
    for (name, since, first_months, range_start, albums) in [
        (
            "since is the range's first day",
            Some("2026-12-31"),
            3,
            "2026-12-31",
            vec![9301, 9302],
        ),
        (
            "never: one month before today",
            None,
            1,
            "2026-12-15",
            vec![9301, 9302, 9303, 9304],
        ),
        (
            "never: twelve months before today",
            None,
            12,
            "2026-01-15",
            vec![9301, 9302, 9303, 9304, 9305, 9306],
        ),
    ] {
        let list = vec![
            new_on(9301, "2027-01-15"),
            new_on(9302, "2026-12-31"),
            new_on(9303, "2026-12-30"),
            new_on(9304, "2026-12-15"),
            new_on(9305, "2026-12-14"),
            new_on(9306, "2026-01-15"),
            new_on(9307, "2026-01-14"),
        ];
        let mut world = World::new(vec![(A, [list, vec![], vec![]])]);
        world.other_albums_empty = true;
        cases.push(Case {
            name,
            world,
            since,
            first_months,
            artists: vec![A],
            want: ok(range_start, vec![], &[]),
            asked: Some(
                [
                    first_pages(A),
                    albums.into_iter().map(tracks_line).collect(),
                    vec![playlist_line(0)],
                ]
                .concat(),
            ),
            among: vec![],
        });
    }

    // The stop rule: a page whose last release is still in the range asks
    // the next; one whose last release is before it does not.
    let mut world = World::new(vec![(A, [vec![], dated(7000, 120), vec![]])]);
    world.other_albums_empty = true;
    cases.push(Case {
        name: "paging goes on while the page ends inside the range, then stops",
        world,
        // 2026-11-20 is 55 days before 2027-01-14: page 1 (0-49) ends
        // inside, page 2 (50-99) ends on 2026-10-07, before.
        since: Some("2026-11-20"),
        first_months: 3,
        artists: vec![A],
        want: ok("2026-11-20", vec![], &[]),
        asked: Some(
            [
                vec![
                    list_line(A, "-", 0),
                    list_line(A, "COMPILATIONS", 0),
                    list_line(A, "EPSANDSINGLES", 0),
                    list_line(A, "EPSANDSINGLES", 50),
                ],
                (7000..=7055).map(tracks_line).collect(),
                vec![playlist_line(0)],
            ]
            .concat(),
        ),
        among: vec![],
    });
    let mut world = World::new(vec![(A, [vec![], dated(7000, 200), vec![]])]);
    world.other_albums_empty = true;
    cases.push(Case {
        name: "a first page that already ends before the range is the last",
        world,
        // 2026-12-20 is 25 days before 2027-01-14: page 1 ends on 2026-11-26.
        since: Some("2026-12-20"),
        first_months: 3,
        artists: vec![A],
        want: ok("2026-12-20", vec![], &[]),
        asked: Some(
            [
                first_pages(A),
                (7000..=7025).map(tracks_line).collect(),
                vec![playlist_line(0)],
            ]
            .concat(),
        ),
        among: vec![],
    });
    let mut world = World::new(vec![(A, [vec![], dated(7000, 50), vec![]])]);
    world.other_albums_empty = true;
    cases.push(Case {
        name: "a full page that is the whole list is the last",
        world,
        since: Some("2026-11-01"),
        first_months: 3,
        artists: vec![A],
        want: ok("2026-11-01", vec![], &[]),
        asked: Some(
            [
                first_pages(A),
                (7000..7050).map(tracks_line).collect(),
                vec![playlist_line(0)],
            ]
            .concat(),
        ),
        among: vec![],
    });

    // A release in several lists and of several artists is fetched once.
    let world = World::new(vec![
        (
            A,
            [
                vec![new_on(9401, "2026-12-01")],
                vec![new_on(9401, "2026-12-01")],
                vec![],
            ],
        ),
        (
            B,
            [
                vec![],
                vec![new_on(9401, "2026-12-01")],
                vec![new_on(9401, "2026-12-01")],
            ],
        ),
    ])
    .tracks(
        9401,
        vec![
            track(94011, "ISRC94011", &[A, B]),
            track(94012, "ISRC94012", &[B]),
        ],
    );
    cases.push(Case {
        name: "a release in several lists is fetched once",
        world,
        since: None,
        first_months: 3,
        artists: vec![A, B],
        want: ok(
            "2026-10-15",
            vec![
                (94011, "2026-12-01", "ISRC94011"),
                (94012, "2026-12-01", "ISRC94012"),
            ],
            &[],
        ),
        asked: Some(
            [
                first_pages(A),
                first_pages(B),
                vec![tracks_line(9401), playlist_line(0)],
            ]
            .concat(),
        ),
        among: vec![],
    });

    // The playlist is loaded whole, and what it holds is dropped by ID or
    // by ISRC: its items' `isrc` is read.
    let mut world = World::new(vec![(
        A,
        [vec![new_on(9501, "2026-12-01")], vec![], vec![]],
    )])
    .tracks(
        9501,
        vec![
            track(5129, "ISRC-IN-PLAYLIST-BY-ID", &[A]),
            track(95012, "ISRCP5000", &[A]),
            track(95013, "NEWISRC95013", &[A]),
        ],
    );
    world.playlist = Answer::Items(
        (0..130)
            .map(|i| playlist_track(5000 + i, &format!("ISRCP{}", 5000 + i)))
            .collect(),
    );
    cases.push(Case {
        name: "the playlist is read whole, its ISRCs too",
        world,
        since: None,
        first_months: 3,
        artists: vec![A],
        want: ok(
            "2026-10-15",
            vec![(95013, "2026-12-01", "NEWISRC95013")],
            &[],
        ),
        asked: Some(
            [
                first_pages(A),
                vec![tracks_line(9501), playlist_line(0), playlist_line(100)],
            ]
            .concat(),
        ),
        among: vec![],
    });

    // An artist whose requests fail is named; the others still answer.
    let failing = |name, answer: Answer, album_fails: bool| {
        let mut world = World::new(vec![
            (A, [vec![new_on(9601, "2026-12-01")], vec![], vec![]]),
            (B, [vec![new_on(9602, "2026-12-02")], vec![], vec![]]),
        ])
        .tracks(9601, vec![track(96011, "ISRC96011", &[A])]);
        if album_fails {
            world.albums.push((9602, answer));
        } else {
            world.artists[1].1[0] = answer;
        }
        Case {
            name,
            world,
            since: None,
            first_months: 3,
            artists: vec![A, B],
            want: ok("2026-10-15", vec![(96011, "2026-12-01", "ISRC96011")], &[B]),
            asked: None,
            among: vec![tracks_line(9601), playlist_line(0)],
        }
    };
    cases.push(failing(
        "an artist's list answering 500 fails the artist",
        Answer::Fails(500, SERVER_500),
        false,
    ));
    cases.push(failing(
        "an artist's list answering 404 fails the artist",
        Answer::Fails(404, ARTIST_404),
        false,
    ));
    cases.push(failing(
        "an artist's list answering 429 fails the artist",
        Answer::Fails(429, "{}"),
        false,
    ));
    cases.push(failing(
        "an album answering 404 fails its artist",
        Answer::Fails(404, ALBUM_404),
        true,
    ));
    cases.push(failing(
        "an album answering 500 fails its artist",
        Answer::Fails(500, SERVER_500),
        true,
    ));

    // Every artist failing fails the request, with the first artist's error.
    let mut world = World::new(vec![
        (A, [vec![], vec![], vec![]]),
        (B, [vec![], vec![], vec![]]),
    ]);
    world.artists[0].1[1] = Answer::Fails(500, SERVER_500);
    world.artists[1].1[2] = Answer::Fails(429, "{}");
    cases.push(Case {
        name: "all artists failing fails the request with the first one's error",
        world,
        since: Some("2026-12-01"),
        first_months: 3,
        artists: vec![B, A],
        want: Err("Tidal answered 429: try again in a moment"),
        asked: None,
        among: vec![playlist_line(0)],
    });

    // A failed playlist load fails the request.
    for (name, status, body, message) in [
        (
            "a playlist answering 404 fails the request",
            404,
            PLAYLIST_404,
            format!("Playlist {UUID} was not found"),
        ),
        (
            "a playlist answering 500 fails the request",
            500,
            SERVER_500,
            "Tidal answered 500".to_owned(),
        ),
    ] {
        let mut world = World::new(vec![(
            A,
            [vec![new_on(9701, "2026-12-01")], vec![], vec![]],
        )])
        .tracks(9701, vec![track(97011, "ISRC97011", &[A])]);
        world.playlist = Answer::Fails(status, body);
        cases.push(Case {
            name,
            world,
            since: None,
            first_months: 3,
            artists: vec![A],
            want: Err(Box::leak(message.into_boxed_str())),
            asked: None,
            among: vec![playlist_line(0)],
        });
    }
    cases
}

/// AC4: what an update asks of Tidal and what it answers.
#[tokio::test]
async fn ac4_fetch_updates() {
    for case in cases() {
        let server = MockServer::start().await;
        case.world.mount(&server).await;
        let client = client_for(&server).await;
        let request = LibraryRequest::ArtistUpdates {
            uuid: UUID.to_owned(),
            artists: tracked(&case.artists, case.since.map(date)),
        };
        let got = client
            .request(request, 100, &words(), case.first_months)
            .await;
        let lines = asked(&server).await;
        match (&case.want, got) {
            (Ok(want), Ok(LibraryResponse::Updates(updates))) => {
                assert_eq!(
                    updates.fetched,
                    date("2027-01-15"),
                    "{}: fetched",
                    case.name
                );
                assert_eq!(
                    updates.range_start,
                    Some(date(want.range_start)),
                    "{}: range",
                    case.name
                );
                let candidates: Vec<(u64, String, String)> = updates
                    .candidates
                    .iter()
                    .map(|c| {
                        (
                            c.track.id.0,
                            c.released.to_string(),
                            c.track.isrc.clone().unwrap_or_default(),
                        )
                    })
                    .collect();
                let expected: Vec<(u64, String, String)> = want
                    .candidates
                    .iter()
                    .map(|(id, day, isrc)| (*id, day.clone(), (*isrc).to_owned()))
                    .collect();
                assert_eq!(candidates, expected, "{}: candidates", case.name);
                let failed: Vec<u64> = updates.failed.iter().map(|a| a.id).collect();
                assert_eq!(failed, want.failed, "{}: failed", case.name);
            }
            (Err(message), Err(error)) => {
                assert_eq!(&error.to_string(), message, "{}: error", case.name);
            }
            (want, got) => panic!("{}: wanted {}, got {got:?}", case.name, want.is_ok()),
        }
        match &case.asked {
            Some(expected) => {
                let mut expected = expected.clone();
                expected.sort();
                assert_eq!(lines, expected, "{}: requests", case.name);
            }
            None => {
                for line in &case.among {
                    assert!(
                        lines.contains(line),
                        "{}: {line} not asked: {lines:?}",
                        case.name
                    );
                }
            }
        }
    }
}

/// AC4: artists are fetched in parallel, at most four at a time.
#[tokio::test]
async fn ac4_artists_in_parallel_at_most_four() {
    let server = MockServer::start().await;
    let trace = Arc::new(Mutex::new(Vec::new()));
    let ids: Vec<u64> = (4001..4010).collect();
    for id in &ids {
        for filter in [None, Some("EPSANDSINGLES"), Some("COMPILATIONS")] {
            let mock = Mock::given(method("GET")).and(path(format!("/v1/artists/{id}/albums")));
            let mock = match filter {
                Some(f) => mock.and(query_param("filter", f)),
                None => mock.and(query_param_is_missing("filter")),
            };
            mock.respond_with(Paged {
                items: Vec::new(),
                delay: Duration::from_millis(150),
                trace: Some((*id, Arc::clone(&trace))),
            })
            .mount(&server)
            .await;
        }
    }
    Mock::given(method("GET"))
        .and(path(format!("/v1/playlists/{UUID}/items")))
        .respond_with(Paged::of(Vec::new()))
        .mount(&server)
        .await;
    let client = client_for(&server).await;
    let request = LibraryRequest::ArtistUpdates {
        uuid: UUID.to_owned(),
        artists: tracked(&ids, None),
    };
    let got = client.request(request, 100, &words(), 3).await.unwrap();
    let LibraryResponse::Updates(updates) = got else {
        panic!("not updates");
    };
    assert!(updates.failed.is_empty() && updates.candidates.is_empty());

    // Each artist is busy from its first request to the end of its last.
    let mut spans: HashMap<u64, (Instant, Instant)> = HashMap::new();
    for (artist, start, delay) in trace.lock().unwrap().iter() {
        let end = *start + *delay;
        let span = spans.entry(*artist).or_insert((*start, end));
        span.0 = span.0.min(*start);
        span.1 = span.1.max(end);
    }
    assert_eq!(spans.len(), ids.len(), "every artist was asked");
    let busiest = spans
        .values()
        .map(|(start, _)| {
            spans
                .values()
                .filter(|(s, e)| s <= start && start < e)
                .count()
        })
        .max()
        .unwrap();
    assert_eq!(
        busiest, 4,
        "at most four artists at a time, and four at once"
    );
}

// --- spec 0034 -----------------------------------------------------------------

fn tracked_at(since: &[(u64, Option<&str>)]) -> Vec<Tracked> {
    since
        .iter()
        .map(|(id, since)| Tracked {
            artist: refs(&[*id]).remove(0),
            since: since.map(date),
        })
        .collect()
}

async fn updates_of(
    client: &LibraryClient,
    artists: Vec<Tracked>,
    cap: Option<u32>,
    progress: Option<Progress>,
) -> tidal_player_core::library::Updates {
    let request = LibraryRequest::ArtistUpdates {
        uuid: UUID.to_owned(),
        artists,
    };
    match client
        .request_with_progress(request, 100, &words(), cap, progress)
        .await
        .expect("an answer")
    {
        LibraryResponse::Updates(updates) => updates,
        other => panic!("not updates: {other:?}"),
    }
}

/// `n` releases of ids from `base`, newest first, a day apart from
/// 2027-01-14.
fn catalogue(base: u64, n: u64) -> Vec<Value> {
    dated(base, n)
}

fn ids_of(base: u64, range: std::ops::RangeInclusive<u64>) -> Vec<String> {
    range.map(|i| tracks_line(base + i)).collect()
}

/// AC4 (0034): each artist over its own range; `None` pages every list to
/// its end and asks every release's tracks; a cap stops as 0032; the range
/// is the earliest start, `None` when one is unbounded; only the asked
/// artists are read.
#[tokio::test]
async fn ac4_fetch_ranges() {
    struct Row {
        name: &'static str,
        artists: Vec<(u64, Option<&'static str>)>,
        cap: Option<u32>,
        range_start: Option<&'static str>,
        asked: Vec<String>,
    }
    let plain = |artist: u64, offsets: &[u32]| -> Vec<String> {
        offsets.iter().map(|o| list_line(artist, "-", *o)).collect()
    };
    let others = |artist: u64| -> Vec<String> {
        ["EPSANDSINGLES", "COMPILATIONS"]
            .iter()
            .map(|f| list_line(artist, f, 0))
            .collect()
    };
    let table = vec![
        Row {
            name: "never without a cap: every page, every release",
            artists: vec![(A, None)],
            cap: None,
            range_start: None,
            asked: [
                plain(A, &[0, 50, 100]),
                others(A),
                ids_of(10_000, 0..=119),
                vec![playlist_line(0)],
            ]
            .concat(),
        },
        Row {
            name: "never with a cap stops as 0032 does",
            artists: vec![(A, None)],
            cap: Some(3),
            range_start: Some("2026-10-15"),
            asked: [
                plain(A, &[0, 50]),
                others(A),
                ids_of(10_000, 0..=91),
                vec![playlist_line(0)],
            ]
            .concat(),
        },
        Row {
            name: "a date ignores the cap and the earliest range is reported",
            artists: vec![(A, Some("2026-12-31")), (B, None)],
            cap: Some(3),
            range_start: Some("2026-10-15"),
            asked: [
                // Both ends count: A from 2026-12-31 is 15 releases, B from
                // 2026-10-15 is 92.
                plain(A, &[0]),
                others(A),
                ids_of(10_000, 0..=14),
                plain(B, &[0, 50]),
                others(B),
                ids_of(20_000, 0..=91),
                vec![playlist_line(0)],
            ]
            .concat(),
        },
        Row {
            name: "a date and an unbounded artist: no lower bound",
            artists: vec![(A, Some("2026-12-31")), (B, None)],
            cap: None,
            range_start: None,
            asked: [
                plain(A, &[0]),
                others(A),
                ids_of(10_000, 0..=14),
                plain(B, &[0, 50, 100]),
                others(B),
                ids_of(20_000, 0..=119),
                vec![playlist_line(0)],
            ]
            .concat(),
        },
        Row {
            name: "only the asked artists are read",
            artists: vec![(B, Some("2027-01-10"))],
            cap: None,
            range_start: Some("2027-01-10"),
            asked: [
                plain(B, &[0]),
                others(B),
                ids_of(20_000, 0..=4),
                vec![playlist_line(0)],
            ]
            .concat(),
        },
    ];
    for row in table {
        let server = MockServer::start().await;
        let mut world = World::new(vec![
            (A, [catalogue(10_000, 120), vec![], vec![]]),
            (B, [catalogue(20_000, 120), vec![], vec![]]),
        ]);
        world.other_albums_empty = true;
        world.mount(&server).await;
        let client = client_for(&server).await;
        let updates = updates_of(&client, tracked_at(&row.artists), row.cap, None).await;
        assert_eq!(
            updates.range_start,
            row.range_start.map(date),
            "{}: range_start",
            row.name
        );
        assert!(updates.failed.is_empty(), "{}: failed", row.name);
        let mut want = row.asked.clone();
        want.sort();
        assert_eq!(asked(&server).await, want, "{}: requests", row.name);
    }
}

/// AC6 (0034): a `429` is waited out and sent again, up to three times; the
/// 4th refusal fails the artist and the others' candidates come back; a
/// `5xx` is not sent again.
#[tokio::test]
async fn ac6_rate_limited_artist() {
    const C: u64 = 3003;
    const D: u64 = 3004;
    let server = MockServer::start().await;
    let mut world = World::new(vec![(
        A,
        [vec![new_on(9801, "2027-01-10")], vec![], vec![]],
    )])
    .tracks(9801, vec![track(98011, "ISRC98011", &[A])]);
    world.other_albums_empty = true;
    world.mount(&server).await;
    let refused = || {
        ResponseTemplate::new(429)
            .insert_header("Retry-After", "0")
            .set_body_raw("{}", "application/json")
    };
    let list = |artist: u64| {
        Mock::given(method("GET"))
            .and(path(format!("/v1/artists/{artist}/albums")))
            .and(query_param_is_missing("filter"))
    };
    async fn empty(server: &MockServer, artist: u64) {
        for filter in ["EPSANDSINGLES", "COMPILATIONS"] {
            Mock::given(method("GET"))
                .and(path(format!("/v1/artists/{artist}/albums")))
                .and(query_param("filter", filter))
                .respond_with(Paged::of(Vec::new()))
                .mount(server)
                .await;
        }
    }
    // B: refused every time. C: a server error. D: refused once.
    list(A + 1).respond_with(refused()).mount(&server).await;
    empty(&server, A + 1).await;
    list(C)
        .respond_with(error(500, SERVER_500))
        .mount(&server)
        .await;
    empty(&server, C).await;
    list(D)
        .respond_with(refused())
        .up_to_n_times(1)
        .mount(&server)
        .await;
    list(D)
        .respond_with(Paged::of(vec![new_on(9802, "2027-01-11")]))
        .mount(&server)
        .await;
    empty(&server, D).await;
    Mock::given(method("GET"))
        .and(path("/v1/albums/9802/tracks"))
        .respond_with(Paged::of(vec![track(98021, "ISRC98021", &[D])]))
        // Before the catch-all of the other albums.
        .with_priority(1)
        .mount(&server)
        .await;
    let client = client_for(&server).await;
    let updates = updates_of(
        &client,
        tracked_at(&[(A, None), (A + 1, None), (C, None), (D, None)]),
        Some(3),
        None,
    )
    .await;
    let failed: Vec<u64> = updates.failed.iter().map(|a| a.id).collect();
    assert_eq!(failed, [A + 1, C], "the refused and the broken artist");
    let got: Vec<u64> = updates.candidates.iter().map(|c| c.track.id.0).collect();
    // Newest release first (0032 AC3): D's 2027-01-11, then A's 2027-01-10.
    assert_eq!(got, [98021, 98011], "the others' candidates come back");
    let lines = asked(&server).await;
    let times = |line: String| lines.iter().filter(|l| **l == line).count();
    assert_eq!(times(list_line(A + 1, "-", 0)), 4, "one try and 3 retries");
    assert_eq!(times(list_line(C, "-", 0)), 1, "a 5xx is not retried");
    assert_eq!(times(list_line(D, "-", 0)), 2, "refused once, then read");
}

/// AC7 (0034): the client reports `(done, total)` as releases are found and
/// read; a release of two artists counts once.
#[tokio::test]
async fn ac7_progress_reports() {
    let server = MockServer::start().await;
    let mut world = World::new(vec![
        (
            A,
            [
                vec![
                    new_on(9901, "2027-01-10"),
                    new_on(9902, "2027-01-09"),
                    new_on(9903, "2027-01-08"),
                ],
                vec![new_on(9904, "2027-01-07"), new_on(9905, "2027-01-06")],
                vec![],
            ],
        ),
        (
            B,
            [
                vec![new_on(9902, "2027-01-09"), new_on(9906, "2027-01-05")],
                vec![],
                vec![],
            ],
        ),
    ]);
    world.other_albums_empty = true;
    world.mount(&server).await;
    let client = client_for(&server).await;
    let seen: Arc<Mutex<Vec<(u32, u32)>>> = Arc::default();
    let progress: Progress = {
        let seen = Arc::clone(&seen);
        Arc::new(move |done, total| seen.lock().unwrap().push((done, total)))
    };
    let updates = updates_of(
        &client,
        tracked_at(&[(A, None), (B, None)]),
        Some(3),
        Some(progress),
    )
    .await;
    assert!(updates.failed.is_empty());
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen.last(), Some(&(6, 6)), "the last report: {seen:?}");
    assert!(seen.iter().all(|(d, t)| d <= t), "done <= total: {seen:?}");
    assert!(
        seen.windows(2)
            .all(|w| w[0].0 <= w[1].0 && w[0].1 <= w[1].1),
        "never backwards: {seen:?}"
    );
    assert!(
        seen.iter().any(|(_, t)| *t > 0) && seen.len() >= 6,
        "reported as it went: {seen:?}"
    );
}
