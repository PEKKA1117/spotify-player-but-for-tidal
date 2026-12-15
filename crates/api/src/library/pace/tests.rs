//! Spec 0034 AC5 and AC6: the pacer against a clock the test moves.

use std::sync::Mutex;

use reqwest::StatusCode;
use reqwest::header::{HeaderMap, HeaderValue};
use tokio::sync::oneshot;

use super::*;

/// A clock that only moves when the test says so.
#[derive(Default)]
struct FakeClock {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    now: Duration,
    timers: Vec<(Duration, oneshot::Sender<()>)>,
    slept: Vec<Duration>,
}

impl Clock for FakeClock {
    fn now(&self) -> Duration {
        self.inner.lock().unwrap().now
    }

    fn sleep(&self, wait: Duration) -> BoxFuture<()> {
        let mut inner = self.inner.lock().unwrap();
        inner.slept.push(wait);
        let (fire, fired) = oneshot::channel();
        let at = inner.now + wait;
        inner.timers.push((at, fire));
        Box::pin(async move {
            let _ = fired.await;
        })
    }
}

impl FakeClock {
    /// Moves the time to the next timer and fires what is due; `false`
    /// when none is waiting.
    fn advance(&self) -> bool {
        let mut inner = self.inner.lock().unwrap();
        let Some(next) = inner.timers.iter().map(|(at, _)| *at).min() else {
            return false;
        };
        inner.now = inner.now.max(next);
        let now = inner.now;
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut inner.timers)
            .into_iter()
            .partition(|(at, _)| *at <= now);
        inner.timers = later;
        for (_, fire) in due {
            let _ = fire.send(());
        }
        true
    }

    fn slept(&self) -> Vec<Duration> {
        self.inner.lock().unwrap().slept.clone()
    }
}

/// Runs `tasks` to the end, moving the clock whenever all of them wait.
async fn drive<T: Send + 'static>(
    clock: &FakeClock,
    tasks: Vec<tokio::task::JoinHandle<T>>,
) -> Vec<T> {
    loop {
        for _ in 0..100 {
            tokio::task::yield_now().await;
        }
        if tasks.iter().all(|t| t.is_finished()) {
            break;
        }
        assert!(clock.advance(), "every task waits and no timer is set");
    }
    let mut out = Vec::new();
    for task in tasks {
        out.push(task.await.unwrap());
    }
    out
}

