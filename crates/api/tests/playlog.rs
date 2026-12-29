//! Spec 0035, the request and the reply: AC6, AC7. No real network.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use base64::Engine as _;
use serde_json::{Value, json};
use tidal_player_api::auth::{
    AuthConfig, AuthError, Authenticator, CLIENT_ID, MemoryStore, PKCE_CLIENT_ID, Session,
    SystemClock,
};
use tidal_player_api::playlog::{ClientInfo, PlayReporter, Reply, ReportError};
use tidal_player_core::playlog::{Action, ActionKind, PendingPlay, Play};
use tidal_player_core::{AudioQuality, TrackId};
use wiremock::matchers::{body_string_contains, header, method, path};
use wiremock::{Mock, MockServer, Request, ResponseTemplate};

fn jwt(claims: &Value) -> String {
    let part = |text: &str| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(text);
    format!(
        "{}.{}.FAKE-SIGNATURE",
        part("{}"),
        part(&claims.to_string())
    )
}

fn token(sid: &str) -> String {
    jwt(&json!({ "uid": 7, "cid": 4242, "sid": sid, "exp": 1 }))
}

fn reporter(server: &MockServer, access_token: &str) -> PlayReporter {
    reporter_at(&server.uri(), access_token)
}

fn reporter_at(base: &str, access_token: &str) -> PlayReporter {
    let session = Session {
        access_token: access_token.into(),
        refresh_token: "FAKE-REFRESH".into(),
        expires_at: SystemTime::now() + Duration::from_secs(3600),
        user_id: 7,
        country_code: "NO".into(),
    };
    let auth = Authenticator::new(
        AuthConfig::with_bases(base, base),
        Arc::new(MemoryStore::with_session(session.clone())),
        session,
        Arc::new(SystemClock),
    )
    .unwrap();
    let client = ClientInfo {
        version: "1.2.3".into(),
        os_name: "Linux".into(),
        os_version: "6.1.0-test".into(),
    };
    PlayReporter::new(Arc::new(auth), client)
}

fn play(n: u64, album: Option<u64>) -> PendingPlay {
    PendingPlay {
        event_id: format!("event-{n}"),
        session_id: format!("session-{n}"),
        play: Play {
            track: TrackId(1000 + n),
            album,
            quality: AudioQuality::HiResLossless,
            started_ms: 1_800_000_000_000,
            start_position_ms: 1_500,
            ended_ms: 1_800_000_040_000,
            end_position_ms: 38_250,
            actions: vec![
                Action {
                    at_ms: 1_800_000_010_000,
                    position_ms: 11_500,
                    kind: ActionKind::Stop,
                },
                Action {
                    at_ms: 1_800_000_013_250,
                    position_ms: 11_500,
                    kind: ActionKind::Start,
                },
            ],
        },
    }
}

/// The form's fields; a repeated one would be lost, so none may be.
fn fields(request: &Request) -> BTreeMap<String, String> {
    let body = String::from_utf8(request.body.clone()).unwrap();
    let url = reqwest::Url::parse(&format!("http://form.invalid/?{body}")).unwrap();
    let pairs: Vec<(String, String)> = url.query_pairs().into_owned().collect();
    let count = pairs.len();
    let fields: BTreeMap<_, _> = pairs.into_iter().collect();
    assert_eq!(fields.len(), count, "a field twice");
    fields
}

fn accepted(ids: &[&str]) -> String {
    let entries: String = ids
        .iter()
        .map(|id| {
            format!(
                "<SendMessageBatchResultEntry><Id>{id}</Id><MessageId>m</MessageId>\
                 </SendMessageBatchResultEntry>"
            )
        })
        .collect();
    batch(&entries)
}

fn batch(entries: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?>\
         <SendMessageBatchResponse xmlns=\"http://queue.amazonaws.com/doc/2012-11-05/\">\
         <SendMessageBatchResult>{entries}</SendMessageBatchResult>\
         <ResponseMetadata><RequestId>r</RequestId></ResponseMetadata>\
         </SendMessageBatchResponse>"
    )
}

