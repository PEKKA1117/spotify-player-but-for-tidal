//! Spec 0023: the commands against a fake player.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::time::Duration;

use clap::Parser;
use tidal_player_core::library::{
    LibraryRequest, LibraryResponse, ListItems, ListPage, ListRef, PageData, PageRequest,
    PlaylistSummary, Updates,
};
use tidal_player_core::protocol::{ClientMessage, ServerMessage};
use tidal_player_core::{ArtistRef, Track, TrackId};

use super::*;
use crate::ipc::client::RecvError;

pub(super) const MINE: &str = "11111111-1111-4111-8111-111111111111";
pub(super) const OTHER: &str = "22222222-2222-4222-8222-222222222222";
pub(super) const THEIRS: &str = "33333333-3333-4333-8333-333333333333";
pub(super) const NEW: &str = "99999999-9999-4999-8999-999999999999";

#[derive(Parser)]
struct Args {
    #[command(subcommand)]
    command: PlaylistCommand,
}

fn parse(args: &[&str]) -> Result<PlaylistCommand, clap::Error> {
    let line = std::iter::once("playlist").chain(args.iter().copied());
    Args::try_parse_from(line).map(|a| a.command)
}

pub(super) fn planned(args: &[&str]) -> Plan {
    plan(&parse(args).expect("parses")).expect("a plan")
}

pub(super) fn track(id: u64) -> Track {
    Track {
        id: TrackId(id),
        title: format!("T{id}"),
        version: None,
        artists: Vec::new(),
        album: None,
        duration: None,
        streamable: true,
        isrc: None,
    }
}

pub(super) fn summary(uuid: &str, title: &str, own: bool) -> PlaylistSummary {
    PlaylistSummary {
        uuid: uuid.into(),
        title: title.into(),
        tracks: Some(0),
        duration: None,
        own,
        description: None,
        public: false,
    }
}

fn empty_page<T>() -> ListPage<T> {
    ListPage {
        items: Vec::new(),
        offset: 0,
        total: 0,
        hidden: 0,
        positions: Vec::new(),
        added: Vec::new(),
    }
}

/// One playlist of the fake library: its tracks, and its total with videos.
struct Stored {
    summary: PlaylistSummary,
    ids: Vec<u64>,
    total: u32,
}

/// A fake player over a fake library, recording what it is asked.
#[derive(Default)]
pub(super) struct Player {
    playlists: HashMap<String, Stored>,
    order: Vec<String>,
    pub(super) sent: Vec<LibraryRequest>,
    /// What `recv` gives next, each after its delay.
    replies: VecDeque<(Duration, ServerMessage)>,
    /// The nth write (0-based) fails with this message.
    pub(super) fail_write: Option<(usize, String)>,
    writes: usize,
    /// The artists whose pages are known: their names.
    pub(super) artists: HashMap<u64, String>,
    /// What an `ArtistUpdates` is answered with.
    pub(super) updates: Option<Result<Updates, String>>,
    /// Sent before an update's answer: the delay before it, the `id` it
    /// carries (`None`: the update's own), `done` and `total`.
    pub(super) progress: Vec<(Duration, Option<u64>, u32, u32)>,
    /// An `ArtistUpdates` is never answered.
    pub(super) silent_update: bool,
    /// The description a playlist has once an update is asked (somebody
    /// edited it meanwhile).
    pub(super) edited_meanwhile: Option<(String, Option<String>)>,
    /// The timeout of each `recv`.
    pub(super) timeouts: Vec<Option<Duration>>,
}

impl Player {
    pub(super) fn with(self, summary: PlaylistSummary, ids: &[u64]) -> Self {
        let total = ids.len() as u32;
        self.with_total(summary, ids, total)
    }

    fn with_total(mut self, summary: PlaylistSummary, ids: &[u64], total: u32) -> Self {
        self.order.push(summary.uuid.clone());
        self.playlists.insert(
            summary.uuid.clone(),
            Stored {
                summary,
                ids: ids.to_vec(),
                total,
            },
        );
        self
    }

    fn page(&self, uuid: &str, offset: u32, limit: u32) -> ListPage<Track> {
        let stored = &self.playlists[uuid];
        let items = stored
            .ids
            .iter()
            .skip(offset as usize)
            .take(limit as usize)
            .copied()
            .map(track)
            .collect();
        ListPage {
            items,
            offset,
            total: stored.total,
            hidden: 0,
            positions: Vec::new(),
            added: Vec::new(),
        }
    }

