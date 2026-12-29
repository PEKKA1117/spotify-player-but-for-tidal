use super::*;
use crate::protocol::{NowPlaying, QueueEntry, RepeatMode};
use crate::{AlbumRef, TrackId};

use ActionKind::{Start, Stop};
use PlaybackState::{Buffering, Loading, Paused, Playing, Stopped};

const WALL: u64 = 1_800_000_000_000;

/// A player whose clock and state the test moves.
struct Player {
    tracker: PlayTracker,
    epoch: Instant,
    now_ms: u64,
    /// Added to the wall clock only: somebody set it.
    clock_set_ms: i64,
    state: PlayerSnapshot,
    plays: Vec<Play>,
}

impl Player {
    /// Entry `n` holds track `n`, each `secs` long.
    fn new(secs: Option<u64>) -> Self {
        let track = |id| Track {
            id: TrackId(id),
            title: format!("Title {id}"),
            version: None,
            artists: Vec::new(),
            album: (id != 3).then(|| AlbumRef {
                id: 100 + id,
                title: "Album".into(),
                cover: None,
            }),
            duration: secs.map(Duration::from_secs),
            streamable: true,
            isrc: None,
        };
        Self {
            tracker: PlayTracker::default(),
            epoch: Instant::now(),
            now_ms: 0,
            clock_set_ms: 0,
            state: PlayerSnapshot {
                queue: (1..=3)
                    .map(|n| QueueEntry {
                        id: EntryId(n),
                        track: track(n),
                        suggested: false,
                    })
                    .collect(),
                current: None,
                state: Stopped,
                position: Duration::ZERO,
                shuffle: false,
                repeat: RepeatMode::Off,
                autoplay: false,
                volume: 100,
                muted: false,
                now_playing: None,
                message: None,
                device: "hw:0".into(),
            },
            plays: Vec::new(),
        }
    }

    fn now(&self) -> Now {
        Now {
            wall_ms: (WALL + self.now_ms)
                .checked_add_signed(self.clock_set_ms)
                .unwrap(),
            mono: self.epoch + Duration::from_millis(self.now_ms),
        }
    }

    fn input(
        &mut self,
        (started, ended, seek): (bool, bool, bool),
        change: impl FnOnce(&mut PlayerSnapshot),
    ) {
        let before = self.state.clone();
        change(&mut self.state);
        let transition = Transition {
            before: &before,
            after: &self.state,
            started,
            ended,
            seek,
        };
        let now = self.now();
        self.plays.extend(self.tracker.update(transition, now));
    }

    /// Time passes; a playing track moves with it, as the engine reports.
    fn wait(&mut self, ms: u64) -> &mut Self {
        self.now_ms += ms;
        if self.state.state == Playing {
            self.input((false, false, false), |s| {
                s.position += Duration::from_millis(ms);
            });
        }
        self
    }

    fn become_playing(&mut self, entry: u64, ended: bool) -> &mut Self {
        self.input((true, ended, false), |s| {
            s.current = Some(EntryId(entry));
            s.state = Playing;
            s.position = Duration::ZERO;
            s.now_playing = Some(NowPlaying {
                quality: AudioQuality::HiResLossless,
                source: "FLAC".into(),
                output: "hw:0".into(),
                bit_perfect: true,
                bit_perfect_reason: None,
                released: false,
            });
        });
        self
    }

    /// Entry `n` loads, then starts.
    fn play(&mut self, entry: u64) -> &mut Self {
        self.input((false, false, false), |s| {
            s.current = Some(EntryId(entry));
            s.state = Loading;
            s.position = Duration::ZERO;
            s.now_playing = None;
        });
        self.become_playing(entry, false)
    }

    /// The preloaded entry `n` follows without a gap.
    fn flow_into(&mut self, entry: u64) -> &mut Self {
        self.become_playing(entry, true)
    }

    fn state(&mut self, state: PlaybackState) -> &mut Self {
        self.input((false, false, false), |s| s.state = state);
        self
    }