/// AC6: every field of "Request format", for a play with an album and one
/// without.
#[tokio::test]
async fn ac6_batch_request_shape() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/event-batch"))
        .respond_with(ResponseTemplate::new(200).set_body_string(accepted(&["event-1", "event-2"])))
        .mount(&server)
        .await;
    let access = token("the-sid");
    let reply = reporter(&server, &access)
        .send(&[play(1, Some(55)), play(2, None)])
        .await
        .unwrap();
    assert_eq!(reply.accepted, ["event-1", "event-2"]);

    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(
        request.headers["authorization"].to_str().unwrap(),
        format!("Bearer {access}")
    );
    assert_eq!(
        request.headers["content-type"].to_str().unwrap(),
        "application/x-www-form-urlencoded"
    );
    let mut fields = fields(request);
    for (n, source, source_id) in [(1, "ALBUM", "55"), (2, "ITEM", "1002")] {
        let mut take = |name: &str| {
            fields
                .remove(&format!("SendMessageBatchRequestEntry.{n}.{name}"))
                .unwrap_or_else(|| panic!("no {name} of {n}"))
        };
        let track = format!("{}", 1000 + n);
        assert_eq!(take("Id"), format!("event-{n}"));
        assert_eq!(
            serde_json::from_str::<Value>(&take("MessageBody")).unwrap(),
            json!({
                "group": "play_log",
                "name": "playback_session",
                "version": 2,
                "ts": 1_800_000_040_000_u64,
                "uuid": format!("event-{n}"),
                "user": { "id": 7, "clientId": 4242, "sessionId": "the-sid" },
                "client": {
                    "token": "4242",
                    "deviceType": "desktop",
                    "version": "1.2.3",
                    "platform": "linux",
                },
                "payload": {
                    "playbackSessionId": format!("session-{n}"),
                    "startTimestamp": 1_800_000_000_000_u64,
                    "startAssetPosition": 1.5,
                    "isPostPaywall": true,
                    "productType": "TRACK",
                    "requestedProductId": track,
                    "actualProductId": track,
                    "actualAssetPresentation": "FULL",
                    "actualAudioMode": "STEREO",
                    "actualQuality": "HI_RES_LOSSLESS",
                    "sourceType": source,
                    "sourceId": source_id,
                    "actions": [
                        {
                            "timestamp": 1_800_000_010_000_u64,
                            "assetPosition": 11.5,
                            "actionType": "PLAYBACK_STOP",
                        },
                        {
                            "timestamp": 1_800_000_013_250_u64,
                            "assetPosition": 11.5,
                            "actionType": "PLAYBACK_START",
                        },
                    ],
                    "endTimestamp": 1_800_000_040_000_u64,
                    "endAssetPosition": 38.25,
                },
            })
        );
        assert_eq!(take("MessageAttribute.1.Name"), "Name");
        assert_eq!(
            take("MessageAttribute.1.Value.StringValue"),
            "playback_session"
        );
        assert_eq!(take("MessageAttribute.1.Value.DataType"), "String");
        assert_eq!(take("MessageAttribute.2.Name"), "Headers");
        assert_eq!(take("MessageAttribute.2.Value.DataType"), "String");
        let mut headers: Value =
            serde_json::from_str(&take("MessageAttribute.2.Value.StringValue")).unwrap();
        let sent = headers["requested-sent-timestamp"].take();
        let sent: u64 = sent.as_str().unwrap().parse().unwrap();
        assert!(sent > 1_700_000_000_000, "{sent}");
        assert_eq!(
            headers,
            json!({
                "app-name": "tidal-player",
                "app-version": "1.2.3",
                "os-name": "Linux",
                "os-version": "6.1.0-test",
                "consent-category": "NECESSARY",
                "requested-sent-timestamp": null,
                "authorization": access,
                "client-id": PKCE_CLIENT_ID,
            })
        );
    }
    assert!(fields.is_empty(), "more fields: {:?}", fields.keys());
}