    fn answer(&mut self, request: &LibraryRequest) -> Result<LibraryResponse, String> {
        use LibraryRequest as R;
        match request {
            R::Page(PageRequest::Artist(id)) => {
                let Some(name) = self.artists.get(id) else {
                    return Err(format!("Artist {id} was not found"));
                };
                Ok(LibraryResponse::Page(PageData::Artist {
                    artist: ArtistRef {
                        id: *id,
                        name: name.clone(),
                    },
                    top_tracks: empty_page(),
                    albums: empty_page(),
                    appears_on: empty_page(),
                }))
            }
            R::ArtistUpdates { .. } => {
                if let Some((uuid, description)) = self.edited_meanwhile.take() {
                    self.playlists.get_mut(&uuid).unwrap().summary.description = description;
                }
                self.updates
                    .clone()
                    .expect("an answer for the update")
                    .map(LibraryResponse::Updates)
            }
            R::Page(PageRequest::Playlist(uuid)) => {
                let Some(stored) = self.playlists.get(uuid) else {
                    return Err(format!("Playlist {uuid} was not found"));
                };
                Ok(LibraryResponse::Page(PageData::Playlist {
                    playlist: stored.summary.clone(),
                    etag: Some("e".into()),
                    tracks: self.page(uuid, 0, 100),
                }))
            }
            R::More {
                list: ListRef::PlaylistTracks(uuid),
                offset,
                limit,
            } => Ok(LibraryResponse::Items(ListItems::Tracks(
                self.page(uuid, *offset, *limit),
            ))),
            R::More {
                list: ListRef::Playlists,
                offset,
                limit,
            } => {
                let items: Vec<PlaylistSummary> = self
                    .order
                    .iter()
                    .skip(*offset as usize)
                    .take(*limit as usize)
                    .map(|u| self.playlists[u].summary.clone())
                    .collect();
                Ok(LibraryResponse::Items(ListItems::Playlists(ListPage {
                    items,
                    offset: *offset,
                    total: self.order.len() as u32,
                    hidden: 0,
                    positions: Vec::new(),
                    added: Vec::new(),
                })))
            }
            _ => {
                let write = self.writes;
                self.writes += 1;
                if let Some((n, message)) = &self.fail_write
                    && *n == write
                {
                    return Err(message.clone());
                }
                Ok(match request {
                    R::CreatePlaylist { title, .. } => {
                        LibraryResponse::Created(summary(NEW, title, true))
                    }
                    R::EditPlaylist {
                        uuid,
                        description: Some(description),
                        ..
                    } => {
                        if let Some(stored) = self.playlists.get_mut(uuid) {
                            stored.summary.description = Some(description.clone());
                        }
                        LibraryResponse::Done
                    }
                    _ => LibraryResponse::Done,
                })
            }
        }
    }

    /// The writes sent, reads left out.
    pub(super) fn writes_sent(&self) -> Vec<LibraryRequest> {
        self.sent
            .iter()
            .filter(|r| {
                !matches!(
                    r,
                    LibraryRequest::Page(_)
                        | LibraryRequest::More { .. }
                        | LibraryRequest::ArtistUpdates { .. }
                )
            })
            .cloned()
            .collect()
    }
}

impl Link for Player {
    fn send(&mut self, message: &ClientMessage) -> io::Result<()> {
        let ClientMessage::Library { id, request } = message else {
            panic!("not a library request: {message:?}");
        };
        self.sent.push(request.clone());
        if matches!(request, LibraryRequest::ArtistUpdates { .. }) {
            for (delay, other, done, total) in &self.progress {
                let id = other.unwrap_or(*id);
                let report = ServerMessage::LibraryProgress {
                    id,
                    done: *done,
                    total: *total,
                };
                self.replies.push_back((*delay, report));
            }
            if self.silent_update {
                return Ok(());
            }
        }
        let result = self.answer(request);
        self.replies.push_back((
            Duration::ZERO,
            ServerMessage::LibraryReply { id: *id, result },
        ));
        Ok(())
    }

    fn recv(&mut self, timeout: Option<Duration>) -> Result<Option<ServerMessage>, RecvError> {
        self.timeouts.push(timeout);
        let Some((delay, message)) = self.replies.pop_front() else {
            return Ok(None);
        };
        std::thread::sleep(delay);
        Ok(Some(message))
    }

    fn close(&mut self) {}
}

