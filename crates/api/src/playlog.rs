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
    pub async fn send(&self, plays: &[PendingPlay]) -> Result<Reply, ReportError> {
        let response = self
            .auth
            .post_event(
                |token, client_id| {
                    let claims = Claims::of(token).ok_or(ReportError::Token)?;
                    let headers = headers(&self.client, token, client_id, unix_ms());
                    Ok::<_, ReportError>(form(&self.client, &claims, &headers, plays))
                },
                REPORT_TIMEOUT,
            )
            .await?;
        if response.status().as_u16() != 200 {
            return Err(ReportError::Http(response.status().as_u16()));
        }
        Ok(read_reply(response.body()))
    }
}

fn unix_ms() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis())
}

/// What the events repeat of the access token, as the token has it.
#[derive(Deserialize)]
struct Claims {
    uid: Value,
    cid: Value,
    sid: Value,
}

impl Claims {
    /// From a JWT; `None` when it is none or lacks one of them.
    fn of(token: &str) -> Option<Self> {
        let payload = token.split('.').nth(1)?.trim_end_matches('=');
        let claims: Self = serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).ok()?).ok()?;
        [&claims.uid, &claims.cid, &claims.sid]
            .iter()
            .all(|claim| claim.is_number() || claim.is_string())
            .then_some(claims)
    }
}

/// The batch's form fields: an SQS `SendMessageBatch` without its `Action`.
fn form(
    client: &ClientInfo,
    claims: &Claims,
    headers: &str,
    plays: &[PendingPlay],
) -> Vec<(String, String)> {
    let mut fields = Vec::with_capacity(plays.len() * 8);
    for (index, pending) in plays.iter().enumerate() {
        for (name, value) in [
            ("Id", pending.event_id.as_str()),
            ("MessageBody", &message(client, claims, pending).to_string()),
            ("MessageAttribute.1.Name", "Name"),
            ("MessageAttribute.1.Value.StringValue", EVENT_NAME),
            ("MessageAttribute.1.Value.DataType", "String"),
            ("MessageAttribute.2.Name", "Headers"),
            ("MessageAttribute.2.Value.StringValue", headers),
            ("MessageAttribute.2.Value.DataType", "String"),
        ] {
            let name = format!("SendMessageBatchRequestEntry.{}.{name}", index + 1);
            fields.push((name, value.to_owned()));
        }
    }
    fields
}

fn message(client: &ClientInfo, claims: &Claims, pending: &PendingPlay) -> Value {
    let cid = match &claims.cid {
        Value::String(cid) => cid.clone(),
        other => other.to_string(),
    };
    json!({
        "group": "play_log",
        "name": EVENT_NAME,
        "version": 2,
        "ts": pending.play.ended_ms,
        "uuid": pending.event_id,
        "user": { "id": claims.uid, "clientId": claims.cid, "sessionId": claims.sid },
        "client": {
            "token": cid,
            "deviceType": "desktop",
            "version": client.version,
            "platform": client.os_name.to_lowercase(),
        },
        "payload": payload(pending),
    })
}

fn payload(pending: &PendingPlay) -> Value {
    let play = &pending.play;
    let track = play.track.to_string();
    // A track reported as its own source does not reach *Recently played*
    // (spec 0035 decision 2).
    let (source, source_id) = match play.album {
        Some(album) => ("ALBUM", album.to_string()),
        None => ("ITEM", track.clone()),
    };
    json!({
        "playbackSessionId": pending.session_id,
        "startTimestamp": play.started_ms,
        "startAssetPosition": seconds(play.start_position_ms),
        "isPostPaywall": true,
        "productType": "TRACK",
        "requestedProductId": track,
        "actualProductId": track,
        "actualAssetPresentation": "FULL",
        // The only mode the resolver lets through (spec 0003).
        "actualAudioMode": "STEREO",
        "actualQuality": play.quality.tidal_name(),
        "sourceType": source,
        "sourceId": source_id,
        "actions": play.actions.iter().map(action).collect::<Vec<_>>(),
        "endTimestamp": play.ended_ms,
        "endAssetPosition": seconds(play.end_position_ms),
    })
}

fn action(action: &Action) -> Value {
    json!({
        "timestamp": action.at_ms,
        "assetPosition": seconds(action.position_ms),
        "actionType": match action.kind {
            ActionKind::Start => "PLAYBACK_START",
            ActionKind::Stop => "PLAYBACK_STOP",
        },
    })
}

fn seconds(ms: u64) -> f64 {
    ms as f64 / 1000.0
}

fn headers(client: &ClientInfo, token: &str, client_id: &str, now_ms: u128) -> String {
    json!({
        "app-name": APP_NAME,
        "app-version": client.version,
        "os-name": client.os_name,
        "os-version": client.os_version,
        "consent-category": "NECESSARY",
        "requested-sent-timestamp": now_ms.to_string(),
        "authorization": token,
        "client-id": client_id,
    })
    .to_string()
}

/// The entries of a `SendMessageBatchResponse`. Anything else (a Wi-Fi
/// login page, a cut-off reply) confirms nothing.
fn read_reply(body: &[u8]) -> Reply {
    parse_reply(body).unwrap_or_default()
}

fn parse_reply(body: &[u8]) -> Option<Reply> {
    let mut reader = Reader::from_reader(body);
    let mut reply = Reply::default();
    let mut root = false;
    // Whether the entry under way is a refusal, its ID and its fault.
    let mut entry: Option<(bool, String, String)> = None;
    let mut field = String::new();
    let mut open = 0usize;
    let mut buffer = Vec::new();
    loop {
        match reader.read_event_into(&mut buffer).ok()? {
            Event::Start(tag) => {
                open += 1;
                let name = tag.local_name().as_ref().to_owned();
                match name.as_str() {
                    "SendMessageBatchResponse" => root = true,
                    "SendMessageBatchResultEntry" => entry = Some(Default::default()),
                    "BatchResultErrorEntry" => {
                        entry = Some((true, String::new(), String::new()));
                    }
                    _ => {}
                }
                field = name;
            }
            Event::Text(text) => {
                if let Some((_, id, fault)) = &mut entry {
                    let into = match field.as_str() {
                        "Id" => id,
                        "SenderFault" => fault,
                        _ => continue,
                    };
                    into.push_str(text.trim());
                }
            }
            Event::End(tag) => {
                open = open.checked_sub(1)?;
                field.clear();
                let ends_entry = matches!(
                    tag.local_name().as_ref(),
                    "SendMessageBatchResultEntry" | "BatchResultErrorEntry"
                );
                if ends_entry && let Some((error, id, fault)) = entry.take() {
                    if !error {
                        reply.accepted.push(id);
                    } else if fault == "true" {
                        reply.refused.push(id);
                    }
                }
            }
            Event::Eof => return (root && open == 0).then_some(reply),
            _ => {}
        }
        buffer.clear();
    }
}
