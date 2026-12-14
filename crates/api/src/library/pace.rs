//! Pacing and `429` waits of an artist-tracking update (spec 0034 "Pacing
//! and `429`"): one [`Pacer`] per update, behind a [`Clock`] seam.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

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
    let _ = (config, refusal, retry_after);
    None
}

/// Paces the requests of one update.
pub(crate) struct Pacer {
    _config: PaceConfig,
    _clock: Arc<dyn Clock>,
}

impl std::fmt::Debug for Pacer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pacer").finish_non_exhaustive()
    }
}

impl Pacer {
    pub(crate) fn new(config: PaceConfig, clock: Arc<dyn Clock>) -> Self {
        Self {
            _config: config,
            _clock: clock,
        }
    }

    /// Sends one request through the pacing; a `429` is waited out and the
    /// request sent again.
    pub(crate) async fn run<F, Fut>(&self, mut send: F) -> Result<ApiResponse, AuthError>
    where
        F: FnMut() -> Fut,
        Fut: Future<Output = Result<ApiResponse, AuthError>>,
    {
        send().await
    }
}

#[cfg(test)]
mod tests;
