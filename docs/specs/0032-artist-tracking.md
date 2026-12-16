# 0032 — Artist-tracking playlists

English | [正體中文](zh-TW/0032-artist-tracking.md)

- **Status**: implemented (2026-12-09); approved 2026-12-08 (the user accepted decisions 14–22 as proposed and asked to implement); draft 2026-12-08
- **Superseded in part by**: [0034](0034-tracking-ranges.md) (#130): the block's `since:` line, the first update's range and `tracking_first_months`, the *Update contents* action and request, the confirm's question and baseline, and pacing; the lines it replaces are marked
- **Owner**: tech-lead (primary session)
- **Issue**: [#125](https://github.com/PEKKA1117/spotify-player-but-for-tidal/issues/125) (the CLI counterpart is [#126](https://github.com/PEKKA1117/spotify-player-but-for-tidal/issues/126))
- **Depends on**: 0006 (implemented: pages, the actions popup, the playlist picker, the artist's lists, the hidden-version words, the whole-list load), 0008 (implemented: `app.toml`, the keymap, the keys help), 0012 (implemented: the filter), 0013 (implemented: key hints), 0019 (implemented: `y/n` questions, `confirm_removals`), 0020 (implemented: the selection), 0022 (implemented: own-playlist actions, the description under the page title, `EditPlaylist`), 0028 (implemented: *Collected Tracks*, which is not a Tidal playlist), 0031 (implemented: sorting a window)
- **User docs**: [`docs/tui.md`](../tui.md) gains "Artist-tracking playlists" and the new actions under "Actions"; [`docs/config.md`](../config.md) gains `tracking_first_months` and the `ConfirmUpdate` command; `examples/app.toml`, `examples/keymap.toml`; `README.md`; their zh-TW copies

## Context

Tidal has no playlist that follows artists: to keep a playlist of an artist's new songs, the user has to look at each artist's page, find what came out since last time, and add it by hand, songs the artist is only featured on included. This spec adds that as a client-side feature: an own playlist can **track** artists, and its actions gain **Update contents**, which finds the tracked artists' tracks released since the playlist was last updated and opens them as a page to pick from. Picked tracks are added in one write.

The state (which artists, and since when) has to live somewhere every device sees, and the player has no server of its own. Decision 1 puts it in the playlist's Tidal description, under a plain-words notice, so it syncs with the playlist and goes away with it.

tidalt had nothing like it.

## Behaviour

### Tracking state in the description

A tracking playlist's description ends with a **state block**:

```
Songs I like from these artists.

[tidal-player] New tracks by the artists below are added by tidal-player. Edit them there, not here.
since: 2026-12-08
artist: 5003258 TryHardNinja
artist: 9320271 Nico Collins
```

- **The notice line** starts with `[tidal-player] ` and is the start of the block. The block is everything from the **last** such line to the end of the description; what comes before it (without the blank line that separates them) is the **user's text**, which may be empty
- **`since:`**, the next line, is the **baseline**: `YYYY-MM-DD`, the day of the last confirmed update, or `never` before the first one
- **`artist:` lines**, one per tracked artist and at least one: the artist's ID, a space, and the name it had when it was tracked (shown in the TUI and readable in Tidal's own apps; never used to fetch anything)
- **Anything else** after the notice line (a missing or misspelt `since:`, a bad date, an `artist:` line without an ID, no artist, another line) makes the block **broken**: the playlist is treated as not tracking, its whole description is shown as text, and nothing is reported as an error. A block written over it (*Track artists…*) replaces everything from its notice line on, keeping the text before it as the user's text (decision 1)
- **Limits**: at most 50 tracked artists, and the whole description at most 4000 characters (Tidal accepts 4000 and refuses 8000 with a `500`, "Facts"). A change that would pass either is refused before anything is sent: `Too many artists to track in <title> (at most 50)`, or `The description of <title> would be too long`
- Lines are separated by `\n`; a `\r` before it and spaces at a line's end are ignored when reading

Only **own** playlists (0006: `creator.id` is the user) are read for a block; a followed playlist's description is shown as it is, and *Collected Tracks* has no description.

### Marks

- **The library's Playlists window**: a tracking playlist's row starts with `↻ ` before its title (the filter (0012) and the sort by name (0031) see the title without it)
- **The playlist page's title** gains `tracking <names>` after its other parts: `Weekly finds · 12 tracks · 41:07 · tracking TryHardNinja, Nico Collins`; with more than three artists, `tracking 7 artists`
- **The description under the title** (0022) is the user's text only; with no user's text there is no description row. A broken block is shown as part of the text, as any description is

### Actions

On an own playlist's row or page (wherever 0022's *Rename…* is offered), after *Make public*/*Make private* and before *Delete playlist*:

- **Not tracking** (no block, or a broken one): *Track artists…*
- **Tracking**: *Update contents*, *Edit tracked artists…*, *Stop tracking*

On an artist's row or page, after *Go to radio*: *Track in playlist…*.

Followed playlists, *Collected Tracks* and every other row offer none of these (decision 7).

### Picking artists (*Track artists…*, *Edit tracked artists…*)

Both open the **Tracked artists** popup: a checklist of the playlist's tracked artists (checked, in the block's order) followed by the user's favorite artists that are not tracked (unchecked, in the library's order), loaded whole as the playlist picker loads its list. `space` checks or unchecks the row under the cursor, `/` filters as in any list (0012), `Enter` saves, `Esc` closes without sending anything.

- **Saving** writes the description once (`EditPlaylist`): the user's text, then a block with the checked artists in the popup's order and the same `since:` (`never` for a playlist that was not tracking). The message row says `Tracking 3 artists in <title>`
- **Nothing checked** on save is *Stop tracking*, with its question (below)
- **Nothing changed** on save sends nothing and closes

### *Track in playlist…*

From an artist: the playlist picker of *Add to playlist…* (0006 AC14: own playlists, *New playlist…* first) opens with the title `Track <artist> in`.

- **A playlist** that is not tracking starts tracking the artist (`since: never`); one that is gets the artist appended to its block, `since:` unchanged. One write (`EditPlaylist`); the message row says `Tracking <artist> in <title>`
- **A playlist that already tracks the artist** sends nothing: `<title> already tracks <artist>`
- **New playlist…** opens 0022's *New playlist* popup with the artist's name as the name; it is created (`CreatePlaylist`) with a description that is only the block (`since: never`, the artist). The typed description, if any, is the user's text above the block

### *Update contents*

1. The message row says `Looking for new tracks for <title>…` and the page stays where it is: no page opens until there is something to show. Other keys keep working; a second *Update contents* on the same playlist while one runs says `Already looking for new tracks for <title>`
2. **The player** finds the candidates (decisions 2, 4, 6, 15):
   - **The range**: since the baseline (`since:`), or, when it is `never`, since today minus `tracking_first_months` months (`app.toml`, default 3; the day clamped to the month's length). "Today" is the player's UTC date, and the answer carries it as the **fetched** date
   - **Releases**: for each tracked artist, three lists, each newest first: the artist's albums, the artist's EPs and singles, and the artist's *Appears on* (`filter=COMPILATIONS`). Each list is read a page of 50 at a time and stops after the first page whose last release is dated before the range, or at its end. A release is **new** when its `releaseDate` is on or after the range's first day and its `streamStartDate`, when it has one, is not after the fetched date (a release announced for later is not offered yet)
   - **Tracks**: each new release's tracks, the whole album. A track is kept when the tracked artist is among the **track's** artists (main or featured; this drops the other songs of a compilation the artist appears on), it is streamable, and its title or version has none of the hidden-version words (`hide_versions`, 0006). Remixes are kept
   - **Already there**: the playlist's tracks are loaded whole; a track whose ID **or ISRC** is in the playlist is dropped
   - **Repeats**: one candidate per track ID and per ISRC across all artists and lists; of two with the same ISRC, the one from the earlier release is kept (a single's track before the album that repeats it), then the lower track ID
   - **Order**: newest release first; within a release, the album's order
   - **Artists are independent**: an artist whose requests fail is left out and named in the answer; the others are offered. A failed playlist load fails the whole update
3. **The answer**:
   - **Candidates**: the **New tracks** page opens (below). With failed artists the message row also says `Could not load <names>`
   - **None, no failures**: `No new tracks for <title> since <date>` (the range's first day); no page
   - **None, some failures**: `No new tracks for <title>; could not load <names>`; no page
   - **All artists failed, or the playlist failed**: the failure, as any failed page says it, in the message row; no page

### The New tracks page

A page (decision 9) titled `New tracks for <title> · <N> tracks · since <date>`, with one window of tracks whose rows show title, artists, album and the release date (`2026-11-28`) in place of the duration. It is a list like any other:

- **Moving, playing and queueing**: as on any track list (`Enter` plays the shown tracks from the selected one, `Z`, the actions popup)
- **Filter** (0012), **sort** (0031, the track keys; `S D` has no dates here) and **selection** (0020, `s c`, `s m`, `s a`, …) work as anywhere
- **`u` (`ConfirmUpdate`)** adds tracks to the playlist and moves the baseline forward (decisions 3, 18):
  - **With a selection**: the selected tracks, in the order shown, at once
  - **Without one**: asks `Add all <N> tracks to <title>? (y/n)`, `N` being the rows shown (a kept filter narrows it); `y` adds them
  - **Then**: one `AddToPlaylist` (0006 AC7: chunks of 100, `412` retried once), and after it succeeds one `EditPlaylist` that rewrites the block with `since:` set to the **fetched** date (decision 21), the artists and user's text as they are now in the playlist's description. The message row says `Added <N> tracks to <title>`, the page closes as `Esc` would (back in history), it is dropped from history so it cannot be confirmed twice, and the playlist's pages are fetched again
- **Leaving** the page (`Esc`, history, another page) adds nothing and moves nothing; history back and forward return to it with its rows as they were, until a confirm or a new *Update contents* of the same playlist replaces it

### *Stop tracking*

Asks `Stop tracking artists in <title>? Its update date is forgotten. (y/n)` (0019's question, skipped when `confirm_removals = false`, decision 11). `y` writes the user's text alone as the description (`EditPlaylist`); the message row says `<title> no longer tracks artists`.

### *Edit description…*

0022's *Edit description…* on a tracking playlist edits the user's text only: the popup opens with it, and saving writes it followed by the block as it was.

### Keys

- **`ConfirmUpdate`**, default `u`, acts only on the New tracks page; elsewhere it does nothing. The keys help lists it there as `add the tracks to the playlist` (dim elsewhere), and key hints have nothing new (it is one key)
- **The Tracked artists popup**'s keys help rows: `space` `check / uncheck`, `enter` `save`, `esc` `cancel`
- No `[[actions]]` name is added: the new actions are reached from the actions popup

## Acceptance criteria

- **AC1** — State block (`tracking::parse(description) -> (user_text, Option<Tracking>)`, `tracking::user_text(description)` (the text before the last notice line, broken block or not) and `tracking::render(user_text, &Tracking) -> Result<String, TooLong>`, table): the example above round-trips; empty user's text; `since: never`; names with spaces, punctuation and CJK; `\r\n` and trailing spaces; the last of two notice lines starts the block; each broken form (no `since:`, bad date, an `artist:` without an ID, no artist, an extra line, a line after) gives the whole text and `None` from `parse` and the text before the notice line from `user_text`; 51 artists and 4001 characters are refused, 50 artists and exactly 4000 characters are not
- **AC2** — Dates (`tracking::Date`, table): parse and print `YYYY-MM-DD`; Tidal's `releaseDate` and `streamStartDate` forms; `minus_months` with month-end clamping (`2026-05-31` − 3 = `2026-02-28`, leap years) and across years; `is_new(release, stream_start, range_start, fetched)`: on the first day, the day before, a future `streamStartDate`, no `streamStartDate`
- **AC3** — Candidates (`tracking::candidates(...)`, pure, table): a track without the tracked artist is dropped; featured on the track counts; unstreamable and hidden-version tracks are dropped and remixes kept; a playlist track's ID or ISRC drops a candidate; one per ID and per ISRC across artists and lists, the earlier release kept, then the lower ID; newest release first and album order within it
- **AC4** — Fetching (`tidal-player-api`, recorded fixtures): the three lists are asked newest first by pages of 50 and paging stops after the first page whose last release is dated before the range; only new releases' tracks are asked; the playlist is loaded whole; `since: never` uses `tracking_first_months` from the fetched date; an artist whose list or album fails is named in `failed` and the others' candidates come back; a failed playlist load fails the request; `Track.isrc` is read from album tracks and playlist items *(replaced by [0034](0034-tracking-ranges.md))*
- **AC5** — Actions (table): own playlist not tracking → *Track artists…*; own and tracking → *Update contents*, *Edit tracked artists…*, *Stop tracking*, in the place above; broken block → *Track artists…*; followed playlist, *Collected Tracks* → none; artist row or page → *Track in playlist…* after *Go to radio* *(replaced by [0034](0034-tracking-ranges.md))*
- **AC6** — Tracked artists popup (table): rows are the tracked artists checked then the untracked favorites; `space` toggles; `Enter` sends one `EditPlaylist` whose description is the user's text and the block with the checked artists and the old `since:` (`never` when new); nothing changed sends nothing; nothing checked asks *Stop tracking*'s question; over 50 artists or 4000 characters sends nothing and shows the message; `Esc` sends nothing
- **AC7** — *Track in playlist…* (table): the picker's title and rows; a not-tracking playlist gets a block with `since: never`; a tracking one gets the artist appended, `since:` kept; already tracked sends nothing with the message; *New playlist…* sends `CreatePlaylist` with the block as description (and the typed text above it); the limits as in AC6
- **AC8** — *Update contents* (table): the request carries the playlist's UUID, the artists and the baseline; the message while it runs; a second one on the same playlist is refused with its message; candidates open the page; none, none with failures and all failed give the messages above and open no page; with some failures the page opens and the message names them *(replaced by [0034](0034-tracking-ranges.md))*
- **AC9** — The New tracks page (table): title; rows with the release date; `Enter`, `Z`, the actions popup, the filter, the track sorts and the selection act as on any track list; leaving sends nothing; history back and forward keep the rows; a new *Update contents* of the same playlist replaces it
- **AC10** — Confirm (table): `u` with a selection sends `AddToPlaylist` of the selected tracks in shown order, then, after `Done`, `EditPlaylist` with `since:` the fetched date and the description's current user's text and artists; `u` without a selection asks with the shown count and `y` sends all shown rows, `n` nothing; a failed add sends no `EditPlaylist` and leaves the page as it was; a failed `EditPlaylist` says `Added <N> tracks to <title>, but its update date was not saved`; success shows `Added <N> tracks to <title>`, goes back, drops the page from history and refetches the playlist's pages; `u` anywhere else does nothing *(replaced by [0034](0034-tracking-ranges.md))*
- **AC11** — *Stop tracking* (table): asks with the text above when `confirm_removals` is on and acts at once when off; `y` sends `EditPlaylist` with the user's text alone; `n`/`Esc` sends nothing
- **AC12** — Marks and the description (table): `↻ ` on tracking rows of the library's Playlists window and nowhere else, ignored by the filter and the name sort; the page title's `tracking` part (one to three names, then a count); the description row shows the user's text only, none when it is empty, the whole text when the block is broken; *Edit description…* opens with the user's text and saves it with the block kept
- **AC13** — Setting: `tracking_first_months` is an integer 1–120, default 3, `TIDAL_PLAYER_TRACKING_FIRST_MONTHS` overrides it, out of range is 0008's config error; `examples/app.toml` lists it; the player passes it to the library client *(replaced by [0034](0034-tracking-ranges.md))*
- **AC14** — Keymap and help: `ConfirmUpdate` is a command bound to `u` by default and to nothing else; it is in the keys help with its text, dim off the New tracks page; the Tracked artists popup's help rows
- **AC15** — Rendering (`insta`, reviewed by eye, + `contains`): at 80 × 24 the New tracks page with a selection, the library's Playlists window with a tracking row, a tracking playlist's page (title and user's text), the Tracked artists popup; no panic from 1 × 1 to 200 × 60 with each (0004 AC17's test, new rows)
- **AC16** — Docs: `docs/tui.md` has "Artist-tracking playlists" and the actions, `docs/config.md` has `tracking_first_months` and `ConfirmUpdate`, `examples/app.toml` and `examples/keymap.toml` have them, `README.md` mentions the feature, the zh-TW copies match; 0006's and 0022's "Out of scope" lines that this spec covers point here

## Edge cases & errors

- **Disconnected or logged out**: the actions send nothing and say so as other writes do (0005); an *Update contents* that is running when the connection drops is forgotten, and its page never opens
- **The playlist changes during an update** (a track added elsewhere): the dedup used the list as loaded, so a track added in between can be added twice. The page's add goes through 0006's duplicate check as *Add to playlist…* does
- **The description changes during an update** (edited in another app): after the tracks are added, the TUI reads the playlist's header again and rewrites the block from what it holds then (user's text and artists), with only `since:` moved. A block that has become broken or gone writes nothing: `Added <N> tracks to <title>; it no longer tracks artists`
- **An artist removed from Tidal** (`404`): a failed artist, named, as any other failure
- **Rate limited (`429`)**: the artist whose request was refused is a failed artist; Tidal's `Retry-After` is not waited for here (0006's requests do not either) *(replaced by [0034](0034-tracking-ranges.md))*
- **A release with no `releaseDate`**: not new (it cannot be placed in the range); counted in no message
- **Old songs uploaded late** (a `releaseDate` years before its `streamStartDate`, "Facts"): not offered, since the range is on `releaseDate` (decision 2). Late versions such as *Sped Up* are hidden anyway by the default `hide_versions`
- **A tracked artist with hundreds of releases**: paging stops at the range's first day, so an update reads about three pages per artist plus one per new release; a first update with a long `tracking_first_months` reads more *(replaced by [0034](0034-tracking-ranges.md))*
- **The same release in two lists** (an artist's single listed in *Appears on* of another tracked artist): its tracks are fetched once per update
- **Many candidates**: the page is one whole list (no paging); the add is chunked by 100 as 0006 AC7 does
- **A tracked artist's name changes**: the block keeps the old name until the artists are edited; nothing is fetched by name
- **The favorites fail to load** in the Tracked artists popup: the popup shows the tracked artists only, with the failure in its title, as the playlist picker shows its own failure (0006)
- **Tiny terminals**: the page and the popup draw like any list and popup (0004 AC17)

## Test plan

Each test is named after its criterion. Red is a failing assertion against stubs with stub bodies (`parse` returns no block, `candidates` returns nothing, the new actions are missing from the popup, the request answers no candidates), no `todo!()` and no compile errors.

| AC | Test (file :: name) | What it asserts | Expected red |
|----|---------------------|-----------------|--------------|
| AC1 | `crates/core/src/tracking/tests.rs` :: `ac1_state_block` (table) | parse and render, broken forms, limits | stub `parse` finds no block |
| AC2 | `crates/core/src/tracking/tests.rs` :: `ac2_dates` (table) | date forms, `minus_months`, `is_new` | stub `is_new` is always `false` |
| AC3 | `crates/core/src/tracking/tests.rs` :: `ac3_candidates` (table) | artist on the track, hidden, unstreamable, ID/ISRC dedup, order | stub returns no candidates |
| AC4 | `crates/api/tests/tracking.rs` :: `ac4_fetch_updates` (table, wiremock + fixtures) | requests asked and not asked, stop rule, range, failed artist, failed playlist, `isrc` | stub answers no candidates and asks nothing |
| AC5 | `crates/core/src/ui/tracking/tests.rs` :: `ac5_tracking_actions` (table) | the actions per row kind and state | the actions are missing |
| AC6 | `crates/core/src/ui/tracking/tests.rs` :: `ac6_tracked_artists_popup` (table) | rows, toggling, the write, limits, `Esc` | the popup does not open |
| AC7 | `crates/core/src/ui/tracking/tests.rs` :: `ac7_track_in_playlist` (table) | picker, append, already tracked, new playlist | the picker adds tracks instead |
| AC8 | `crates/core/src/ui/tracking/tests.rs` :: `ac8_update_contents` (table) | request, messages, page or no page | stub sends no request |
| AC9 | `crates/core/src/ui/tracking/tests.rs` :: `ac9_new_tracks_page` (table) | title, rows, list keys, history | the page has no rows |
| AC10 | `crates/core/src/ui/tracking/tests.rs` :: `ac10_confirm_update` (table) | the two writes in order, question, failures, history | `u` does nothing |
| AC11 | `crates/core/src/ui/tracking/tests.rs` :: `ac11_stop_tracking` (table) | question, `confirm_removals`, the write | the action sends nothing |
| AC12 | `crates/core/src/ui/tracking/tests.rs` :: `ac12_marks_and_description` (table) | row mark, title part, description row, *Edit description…* | no mark; the block is shown |
| AC13 | `crates/app/src/config/tests.rs` :: `ac13_tracking_first_months` (table) + `crates/app/tests/examples.rs`'s defaults check | parse, range, env, default, example | the key is unknown |
| AC14 | `crates/core/src/ui/keymap/tests.rs` :: `ac14_confirm_update_binding` + `crates/core/src/ui/help/tests.rs` :: `ac14_tracking_in_help` | default `u`, help rows and dimming | `ConfirmUpdate` is not a command |
| AC15 | `crates/app/src/tui/render.rs` :: `ac15_tracking_*` (snapshots), `ac17_no_panic_any_size` (new rows) | the four screens, sizes | stub render shows no mark or date |
| AC16 | `crates/app/tests/docs.rs` :: `ac16_tracking_documented` + zh-TW copies and README reviewed at acceptance | `tui.md`, `config.md`, examples, zh-TW copies | docs not yet changed |

Checked by hand at acceptance, in tmux against the live API, on a throwaway playlist deleted afterwards: *Track in playlist…* from an artist's page into *New playlist…*; *Edit tracked artists…* adds a second artist from the favorites; the description in Tidal's web player shows the notice and the block; *Update contents* with `since: never` opens the New tracks page with the last months' tracks, a featured track among them where one exists (assumption A4); `s c` on two rows and `u` adds them, and the block's `since:` is today; *Update contents* again says there is nothing new; *Stop tracking* leaves the user's text.

## Crate placement

- `tidal-player-core::track`: `Track` gains `isrc: Option<String>` (`#[serde(default)]`, so a client and a player one release apart still talk)
- `tidal-player-core::tracking` (new; pure, no I/O, no new dependency): `Date` (parse, print, `minus_months`), `Tracking { since: Option<Date>, artists: Vec<ArtistRef> }`, `parse`, `user_text`, `render`, `TooLong`, `is_new`, `Release`, `candidates`. It is core because both clients (this TUI and #126's CLI) and the player's library client use it
- `tidal-player-core::library`: `LibraryRequest::ArtistUpdates { uuid, artists: Vec<ArtistRef>, since: Option<Date> }` → `LibraryResponse::Updates(Updates)`, `Updates { fetched: Date, range_start: Date, candidates: Vec<Candidate>, failed: Vec<ArtistRef> }`, `Candidate { track: Track, released: Date }`. A library request, not a page request: there is no page until the answer is known
- `tidal-player-api::library::updates` (new module): the three lists with the stop rule, the album tracks, the whole playlist, artists in parallel (at most 4 at a time), each artist's failure caught on its own. `TrackDto` reads `isrc`. Takes `hidden_words` and `first_months` as `credits` takes `hidden_words`
- `tidal-player-core::ui`: a new `tracking` module: the actions' handlers, `Popup::TrackedArtists`, the *Track in playlist…* picker title (0006's picker with a `Purpose`), the pending update per playlist, `PageKind::NewTracks(uuid)` (no `request()`: its rows come from the answer and are kept for history), `Rows::Candidates`, the confirm's two writes. `popup::playlist_actions`/`artist_actions` gain the actions, `MenuAction` its variants; `keymap` gains `ConfirmUpdate`; `help` its rows; `page::Page::title` the `tracking` part; 0022's description editing goes through `tracking::parse`/`render`
- `tidal-player` (binary): `config`/`settings` read `tracking_first_months` and the player's runtime passes it with `hidden_words`; `tui/render` draws the mark, the release-date column and the popup
- `xtask layering`: no change

## Facts vs. assumptions

Verified (2026-12-08, live Tidal, `scripts/tidal-artist-tracking-probe.sh`, three artists of the maintainer's favorites):

- `artists/{id}/albums` (plain) and with `filter=EPSANDSINGLES` and `filter=COMPILATIONS` come newest first by `releaseDate` on their first page; `orderBy=RELEASE_DATE&orderDirection=DESC` gives the same order (it adds nothing)
- Every release carried `releaseDate` (`YYYY-MM-DD`) and `streamStartDate` (`2026-11-28T00:00:00.000+0000`). They often differ: *Delusional Daydreams (Sped Up)* 2025-04-25 / 2025-06-13, *Control* 2018-12-28 / 2020-11-08
- *Appears on* lists other artists' singles with the artist **featured** at album level (7 of TryHardNinja's 13), and also compilations and EPs where the artist is not credited on the album at all (5 of 13)
- The artist's *All tracks* (`pages/contributor` → `ITEM_LIST_WITH_ROLES`, 0006) is ordered by popularity, pages by at most 50 (`limit=100` is a `400`), and lists the artist as `FEATURED` on 1 of 291 tracks; none of the 7 featured singles in *Appears on* is in it. It is not a source of features (decision 15)
- Album tracks (`albums/{id}/tracks`) carry `isrc` (`QTAFB2642213`) and `streamStartDate`; their `album` object has no `releaseDate`, so a track's release date comes from the release it was fetched from
- A playlist (`users/{id}/playlists`, `playlists/{uuid}`) carries `created`, `lastUpdated` and `lastItemAddedAt`
- The description (`POST playlists/{uuid}`, `description=`) on a throwaway private playlist: 255, 256, 500, 501, 1000, 1001, 2000 and 4000 ASCII characters and 300, 500, 1000 and 2000 CJK characters (5897 bytes) were stored and read back unchanged, newlines and `{"a":[1,2]} <x> & ü` included; 8000 characters answered `500` (`subStatus 999`) and left the description as it was. The limit counts characters, not bytes

Verified (2026-12-08, recorded fixtures `crates/api/tests/fixtures/metadata/playlist_page_with_video.json`, `album_page.json`): playlist items and album pages' tracks carry `isrc`.

Still assumed:

- A1: the three lists stay in `releaseDate` order past their first page (seen on first pages only; the stop rule depends on it). Checked at acceptance on an artist with more than 50 EPs and singles. **Held** (2026-12-09, TryHardNinja, 220 EPs and singles, release days from Tidal's public album pages): rows 47–54 of EPs and singles, across the 50th, run 2022-11-18, 10-21, 10-08, 10-01, 09-10, 04-15, 03-20, 03-20, newest first
- A2: Tidal's description limit is somewhere from 4000 to 7999 characters; this spec uses 4000
- A3: a release announced for a later day has a `streamStartDate` after today (none was seen)
- A4: a track on which the artist is featured inside another artist's album (not credited on the album) is listed in *Appears on* through that album; not seen either way. If it is not, such features are not offered: checked at the hands-on run. Still open after the run of 2026-12-09, which met no such track (the one Appears on track offered, Mori Calliope's on the compilation *J-POP ON : GAME MODE*, lists Mori Calliope as the track's main artist)
- A5: the description written through `POST playlists/{uuid}` is what Tidal's own apps show (seen read back through the API, not in the apps)

## Decisions

Answered by the user on 2026-12-08, in #125:

1. **Where the state lives**: the playlist's Tidal description, after a notice that says, in plain words, that tidal-player maintains it and it is not to be edited by hand; a broken block is "not tracking", never an error. *(Lost: a local state file, which does not sync between devices)*
2. **The baseline**: the day of the last confirmed update, compared with each release's `releaseDate`; the first update offers the last `tracking_first_months` months *(replaced by [0034](0034-tracking-ranges.md))*
3. **Shown but not picked tracks are not remembered**: the baseline moves forward on a confirmed update, so they are not offered again
4. **Where "featured on" comes from**: left to this spec (answered in 15)
5. **Alternate versions** are dropped with `hide_versions`; remixes are kept, and the page's filter narrows them
6. **De-duplication**: left to this spec (answered in 17)
7. **Only own playlists** track artists; deleting the playlist deletes the state
8. **The CLI** is #126; this spec is the TUI only
9. **The candidates open as a page**, with filter, sort and selection, and a confirm action; leaving adds nothing
10. *(No new state requests: the description is read and written through 0006's and 0022's requests)*
11. ***Stop tracking* asks `y/n`** under `confirm_removals`
12. *(`logout` has nothing to forget)*
13. ***Track in playlist…*** reuses the *Add to playlist…* picker, *New playlist…* first

Proposed by this draft and accepted as proposed by the user on 2026-12-08:

14. **The block's format**: the notice line, `since:` and one `artist: <id> <name>` per artist (above). *Alternatives*: one line of JSON (shorter, unreadable in Tidal's apps); IDs without names (shorter, but the TUI would fetch every name to show `tracking …`) *(replaced by [0034](0034-tracking-ranges.md))*
15. **Sources of new tracks**: the artist's albums, EPs and singles, and *Appears on*, then each new release's tracks filtered to those with the artist on the track. *All tracks* (credits) is not used: the probe found it misses featured singles, orders by popularity and must be read whole. *Alternative*: *Appears on* plus *All tracks* (6 more requests for an artist like TryHardNinja, for 1 more featured track in the probe)
16. **One popup for starting and editing**: *Track artists…* and *Edit tracked artists…* open the same checklist (tracked artists, then favorites). *Alternatives*: an artist search in the popup (a search request per keystroke, a new kind of popup); separate *Add artist…* / *Remove artist…* actions
17. **De-duplication**: by track ID and by ISRC, against the playlist and among the candidates, the earlier release kept. *Alternatives*: by track ID only (a single's track and the album's copy of it both offered, and both added if both are picked); keep the later release (the album's copy)
18. **Confirm**: `u` (`ConfirmUpdate`) on the page; with a selection it adds the selected tracks, without one it asks before adding every row shown. *Alternatives*: `Enter` (but `Enter` plays a track on every other list, and a candidate is worth hearing first); adding nothing without a selection
19. **Marks**: `↻ ` before the row's title in the library; `tracking <names>` in the page title. *Alternatives*: a column; a suffix after the title
20. **Limits**: 50 artists, 4000 characters. *Alternative*: characters only (an update of 120 artists reads at least 360 lists)
21. **The baseline written** is the day the candidates were fetched, not the day of the confirm, so a release that came out between the two is offered next time. *Alternative*: the confirm's day
22. **The first update's range**: `tracking_first_months`, default 3, read by the player. *Alternatives*: a fixed 3 months; asked each first update *(replaced by [0034](0034-tracking-ranges.md))*

## Out of scope

- The CLI (`playlist create` / `track` / `update`): #126, [0033](0033-tracking-commands.md)
- Updating on a schedule or in the background, and telling the user that new tracks exist without an update
- Tracking artists in followed playlists or in *Collected Tracks*
- Remembering tracks that were shown and not picked (decision 3)
- Looking up artists other than favorites and tracked ones in the Tracked artists popup (*Track in playlist…* from any artist's page covers them)
- Sorting by release date (#62's columns)
- Videos

## Implementation notes (choices made where the spec was silent, 2026-12-08)

- **Reading the block**: the user's text is the description before the last notice line, less the line break that ends it and at most one blank separator line (a `\r` before either is dropped too); the rest of it is kept as written, so `render`'s output reads back exactly. Blank lines after the block are ignored, so a description ending in a line break is not broken. Spaces and `\r` at the end of a block line are trimmed. The line after the notice must be `since:` and the `artist:` lines follow it; any other order is broken. `since:` must be `never` or a real calendar day (`2026-02-30` is broken). An `artist:` line needs a numeric ID; its name may be empty and is trimmed
- **Writing the block**: with no user's text the description is the block alone, otherwise the user's text, a blank line and the block. A name's line breaks become spaces. The artist limit is checked first (`TooLong::Artists`), then the characters (`TooLong::Characters`) of the whole description as written, user's text and notice included
- **Dates**: `Date::parse` is strict `YYYY-MM-DD` and refuses days that do not exist; `Date::parse_tidal` reads the date part of `releaseDate` and `streamStartDate` as written, ignoring the time and offset. The fetched date is the player's UTC day (`Date::from_unix_secs`), computed in `tidal-player-api`, since core has no clock. A `Date` crosses the protocol as the string `"YYYY-MM-DD"`
- **Candidates**: `candidates` takes the new releases of every tracked artist and list in any order. A track ID or ISRC seen in two releases keeps the earlier release, then the lower track ID; the same track twice in one release is one row. Releases of the same day keep the order they were fetched in
- **Fetching updates** (S2, `tidal-player-api::library::updates`): "today" is the UTC day of the `Authenticator`'s clock. An artist's three lists are read in parallel, each in pages of 50; its releases are fetched one after the other, so 4 artists at a time are at most 4 album requests at a time. A release in several lists or of several artists is fetched once for the whole update, its failure included, so the artists that share it fail together. A page shorter than 50, or one that reaches the list's total, is the list's last; a page whose last row has no readable `releaseDate` does not stop the paging. Every artist failing fails the request with the first artist's error (in the order asked); some failing is an answer with `failed`. A failed artist's tracks are not offered under another artist's release, since `candidates` looks only for the artists that were read
- **The TUI** (S3): *Track in playlist…* is 0006's playlist picker with a tracking purpose (`Track <artist> in`); its *New playlist…* is prefilled with the artist's name and adds no track. The Tracked artists popup loads the favorite artists whole, filters with `/` (`Esc` while typing clears the filter), and shows a failure to load them as a status row, as the playlist picker does. A save refused by a limit keeps the popup open so artists can be unchecked. Writes that add a block start from `user_text`, so a broken block is replaced. A second `u` while a confirm runs does nothing; after `Done` the playlist's header is read again before the block is rewritten. A failed `EditPlaylist` after the add still closes the page and drops it from history, since a second confirm would add the tracks again; a page the user has already left has its rows emptied instead. `ConfirmUpdate` is listed in every list window's keys help, dim off the New tracks page. There is no actions popup on a playlist's own page, so the playlist actions are on its rows (library, search, browse)