/// AC6: after a `401` the whole form is made again from the new token, and
/// from the client it was refreshed under.
#[tokio::test]
async fn ac6_new_token_new_form() {
    let server = MockServer::start().await;
    let (old, new) = (token("old"), token("new"));
    Mock::given(path("/event-batch"))
        .and(header("authorization", format!("Bearer {old}").as_str()))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    Mock::given(path("/event-batch"))
        .and(header("authorization", format!("Bearer {new}").as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_string(accepted(&["event-1"])))
        .mount(&server)
        .await;
    Mock::given(path("/token"))
        .and(body_string_contains(PKCE_CLIENT_ID))
        .respond_with(
            ResponseTemplate::new(400).set_body_json(json!({ "error": "invalid_client" })),
        )
        .mount(&server)
        .await;
    Mock::given(path("/token"))
        .and(body_string_contains(CLIENT_ID))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "access_token": new, "expires_in": 3600 })),
        )
        .mount(&server)
        .await;
    let reply = reporter(&server, &old).send(&[play(1, None)]).await;
    assert_eq!(reply.unwrap().accepted, ["event-1"]);
    let requests = server.received_requests().await.unwrap();
    let last = String::from_utf8(requests.last().unwrap().body.clone()).unwrap();
    assert!(last.contains(&new) && !last.contains(&old));
    assert!(last.contains(CLIENT_ID) && !last.contains(PKCE_CLIENT_ID));
}

/// AC7: only what the reply lists is settled.
#[tokio::test]
async fn ac7_keeps_what_was_not_confirmed() {
    let fault = |id: &str, fault: &str| {
        format!(
            "<BatchResultErrorEntry><Id>{id}</Id><Code>InvalidMessage</Code>\
             <SenderFault>{fault}</SenderFault></BatchResultErrorEntry>"
        )
    };
    let ok = |accepted: &[&str], refused: &[&str]| {
        let owned = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect();
        Ok(Reply {
            accepted: owned(accepted),
            refused: owned(refused),
        })
    };
    let rows = [
        (
            "both",
            200,
            accepted(&["event-1", "event-2"]),
            ok(&["event-1", "event-2"], &[]),
        ),
        (
            "one listed",
            200,
            accepted(&["event-2"]),
            ok(&["event-2"], &[]),
        ),
        (
            "the sender's fault",
            200,
            batch(&fault("event-1", "true")),
            ok(&[], &["event-1"]),
        ),
        (
            "Tidal's fault",
            200,
            batch(&fault("event-1", "false")),
            ok(&[], &[]),
        ),
        ("an empty reply", 200, String::new(), ok(&[], &[])),
        (
            "a login page",
            200,
            "<html><body>Welcome to the Wi-Fi</body></html>".into(),
            ok(&[], &[]),
        ),
        ("not XML", 200, "{\"ok\":true}".into(), ok(&[], &[])),
        (
            "cut off after an entry",
            200,
            accepted(&["event-1"])
                .split("<ResponseMetadata>")
                .next()
                .unwrap()
                .into(),
            ok(&[], &[]),
        ),
        (
            "500",
            500,
            accepted(&["event-1"]),
            Err(ReportError::Http(500)),
        ),
        ("400", 400, String::new(), Err(ReportError::Http(400))),
        (
            "another 2xx",
            202,
            accepted(&["event-1"]),
            Err(ReportError::Http(202)),
        ),
    ];
    for (name, status, body, want) in rows {
        let server = MockServer::start().await;
        Mock::given(path("/event-batch"))
            .respond_with(ResponseTemplate::new(status).set_body_string(body))
            .mount(&server)
            .await;
        let got = reporter(&server, &token("s"))
            .send(&[play(1, Some(5)), play(2, Some(5))])
            .await;
        assert_eq!(got, want, "{name}");
    }

    // A token without what the events need: nothing is sent.
    for bad in [
        "FAKE-ACCESS".into(),
        jwt(&json!({ "uid": 7, "cid": 1 })),
        "a.!.c".into(),
    ] {
        let server = MockServer::start().await;
        let got = reporter(&server, &bad).send(&[play(1, None)]).await;
        assert_eq!(got, Err(ReportError::Token), "{bad}");
        assert!(server.received_requests().await.unwrap().is_empty());
    }
}

/// AC9: what is logged of a failure has no address and nothing of the
/// request.
#[tokio::test]
async fn ac9_errors_say_nothing_private() {
    // Nothing listens on the discard port.
    let reporter = reporter_at("http://127.0.0.1:9", &token("s"));
    let error = reporter.send(&[play(1, None)]).await.unwrap_err();
    assert!(matches!(error, ReportError::Auth(AuthError::Transport(_))));
    assert_eq!(error.to_string(), "network error talking to Tidal");
}
