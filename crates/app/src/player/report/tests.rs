use std::sync::Mutex;

use tidal_player_core::{AudioQuality, TrackId};
use tokio::runtime::Runtime;

use super::*;

const NOW: u64 = 1_800_000_000_000;
const DAY: u64 = 24 * 3600 * 1000;

fn clock() -> u64 {
    NOW
}

fn play(track: u64, ended_ms: u64) -> Play {
    Play {
        track: TrackId(track),
        album: Some(5),
        quality: AudioQuality::Lossless,
        started_ms: ended_ms - 40_000,
        start_position_ms: 0,
        ended_ms,
        end_position_ms: 40_000,
        actions: Vec::new(),
    }
}

/// What the fake Tidal does with a batch.
#[derive(Clone, Copy, PartialEq)]
enum Answer {
    Accepts,
    Refuses,
    /// `200`, listing nothing.
    Ignores,
    Fails,
    Hangs,
}

/// Records each batch (its tracks and event IDs) and answers it.
#[derive(Clone)]
struct FakeTidal {
    answer: Arc<Mutex<Answer>>,
    batches: Arc<Mutex<Vec<Vec<PendingPlay>>>>,
}

impl FakeTidal {
    fn new(answer: Answer) -> Self {
        Self {
            answer: Arc::new(Mutex::new(answer)),
            batches: Arc::default(),
        }
    }

    fn answers(&self, answer: Answer) {
        *self.answer.lock().unwrap() = answer;
    }

    fn tracks(&self) -> Vec<Vec<u64>> {
        let batches = self.batches.lock().unwrap();
        batches
            .iter()
            .map(|b| b.iter().map(|p| p.play.track.0).collect())
            .collect()
    }

    /// Waits until `count` batches came.
    fn wait(&self, count: usize) {
        wait_for(&format!("{count} batches"), || {
            self.batches.lock().unwrap().len() >= count
        });
    }
}

impl SendPlays for FakeTidal {
    fn send(&self, plays: Vec<PendingPlay>) -> BoxFuture<'static, Result<Reply, ReportError>> {
        let ids = plays.iter().map(|p| p.event_id.clone()).collect();
        self.batches.lock().unwrap().push(plays);
        let answer = *self.answer.lock().unwrap();
        Box::pin(async move {
            match answer {
                Answer::Accepts => Ok(Reply {
                    accepted: ids,
                    refused: Vec::new(),
                }),
                Answer::Refuses => Ok(Reply {
                    accepted: Vec::new(),
                    refused: ids,
                }),
                Answer::Ignores => Ok(Reply::default()),
                Answer::Fails => Err(ReportError::Http(503)),
                Answer::Hangs => std::future::pending().await,
            }
        })
    }
}

fn wait_for(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < deadline, "waited 5 s for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A state directory and the runtime of the player on it.
struct Machine {
    dir: tempfile::TempDir,
    runtime: Runtime,
}

impl Machine {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
            runtime: Runtime::new().unwrap(),
        }
    }

    fn start(&self, tidal: &FakeTidal) -> Reporter {
        let handle = self.runtime.handle();
        Reporter::new(RealFs, self.dir.path(), clock, tidal.clone(), handle)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// The tracks in `plays.json`; `None` without the file.
    fn kept(&self) -> Option<Vec<u64>> {
        let text = std::fs::read_to_string(self.path(PLAYS_FILE)).ok()?;
        let file: serde_json::Value = serde_json::from_str(&text).expect("whole JSON");
        let plays = file["plays"].as_array().unwrap();
        Some(
            plays
                .iter()
                .map(|p| p["play"]["track"].as_u64().unwrap())
                .collect(),
        )
    }
}

