# 0035 — Reporting plays to Tidal

English | [正體中文](zh-TW/0035-report-plays.md)

- **Status**: implemented (2026-12-29; approved 2026-12-29; draft 2026-12-27)
- **Owner**: primary session
- **Issue**: [#134](https://github.com/PEKKA1117/spotify-player-but-for-tidal/issues/134)
- **Depends on**: 0002 (implemented: login), 0003 (implemented: the engine), 0004 (implemented: the queue), 0008 (implemented: `app.toml`), 0009 (implemented: the state directory), 0025 (implemented: how the runtime knows what a track does), 0027 (implemented: the log)
- **User docs**: [`docs/playback.md`](../playback.md), [`docs/config.md`](../config.md), `examples/app.toml`, `README.md`, and their zh-TW copies

## Context

tidal-player only asks Tidal for streams; it never says "this track was listened to". Tracks played with it therefore stay out of *Recently played*, and Tidal's recommendations cannot use them. The official players send a `playback_session` event besides. python-tidal's PR #415 (not merged) does the same after Tidal's open-source SDKs; this spec takes it as a reference, and the request that was tried against the live service as the authority on the format.

## Behaviour

`app.toml` gains `report_plays` (environment `TIDAL_PLAYER_REPORT_PLAYS`, `on`/`off`), `false` by default.

When it is on, the process that really plays (the standalone TUI, the daemon, `play`) records a play each time a track stops playing: it ended, was skipped or stopped, the queue was replaced, or the player shut down. It counts when at least 30 s were heard; for a track shorter than 30 s, its length less 1 s. Paused and buffering time does not count.

A play holds the track, when and where in the track it began and ended, the pauses and seeks between, and the quality Tidal granted. The source is always the track's album, wherever it was played from. Only a track without an album names itself as the source.

Sending happens in the background: it never touches playback, and a failure shows nothing on screen, only a line in the log. What was not sent is kept in the state directory and tried again when the next play is recorded or the player next starts.

## Acceptance criteria

- **AC1** (gate, passed 2026-12-29): a play really heard, sent with tidal-player's own login and the album as its source, shows up in the official app's *Recently played*
- **AC2**: `report_plays` is off by default. While off, no request is sent and no file is made. A wrong value is an error at start, as 0008 does
- **AC3**: less than the threshold is not recorded; paused and buffering time does not count
- **AC4**: pauses, resumes and seeks are recorded as actions; a seek is a stop at the old position and a start at the new one
- **AC5**: at most one play per playthrough; repeat-track gives one per round; a gapless change ends the play before it
- **AC6**: the request is a form batch (`SendMessageBatch`) of at most 10 events named `playback_session`, with the fields of "Request format". The source is the album, or the track when it has none. The user fields come from the access token; the client fields say tidal-player and the operating system as they are, never an official app
- **AC7**: what the reply lists as taken is removed; what it calls the sender's fault (`SenderFault`) is dropped with a line in the log; anything else (not listed, not the expected format, a network error, a `5xx`) is kept
- **AC8**: unsent plays are in `plays.json`, written to a temporary file and renamed. Beyond 14 days or 500 plays the oldest go. A file that cannot be understood is renamed `plays.json.bad` and the player starts as usual
- **AC9**: sending holds up neither playback nor keys; no token and no request content appears in the log
- **AC10**: shutting down saves the current play first; the next start sends it
- **AC11**: `tidal-player logout` deletes `plays.json`
- **AC12**: an attached TUI reports nothing: a play is not repeated because several clients show it
- **AC13**: the user docs say that it is off by default, that turning it on sends what you listen to and your operating system to Tidal, and that this is not an official client

## Request format

What the live service took on 2026-12-29. `POST https://ec.tidal.com/api/event-batch` with `Authorization: Bearer <access token>` and an `application/x-www-form-urlencoded` body. The fields of event N, from 1, start with `SendMessageBatchRequestEntry.N.`:

| Field | Value |
|---|---|
| `Id` | the event's UUID |
| `MessageBody` | the event as JSON (below) |
| `MessageAttribute.1.Name` | `Name` |
| `MessageAttribute.1.Value.StringValue` | `playback_session` |
| `MessageAttribute.1.Value.DataType` | `String` |
| `MessageAttribute.2.Name` | `Headers` |
| `MessageAttribute.2.Value.StringValue` | the headers as JSON (below) |
| `MessageAttribute.2.Value.DataType` | `String` |

`MessageBody` (`<…>` describes a value; times and positions are JSON numbers):

```json
{
  "group": "play_log",
  "name": "playback_session",
  "version": 2,
  "ts": "<as endTimestamp>",
  "uuid": "<as Id>",
  "user": {
    "id": "<the token's uid, as it is>",
    "clientId": "<the token's cid, as it is>",
    "sessionId": "<the token's sid, as it is>"
  },
  "client": {
    "token": "<the token's cid, as a string>",
    "deviceType": "desktop",
    "version": "<tidal-player's version>",
    "platform": "<the operating system in lower case: linux>"
  },
  "payload": {
    "playbackSessionId": "<a UUID per play>",
    "startTimestamp": "<Unix milliseconds>",
    "startAssetPosition": 0.0,
    "isPostPaywall": true,
    "productType": "TRACK",
    "requestedProductId": "<track ID, a string>",
    "actualProductId": "<track ID, a string>",
    "actualAssetPresentation": "FULL",
    "actualAudioMode": "STEREO",
    "actualQuality": "<the granted quality: LOSSLESS>",
    "sourceType": "ALBUM",
    "sourceId": "<Track.album.id, a string>",
    "actions": [
      {
        "timestamp": "<Unix milliseconds>",
        "assetPosition": 12.672,
        "actionType": "PLAYBACK_STOP"
      }
    ],
    "endTimestamp": "<Unix milliseconds>",
    "endAssetPosition": "<seconds>"
  }
}
```

`actionType` is `PLAYBACK_STOP` or `PLAYBACK_START`. Without an album, `sourceType` is `ITEM` and `sourceId` the track ID. The player plays stereo streams only (0003), so `actualAudioMode` is always `STEREO`.

The headers, all strings:

```json
{
  "app-name": "tidal-player",
  "app-version": "<tidal-player's version>",
  "os-name": "<the operating system: Linux>",
  "os-version": "<its version; the kernel release on Linux>",
  "consent-category": "NECESSARY",
  "requested-sent-timestamp": "<Unix milliseconds>",
  "authorization": "<the access token, without Bearer>",
  "client-id": "<the client the token was refreshed under; the PKCE client when tried>"
}
```

The reply is XML: `200` with a `SendMessageBatchResultEntry` (its `Id`) per event taken, and a `BatchResultErrorEntry` (`Id`, `SenderFault`) per event refused.

## Edge cases & errors

- The session expired: kept, sent after a new login
- The access token lacks a needed field: not sent, one line in the log
- The system clock is changed: how long was heard is measured on the monotonic clock
- The program crashes: the play in progress is lost, the saved ones are not
- The track has no known length: the threshold is 30 s
- `play` of one track ID with `report_plays` on asks for the track's metadata, or its album would not be known; when that request fails the track plays as before and is its own source

## Test plan

| AC | Test | Asserts | Red failure |
|---|---|---|---|
| AC1 | By hand | The official app's *Recently played* shows it. Needs a real account, so no automated test. Passed 2026-12-29 | — |
| AC2 | `crates/app/src/config/tests.rs` :: `ac2_report_plays_defaults_off`; `crates/app/tests/daemon.rs` :: `ac2_off_sends_and_writes_nothing` | The default, the file, the variable, wrong values; a daemon with it off sends nothing and makes no file | The setting is ignored |
| AC3 | `crates/core/src/playlog/tests.rs` :: `ac3_counts_only_listened_time` | The threshold, pauses, buffering | Nothing is recorded |
| AC4 | `crates/core/src/playlog/tests.rs` :: `ac4_records_pause_and_seek` | The actions' order, times and positions | Nothing is recorded |
| AC5 | `crates/core/src/playlog/tests.rs` :: `ac5_one_play_per_playthrough` | Repeat, gapless, skip, stop, a replaced queue | Nothing is recorded |
| AC6 | `crates/api/tests/playlog.rs` :: `ac6_batch_request_shape` | The request at a mock server, with and without an album | No request |
| AC7 | `crates/api/tests/playlog.rs` :: `ac7_keeps_what_was_not_confirmed` | Every kind of reply | Nothing is confirmed |
| AC8 | `crates/app/src/player/report/tests.rs` :: `ac8_persists_unsent` | The file, its limits, a bad file | No file |
| AC9 | `crates/app/src/player/report/tests.rs` :: `ac9_sending_never_blocks_or_leaks` | A sender that never answers; the log's lines | Nothing is sent |
| AC10 | `crates/app/src/player/report/tests.rs` :: `ac10_saves_on_shutdown` | A shutdown while a request hangs, then the next start | No file |
| AC11 | `crates/app/tests/daemon.rs` :: `ac11_logout_removes_plays` | The files are gone | They remain |
| AC12 | `crates/app/tests/daemon.rs` :: `ac12_attached_tui_does_not_report` | One event with a daemon and two clients, all with it on | No event |
| AC13 | `crates/app/tests/docs.rs` :: `ac13_report_plays_documented` | The setting and the three statements, in both languages | No table row |

## Crate placement

- `tidal-player-core`: `playlog`, pure. It takes the state changes the 0025 hook takes (`Transition`) and the time, and gives finished plays
- `tidal-player-api`: `playlog`, building the request and reading the reply; `Authenticator` gains the request whose body holds the token
- The binary: `player/report.rs` keeps, saves and sends in the background, called from `player/runtime.rs`; the setting is in `config` and `settings`

## Facts vs. assumptions

**Read in the code** (2026-12-27, master `87c3842`)

- The program talks to Tidal's login, API and image hosts, and writes only for the login, the collection and playlists. Nothing reports plays

**Tried against the live service** (2026-12-29, PKCE client)

- Track 348841508 with `ITEM` as the source: `200`, but the maintainer did not see it in the official app's *Recently played*. With `ALBUM`: it showed up. Each once
- So a `200` does not mean the play counted; only *Recently played* does
- Playing with tidal-player without reporting does not put the track there: checked before both sends
- Track 317201496, played in real time with a pause and a seek (four actions), sent from Rust with `ALBUM`: `200`, and the album was first in the *Recently played* of Tidal's home feed 10 s later. The feed is what 0024's *Home* reads
- The finished feature: a daemon with `report_plays = true` played track 348841508 in real time for 35 s with a pause and was stopped while it played. `plays.json` held the play; the next start sent it and removed the file, and the album went to the top of the same feed
- The same feed also had `TRACK` 348841508. It may be the earlier `ITEM` play, shown there though the app did not show it; nobody checked. The decision does not depend on it
- The access token has `uid`, `cid` (numbers) and `sid` (a string)
- ALSA's `null` device does not run in real time (39 s of a track in 13 s), so a play on it is not a play and must not be sent to Tidal

**Assumed**

- The 30 s threshold, the 14 days, 10 events per batch and the reply to a refused event: from python-tidal's reading of the official SDKs
- Not tried live: several events in one batch, a start position other than 0, a token of the device-flow client, a play from a playlist reported as its album's
- Tidal takes a repeated event UUID once, so sending again what a lost reply had confirmed does not count twice
- Whether it changes recommendations or what artists are paid: unknown

What "Request format" does not cover was taken from python-tidal PR #415, `tidalapi/playlog.py`.

## Decisions

1. **On or off by default**: off (2026-12-29). It sends what you listen to, from a client that is not official. Lost: on
2. **The source**: the track's album, else the track (2026-12-29). A track reported as its own source was not seen in *Recently played*; the album's ID is in the track's metadata, so this does not wait for #53. The cost: a track heard from a playlist counts as its album's. Lost: the track always; waiting for the queue to know its context
3. **What could not be sent**: saved and sent later (2026-12-29), at the cost of a file and the retries. Lost: dropped

## Out of scope

- Plays from before the setting was turned on
- Videos
- Last.fm and other scrobbling (the 0025 hook does it)
- Showing *Recently played* in the player (#68, not planned)

## Implementation notes

- Buffering is recorded as pausing is: a stop and a start at the same position. It is silence too, and the format has no other word for it
- A play begins when the track is first heard, not when it is loaded. Its times are the wall clock at that moment plus what the monotonic clock says has passed, so setting the clock in between bends nothing. The monotonic clock stands still while the machine sleeps: a play that spans a suspend ends earlier for Tidal than it did
- A play that ended by itself ends at the track's length; one that was stopped, at the last position known before the stop
- One round of sending goes through what is kept in batches of 10 and stops at the first that fails. A round starts with the player and with each recorded play; there is no timer
- `plays.json` is removed when nothing is left in it. Each play keeps its event and session IDs there, so sending it again is the same event
- Shutting down waits up to 2 s for the last save, never for the sending. `play` does so too when its queue runs out, so the play of a single track usually goes out at the next start of a player with `report_plays` on
- `Authenticator::post_event` builds the form anew after a `401`, because the token is in it
- `logout` cannot reach into a running player: that one writes `plays.json` again at its next change, as with `playback.json` (0009). And a login over another account without `logout` first sends the earlier account's plays as the new one's: the file does not say whose they are
- In debug builds `TIDAL_PLAYER_API_BASE` moves the collector too (`<base>/event-batch`), so no test reaches Tidal's