/// Runs `args`: the exit code, stdout, stderr. `typed`: the terminal.
fn run_with(player: &mut Player, args: &[&str], typed: Option<&str>) -> (u8, String, String) {
    run_plan(player, &planned(args), typed, false)
}

/// Runs `plan`: the exit code, stdout, stderr. `typed`: the terminal's
/// input, `None` no terminal on stdin; `progress`: stderr is a terminal.
pub(super) fn run_plan(
    player: &mut Player,
    plan: &Plan,
    typed: Option<&str>,
    progress: bool,
) -> (u8, String, String) {
    let timing = Timing {
        reply: Duration::from_secs(1),
        idle: Duration::from_secs(1),
    };
    run_timed(player, plan, typed, progress, timing)
}

/// [`run_plan`] with `timing`.
pub(super) fn run_timed(
    player: &mut Player,
    plan: &Plan,
    typed: Option<&str>,
    progress: bool,
    timing: Timing,
) -> (u8, String, String) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let mut input = typed.map(|t| t.as_bytes());
    let terminal = input.as_mut().map(|t| t as &mut dyn BufRead);
    let code = execute(player, plan, timing, &mut out, &mut err, terminal, progress);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

pub(super) fn run_it(player: &mut Player, args: &[&str]) -> (u8, String, String) {
    run_with(player, args, None)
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

/// AC1: every command's plan; a UUID or a playlist link.
#[test]
fn ac1_parse() {
    let link = format!("https://tidal.com/browse/playlist/{MINE}");
    let rows: Vec<(Vec<&str>, Plan)> = vec![
        (vec!["list"], Plan::List { json: false }),
        (vec!["list", "--json"], Plan::List { json: true }),
        (
            vec!["new", " Road ", "-d", "Words", "--public"],
            Plan::New {
                title: "Road".into(),
                description: "Words".into(),
                public: true,
                track: Vec::new(),
            },
        ),
        (
            vec!["new", "Road"],
            Plan::New {
                title: "Road".into(),
                description: String::new(),
                public: false,
                track: Vec::new(),
            },
        ),
        (
            vec!["edit", MINE, "--name", " A ", "--description", ""],
            Plan::Edit {
                uuid: MINE.into(),
                title: Some("A".into()),
                description: Some(String::new()),
                public: None,
            },
        ),
        (
            vec!["edit", &link, "--private"],
            Plan::Edit {
                uuid: MINE.into(),
                title: None,
                description: None,
                public: Some(false),
            },
        ),
        (
            vec!["delete", MINE, "--yes"],
            Plan::Delete {
                uuid: MINE.into(),
                yes: true,
            },
        ),
        (
            vec!["fork", &link, "--name", " Copy "],
            Plan::Fork {
                uuid: MINE.into(),
                name: Some("Copy".into()),
            },
        ),
        (
            vec!["import", MINE, OTHER, "--duplicates"],
            Plan::Import {
                from: MINE.into(),
                to: OTHER.into(),
                duplicates: true,
            },
        ),
    ];
    for (args, want) in rows {
        assert_eq!(planned(&args), want, "{args:?}");
    }
}

/// AC1: refused with nothing sent; clap refuses the two flags together.
#[test]
fn ac1_refused() {
    let track = "https://tidal.com/browse/track/1";
    let album = "https://tidal.com/browse/album/1";
    let rows: Vec<(Vec<&str>, UsageError)> = vec![
        (vec!["delete", "1"], UsageError::NotAPlaylist("1".into())),
        (vec!["delete", "x"], UsageError::NotAPlaylist("x".into())),
        (vec!["fork", track], UsageError::NotAPlaylist(track.into())),
        (vec!["fork", album], UsageError::NotAPlaylist(album.into())),
        (vec!["new", "  "], UsageError::BlankName),
        (vec!["edit", MINE, "--name", " "], UsageError::BlankName),
        (vec!["fork", MINE, "--name", " "], UsageError::BlankName),
        (vec!["edit", MINE], UsageError::NothingToChange),
        (vec!["import", MINE, MINE], UsageError::SamePlaylist),
    ];
    for (args, want) in rows {
        assert_eq!(plan(&parse(&args).unwrap()), Err(want), "{args:?}");
    }
    assert!(parse(&["edit", MINE, "--public", "--private"]).is_err());
}

/// AC2: tab-separated, a title's tabs and line breaks as spaces.
#[test]
fn ac2_list_lines() {
    let mut player = Player::default()
        .with(
            PlaylistSummary {
                tracks: Some(39),
                ..summary(MINE, "Late\tnight\nout", true)
            },
            &[],
        )
        .with(summary(THEIRS, "Theirs", false), &[]);
    let (code, out, err) = run_it(&mut player, &["list"]);
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(
        out,
        format!("{MINE}\town\t39\tLate night out\n{THEIRS}\tfollowed\t0\tTheirs\n")
    );
}

/// AC2: every page is read.
#[test]
fn ac2_list_pages() {
    let mut player = Player::default();
    for n in 0..120 {
        player = player.with(summary(&format!("p{n}"), "P", true), &[]);
    }
    let (code, out, _) = run_it(&mut player, &["list"]);
    assert_eq!(code, 0);
    assert_eq!(out.lines().count(), 120);
    let offsets: Vec<u32> = player
        .sent
        .iter()
        .map(|r| match r {
            LibraryRequest::More { offset, .. } => *offset,
            other => panic!("{other:?}"),
        })
        .collect();
    assert_eq!(offsets, vec![0, 50, 100]);
}

/// AC2: one array; `null` when unknown or empty.
#[test]
fn ac2_list_json() {
    let mut player = Player::default().with(
        PlaylistSummary {
            tracks: None,
            description: Some("Words".into()),
            public: true,
            ..summary(MINE, "Late", true)
        },
        &[],
    );
    let (code, out, _) = run_it(&mut player, &["list", "--json"]);
    assert_eq!(code, 0);
    let got: serde_json::Value = serde_json::from_str(&out).expect("JSON");
    assert_eq!(
        got,
        serde_json::json!([{
            "uuid": MINE,
            "title": "Late",
            "own": true,
            "public": true,
            "tracks": null,
            "description": "Words",
            "tracking": null,
        }])
    );
    let (_, empty, _) = run_it(&mut Player::default(), &["list", "--json"]);
    assert_eq!(empty.trim(), "[]");
}

/// AC3: the UUID on stdout; `--public` after creating.
#[test]
fn ac3_new() {
    let mut player = Player::default();
    let (code, out, err) = run_it(&mut player, &["new", "Road", "-d", "W", "--public"]);
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(out, format!("{NEW}\n"));
    assert_eq!(
        player.sent,
        vec![
            LibraryRequest::CreatePlaylist {
                title: "Road".into(),
                description: "W".into(),
            },
            LibraryRequest::SetPlaylistPublic {
                uuid: NEW.into(),
                public: true,
            },
        ]
    );
}

/// AC3: created but not public: the UUID, the reason, exit 1.
#[test]
fn ac3_new_public_fails() {
    let mut player = Player {
        fail_write: Some((1, "Could not reach Tidal".into())),
        ..Player::default()
    };
    let (code, out, err) = run_it(&mut player, &["new", "Road", "--public"]);
    assert_eq!(code, 1);
    assert_eq!(out, format!("{NEW}\n"));
    assert_eq!(err, "Could not reach Tidal\n");
}

/// AC4: only what was given.
#[test]
fn ac4_edit() {
    let edit = |title: Option<&str>, description: Option<&str>| LibraryRequest::EditPlaylist {
        uuid: MINE.into(),
        title: title.map(Into::into),
        description: description.map(Into::into),
    };
    let public = |public| LibraryRequest::SetPlaylistPublic {
        uuid: MINE.into(),
        public,
    };
    let rows: Vec<(Vec<&str>, Vec<LibraryRequest>)> = vec![
        (vec!["--name", "A"], vec![edit(Some("A"), None)]),
        (vec!["--description", ""], vec![edit(None, Some(""))]),
        (vec!["--public"], vec![public(true)]),
        (vec!["--private"], vec![public(false)]),
        (
            vec!["--name", "A", "--description", "B", "--public"],
            vec![edit(Some("A"), Some("B")), public(true)],
        ),
    ];
    for (flags, want) in rows {
        let mut player = Player::default().with(summary(MINE, "Mine", true), &[]);
        let args = [vec!["edit", MINE], flags.clone()].concat();
        let (code, out, err) = run_it(&mut player, &args);
        assert_eq!((code, out.as_str(), err.as_str()), (0, "", ""), "{flags:?}");
        assert_eq!(player.writes_sent(), want, "{flags:?}");
    }
}

/// AC5: a followed playlist is refused before any write.
#[test]
fn ac5_not_your_playlist() {
    let rows: [Vec<&str>; 3] = [
        vec!["edit", THEIRS, "--name", "A"],
        vec!["delete", THEIRS, "--yes"],
        vec!["import", MINE, THEIRS],
    ];
    for args in rows {
        let mut player = Player::default()
            .with(summary(MINE, "Mine", true), &[1])
            .with(summary(THEIRS, "Theirs", false), &[]);
        let (code, _, err) = run_it(&mut player, &args);
        assert_eq!(code, 1, "{args:?}");
        assert_eq!(err, "Theirs is not your playlist\n", "{args:?}");
        assert_eq!(player.writes_sent(), vec![], "{args:?}");
    }
}

/// AC6: asks on a terminal, refuses without one.
#[test]
fn ac6_delete() {
    let delete = vec![LibraryRequest::DeletePlaylist { uuid: MINE.into() }];
    // (flags, the terminal, exit code, deleted, what stderr holds)
    type Row<'a> = (Vec<&'a str>, Option<&'a str>, u8, bool, &'a str);
    let rows: Vec<Row> = vec![
        (vec!["--yes"], None, 0, true, ""),
        (vec![], Some("y\n"), 0, true, "Delete Mine? (y/n) "),
        (vec![], Some("n\n"), 0, false, "Delete Mine? (y/n) "),
        (vec![], Some(""), 0, false, "Delete Mine? (y/n) "),
        (
            vec![],
            None,
            2,
            false,
            "Use --yes to delete without a terminal\n",
        ),
    ];
    for (flags, typed, code, deleted, stderr) in rows {
        let mut player = Player::default().with(summary(MINE, "Mine", true), &[]);
        let args = [vec!["delete", MINE], flags].concat();
        let got = run_with(&mut player, &args, typed);
        assert_eq!((got.0, got.2.as_str()), (code, stderr), "{typed:?}");
        let want = if deleted { delete.clone() } else { vec![] };
        assert_eq!(player.writes_sent(), want, "{typed:?}");
        if typed.is_none() && code == 2 {
            assert_eq!(player.sent, vec![], "nothing sent");
        }
    }
}