    fn stop(&mut self) -> &mut Self {
        self.input((false, false, false), |s| {
            s.state = Stopped;
            s.position = Duration::ZERO;
        });
        self
    }

    /// The last track of the queue ends.
    fn run_out(&mut self) -> &mut Self {
        self.input((false, true, false), |s| {
            s.state = Stopped;
            s.position = Duration::ZERO;
        });
        self
    }

    fn seek(&mut self, ms: u64) -> &mut Self {
        self.input((false, false, true), |s| {
            s.position = Duration::from_millis(ms);
        });
        self
    }
}

/// AC3: 30 s heard, or a shorter track less 1 s; silence does not count,
/// and neither does the system clock.
#[test]
fn ac3_counts_only_listened_time() {
    type Run = fn(&mut Player);
    let rows: &[(&str, Option<u64>, Run, usize)] = &[
        ("30 s", Some(200), |p| _ = p.play(1).wait(30_000).stop(), 1),
        (
            "under 30 s",
            Some(200),
            |p| _ = p.play(1).wait(29_999).stop(),
            0,
        ),
        (
            "a short track",
            Some(20),
            |p| _ = p.play(1).wait(19_000).stop(),
            1,
        ),
        (
            "too little of it",
            Some(20),
            |p| _ = p.play(1).wait(18_999).stop(),
            0,
        ),
        (
            "no length: 30 s",
            None,
            |p| _ = p.play(1).wait(29_999).stop(),
            0,
        ),
        (
            "no length, heard",
            None,
            |p| _ = p.play(1).wait(30_000).stop(),
            1,
        ),
        (
            "a pause is not heard",
            Some(200),
            |p| {
                p.play(1).wait(20_000).state(Paused).wait(60_000);
                p.state(Playing).wait(9_999).stop();
            },
            0,
        ),
        (
            "both sides of a pause are",
            Some(200),
            |p| {
                p.play(1).wait(20_000).state(Paused).wait(60_000);
                p.state(Playing).wait(10_000).stop();
            },
            1,
        ),
        (
            "buffering is not heard",
            Some(200),
            |p| {
                p.play(1).wait(20_000).state(Buffering).wait(60_000);
                p.state(Playing).wait(9_999).stop();
            },
            0,
        ),
        (
            "ending while paused",
            Some(200),
            |p| _ = p.play(1).wait(30_000).state(Paused).wait(5_000).stop(),
            1,
        ),
        (
            "seeking to the end is not listening",
            Some(200),
            |p| _ = p.play(1).wait(5_000).seek(195_000).wait(5_000).run_out(),
            0,
        ),
        (
            "loading is not heard",
            Some(200),
            |p| {
                p.play(1).wait(10_000);
                p.input((false, false, false), |s| s.state = Loading);
                p.wait(60_000).stop();
            },
            0,
        ),
    ];
    for (name, secs, run, want) in rows {
        let mut player = Player::new(*secs);
        run(&mut player);
        assert_eq!(player.plays.len(), *want, "{name}");
    }

    // The clock is set back an hour in the middle: the play's times stay
    // in order and as far apart as they were.
    let mut player = Player::new(Some(200));
    player.play(1).wait(20_000);
    player.clock_set_ms = -3_600_000;
    player.state(Paused).wait(1_000).state(Playing);
    player.wait(20_000).stop();
    let play = &player.plays[0];
    assert_eq!((play.started_ms, play.ended_ms), (WALL, WALL + 41_000));
    assert_eq!(play.actions[0].at_ms, WALL + 20_000);
}