fn response(status: u16, retry_after: Option<&str>) -> Result<ApiResponse, AuthError> {
    let mut headers = HeaderMap::new();
    if let Some(value) = retry_after {
        headers.insert("retry-after", HeaderValue::from_str(value).unwrap());
    }
    Ok(ApiResponse::new(
        StatusCode::from_u16(status).unwrap(),
        headers,
        Vec::new(),
    ))
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

fn secs(n: u64) -> Duration {
    Duration::from_secs(n)
}

/// AC5: at most 4 requests in flight, each start 250 ms after the
/// previous one, a finished request frees its place.
#[tokio::test(flavor = "current_thread")]
async fn ac5_pacing() {
    let clock = Arc::new(FakeClock::default());
    let pacer = Arc::new(Pacer::new(PaceConfig::production(), clock.clone()));
    let starts = Arc::new(Mutex::new(Vec::new()));
    let flying = Arc::new(Mutex::new((0usize, 0usize)));
    let mut tasks = Vec::new();
    for _ in 0..10 {
        let (pacer, clock, starts, flying) = (
            Arc::clone(&pacer),
            Arc::clone(&clock),
            Arc::clone(&starts),
            Arc::clone(&flying),
        );
        tasks.push(tokio::spawn(async move {
            pacer
                .run(|| {
                    starts.lock().unwrap().push(clock.now());
                    {
                        let mut f = flying.lock().unwrap();
                        f.0 += 1;
                        f.1 = f.1.max(f.0);
                    }
                    let (clock, flying) = (Arc::clone(&clock), Arc::clone(&flying));
                    async move {
                        // Each request takes 2 s.
                        clock.sleep(secs(2)).await;
                        flying.lock().unwrap().0 -= 1;
                        response(200, None)
                    }
                })
                .await
        }));
    }
    drive(&clock, tasks).await;
    let mut starts = starts.lock().unwrap().clone();
    starts.sort();
    assert_eq!(
        starts,
        [0, 250, 500, 750, 2000, 2250, 2500, 2750, 4000, 4250].map(ms)
    );
    assert_eq!(flying.lock().unwrap().1, 4, "four at once, never more");
}

/// AC6: the wait after a refusal: `Retry-After` up to 30 s, else 2, 4, 8 s;
/// the 4th refusal fails; no request starts during a wait; a `5xx` is not
/// retried.
#[tokio::test(flavor = "current_thread")]
async fn ac6_retry_waits() {
    struct Row {
        name: &'static str,
        /// The statuses answered in turn, with their `Retry-After`.
        answers: Vec<(u16, Option<&'static str>)>,
        waits: Vec<Duration>,
        /// Requests sent, and the status the caller gets.
        sent: usize,
        status: u16,
    }
    let table = [
        Row {
            name: "Retry-After 3",
            answers: vec![(429, Some("3")), (200, None)],
            waits: vec![secs(3)],
            sent: 2,
            status: 200,
        },
        Row {
            name: "Retry-After 90 waits 30",
            answers: vec![(429, Some("90")), (200, None)],
            waits: vec![secs(30)],
            sent: 2,
            status: 200,
        },
        Row {
            name: "no Retry-After: 2, 4, 8",
            answers: vec![(429, None), (429, None), (429, None), (200, None)],
            waits: vec![secs(2), secs(4), secs(8)],
            sent: 4,
            status: 200,
        },
        Row {
            name: "a Retry-After that is no number is no Retry-After",
            answers: vec![(429, Some("soon")), (200, None)],
            waits: vec![secs(2)],
            sent: 2,
            status: 200,
        },
        Row {
            name: "the 4th refusal fails",
            answers: vec![
                (429, None),
                (429, None),
                (429, None),
                (429, None),
                (200, None),
            ],
            waits: vec![secs(2), secs(4), secs(8)],
            sent: 4,
            status: 429,
        },
        Row {
            name: "Retry-After 0 retries at once",
            answers: vec![(429, Some("0")), (200, None)],
            waits: vec![],
            sent: 2,
            status: 200,
        },
        Row {
            name: "a 5xx is not retried",
            answers: vec![(503, None), (200, None)],
            waits: vec![],
            sent: 1,
            status: 503,
        },
    ];
    for row in table {
        let clock = Arc::new(FakeClock::default());
        let config = PaceConfig {
            spacing: Duration::ZERO,
            ..PaceConfig::production()
        };
        let pacer = Arc::new(Pacer::new(config, clock.clone()));
        let starts = Arc::new(Mutex::new(Vec::new()));
        let mut answers = row.answers.clone().into_iter();
        let task = {
            let (clock, starts) = (Arc::clone(&clock), Arc::clone(&starts));
            tokio::spawn(async move {
                pacer
                    .run(|| {
                        starts.lock().unwrap().push(clock.now());
                        let (status, after) = answers.next().expect("no answers left");
                        async move { response(status, after) }
                    })
                    .await
            })
        };
        let got = drive(&clock, vec![task]).await.pop().unwrap().unwrap();
        assert_eq!(got.status().as_u16(), row.status, "{}: status", row.name);
        assert_eq!(clock.slept(), row.waits, "{}: waits", row.name);
        let starts = starts.lock().unwrap().clone();
        assert_eq!(starts.len(), row.sent, "{}: requests", row.name);
        // Each start comes after the wait for the refusal before it.
        let mut at = Duration::ZERO;
        for (start, wait) in starts.iter().skip(1).zip(&row.waits) {
            at += *wait;
            assert!(*start >= at, "{}: a request started in a wait", row.name);
        }
    }

    // A wait holds every request of the update, not only the refused one:
    // A is refused at 0 s with `Retry-After: 3`, B asks at 1 s and starts
    // only when the wait is over.
    let clock = Arc::new(FakeClock::default());
    let config = PaceConfig {
        spacing: Duration::ZERO,
        ..PaceConfig::production()
    };
    let pacer = Arc::new(Pacer::new(config, clock.clone()));
    let starts = Arc::new(Mutex::new(Vec::new()));
    let task = |name: &'static str, delay: Duration, answers: Vec<(u16, Option<&'static str>)>| {
        let (pacer, clock, starts) = (Arc::clone(&pacer), Arc::clone(&clock), Arc::clone(&starts));
        let mut answers = answers.into_iter();
        tokio::spawn(async move {
            clock.sleep(delay).await;
            pacer
                .run(|| {
                    starts.lock().unwrap().push((name, clock.now()));
                    let (status, after) = answers.next().expect("no answers left");
                    async move { response(status, after) }
                })
                .await
        })
    };
    let tasks = vec![
        task("A", Duration::ZERO, vec![(429, Some("3")), (200, None)]),
        task("B", secs(1), vec![(200, None)]),
    ];
    for got in drive(&clock, tasks).await {
        assert_eq!(got.unwrap().status().as_u16(), 200, "two requests: status");
    }
    let mut starts = starts.lock().unwrap().clone();
    starts.sort();
    assert_eq!(
        starts,
        [("A", secs(0)), ("A", secs(3)), ("B", secs(3))],
        "two requests: B starts in A's wait"
    );
}