/// AC7: the description and the default name, then the tracks.
#[test]
fn ac7_fork() {
    let mut player = Player::default().with(
        PlaylistSummary {
            description: Some("Words".into()),
            ..summary(THEIRS, "Theirs", false)
        },
        &[1, 2],
    );
    let (code, out, err) = run_it(&mut player, &["fork", THEIRS]);
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(out, format!("{NEW}\n"));
    let mut want = vec![LibraryRequest::CreatePlaylist {
        title: "Theirs (copy)".into(),
        description: "Words".into(),
    }];
    want.push(LibraryRequest::AddToPlaylist {
        uuid: NEW.into(),
        tracks: vec![TrackId(1), TrackId(2)],
        allow_duplicates: true,
    });
    assert_eq!(player.writes_sent(), want);

    let mut named = Player::default().with(summary(THEIRS, "Theirs", false), &[]);
    run_it(&mut named, &["fork", THEIRS, "--name", "Mine now"]);
    assert_eq!(
        named.writes_sent(),
        vec![LibraryRequest::CreatePlaylist {
            title: "Mine now".into(),
            description: String::new(),
        }],
        "an empty source: created, nothing added"
    );
}

/// AC7: every page read, 100 tracks per request, in order.
#[test]
fn ac7_fork_batches() {
    let ids: Vec<u64> = (1..=250).collect();
    let mut player = Player::default().with(summary(MINE, "Mine", true), &ids);
    let (code, _, _) = run_it(&mut player, &["fork", MINE]);
    assert_eq!(code, 0);
    let got = player.writes_sent();
    assert_eq!(got[1..], adds(NEW, &[1..101, 101..201, 201..251]));
}

