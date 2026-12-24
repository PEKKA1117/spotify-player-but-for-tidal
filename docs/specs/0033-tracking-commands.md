# 0033 — Artist-tracking commands

English | [正體中文](zh-TW/0033-tracking-commands.md)

- **Status**: implemented (2026-12-16); approved 2026-12-16 (the user accepted the revision, decision 12 as the TUI); draft 2026-12-16 (revised to 0034, as 0034's decision 12 asks); approved 2026-12-09 against 0032 (the user accepted decisions 4–7 as proposed); draft 2026-12-09; amended 2026-12-16 (AC5: removing every artist with no terminal exits 1, the header being read first)
- **Owner**: tech-lead (primary session)
- **Issue**: [#126](https://github.com/PEKKA1117/spotify-player-but-for-tidal/issues/126)
- **Depends on**: 0023 (implemented: `tidal-player playlist`, its `Session`, exit codes and `delete`'s question), 0032 (implemented: artist-tracking playlists, `tracking::parse`/`user_text`/`render`, the limits), 0034 (implemented: one since per artist, `Tracking::advanced`, `ArtistUpdates` with the chosen artists, `Updates.range_start`, `ServerMessage::LibraryProgress`, the player's pacing)
- **User docs**: [`docs/daemon.md`](../daemon.md) ("Playlists from a shell" gains "Tracking artists") and its zh-TW copy, `README.md` and its zh-TW copy

## Context

0032 lets an own playlist track artists, and 0034 gives each tracked artist its own date, but only from the TUI: the artists are picked in a popup and the new tracks in a page. A playlist that should stay up to date has to be opened by hand. This spec adds the same to `tidal-player playlist` (0023), so a tracking playlist can be set up and updated from a shell or a systemd timer, with no TUI.

Everything is built in the client from requests that exist: the block is read and written through the description (0032 decision 1, 0022's `EditPlaylist`), and the new tracks come from 0034's `ArtistUpdates`, answered by the player with its own `hide_versions`, `tracking_first_months` and pacing.

This spec was approved on 2026-12-09 against 0032's block (one shared `since:`) and was not implemented. 0034 replaced that block and its update rules, so this revision follows 0034 throughout and adds what 0034 gave the TUI: updating some artists, from the start, and skipping.

tidalt had nothing like it.

## Behaviour

`ARTIST` is an artist's Tidal ID (`5003258`) or its link (`https://tidal.com/artist/5003258`, any form 0030's `parse_link` reads as an artist). A bare number is an artist here, not a track. `PLAYLIST` is as in 0023. Exit codes are 0023's (0 done, 1 no player / the player's error / no answer, 2 a bad argument with nothing sent), with the additions below.

| Command | Does | Prints on success |
|---|---|---|
| `new NAME [-d DESCRIPTION] [--public] [--track ARTIST]…` | 0023's `new`; with `--track`, the playlist is created tracking those artists | The new UUID |
| `track PLAYLIST [--json]` | Shows what the playlist tracks | See below |
| `track PLAYLIST ARTIST…` | Tracks these artists too; a playlist not tracking starts | Nothing |
| `track PLAYLIST --remove ARTIST…` | Stops tracking these artists | Nothing |
| `track PLAYLIST --stop [--yes]` | Stops tracking | Nothing |
| `update PLAYLIST [ARTIST…] --list [--json] [--from-start]` | Lists the new tracks; writes nothing | See below |
| `update PLAYLIST [ARTIST…] --all [--from-start]` | Adds every new track and moves the artists' dates | `Added 7 tracks to <title>` |
| `update PLAYLIST [ARTIST…] --skip [--from-start]` | Adds nothing and moves the artists' dates | `Skipped 7 tracks for <title>` |

`track` and `update` work on own playlists only (0023 AC5's `<title> is not your playlist`, exit 1).

### The block

The block is 0034's: the notice line, then one `artist: <id> <since> <name>` line per tracked artist, `<since>` a date or `never`. Every artist this spec adds is written at `never`; an artist already tracked keeps its since unless an update moves it. A block in 0032's form (a `since:` line) is broken (0034 decision 13), so its playlist does not track artists here either.

### `new --track`

Each artist's name is read first (the artist page, `PageRequest::Artist`), then the block is written with them in the order given, each at `never`, and the `-d` text as the user's text. Only then is the playlist created, in one `CreatePlaylist` with that description. An artist that cannot be read (unknown ID, network) stops it before anything is created: `Artist 123 was not found`, or the player's error, exit 1. 0032's limits are checked before anything is sent: `Too many artists to track in <title> (at most 50)`, `The description of <title> would be too long`, exit 1. An artist given twice is tracked once.

### `track PLAYLIST`: the state

```
$ tidal-player playlist track a5f9389f-ab20-4d4a-937a-a21ec2559abb
5003258	2026-12-08	TryHardNinja
9320271	never	Nico Collins
```

One line per tracked artist, in the block's order: the ID, its since (`YYYY-MM-DD` or `never`) and the name as the block holds it, tabs and line breaks in it as spaces. `--json` prints `{"artists": [{"id": 5003258, "name": "TryHardNinja", "since": "2026-12-08"}, {"id": 9320271, "name": "Nico Collins", "since": null}]}`. A playlist that does not track artists (no block, or a broken one, 0032's form included) prints nothing and exits 1 with `<title> does not track artists`, so `if tidal-player playlist track … >/dev/null` tells the two apart.

### Changing the artists

One `EditPlaylist` (description only) per command, from the playlist's header read first:

- **Adding** (`track PLAYLIST ARTIST…`): artists already tracked are skipped with `<title> already tracks <name>` on stderr and keep their since; the others' names are read (as `new --track`) and appended at `never` in the order given. A playlist not tracking gets a new block after `tracking::user_text`, so a broken block (0032's form included) is replaced (0032 AC7) and its artists are not carried over. Nothing new to add sends nothing, exit 0
- **Removing** (`--remove ARTIST…`): by ID, no name read; an ID not tracked is noted (`<title> does not track artist 123`) and is not an error. The others keep their order and since. Removing every tracked artist is `--stop`, with its question on a terminal; with no terminal it exits 1 with `Use --stop --yes to stop tracking without a terminal` and nothing is written (the header was already read, so it is not a usage error). On a playlist not tracking: `<title> does not track artists`, exit 1, nothing sent
- **Stopping** (`--stop`): on a terminal asks `Stop tracking artists in <title>? Its update dates are forgotten. (y/n)` on stderr; `y` writes the user's text alone, anything else exits 0 with nothing sent. `--yes` does not ask; with no terminal on stdin and no `--yes`, exit 2 with `Use --yes to stop tracking without a terminal`, before anything is sent. A playlist not tracking: nothing sent, `<title> does not track artists` on stderr, exit 0
- **Limits**: as `new --track`, checked before the write

