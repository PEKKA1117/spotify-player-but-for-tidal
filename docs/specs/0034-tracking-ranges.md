# 0034 — Tracking ranges: one date per artist, whole catalogues, paced updates

English | [正體中文](zh-TW/0034-tracking-ranges.md)

- **Status**: implemented (2026-12-15); approved 2026-12-15 (the user accepted the draft as written); draft 2026-12-15
- **Owner**: tech-lead (primary session)
- **Issue**: [#130](https://github.com/PEKKA1117/spotify-player-but-for-tidal/issues/130)
- **Depends on**: 0032 (implemented: artist-tracking playlists; this spec replaces the parts listed under "Context"), 0005 (implemented: the socket's messages), 0006 (implemented: the library requests and their failures), 0008 (implemented: `app.toml`), 0012 (implemented: the filter), 0019 (implemented: questions), 0020 (implemented: the selection). 0033 (#126, the CLI, approved, not implemented) is revised to this spec after it lands (decision 12)
- **User docs**: [`docs/tui.md`](../tui.md) "Artist-tracking playlists" (the block, *Update contents…*, *Update contents from the start…*, the `a/s/n` question, progress); [`docs/config.md`](../config.md) `tracking_first_months`; `examples/app.toml`; `README.md`; their zh-TW copies

## Context

0032 gives a tracking playlist one baseline, `since:`, and its first update (`since: never`) looks back `tracking_first_months` months (default 3). #130 came from a real case: `TIDAL_PLAYER_TRACKING_FIRST_MONTHS=108` on a new MY FIRST STORY playlist offered 99 tracks (2017-12-11 → 2026-12-11), and the band's 47 tracks from before 2017-12 were never offered. Once that update was confirmed, `since:` moved to the fetched date, so widening the setting afterwards changed nothing. The month count is a guess, and it is wrong both for a new playlist meant to hold an artist's whole catalogue and for one that already holds a few of the artist's tracks.

Three more limits of 0032 come from the shared baseline:

- **An artist added later** (*Edit tracked artists…*, *Track in playlist…*) only gets what came out after the shared `since:`
- **A failed artist** loses the days of an update the others confirm: `since:` moves for everyone
- **Nothing can be updated for one artist alone**, and nothing can be dismissed: a confirm needs at least one track added

Long ranges make a fourth limit visible: the update has no pacing and does not wait on a `429` (0032 "Edge cases"). A whole catalogue is hundreds of requests.

This spec replaces, in 0032: the block's `since:` line and decision 14 (the format), decisions 2 and 22 and AC13 (the range and the setting), AC4's range rule, AC5's *Update contents* entry, AC8's request, AC10's question and the baseline it writes, and the `429` and "hundreds of releases" lines of "Edge cases". Everything else in 0032 holds.

## Behaviour

### The state block

```
Songs I like from these artists.

[tidal-player] New tracks by the artists below are added by tidal-player. Edit them there, not here.
artist: 5003258 2026-12-08 TryHardNinja
artist: 9320271 never Nico Collins
```

- **The notice line** is 0032's, unchanged
- **`artist:` lines**, one per tracked artist and at least one: the artist's ID, a space, the artist's **since** (`YYYY-MM-DD`, the fetched day of the last update confirmed or skipped for this artist, or `never`), a space, and the name. There is no `since:` line
- **0032's block is not read** (decision 13): a block with a `since:` line, or with an `artist:` line without a since, is broken, so its playlist is not tracking and its whole description is shown as text. *Track artists…* replaces it, as it replaces any broken block (0032)
- **Broken** as in 0032 (less its `since:` rules), plus: an `artist:` line whose second field is neither a real calendar day nor `never`; any `since:` line
- **Limits**: 0032's (50 artists, 4000 characters of the whole description as written)
- **New artists start at `never`**: *Track artists…*, *Edit tracked artists…*, *Track in playlist…* and its *New playlist…* write `never` for every artist they add and keep the since of artists already tracked

### An artist's range

Each tracked artist is read over its own range:

- **A date**: from that day, as 0032's baseline
- **`never`**: no lower bound, the whole catalogue: every page of the three lists to the end. With `tracking_first_months` set, from today minus that many months instead (0032's month arithmetic). The playlist's contents play no part in the range (decision 4)

The rest of 0032's *Update contents* (the three lists, what makes a release new, the tracks kept, dropping what is already in the playlist, repeats, order) is unchanged.

### Actions

An own tracking playlist's actions are *Update contents…*, *Update contents from the start…*, *Edit tracked artists…*, *Stop tracking*, in 0032's place.

### The Update popup

*Update contents…* opens the **Update** popup, titled `Update <title>`: a first row *All artists*, then the tracked artists in the block's order, each with its since on the right (`since 2026-12-08`, `never`). *Update contents from the start…* opens the same popup titled `Update <title> from the start`, where every row's right side says `from the start`.

- `space` checks or unchecks the artist under the cursor (not *All artists*); `/` filters (0012); `Esc` closes and sends nothing
- `Enter` updates the checked artists; with none checked, the row under the cursor: one artist, or every artist on *All artists*
- **One tracked artist**: no popup; the action updates that artist at once
- **From the start**: the request gives the chosen artists `never` as their since for this update only; the block is not changed until the update is confirmed or skipped

### Running an update

- The request carries the playlist and the chosen artists, each with its since (`never` from the start). Artists not chosen are not read and their since does not change
- `Looking for new tracks for <title>…` as in 0032, then, as the player reports progress, `Looking for new tracks for <title>… <done>/<total> releases`: `done` is the releases whose tracks were read, `total` the new releases found so far (it grows while the lists are read). The player reports at most once a second, and only to the client that asked
- **The answer** is 0032's, with these texts: `<date>` is the earliest first day of the chosen artists' ranges; when one of them has no lower bound the range is `all releases`:
  - `No new tracks for <title> since <date>` / `No new tracks for <title> in all releases`
  - The New tracks page's title: `New tracks for <title> · <N> tracks · since <date>` / `· all releases`

### Pacing and `429`

Only an update is paced; every other request is as before.

- **Pacing**: one pacer for the whole update (its lists, its releases' tracks and the playlist load): at most **4** requests in flight, and each request starts at least **250 ms** after the previous one started
- **`429`**: the pacer stops starting requests for the wait, then the refused request is sent again. The wait is the response's `Retry-After` in seconds, at most 30 s, or without one 2 s, then 4 s, then 8 s. A request refused a 4th time fails, and its artist is a failed artist (0032). Other failures are not retried
- A failed artist keeps its since (below), so the next update reads its range again
- **Beside other requests**: an update does not wait in, or hold up, its client's queue of library requests (0006 "Talking to the player" answers a client's requests one at a time): pages opened while it runs load as usual

### The New tracks page's confirm

`u` (`ConfirmUpdate`):

- **With a selection**: adds the selected tracks, as 0032
- **Without one**: asks `Add all <N> tracks to <title>, skip them all, or cancel? (a/s/n)`, `N` being the rows shown. `a` adds them (0032's `y`); `s` adds nothing and only rewrites the block; `n` or `Esc` sends nothing. The question is asked whatever `confirm_removals` says, as 0032's was
- **The block** (after the add, or at once for `s`): the playlist's header is read again and the block rewritten from it (user's text and artists as they are then), with the since of every artist that was **read** by this update (asked and not failed) set to the **fetched** date. Artists not asked, failed artists and artists added meanwhile keep theirs; artists removed meanwhile stay removed
- **Messages**: `Added <N> tracks to <title>` (0032), `Skipped <N> tracks for <title>`; a failed rewrite after an add is 0032's `Added <N> tracks to <title>, but its update date was not saved`, after a skip `The update date of <title> was not saved`; a block gone or broken by then is 0032's `…; it no longer tracks artists`. After `a` or `s` the page closes and leaves history as in 0032 AC10

### Setting

`tracking_first_months` (`app.toml`, `TIDAL_PLAYER_TRACKING_FIRST_MONTHS`): an integer 1–120, **unset by default**. Unset, an artist at `never` (or updated from the start) is read over its whole catalogue; set, over that many months at most. It no longer applies to artists with a date. An out-of-range value is still 0008's config error, and a file written for 0032 still loads (decision 7).

### Keys

- The Update popup's keys help rows: `space` `check / uncheck`, `enter` `update`, `esc` `cancel`
- No new command: `u` is still `ConfirmUpdate`; the `a/s/n` keys are the question's own, as `y/n` are

## Acceptance criteria

- **AC1** — The block (`tracking::parse`, `render`, `user_text`, table): the example above round-trips; an artist at `never` and at a date; each new broken form (a bad since, `2026-02-30`, a missing since with a name, 0032's block with a date and with `never`, a `since:` line anywhere) gives the whole text and `None` from `parse` and the text before the notice from `user_text`; 0032's other broken forms (an `artist:` without an ID, no artist, an extra line, a line after) still broken; an artist whose name starts with `never` or a date reads as that name; the limits at 50/51 artists and 4000/4001 characters with dated lines
- **AC2** — Advancing (`Tracking::advanced(read, fetched)`, table): the read artists' since becomes `fetched`; others keep theirs, `never` included; an ID in `read` that is not tracked is ignored; order and names unchanged
- **AC3** — Ranges (`tracking::range_start(since, cap, fetched)` and `is_new` with `Option<Date>`, table): a date gives itself, cap or not; `never` without a cap gives `None`; `never` with a cap gives `fetched` minus the cap; `is_new` with `None` accepts a release of any `releaseDate` whose `streamStartDate` is not after the fetched day, and still refuses one without `releaseDate`
- **AC4** — Fetching (`tidal-player-api`, recorded fixtures): each artist is read over its own range; an artist with `None` pages every list to its end (a page shorter than 50 or reaching the total) and asks every release's tracks; with a cap it stops as 0032; `Updates.range_start` is the earliest range start, `None` when one is unbounded; only the asked artists are read
- **AC5** — Pacing (`tidal-player-api::library::pace`, a fake clock): no more than 4 requests in flight; each start at least 250 ms after the previous start; a request finishing frees its place
- **AC6** — `429` (pacer unit table + recorded fixtures): `Retry-After: 3` waits 3 s, `Retry-After: 90` waits 30 s, none waits 2, 4, 8 s; no request starts during a wait; the 4th `429` fails the request and its artist is in `failed` while the others' candidates come back; a `5xx` is not retried
- **AC7** — Progress: the library client reports `(done, total)` as releases are found and read, the player sends `ServerMessage::LibraryProgress { id, done, total }` to the asking client only and at most once a second, the last report before the answer included; an update runs beside the client's other library requests, so a page asked while it runs is answered before it; the TUI's message row shows `… <done>/<total> releases` for the update with that `id` and ignores others
- **AC8** — The Update popup (table): the title, *All artists* then the artists with their since; `space` on an artist and not on *All artists*; `Enter` with checked artists, with none on an artist row, on *All artists*; `/` and `Esc`; one tracked artist opens no popup and sends the request; *from the start* sends every chosen artist at `never` and leaves the block as it is
- **AC9** — Actions (table): an own tracking playlist offers *Update contents…*, *Update contents from the start…*, *Edit tracked artists…*, *Stop tracking* in 0032's place; *Track artists…*, *Edit tracked artists…*, *Track in playlist…* and *New playlist…* write `never` for added artists and keep the others' since
- **AC10** — Confirm (table): `u` with a selection as 0032; without one the `a/s/n` question with the shown count; `a` adds all then rewrites the block; `s` sends no `AddToPlaylist` and one `EditPlaylist`; `n`/`Esc` sends nothing; the rewrite reads the header again and moves only read artists to the fetched date (failed, not asked and newly added keep theirs); the messages for each outcome; `a` and `s` close the page and drop it from history
- **AC11** — Texts (table): the answer's messages and the page title with a date range, an unbounded one and mixed artists (the earliest date, or `all releases`)
- **AC12** — Setting: `tracking_first_months` unset by default; 1–120 sets the cap; out of range is 0008's error; `TIDAL_PLAYER_TRACKING_FIRST_MONTHS` overrides it; `examples/app.toml` shows it commented out; the player passes `Option<u32>` to the library client
- **AC13** — Rendering and docs: snapshots at 80 × 24 of the Update popup, the popup from the start, and the New tracks page with `all releases`; `ac17_no_panic_any_size` gains the popup; `docs/tui.md` and `docs/config.md` describe the above, `examples/app.toml` matches, the zh-TW copies match; 0032 points here where this spec replaces it

## Edge cases & errors

- **A playlist tracked with 0032**: after the upgrade it is not tracking; its description shows the old block as text, and *Track artists…* (the old artists are not pre-checked) writes a new block at `never`. Release notes say so, and how to start again
- **A big first update**: a few hundred requests at 4 a second takes minutes. Progress shows it is working; other keys keep working; leaving the page does not stop it (0032). The answer opens the page whenever it comes
- **The connection drops during a long update**: as 0032, the update is forgotten and its page never opens; the block is unchanged
- **The same release in two artists' ranges**: fetched once (0032), counted once in `total`
- **Several hundred candidates**: one page; `a` adds them in chunks of 100 (0006 AC7)
- **A `429` on the playlist load**: retried as any request of the update; failing after the retries fails the update (0032: a failed playlist load fails the request)
- **Every chosen artist fails**: the update fails as in 0032; nothing is written
- **`s` with a kept filter**: `N` is the rows shown; skipping moves the dates the same way whatever is shown, since nothing is added
- **An artist removed from the block during the update** (another device): the rewrite does not bring it back
- **A Tidal limit tighter than the pacing**: the `429` waits absorb it; the update is slower, not wrong
- **A TUI and a daemon from different releases**: the request's shape changes, so they cannot run an update together; the release notes say to restart the daemon after upgrading, as for any protocol change

## Test plan

Each test is named after its criterion. Red is a failing assertion against stub bodies (the new `parse` arm finds no block, `advanced` returns its input, `range_start` returns the date it is given or `fetched`, the pacer lets everything through, the popup does not open, `s` does nothing); no `todo!()` and no compile errors.

| AC | Test (file :: name) | What it asserts | Expected red |
|----|---------------------|-----------------|--------------|
| AC1 | `crates/core/src/tracking/tests.rs` :: `ac1_block_with_dates` (table) | round trip, broken forms (0032's block among them), limits | stub reads no dated `artist:` line |
| AC2 | `crates/core/src/tracking/tests.rs` :: `ac2_advanced` (table) | only read artists move | stub returns its input |
| AC3 | `crates/core/src/tracking/tests.rs` :: `ac3_artist_range` (table) | date, `never`, cap; `is_new` with `None` | stub always gives the cap's date |
| AC4 | `crates/api/tests/tracking.rs` :: `ac4_fetch_ranges` (table, wiremock + fixtures) | per-artist ranges, paging to the end, `range_start` | stub stops at the first page |
| AC5 | `crates/api/src/library/pace.rs` :: `ac5_pacing` (fake clock) | in flight ≤ 4, 250 ms between starts | stub lets every request start at once |
| AC6 | `crates/api/src/library/pace.rs` :: `ac6_retry_waits` (table) + `crates/api/tests/tracking.rs` :: `ac6_rate_limited_artist` | waits, cap, 4th refusal, `5xx` | stub never retries |
| AC7 | `crates/api/tests/tracking.rs` :: `ac7_progress_reports` + `crates/app/src/player/runtime/tests.rs` :: `ac7_progress_forwarded`, `ac7_update_beside_other_requests` + `crates/core/src/ui/tracking/tests.rs` :: `ac7_progress_message` | reports, throttling, the asking client only, not queued, the message row | no report is sent |
| AC8 | `crates/core/src/ui/tracking/tests.rs` :: `ac8_update_popup` (table) | rows, keys, the request, one artist, from the start | the action sends the old request |
| AC9 | `crates/core/src/ui/tracking/tests.rs` :: `ac9_actions_and_new_artists` (table) | the actions; `never` for added artists | the old action list |
| AC10 | `crates/core/src/ui/tracking/tests.rs` :: `ac10_confirm_or_skip` (table) | the question, `a`, `s`, `n`, the rewrite, messages | the old `y/n` question |
| AC11 | `crates/core/src/ui/tracking/tests.rs` :: `ac11_range_texts` (table) | messages and title | the old `since <date>` text |
| AC12 | `crates/app/src/config/tests.rs` :: `ac12_tracking_first_months_cap` (table) + `crates/app/tests/examples.rs`'s defaults check | unset default, range, env | default 3 |
| AC13 | `crates/app/src/tui/render/tests.rs` :: `ac13_update_popup_80x24`, `ac13_update_popup_from_start_80x24`, `ac13_new_tracks_all_releases_80x24`, `ac17_no_panic_any_size` (new rows) + `crates/app/tests/docs.rs` :: `ac13_tracking_ranges_documented` | screens, sizes, docs | stub render has no popup; docs unchanged |

Checked by hand at acceptance, in tmux against the live API, on a throwaway playlist deleted afterwards: track two artists, one with a large catalogue; *Update contents…* → *All artists* shows progress and opens the page with `all releases`; `u` → `s`, and the block shows both artists at today; *Update contents from the start…* on the large one only; note whether a `429` came, its `Retry-After`, and how long the update took (assumption A6); `s c` on two rows and `u` adds them; *Edit tracked artists…* adds a third, at `never`.

## Crate placement

- `tidal-player-core::tracking`: `Tracking { artists: Vec<Tracked> }`, `Tracked { artist: ArtistRef, since: Option<Date> }`; `parse` reads the new form only (decision 13), `render` writes it; `Tracking::advanced`; `range_start(since, cap, fetched) -> Option<Date>`; `is_new(release, stream_start, range_start: Option<Date>, fetched)`
- `tidal-player-core::library`: `LibraryRequest::ArtistUpdates { uuid, artists: Vec<Tracked> }`; `Updates.range_start: Option<Date>`
- `tidal-player-core::protocol`: `ServerMessage::LibraryProgress { id, done: u32, total: u32 }`
- `tidal-player-api::library::pace` (new): the pacer (in-flight limit, spacing, the `429` wait) behind a clock seam, and the pure wait rule (`Retry-After` or the backoff step). The `429` error carries `Retry-After` when Tidal sends one
- `tidal-player-api::library::updates`: per-artist ranges, unbounded paging, every request through the pacer, progress through a callback the caller passes; `cap: Option<u32>` replaces `first_months`
- `tidal-player` (binary): `config`/`settings` `tracking_first_months: Option<u32>`; `player/runtime` forwards progress to the asking client, at most once a second; `tui/render` draws the Update popup
- `tidal-player-core::ui::tracking`: the Update popup, the two actions, the `a/s/n` question, the rewrite through `advanced`, the progress message
- `xtask layering`: no change

## Facts vs. assumptions

Verified (0032 "Facts", 2026-12-08): the three lists are newest first by `releaseDate`, and a release's date comes from the list it is found in, not from its tracks. Verified (code, 2026-12-15): no request of the library client is paced or retried, and a `429` is shown as `Tidal answered 429: try again in a moment` (0006).

Still assumed:

- A6: Tidal's rate limit for the API the player uses is unknown, as is whether its `429` carries `Retry-After`. 4 requests a second with at most 4 in flight is a guess below the limits other clients report. Checked at the hands-on run (a whole catalogue of a large artist); tightened if `429`s come. **Checked 2026-12-15** (hands-on run, the production pacer, debug log of every `429`): two artists from `never` (LiSA, Excel ⭑.ᐟ), 208 releases in 94 s, then LiSA alone from the start in 59 s: no `429` came, so whether one carries `Retry-After` is still unknown; the pacing stays as it is
- 0032's A1 (order past the first page) held on 2026-12-09; an unbounded read now depends on it for every page, not only the first few

## Decisions

Answered by the user on 2026-12-15, while designing #130:

1. **One date per artist** in the block (`artist: <id> <since> <name>`), no shared `since:`. *(Lost: one shared `since:` and a first-update rule only, the format unchanged; a `never` mark only for artists added later)*
2. **Reading the whole catalogue on request**: *Update contents from the start…*, every chosen artist at `never` for one update. *(Lost: a third since value `all` set per artist in the Tracked artists popup)*
3. **`tracking_first_months` stays as an optional cap**, unset by default, applying only to unbounded ranges. *(Lost: removed and ignored with a warning; removed and refused as unknown, which would stop a player whose `app.toml` sets it)*
4. **`never` means the whole catalogue; the playlist is never looked at.** A track in the playlist says nothing about which of the artist's older tracks the user wants: one found by chance and added long before tracking would cut off everything before it. *(Lost: starting from the newest of the artist's tracks in the playlist, matched by album ID against the artist's lists; starting from today when the playlist has a track by the artist, pinned when tracking starts or at the first update)*
5. ***Appears on* is read as far as the other lists**: nothing special for unbounded ranges; `tracking_first_months` is the brake. *(Lost: a fixed shorter range for *Appears on*; skipping it when unbounded)*
6. **Dismissing without adding**: `u` without a selection asks `a/s/n` (add all, skip all, cancel). *(Lost: a separate `DismissUpdate` command with its own `y/n`)*
7. **Pacing and `429`**: one pacer per update, 4 in flight, 250 ms between starts, `Retry-After` (≤ 30 s) or 2/4/8 s, 3 retries. This departs from 0006's "never retried in a loop" for this one request, which is a bounded batch. *(Lost: no pacing, a `429` failing the artist as in 0032)*
8. **Progress**: `LibraryProgress` to the asking client, shown in the message row. *(Lost: one message until the answer)*
9. **Updating some artists**: the Update popup, *All artists* first. *(Lost: always all artists)*
10. **A failed artist keeps its since**; the others move. *(Lost: 0032's shared move, which skips the failed artist's days)*
11. **The spec**: a new spec that names what it replaces in 0032, rather than rewriting 0032, which stays the record of v1.5.7
12. **Order with #126**: this spec lands first; 0033 is then revised to its block, request and per-artist dates before the CLI is implemented
13. **No compatibility with 0032's block** (the user, 2026-12-15, after S1's verifier found that reading it misread artist names starting with `never`): a 0032 block is broken, and the playlist is tracked again by hand. *(Lost: reading it with its `since:` on every artist, telling the forms apart by the name's first word or by the `since:` line's place)*

## Out of scope

- The CLI: [0033](0033-tracking-commands.md), revised after this spec (decision 12)
- Remembering, per track, what was shown and not picked (0032 decision 3 still holds)
- Pacing or retrying any request other than an update
- Cancelling an update that is running
- A setting for the pacing

## Implementation notes

- The *New tracks* page's header (`Header::NewTracks`) carries the IDs of the artists the update read (asked, not failed); `ConfirmUpdate`'s rewrite passes them to `Tracking::advanced`, so artists added or not asked keep their since.
- The library client takes `cap: Option<u32>` (`LibraryClient::request`, and `request_with_progress` with the progress callback); the player's `LibrarySettings::first_months` is `None` unless `tracking_first_months` is set.
- A range's first day counts: an artist at `2026-12-31` reads a release of that day, as 0032's baseline did (`is_new`'s `>=`).
- The pacer sees a `429` as the response itself, its headers with it, and reads `Retry-After` there (whole seconds; anything else is no `Retry-After`). `Retry-After: 0` sends the request again at once. After the 4th refusal the `429` becomes the request's error as before (`Tidal answered 429: try again in a moment`). A request's place among the 4 in flight is freed while it waits out a `429`; the wait holds back every start.
- Progress: `total` counts a new release the first time any artist or list finds it, `done` a release once its last page of tracks is read; a release that fails is never done. The player sends a report when at least 1 s has passed since the last one it sent; a sooner one is held (a later one replaces it) and goes out with the next report allowed or just before the answer. With no timer in the player, a held report can wait while the update itself waits (a `429`).
- An update runs beside its client's queue: the runtime keeps it by client and request ID, not in the queue; a client that leaves drops its updates as it drops its queue.
- The player's socket hub gains `progress_library` (`ipc/server.rs`) to send `LibraryProgress` to one client, as `reply_library` sends an answer.