/// AC7: an empty source still makes a playlist.
#[test]
fn ac7_fork_empty() {
    let mut player = Player::default().with(summary(MINE, "Mine", true), &[]);
    let (code, out, _) = run_it(&mut player, &["fork", MINE]);
    assert_eq!((code, out), (0, format!("{NEW}\n")));
    assert_eq!(player.writes_sent().len(), 1);
}

/// AC8: what `TO` has and repeats in `FROM` are skipped, in `FROM`'s order.
#[test]
fn ac8_import() {
    let mut player = Player::default()
        .with(summary(THEIRS, "Theirs", false), &[3, 1, 2, 3, 4])
        .with(summary(MINE, "Mine", true), &[1, 9]);
    let (code, out, err) = run_it(&mut player, &["import", THEIRS, MINE]);
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(out, "Added 3 tracks to Mine, skipped 2\n");
    assert_eq!(
        player.writes_sent(),
        vec![LibraryRequest::AddToPlaylist {
            uuid: MINE.into(),
            tracks: [3, 2, 4].map(TrackId).to_vec(),
            allow_duplicates: true,
        }]
    );

    // Nothing new: nothing sent.
    let mut again = Player::default()
        .with(summary(THEIRS, "Theirs", false), &[1])
        .with(summary(MINE, "Mine", true), &[1]);
    let (code, out, _) = run_it(&mut again, &["import", THEIRS, MINE]);
    assert_eq!(
        (code, out.as_str()),
        (0, "Added 0 tracks to Mine, skipped 1\n")
    );
    assert_eq!(again.writes_sent(), vec![]);
}

