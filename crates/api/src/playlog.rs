//! Reporting plays to Tidal (spec 0035): the `playback_session` events of
//! finished plays, in the form batch Tidal's event collector takes, and
//! what its reply says of each. The format is the spec's "Request format".
//!
//! The request holds the access token and what was listened to: neither an
//! error nor a log line may quote it or the reply.

use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use quick_xml::events::Event;
use quick_xml::reader::Reader;
use serde::Deserialize;
use serde_json::{Value, json};
use tidal_player_core::playlog::{Action, ActionKind, PendingPlay};

use crate::auth::{AuthError, Authenticator};

/// The most events in one request.
pub const MAX_BATCH: usize = 10;
/// How long the request may take.
pub const REPORT_TIMEOUT: Duration = Duration::from_secs(10);

const EVENT_NAME: &str = "playback_session";
const APP_NAME: &str = "tidal-player";

/// The program and the machine, as the events name them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientInfo {
    /// tidal-player's version.
    pub version: String,
    /// `Linux`.
    pub os_name: String,
    pub os_version: String,
}

/// What the reply says of a batch, by event ID. A play in neither list was
/// not confirmed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reply {
    pub accepted: Vec<String>,
    /// The sender's fault: refused again if sent again.
    pub refused: Vec<String>,
}

/// Why nothing of a batch was confirmed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReportError {
    #[error("the access token lacks a field the report needs")]
    Token,
    #[error("Tidal answered HTTP {0}")]
    Http(u16),
    /// No URL, which the log never has.
    #[error("{}", auth_reason(.0))]
    Auth(#[from] AuthError),
}

fn auth_reason(error: &AuthError) -> String {
    match error {
        AuthError::Transport(_) => "network error talking to Tidal".into(),
        other => other.to_string(),
    }
}

/// Sends plays with the player's login.
#[derive(Debug, Clone)]
pub struct PlayReporter {
    auth: Arc<Authenticator>,
    client: ClientInfo,
}

impl PlayReporter {
    pub fn new(auth: Arc<Authenticator>, client: ClientInfo) -> Self {
        Self { auth, client }
    }

    /// Sends one batch, of at most [`MAX_BATCH`] plays.
    pub async fn send(&self, _plays: &[PendingPlay]) -> Result<Reply, ReportError> {
        Ok(Reply::default())
    }
}
