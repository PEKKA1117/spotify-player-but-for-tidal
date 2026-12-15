//! Pacing and `429` waits of an artist-tracking update (spec 0034 "Pacing
//! and `429`"): one [`Pacer`] per update, behind a [`Clock`] seam.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::Semaphore;

use crate::ApiResponse;
use crate::auth::AuthError;

type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// How an update's requests are paced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaceConfig {
    /// Requests in flight at once.
    pub in_flight: usize,
    /// The least time between two starts.
    pub spacing: Duration,
    /// The longest wait a `Retry-After` is obeyed for.
    pub retry_cap: Duration,
    /// The waits of the 1st, 2nd, ... refusal without a `Retry-After`; a
    /// refusal past the last fails the request.
    pub backoff: Vec<Duration>,
}

impl PaceConfig {
    /// What the player uses (spec 0034 decision 7).
    pub fn production() -> Self {
        Self {
            in_flight: 4,
            spacing: Duration::from_millis(250),
            retry_cap: Duration::from_secs(30),
            backoff: [2, 4, 8].map(Duration::from_secs).to_vec(),
        }
    }
}

/// Time, as the pacer needs it.
pub(crate) trait Clock: Send + Sync {
    /// Time since the clock's origin.
    fn now(&self) -> Duration;
    /// Returns after `wait`.
    fn sleep(&self, wait: Duration) -> BoxFuture<()>;
}

/// The wait after the `refusal`-th (1-based) `429` of a request: its
/// `Retry-After` in seconds (at most the cap), else the backoff step;
/// `None` when the request is out of retries.
pub(crate) fn wait_for(
    config: &PaceConfig,
    refusal: usize,
    retry_after: Option<&str>,
) -> Option<Duration> {
    let step = config.backoff.get(refusal.checked_sub(1)?)?;
    let told = retry_after
        .and_then(|text| text.trim().parse::<u64>().ok())
        .map(Duration::from_secs);
    Some(told.map_or(*step, |wait| wait.min(config.retry_cap)))
}

/// The real time.
struct TokioClock(Instant);

impl Clock for TokioClock {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }

    fn sleep(&self, wait: Duration) -> BoxFuture<()> {
        Box::pin(tokio::time::sleep(wait))
    }
}

/// When the next request may start.
#[derive(Debug, Default)]
struct Gate {
    /// A start was at `next - spacing`.
    next: Duration,
    /// No start before this, for a `429`'s wait.
    blocked_until: Duration,
}

/// Paces the requests of one update.
pub(crate) struct Pacer {
    config: PaceConfig,
    clock: Arc<dyn Clock>,
    places: Semaphore,
    gate: Mutex<Gate>,
}

impl std::fmt::Debug for Pacer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pacer").finish_non_exhaustive()
    }
}

impl Pacer {
    /// A pacer on the real time.
    pub(crate) fn real(config: PaceConfig) -> Self {
        Self::new(config, Arc::new(TokioClock(Instant::now())))
    }

    pub(crate) fn new(config: PaceConfig, clock: Arc<dyn Clock>) -> Self {
        Self {
            places: Semaphore::new(config.in_flight.max(1)),
            config,
            clock,
            gate: Mutex::default(),
        }
    }

    /// Sends one request through the pacing; a `429` is waited out and the
    /// request sent again, until [`wait_for`] gives up, and then the `429`
    /// is the answer. Anything else is the answer at once.
    pub(crate) async fn run<F, Fut>(&self, mut send: F) -> Result<ApiResponse, AuthError>
    where
        F: FnMut() -> Fut,
        Fut: Future<Output = Result<ApiResponse, AuthError>>,
    {
        let mut refusals = 0;
        loop {
            let response = {
                let _place = self.places.acquire().await;
                self.wait_for_start().await;
                send().await?
            };
            if response.status().as_u16() != 429 {
                return Ok(response);
            }
            refusals += 1;
            let retry_after = response.header("retry-after");
            let wait = wait_for(&self.config, refusals, retry_after);
            tracing::debug!(refusals, ?retry_after, ?wait, "rate limited (429)");
            let Some(wait) = wait else {
                return Ok(response);
            };
            let until = self.clock.now() + wait;
            let mut gate = self.gate.lock().unwrap_or_else(|e| e.into_inner());
            gate.blocked_until = gate.blocked_until.max(until);
        }
    }

    /// Returns when a request may start, and counts it as started.
    async fn wait_for_start(&self) {
        loop {
            let wait = {
                let mut gate = self.gate.lock().unwrap_or_else(|e| e.into_inner());
                let now = self.clock.now();
                let earliest = gate.next.max(gate.blocked_until);
                if now >= earliest {
                    gate.next = now + self.config.spacing;
                    return;
                }
                earliest - now
            };
            self.clock.sleep(wait).await;
        }
    }
}

#[cfg(test)]
mod tests;