/// AC8: `--duplicates` adds them all.
#[test]
fn ac8_import_duplicates() {
    let mut player = Player::default()
        .with(summary(THEIRS, "Theirs", false), &[1, 1])
        .with(summary(MINE, "Mine", true), &[1]);
    let (code, out, _) = run_it(&mut player, &["import", THEIRS, MINE, "--duplicates"]);
    assert_eq!(
        (code, out.as_str()),
        (0, "Added 2 tracks to Mine, skipped 0\n")
    );
    assert_eq!(
        player.writes_sent(),
        vec![LibraryRequest::AddToPlaylist {
            uuid: MINE.into(),
            tracks: [1, 1].map(TrackId).to_vec(),
            allow_duplicates: true,
        }]
    );
}

/// AC9: a total above the tracks read is videos.
#[test]
fn ac9_skipped_videos() {
    for (total, line) in [(3, "Skipped 1 video\n"), (4, "Skipped 2 videos\n")] {
        let mut player = Player::default().with_total(summary(MINE, "Mine", true), &[1, 2], total);
        let (code, _, err) = run_it(&mut player, &["fork", MINE]);
        assert_eq!((code, err.as_str()), (0, line));
    }
}

/// AC9: how far it got, and `fork`'s UUID.
#[test]
fn ac9_partial_failure() {
    let ids: Vec<u64> = (1..=250).collect();
    let failing = |player: Player, n| Player {
        fail_write: Some((n, "Could not reach Tidal".into())),
        ..player
    };
    // The create is write 0, so the second batch is write 2.
    let mut fork = failing(Player::default().with(summary(MINE, "Mine", true), &ids), 2);
    let (code, out, err) = run_it(&mut fork, &["fork", MINE]);
    assert_eq!(code, 1);
    assert_eq!(out, format!("{NEW}\n"));
    assert_eq!(
        err,
        "Added 100 of 250 tracks to Mine (copy): Could not reach Tidal\n"
    );

    let mut import = failing(
        Player::default()
            .with(summary(THEIRS, "Theirs", false), &ids)
            .with(summary(MINE, "Mine", true), &[]),
        1,
    );
    let (code, out, err) = run_it(&mut import, &["import", THEIRS, MINE]);
    assert_eq!((code, out.as_str()), (1, ""));
    assert_eq!(
        err,
        "Added 100 of 250 tracks to Mine: Could not reach Tidal\n"
    );
}

/// A player that does not answer, and one that does not exist in the list.
#[test]
fn ac10_no_answer_and_not_found() {
    struct Silent;
    impl Link for Silent {
        fn send(&mut self, _: &ClientMessage) -> io::Result<()> {
            Ok(())
        }
        fn recv(&mut self, _: Option<Duration>) -> Result<Option<ServerMessage>, RecvError> {
            Ok(None)
        }
        fn close(&mut self) {}
    }
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let plan = Plan::List { json: false };
    let timing = Timing {
        reply: Duration::ZERO,
        idle: Duration::ZERO,
    };
    let code = execute(&mut Silent, &plan, timing, &mut out, &mut err, None, false);
    assert_eq!(code, 1);
    assert_eq!(
        String::from_utf8(err).unwrap(),
        "The player did not answer\n"
    );

    let mut player = Player::default();
    let (code, _, err) = run_it(&mut player, &["fork", MINE]);
    assert_eq!(code, 1);
    assert_eq!(err, format!("Playlist {MINE} was not found\n"));
}