/// AC8: what was not sent is in the file, within its limits, and a bad
/// file stops nothing.
#[test]
fn ac8_persists_unsent() {
    use std::os::unix::fs::PermissionsExt;
    // What Tidal does decides what stays (AC7's other half).
    for (name, answer, want) in [
        ("accepted", Answer::Accepts, None),
        ("refused", Answer::Refuses, None),
        ("not listed", Answer::Ignores, Some(vec![1])),
        ("failed", Answer::Fails, Some(vec![1])),
    ] {
        let machine = Machine::new();
        let tidal = FakeTidal::new(answer);
        let mut reporter = machine.start(&tidal);
        assert_eq!(machine.kept(), None, "{name}: no plays, no file");
        reporter.record(play(1, NOW));
        tidal.wait(1);
        wait_for(name, || machine.kept() == want);
        reporter.finish();
        assert_eq!(machine.kept(), want, "{name}");
        assert_eq!(tidal.tracks(), [[1]], "{name}: tried once");
        assert!(!machine.path(PLAYS_TMP).exists(), "{name}");
    }

    // The next play tries the others again, under the same IDs; so does
    // the next start. At most ten to a batch.
    let machine = Machine::new();
    let tidal = FakeTidal::new(Answer::Fails);
    let mut reporter = machine.start(&tidal);
    for n in 1..=12 {
        reporter.record(play(n, NOW));
        wait_for("the save", || {
            machine.kept().is_some_and(|k| k.len() == n as usize)
        });
    }
    reporter.finish();
    let mode = std::fs::metadata(machine.path(PLAYS_FILE)).unwrap();
    assert_eq!(mode.permissions().mode() & 0o777, 0o600);
    let first = tidal.batches.lock().unwrap()[0][0].clone();
    let tidal = FakeTidal::new(Answer::Accepts);
    let mut reporter = machine.start(&tidal);
    tidal.wait(2);
    wait_for("an empty file", || machine.kept().is_none());
    reporter.finish();
    let tracks: Vec<Vec<u64>> = vec![(1..=10).collect(), vec![11, 12]];
    assert_eq!(tidal.tracks(), tracks);
    assert_eq!(tidal.batches.lock().unwrap()[0][0], first);
    assert_ne!(first.event_id, first.session_id);

    // The limits, oldest first.
    let machine = Machine::new();
    let file = |plays: Vec<Play>| {
        let plays: Vec<PendingPlay> = plays
            .into_iter()
            .enumerate()
            .map(|(n, play)| PendingPlay {
                event_id: format!("e{n}"),
                session_id: format!("s{n}"),
                play,
            })
            .collect();
        serde_json::json!({ "version": 1, "plays": plays }).to_string()
    };
    let old = vec![play(1, NOW - 14 * DAY - 1), play(2, NOW - 14 * DAY)];
    std::fs::write(machine.path(PLAYS_FILE), file(old)).unwrap();
    machine.start(&FakeTidal::new(Answer::Fails)).finish();
    assert_eq!(machine.kept(), Some(vec![2]), "14 days");
    let many = (1..=500).map(|n| play(n, NOW)).collect();
    std::fs::write(machine.path(PLAYS_FILE), file(many)).unwrap();
    let mut reporter = machine.start(&FakeTidal::new(Answer::Hangs));
    reporter.record(play(501, NOW));
    reporter.finish();
    assert_eq!(machine.kept(), Some((2..=501).collect()), "500 plays");

    // A file nobody understands is set aside.
    for bad in ["{", "[]", "{\"version\":2,\"plays\":[]}"] {
        let machine = Machine::new();
        std::fs::write(machine.path(PLAYS_FILE), bad).unwrap();
        let tidal = FakeTidal::new(Answer::Fails);
        let mut reporter = machine.start(&tidal);
        reporter.record(play(7, NOW));
        reporter.finish();
        let kept = std::fs::read_to_string(machine.path(PLAYS_BAD)).unwrap();
        assert_eq!(kept, bad);
        assert_eq!(machine.kept(), Some(vec![7]), "{bad}");
    }
}

/// AC9: a Tidal that never answers holds up nobody, and the log has no
/// ID of a play or of its track.
#[test]
fn ac9_sending_never_blocks_or_leaks() {
    let machine = Machine::new();
    let tidal = FakeTidal::new(Answer::Hangs);
    let mut reporter = machine.start(&tidal);
    reporter.record(play(1, NOW));
    tidal.wait(1);
    let before = Instant::now();
    for n in 2..=20 {
        reporter.record(play(n, NOW));
    }
    assert!(before.elapsed() < Duration::from_millis(100));
    wait_for("the saves", || {
        machine.kept().is_some_and(|k| k.len() == 20)
    });
    assert_eq!(tidal.tracks(), [[1]], "one batch at a time");

    // Every line of a failure, a refusal and a success.
    use tracing_subscriber::layer::SubscriberExt as _;
    let lines = Lines::default();
    let subscriber = tracing_subscriber::registry().with(lines.clone());
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let tidal = FakeTidal::new(Answer::Fails);
    tracing::subscriber::with_default(subscriber, || {
        let sender = tidal.clone();
        let mut reporter = Reporter::new(RealFs, dir.path(), clock, sender, runtime.handle());
        for (count, answer) in [Answer::Fails, Answer::Refuses, Answer::Accepts]
            .into_iter()
            .enumerate()
        {
            tidal.answers(answer);
            reporter.record(play(987_654, NOW));
            runtime.block_on(async {
                while tidal.batches.lock().unwrap().len() <= count {
                    tokio::task::yield_now().await;
                }
                for _ in 0..10 {
                    tokio::task::yield_now().await;
                }
            });
        }
    });
    let lines = lines.0.lock().unwrap().clone();
    assert_eq!(lines.len(), 3, "{lines:?}");
    let batches = tidal.batches.lock().unwrap();
    for line in &lines {
        assert!(!line.contains("987654"), "{line}");
        for sent in batches.iter().flatten() {
            assert!(!line.contains(&sent.event_id), "{line}");
            assert!(!line.contains(&sent.session_id), "{line}");
        }
    }
}

/// Every event's fields, as text.
#[derive(Clone, Default)]
struct Lines(Arc<Mutex<Vec<String>>>);

impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Lines {
    fn on_event(&self, event: &tracing::Event<'_>, _: tracing_subscriber::layer::Context<'_, S>) {
        struct Text(String);
        impl tracing::field::Visit for Text {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                self.0 += &format!("{field}={value:?} ");
            }
        }
        let mut text = Text(String::new());
        event.record(&mut text);
        self.0.lock().unwrap().push(text.0);
    }
}

/// AC10: a shutdown saves the last play at once, whatever the request that
/// is out does; the next start sends it.
#[test]
fn ac10_saves_on_shutdown() {
    let machine = Machine::new();
    let tidal = FakeTidal::new(Answer::Hangs);
    let mut reporter = machine.start(&tidal);
    reporter.record(play(1, NOW));
    tidal.wait(1);
    let before = Instant::now();
    reporter.record(play(2, NOW));
    reporter.finish();
    assert_eq!(machine.kept(), Some(vec![1, 2]));
    assert!(before.elapsed() < Duration::from_secs(1));

    let tidal = FakeTidal::new(Answer::Accepts);
    let mut reporter = machine.start(&tidal);
    tidal.wait(1);
    wait_for("an empty file", || machine.kept().is_none());
    reporter.finish();
    assert_eq!(tidal.tracks(), [[1, 2]]);
}