### `update`

1. The header is read: own and tracking (`<title> does not track artists`, exit 1, otherwise)
2. **The chosen artists**: the `ARTIST`s given, or every tracked artist when none is given, in the block's order. An `ARTIST` the block does not track refuses the whole command before the update is sent: `<title> does not track artist 123`, exit 1. Each chosen artist goes with its since from the block; with `--from-start`, with `never` for this update only (0034 "The Update popup"). Artists not chosen are not read and their since does not change
3. `ArtistUpdates { uuid, artists }` is sent. While the player works it sends `LibraryProgress { id, done, total }` (0034 AC7); the answer is waited for as long as these keep coming: the command gives up only after **2 minutes** without any message about this update (`UPDATE_IDLE`): `The player did not answer`, exit 1, nothing written. Every other request keeps 0005's 5 s
4. **Progress**: when stderr is a terminal, `Looking for new tracks for <title>…` is shown on stderr at once and rewritten in place as reports come (`Looking for new tracks for <title>… 12/208 releases`, 0034's text), and cleared before anything else is printed. Without a terminal nothing is shown until the answer, so a timer's log holds only the outcome
5. The answer is used as 0034's TUI uses it, without a page. `<range>` below is `since <date>` with the answer's `range_start`, or `in all releases` when it is `None` (0034 AC11)

**`--list`** writes nothing. One candidate per line, in the answer's order (newest release first, album order within it):

```
$ tidal-player playlist update a5f9389f-ab20-4d4a-937a-a21ec2559abb --list
2026-11-28	512345678	TryHardNinja, Nico Collins	Fight Song (Remix)
2026-11-14	498765432	TryHardNinja	Night Shift
```

The release date, the track ID, the track's artists and its title with the version (`display_title`), tabs and line breaks as spaces. `--json` prints an array of `{"id", "title", "version", "artists": [{"id", "name"}], "album", "released", "isrc"}` (`version`, `album`, `isrc` `null` when unknown). stderr ends with `<N> new tracks for <title> <range>`, or `No new tracks for <title> <range>` when there are none (stdout empty, `[]` with `--json`).

**`--all`** adds them, then moves the dates:

- **Candidates**: added in the answer's order, 100 per `AddToPlaylist` (0023's batches, `allow_duplicates` set: the candidates already leave out the playlist's tracks by ID and ISRC)
- **The dates**: then the header is read again and one `EditPlaylist` rewrites the block from the description it holds then, as `Tracking::advanced(read, fetched)`: the since of every artist that was **read** (chosen and not failed) becomes the answer's **fetched** date; artists not chosen, failed artists and artists added meanwhile keep theirs; artists removed meanwhile stay removed (0034 "The New tracks page's confirm")
- **Messages**: stdout says `Added <N> tracks to <title>`
- **None**: nothing is written and no date moves, as in the TUI (decision 12): stderr says `No new tracks for <title> <range>`, exit 0
- **A block gone or broken** by the second read: the tracks stay, no `EditPlaylist`: `Added <N> tracks to <title>; it no longer tracks artists` on stderr, exit 0
- **An add that fails**: 0023's `Added N of M tracks to <title>: <reason>`, no `EditPlaylist`, exit 1. The next update offers the rest again (the added ones are in the playlist now)
- **The `EditPlaylist` failing**: `Added <N> tracks to <title>, but its update date was not saved`, exit 1

**`--skip`** adds nothing and moves the dates as `--all` does (0034's `s`): no `AddToPlaylist`, the header read again and one `EditPlaylist`. stdout says `Skipped <N> tracks for <title>` (`N` the candidates), with none nothing is written and `No new tracks for <title> <range>` is on stderr (decision 12); a block gone or broken by then: `Skipped <N> tracks for <title>; it no longer tracks artists` on stderr, exit 0; the `EditPlaylist` failing: `The update date of <title> was not saved`, exit 1.

**Failed artists** (decision 3): one artist failing does not stop the others. With `--all` the others' tracks are added; with either `--all` or `--skip` the others' dates move and the failed artists keep theirs (0034 decision 10), so the next update reads their days again. stderr says `Could not load <names>; their update dates were kept`, exit 1, so a timer shows it. With none found and some failed: `No new tracks for <title> <range>; could not load <names>`, nothing written, exit 1. With `--list` the candidates are printed and the same names are on stderr, exit 1. All chosen artists failing, or the playlist failing to load, is the player's error, exit 1, nothing written.

### 0023's commands on a tracking playlist

- **`edit --description TEXT`** sets the user's text and keeps the block, as 0032's *Edit description…* does; `--description ""` clears the user's text only. The limits apply (`The description of <title> would be too long`, exit 1, nothing sent). A playlist not tracking (or with a broken block) is as in 0023: the whole description is replaced
- **`fork`** copies the user's text only: a fork is a copy of the tracks, and does not track (decision 4)
- **`list --json`** gains `"tracking"`: the object `track --json` prints, or `null` for each playlist not tracking; followed playlists are always `null`. `description` stays the whole description. The tab-separated lines do not change

## Acceptance criteria

- **AC1** — Parsing (table): `ARTIST` takes a bare number (an artist) or an artist link, anything else is exit 2 `Not an artist: <text>`; `new --track` repeats; `track PLAYLIST` alone is the state, with `ARTIST…` adding, `--remove ARTIST…` removing, `--stop` stopping; exit 2 with nothing sent for: `ARTIST…` with `--remove` or `--stop`, `--remove` with `--stop`, `--remove` with no artist, `--json` with a change, `--yes` without `--stop`; `update` takes `ARTIST…` and needs exactly one of `--all`, `--skip` and `--list` (`Give --all to add the new tracks, --skip to skip them or --list to list them`), `--json` only with `--list`, `--from-start` with any of the three; an artist given twice is one
- **AC2** — `new --track`: reads each artist's page before `CreatePlaylist`, which carries `render(-d text, the artists in order, each at never)`; an unreadable artist sends no `CreatePlaylist` and exits 1; 51 artists or a description over 4000 characters exits 1 with 0032's message and sends nothing; `--public` as 0023 AC3
- **AC3** — `track PLAYLIST`: the lines and `--json` for a tracking playlist (a date and `never` / `null`); not tracking, broken and 0032's form all exit 1 with `<title> does not track artists` and print nothing on stdout; a followed playlist is 0023's not-your-playlist
- **AC4** — Adding (table): a playlist not tracking gets a block after its user's text, every artist at `never` (a broken block, 0032's form included, replaced); a tracking one gets the new artists appended at `never` and the others' since kept; already tracked ones are noted and their pages not read; all already tracked sends nothing, exit 0; one `EditPlaylist` with only `description`; the limits send nothing
- **AC5** — Removing and stopping (table): `--remove` keeps the others in order with their since, notes IDs not tracked; removing all is `--stop`, with its question on a terminal, and with no terminal exit 1 (`Use --stop --yes to stop tracking without a terminal`) with nothing written; `--stop` with `--yes` writes the user's text alone; on a terminal `y` writes it and anything else sends nothing (exit 0); with no terminal and no `--yes`, `--stop` is exit 2 before anything is sent; `--remove` on a playlist not tracking is exit 1 with nothing sent, `--stop` on one is exit 0 with nothing sent
- **AC6** — `update --list` and the request (table): the header is read and a playlist not own or not tracking is refused; `ArtistUpdates` carries the UUID and the chosen artists in the block's order with their since (all artists when none is given; only the given ones otherwise; every one at `never` with `--from-start`); an `ARTIST` not tracked sends no update and exits 1; the lines and `--json` in the answer's order; the stderr summary with a date range and with `in all releases`; none; nothing is written
- **AC7** — `update --all` (table): `AddToPlaylist` batches of 100 in order with `allow_duplicates`; then a header read and one `EditPlaylist` whose description is the block as it is now through `advanced`: read artists at the fetched date, not chosen ones and ones added meanwhile unchanged, removed ones gone; `Added <N> tracks to <title>`; none sends nothing after the update, exit 0; a block gone by the second read sends no `EditPlaylist`; a failed add sends no `EditPlaylist` (exit 1); a failed `EditPlaylist` gives its message (exit 1)
- **AC8** — `update --skip` (table): no `AddToPlaylist`; the header read and one `EditPlaylist` as AC7's; `Skipped <N> tracks for <title>`; none sends nothing after the update; a block gone; a failed `EditPlaylist` gives `The update date of <title> was not saved` (exit 1)
- **AC9** — Failed artists (table): with `--all`, the others' tracks are added, the `EditPlaylist` moves the others only, with `Could not load <names>; their update dates were kept`, exit 1; the same with `--skip` (no add); none and some failed: nothing written, exit 1 with its message; `--list` prints the candidates and the names, exit 1; every chosen artist failed is the player's error, nothing written
- **AC10** — Waiting and progress (table): the update's `recv` waits up to `UPDATE_IDLE` (2 min) and each `LibraryProgress` with the update's `id` gives it `UPDATE_IDLE` again, a report with another `id` does not; silence for `UPDATE_IDLE` is `The player did not answer` (exit 1) with nothing written; other requests wait 5 s; with stderr a terminal, the first line and each report's line are written in place and cleared before the outcome; without one, stderr holds only the outcome
- **AC11** — 0023 on a tracking playlist (table): `edit --description` keeps the block (and `""` clears the user's text only), refused over 4000 characters; on a playlist not tracking it replaces the whole description as before; `fork` creates the copy with the user's text only; `list --json` has `tracking` (the state's object, or `null` for no block, a broken one and followed playlists)
- **AC12** — Through the binary: `playlist track 5003258 x` is exit 2 (`Not a playlist: 5003258`… as 0023) and `playlist update <uuid>` with none of the three modes is exit 2, nothing sent; with no player, `track` and `update` exit 1 with 0005's message
- **AC13** — Docs: `docs/daemon.md` documents the commands, the per-artist dates, `--list`, `--all`, `--skip`, `--from-start` and choosing artists, exit 1 on failed artists, and a systemd timer example; `README.md` mentions it; the zh-TW copies match; 0032's and 0034's "Out of scope" CLI lines point here

## Edge cases & errors

| Case | Behaviour |
|---|---|
| Not logged in, no player | 0023's: the player's `LoginRequired` message, or 0005's no-player message, exit 1 |
| The TUI has a New tracks page of the same playlist open | Independent: whichever confirms first adds and moves the dates; the other's add goes through as any add (its rows were fetched before) |
| The description is edited between `update`'s reads | The second read is what the block is rewritten from (artists, their since and user's text as they are then), only the read artists moved (0034) |
| Two `update --all` of one playlist at once (two timers) | Not prevented: both can add the same tracks. The timer example runs one per playlist |
| A first update of many artists at `never` | Minutes (0034: 208 releases in 94 s). It keeps going while progress comes; the timer example has no `TimeoutStartSec` short enough to cut it off |
| The player goes quiet for 2 minutes (stuck, or a `429` wait chain with no release finished) | `The player did not answer`, exit 1, nothing written. The player may still be working; its answer is dropped, and the next update reads the same ranges |
| The player stops during an update | 0005's lost connection message, exit 1, nothing written |
| An artist link to another host, a mix or a track link as `ARTIST` | `Not an artist: <text>`, exit 2 |
| An artist's name changed on Tidal | The block keeps the name it was tracked with (0032); `track` prints that one |
| A playlist tracked with 0032 (a `since:` line) | Not tracking: `track` exits 1, `update` refuses it; `track PLAYLIST ARTIST…` starts a new block at `never` (0034 "Edge cases") |
| `new --track` with `-d` text that ends with the block's notice line | The user's text is what `-d` gave; `render` writes it, and the next read takes the last notice line as the block's start (0032 AC1) |
| An artist at `never` with `tracking_first_months` set in the player | The player's cap sets the range (0034 "Setting"), from its own `app.toml` and environment, not the CLI's; `<range>` is then a date |
| `update --all` on a timer when nothing is new | Nothing is written (decision 12), so the next run reads the same ranges again, growing by a day each run; an artist at `never` whose whole catalogue is already in the playlist is read whole on every run until one of the update's artists has something new. Choosing artists keeps such a run short |

## Test plan

Red is a failing assertion against stubs (the new plans refused, the new flows sending nothing), no `todo!()` and no compile errors. Tests run against 0023's fake player (`Player` in `cli/playlist/tests.rs`), given `ArtistUpdates` answers, `LibraryProgress` reports and artist page answers; it records each `recv`'s timeout. Whether stderr is a terminal is passed to the flow, not read from the process.

| AC | Test (file :: name) | What it asserts | Expected red |
|---|---|---|---|
| AC1 | `crates/app/src/cli/playlist/tracking/tests.rs` :: `ac1_parse` (table), `ac1_refused` (table) | Plans and usage errors | The stub `plan` refuses the new forms |
| AC2 | `crates/app/src/cli/playlist/tracking/tests.rs` :: `ac2_new_tracking` (table) | Requests in order, the description at `never`, refusals | `--track` is ignored |
| AC3 | `crates/app/src/cli/playlist/tracking/tests.rs` :: `ac3_state` (table) | stdout, stderr, exit code | Nothing is printed |
| AC4 | `crates/app/src/cli/playlist/tracking/tests.rs` :: `ac4_add_artists` (table) | The one `EditPlaylist`, pages read, notes | Nothing is sent |
| AC5 | `crates/app/src/cli/playlist/tracking/tests.rs` :: `ac5_remove_and_stop` (table) | Writes, the question, exit codes | Nothing is sent |
| AC6 | `crates/app/src/cli/playlist/tracking/tests.rs` :: `ac6_list` (table) | The request's artists and since, the lines and JSON, the ranges, no write | Nothing is sent |
| AC7 | `crates/app/src/cli/playlist/tracking/tests.rs` :: `ac7_update_all` (table) | Batches, the second read, the `EditPlaylist` through `advanced`, messages | Nothing is sent |
| AC8 | `crates/app/src/cli/playlist/tracking/tests.rs` :: `ac8_update_skip` (table) | No add, the `EditPlaylist`, messages | Nothing is sent |
| AC9 | `crates/app/src/cli/playlist/tracking/tests.rs` :: `ac9_failed_artists` (table) | Adds, dates moved for the others only, messages, exit 1 | Nothing is sent |
| AC10 | `crates/app/src/cli/playlist/tracking/tests.rs` :: `ac10_wait_and_progress` (table) | The `recv` timeouts, other `id`s ignored, silence, the progress lines with and without a terminal | The update waits 5 s and shows nothing |
| AC11 | `crates/app/src/cli/playlist/tracking/tests.rs` :: `ac11_tracking_aware` (table: edit, fork, list) | The descriptions sent, the JSON | The whole description is replaced and copied |
| AC12 | `crates/app/tests/daemon.rs` :: `ac12_tracking_exit_codes` | The binary's exit codes and messages | The subcommands do not exist |
| AC13 | `crates/app/tests/docs.rs` :: `ac13_tracking_commands_documented` + the zh-TW copies and README read at acceptance | The commands, the modes and the timer example are in `daemon.md` | The section is missing |

**Hands-on check** (live Tidal, an isolated player with the existing session, a throwaway playlist deleted after): `new --track` with two artists (one with a large catalogue) and `-d`, then `track` and `track --json` (both at `never`); the description in Tidal's web player; `track` adding a third and `--remove` one; `update <the small artist> --list` from a terminal, with progress, then `--all`, and `track` showing today for that artist only; `update --skip` for all, timing it (assumption A1: no 2-minute silence); `update --all` again saying there is nothing new and leaving the block as it is; `update <the large artist> --from-start --list`; `edit --description` keeping the block; `update … --all 2>log` with no terminal leaving only the outcome in `log`; `track --stop` from a terminal and refused without one. It prints to a shell, so the PR quotes the output.

## Crate placement

- `tidal-player` (binary), `cli/playlist.rs`: `PlaylistCommand` gains `New`'s `--track`, `Track` and `Update`; `Plan` their plans; `Session` gains the update's wait (`UPDATE_IDLE`, renewed by its `LibraryProgress`, each report passed to a callback); `edit`, `fork` and `list --json` go through `tracking`
- `tidal-player`, `cli/playlist/tracking.rs` (new) with `tracking/tests.rs`: the artist argument, the `track` and `update` flows, the chosen artists, the progress line, the state's lines and JSON, the candidates' lines and JSON. Generic over `Link`, as 0023
- `tidal-player-core`: no change (`tracking::parse`, `user_text`, `render`, `Tracking::advanced`, `LibraryRequest::ArtistUpdates`, `ServerMessage::LibraryProgress`, `item::parse_link` exist). `tidal-player-api`, the player: no change
- `xtask layering`: no change

## Facts vs. assumptions

Facts, from the code (2026-12-16, `master` at `05792d7`, v1.5.8):

- `tracking::parse`, `user_text` and `render` (with `TooLong::Artists`, `TooLong::Characters`) and `Tracking::advanced(read, fetched)` are public in `tidal-player-core`; `Tracking { artists: Vec<Tracked> }`, `Tracked { artist: ArtistRef, since: Option<Date> }`; the TUI's writes go through them
- `LibraryRequest::ArtistUpdates { uuid, artists: Vec<Tracked> }` answers `LibraryResponse::Updates(Updates { fetched, range_start: Option<Date>, candidates, failed })`; the player reads the playlist whole, reads only the artists asked, each over its own since, uses its own `hide_versions`, `tracking_first_months` and pacing, and fails the request only when every artist (or the playlist) fails. Any client can send it over the socket, as 0023's requests
- The player sends `ServerMessage::LibraryProgress { id, done, total }` to the asking client only, at most once a second, the last report before the answer included (0034 AC7); an update runs beside its client's other library requests
- `PageRequest::Artist(id)` answers `PageData::Artist { artist: ArtistRef, … }`: the name. `item::parse_link` reads artist links (`Link::Artist`); `parse_item` does not
- `Session::ask` waits `REPLY_TIMEOUT` (5 s) from the send for every answer and skips any other message; the fake `Link` in 0023's tests records what is sent and answers at once
- `AddToPlaylist` with `allow_duplicates` sends `onDupes=ADD`; without it Tidal's own handling of a repeat applies
- 0034's hands-on run (2026-12-15): two artists from `never`, 208 releases, 94 s; one of them alone from the start, 59 s; no `429`

Assumed:

- A1: no update goes 2 minutes without a report while it is working. Reports come as releases are found and read; the longest quiet stretch is a chain of `429` waits (at most 30 s each, three retries) on requests that finish no release, which 0034's run never saw. Checked at the hands-on run (`--skip` on all artists, timed); `UPDATE_IDLE` is raised if a silence comes near it. Held on 2026-12-16: `--skip` on two artists, 325 tracks in 75 s; one artist from the start, 250 releases in 66 s with at most 1.3 s between progress changes (the log was at info level, so `429`s were not counted)
- A2: reading an artist's page only for its name is cheap enough for a command (the TUI opens it as a page in about a second); no lighter request is needed

## Decisions

Answered by the user on 2026-12-09:

1. **Creating** is 0023's `new` with `--track ARTIST` (repeated). *(Lost: a separate `create` command, as the issue first wrote it, beside a `new` that does nearly the same)*
2. **Changing** is one `track` command: no artist shows the state, `ARTIST…` adds, `--remove` removes, `--stop` stops, which asks on a terminal and needs `--yes` without one, as `delete`. *(Lost: `track` / `untrack`; `track --set` replacing the whole list)*

Proposed by the 2026-12-09 draft and accepted as proposed by the user on 2026-12-09:

4. **0023's commands respect the block**: `edit --description` edits the user's text only, `fork` does not copy the block, `list --json` shows the state. *Alternative*: leaving 0023 as it is (`edit --description` would erase the tracking, `fork` would make a second playlist tracking the same artists from the same dates)
7. **No-ops are not errors** (adding a tracked artist, removing one not tracked, stopping a playlist not tracking): exit 0 with a note, so scripts can repeat them. Only the state (`track PLAYLIST`) exits 1 for a playlist not tracking, as a test

Revised to 0034, answered by the user on 2026-12-16:

3. **Failed artists**: the others' tracks are added and their dates move; the failed artists keep theirs (0034 decision 10), and the exit code is 1 so a timer shows it. *(Was, against 0032's shared date: the date kept for everyone. Lost then: moving the date and exiting 0; adding nothing until every artist loads)*
5. **Waiting**: as long as the player reports progress, giving up after 2 minutes without a word (`UPDATE_IDLE`). *(Was: a fixed 5-minute `UPDATE_TIMEOUT`, which a whole-catalogue update can pass. Lost: a fixed 5 or 30 minutes; no limit)*
6. **`update` needs exactly one of `--all`, `--skip` and `--list`**: none is a default, so a typo cannot add tracks or move dates, and a bare `update` cannot look like it did something. `--list` is the earlier draft's `--dry-run`, renamed. *(Lost: `--dry-run` as the default; keeping the name `--dry-run`)*
8. **Choosing artists**: `update PLAYLIST ARTIST…` updates those only, as the Update popup's checked rows; none given is every artist (*All artists*). *(Lost: always all artists)*
9. **`--from-start`**: every chosen artist read at `never` for this update, as *Update contents from the start…*. *(Lost: no way to read again from the start from a shell)*
10. **`--skip`**: moves the dates without adding, as the `a/s/n` question's `s`. *(Lost: `--all` and `--dry-run` only)*
11. **Progress on a terminal only**, rewritten in place on stderr. *(Lost: a line per report always, which fills a timer's log; nothing until the answer)*

12. **No new tracks writes nothing** under `--all` and `--skip`, as the TUI's *No new tracks* (0032, 0034): the dates move only when an update found something. *(Lost: moving the read artists' dates all the same, so that a timer would not read an unchanged range again)*

## Out of scope

- Updating every tracking playlist in one command (a script over `list --json`'s `tracking` does it)
- Picking some of the candidates (the TUI's page does it)
- Searching artists by name (`ARTIST` is an ID or a link)
- Setting an artist's since to a given date
- A lock against two updates of one playlist at once
- Cancelling an update from the CLI (0034's out of scope); the player is not told when the CLI gives up
- The player updating on its own schedule (0032's out of scope)

## Implementation notes

Choices made where the spec was silent:

- **Arguments**: `--remove` takes its own artists (`--remove ARTIST…`), apart from the positional `ARTIST…` of adding, so `track PLAYLIST 1 --remove 2` is refused (`Give the artists to remove after --remove, not before it`); `PLAYLIST` comes before `--remove`, which would take it otherwise. The usage errors the spec does not word are: `--stop takes no artists`, `--remove and --stop cannot be used together`, `--remove needs at least one artist`, `--json only shows the state: it cannot be used with a change`, `--yes only goes with --stop` and `--json only goes with --list`
- **The limits** are checked as early as they can be: the artist count and the user's text with the notice line (`render` of no artists, against 4000 characters) before any page is read for `new --track` (adding to a playlist reads the pages first), the whole description after the names are known
- **Several messages for one outcome**: with no new tracks and some artists failed, every mode says `No new tracks for <title> <range>; could not load <names>` (exit 1), `--list` printing its (empty) output first. `--list` with candidates and failed artists ends with `Could not load <names>` (no "dates kept": it writes nothing). Counts are `1 track` / `2 tracks` and `1 new track` / `2 new tracks`
- **Moving the dates** reports "not saved" (exit 1, `--all`'s or `--skip`'s message) when the second header read fails, or when the rewritten block would pass 4000 characters (a date is longer than `never`), as well as when the `EditPlaylist` fails. With `--all`, `Added <N> tracks to <title>` goes to stdout only once the dates are saved
- **Progress**: `\r<text>\x1b[K` rewrites the line and `\r\x1b[K` clears it, also before an error; a report with another `id` is skipped, as every other message while waiting
- **JSON**: `--list --json`'s `album` is the album's title; `track --json` is one line. `list --json`'s `tracking` is `null` for a followed playlist whatever its description holds
- **Seams**: `execute` takes a `Timing { reply, idle }` (`REPLY_TIMEOUT` and `UPDATE_IDLE` in `run`, short values in tests) and whether stderr is a terminal; `Plan::New` gains `track`, and `Plan` gains `Track` and `Update`