/// AC4: what a play is made of, its pauses and seeks as actions.
#[test]
fn ac4_records_pause_and_seek() {
    let action = |at: u64, position_ms: u64, kind| Action {
        at_ms: WALL + at,
        position_ms,
        kind,
    };
    let mut player = Player::new(Some(200));
    player.wait(500).play(1).wait(12_000);
    player.state(Paused).wait(3_000).state(Playing).wait(5_000);
    player.seek(60_000).wait(17_000);
    player.state(Buffering).wait(2_000).state(Playing);
    player.wait(1_000).stop();
    assert_eq!(
        player.plays,
        [Play {
            track: TrackId(1),
            album: Some(101),
            quality: AudioQuality::HiResLossless,
            started_ms: WALL + 500,
            start_position_ms: 0,
            ended_ms: WALL + 40_500,
            // Where it was, not the 0:00 of a stopped player.
            end_position_ms: 78_000,
            actions: vec![
                action(12_500, 12_000, Stop),
                action(15_500, 12_000, Start),
                action(20_500, 17_000, Stop),
                action(20_500, 60_000, Start),
                action(37_500, 77_000, Stop),
                action(39_500, 77_000, Start),
            ],
        }]
    );

    // A seek while paused: the resume starts at the new position.
    let mut player = Player::new(Some(200));
    player.play(1).wait(30_000).state(Paused).seek(90_000);
    player.state(Playing).wait(1_000).stop();
    assert_eq!(
        player.plays[0].actions,
        [action(30_000, 30_000, Stop), action(30_000, 90_000, Start)]
    );

    // Started in the middle (a restored session); no album.
    let mut player = Player::new(Some(200));
    player.input((true, false, false), |_| {});
    player.play(3);
    player.tracker = PlayTracker::default();
    player.input((true, false, false), |s| {
        s.position = Duration::from_secs(50)
    });
    player.wait(30_000).stop();
    assert_eq!(player.plays[0].start_position_ms, 50_000);
    assert_eq!(player.plays[0].album, None);
}

/// AC5: one play per playthrough, however it ends.
#[test]
fn ac5_one_play_per_playthrough() {
    type Run = fn(&mut Player);
    /// Name, what happens, and the (track, end position in s) of each play.
    type Row = (&'static str, Run, &'static [(u64, u64)]);
    let rows: &[Row] = &[
        (
            "gapless ends the one before",
            |p| _ = p.play(1).wait(40_000).flow_into(2).wait(35_000).run_out(),
            &[(1, 40), (2, 40)],
        ),
        (
            "repeat: one per round",
            |p| {
                p.play(1).wait(40_000).flow_into(1).wait(40_000);
                p.flow_into(1).wait(10_000).stop();
            },
            &[(1, 40), (1, 40)],
        ),
        (
            "skipped",
            |p| {
                _ = p
                    .play(1)
                    .wait(31_000)
                    .play(2)
                    .wait(5_000)
                    .play(3)
                    .wait(32_000)
                    .stop()
            },
            &[(1, 31), (3, 32)],
        ),
        (
            "played again from the queue",
            |p| _ = p.play(1).wait(31_000).play(1).wait(32_000).stop(),
            &[(1, 31), (1, 32)],
        ),
        (
            "back to the start is a seek",
            |p| _ = p.play(1).wait(31_000).seek(0).wait(32_000).stop(),
            &[(1, 32)],
        ),
        (
            "stopped twice",
            |p| _ = p.play(1).wait(31_000).stop().stop(),
            &[(1, 31)],
        ),
        (
            "removed from the queue",
            |p| {
                p.play(1).wait(31_000);
                p.input((false, false, false), |s| {
                    s.queue.clear();
                    s.current = None;
                    s.state = Stopped;
                });
            },
            &[(1, 31)],
        ),
        (
            "the player shuts down",
            |p| {
                p.play(1).wait(31_000);
                for _ in 0..2 {
                    let (state, now) = (p.state.clone(), p.now());
                    p.plays.extend(p.tracker.shutdown(&state, now));
                }
            },
            &[(1, 31)],
        ),
    ];
    for (name, run, want) in rows {
        let mut player = Player::new(Some(40));
        run(&mut player);
        let got: Vec<(u64, u64)> = player
            .plays
            .iter()
            .map(|p| (p.track.0, p.end_position_ms / 1_000))
            .collect();
        assert_eq!(got, *want, "{name}");
    }
}
