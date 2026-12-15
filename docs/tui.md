English | [正體中文](zh-TW/tui.md)

# The TUI

Plain `tidal-player` (optionally with [items](playback.md#items)) opens the terminal interface. With no player running, the player and the screen run in one process (standalone): quitting stops playback and releases the audio device. With a player already running (a [daemon](daemon.md), or another TUI), the TUI attaches to it instead: the screen and the keys are the same, and quitting leaves the music playing (see [Attaching a TUI](daemon.md#attaching-a-tui)). Design: [spec 0004](specs/0004-queue-and-controls.md), [spec 0005](specs/0005-daemon-and-clients.md) and [spec 0006](specs/0006-library.md) (pages and the library) and [spec 0007](specs/0007-search.md) (search) and [spec 0011](specs/0011-mixes-and-radio.md) (mixes and radio) and [spec 0008](specs/0008-keymap-and-config.md) (keymap, config files and the keys help) and [spec 0013](specs/0013-key-hints.md) (key hints) and [spec 0014](specs/0014-device-selection.md) (the output device) and [spec 0016](specs/0016-cover-art.md) (the album cover) and [spec 0021](specs/0021-lyrics.md) (lyrics) and [spec 0027](specs/0027-logs-page.md) (the logs page).

## The screen

One frame titled `tidal-player`, with the **playback window** (4 rows, more with the [album cover](#album-cover)) at the top and one **page** below it. The first page is the **queue**; [Pages](#pages) lists the others:

```
┌tidal-player──────────────────────────────────────────────────────────────────┐
│▶ Hell Above · Pierce The Veil                     shuffle  repeat: queue  80%│
│  Collide With The Sky                                                        │
│  LOSSLESS FLAC 16-bit 44.1 kHz → hw:1,0 · not bit-perfect: volume below 100% │
│  ━━━━━━━━━━━━━━━━━━━━━━━━━──────────────────────────────────────  1:23 / 3:32│
│┌Queue (12)──────────────────────────────────────────────────────────────────┐│
││  1   May These Noises Start…  Pierce The Veil    Collide With The S…   4:01││
││▶ 2   Hell Above               Pierce The Veil    Collide With The S…   3:32││
││  3   A Match Into Water       Pierce The Veil    Collide With The S…   4:22││
│…                                                                             │
││  9   I'm Low On Gas And You…  Pierce The Veil    Collide With The S…   3:43││
││  ── Suggested ─────────────────────────────────────────────────────────────││
││  10  If I'm James Dean, You…  Sleeping With Si…  With Ears To See A…   3:39││
```

### Playback window

1. The state, the title and the artists, and on the right the modes:
   - `▶` playing, `⏸` paused, `…` loading or buffering, `■` stopped; `Nothing playing` when the queue is empty
   - `shuffle` when shuffle is on, `repeat: queue` or `repeat: track` when repeat is on, `autoplay` when autoplay is on, then the volume (`80%`), or `muted`
2. The album
3. How it plays: the quality Tidal granted, the format, the output device, and `bit-perfect` or why it is not (as the "Track" and "Output" lines of [`play`](playback.md#output-kinds-and-bit-perfect)), then ` · device released` while paused with the device [released](daemon.md#releasing-the-device-while-paused). When something went wrong, the message takes this row instead (see [Failures](#failures)); so does `Disconnected from the player: reconnecting…` while an attached TUI has lost its player
4. The progress bar, the position and the length. When Tidal does not give the length, there is no bar: `1:23 / ?:??`. With the [album cover](#album-cover) the window is taller and the bar is on its last row

At start the player resumes the last session: the queue it had, `■` stopped at the same position, with its modes and volume; `Space` plays from there (see [Resuming the last session](playback.md#resuming-the-last-session)).

#### Album cover

When the terminal can draw images, the album cover is drawn left of these lines, and the playback window is taller while it shows (`cover_img_rows`, 6 rows by default) so the cover is square:

```
┌tidal-player──────────────────────────────────────────────────────────────────┐
│████████████ ▶ Hell Above · Pierce The Veil        shuffle  repeat: queue  80%│
│████████████   Collide With The Sky                                           │
│████████████   LOSSLESS FLAC 16-bit 44.1… · not bit-perfect: volume below 100%│
│████████████                                                                  │
│████████████                                                                  │
│████████████   ━━━━━━━━━━━━━━━━━━━━──────────────────────────────  1:23 / 3:32│
│┌Queue (12)──────────────────────────────────────────────────────────────────┐│
```

- **When it shows**: `cover_img` is on (the default), the terminal draws images with one of the protocols below, and the terminal is large enough: at least `cover_img_rows + 2` rows inside the frame, and the cover's width plus 21 columns. In a smaller terminal the window is the usual 4 rows, and the cover comes back as soon as the terminal is resized larger. While the cover shows, its place is kept whatever plays: with nothing playing, a track without a cover, or while its cover loads, the area is blank and the window stays tall, so the page below does not jump between tracks
- **Protocols**: at start the TUI asks the terminal which one it supports (it waits at most 2 seconds for the answer, once):

  | Protocol | Terminals |
  |---|---|
  | kitty graphics | kitty, Ghostty |
  | sixel | foot, xterm (started with `-ti vt340`), mlterm |
  | iTerm2 inline images | iTerm2, WezTerm |

  Tried so far: foot (sixel), kitty, WezTerm (iTerm2) and tmux 3.8 in foot. The other terminals here are listed from `ratatui-image`'s compatibility notes and have not been tried yet, nor have GNOME Terminal and `halfblocks`; if one does not behave as described, please open an issue

  A terminal that answers with none of them (GNOME Terminal and other VTE terminals without sixel, the Linux console) shows no cover, and so does Konsole, whose sixel is not trusted (try `cover_img_protocol = "sixel"` there): the window is the usual 4 rows. `cover_img_protocol = "halfblocks"` draws a low-resolution cover with coloured `▀` cells in any colour terminal
- **Forcing a protocol**: `cover_img_protocol` (`auto`, `sixel`, `kitty`, `iterm2`, `halfblocks`) picks one whatever the terminal answered, for a terminal whose answer is wrong (xterm with window operations disallowed, its default, answers without its cell size, so `auto` finds nothing: set `"sixel"`). The TUI cannot see what the terminal drew: if the cover shows garbage or nothing, force another protocol or turn the cover off
- **tmux**: the image goes through tmux to the outer terminal, which needs passthrough. The TUI switches it on for its own pane by itself at start (`tmux set -p allow-passthrough on`), so usually there is nothing to do; only if that fails (a tmux too old for per-pane options, for instance) put `set -g allow-passthrough on` in `tmux.conf`. The protocol is the outer terminal's, the one the TUI found when it started. tmux is recognized by `TERM` (`tmux-…`) or `TERM_PROGRAM=tmux`
- **Turning it off**: `cover_img = false` (or `TIDAL_PLAYER_COVER_IMG=off`): the TUI sends the terminal nothing and the screen is exactly as without the cover. See [Configuration](config.md#apptoml) for the three settings
- **Where the image comes from**: the TUI never downloads a cover. The player (standalone, or the daemon an attached TUI shows) keeps the current track's cover in its cover cache (see [Album covers](mpris.md#album-covers)), and the TUI reads it from there, a moment after the track starts the first time. So `max_cover_arts = 0` shows no cover, and the TUI and its daemon must use the same cache directory: set `TIDAL_PLAYER_CACHE_DIR` for both or for neither
- A cover that cannot be read or decoded leaves the area blank for that track, and the log says why once

### Queue

The queue in the order it plays (shuffled when shuffle is on). The playing track is marked `▶` and kept in view when it changes. The highlighted row is the **cursor**, which you move with the keys below; it stays on its track when the queue changes, and moves to the neighbouring row when its track is removed. Tracks added by [autoplay](#shuffle-repeat-and-autoplay) come after a `Suggested` row and are drawn dimmed.

In a narrow terminal the columns are cut with `…`; the album column goes first, then the artist. In a terminal of fewer than 8 rows (9 while the session-expired line shows) only the playback window is shown, whatever the page. When the session has expired, the last row says `Session expired — run "tidal-player login" in another terminal` (see [Logging in](login.md)).

## Keys

The default keys, with the command each one runs. Every key can be changed in `keymap.toml`, and the settings below in `app.toml`: see [Configuration](config.md), which lists every command with its key syntax (`C-s` is Control-s, `M-p` Alt-p, `backtab` Shift-Tab).

| Key | Command | Does |
|---|---|---|
| `space` | `ResumePause` | play/pause |
| `n` / `p` | `NextTrack` / `PreviousTrack` | next / previous track |
| `>` / `<` | `SeekForward` / `SeekBackward` | seek forward / backward by the seek step (5 s) |
| `^` | `SeekStart` | back to the start of the track |
| `C-s` | `Shuffle` | shuffle on/off |
| `C-r` | `Repeat` | repeat: off → queue → track → off |
| `A` | `ToggleAutoplay` | autoplay on/off |
| `+` / `-` | `VolumeUp` / `VolumeDown` | volume up / down by the volume step (5 %) |
| `_` | `Mute` | mute / unmute |
| `D` | `SwitchDevice` | choose the [output device](#output-device) (the Devices popup) |
| `T` | `SwitchTheme` | choose a [theme](#themes) (the Themes popup) |
| `o` | `AddToQueuePrompt` | add a link or track ID to the end of the queue |
| `O` | `PlayNextPrompt` | add a link or track ID to play next |
| `j`, `down`, `C-n` / `k`, `up`, `C-p` | `SelectNextOrScrollDown` / `SelectPreviousOrScrollUp` | move the cursor down, up |
| `g g` / `G`, `end` | `SelectFirstOrScrollToTop` / `SelectLastOrScrollToBottom` | move the cursor to the top, to the last loaded row |
| `C-f`, `page_down` / `C-b`, `page_up` | `PageSelectNextOrScrollDown` / `PageSelectPreviousOrScrollUp` | move the cursor down, up by a window's height |
| `enter` | `ChooseSelected` | on the queue: play the entry; on a page: play the track with its list, or open the album, playlist or artist (see [Playing and queueing](#playing-and-queueing-from-a-page)); in a popup: run the entry |
| `Z`, `C-z` | `AddSelectedItemToQueue` | add the selected track, album or playlist to the end of the queue |
| `d d` | `RemoveSelectedItem`* | remove the row under the cursor from its list (the queue, your playlists, your collection), after a [`y/n` question](#confirming-removals); `RemoveFromQueue` does the same on the queue and has no key of its own |
| `s c` | `SelectCurrent`* | [select](#selecting-rows) the row under the cursor, or unselect it |
| `s j`, `s <N> j` / `s k`, `s <N> k` | `SelectDown`* / `SelectUp`* | select `N` rows (default 1) from the cursor down, up |
| `s m` | `SelectMotion`* | motion mode on / off: the rows between where it started and the cursor are selected |
| `s a` | `SelectionActions`* | the actions on the selected rows |
| `d s` | `RemoveSelection`* | remove the selected rows from their list, after a [`y/n` question](#confirming-removals) that lists them |
| `S t` / `S a` / `S A` / `S d` / `S D` | `SortTrackByTitle`* / `SortTrackByArtists`* / `SortTrackByAlbum`* / `SortTrackByDuration`* / `SortTrackByAddedDate`* | [sort](#sorting-a-list) the focused track window by title, artists, album, duration, date added |
| `S r` | `ReverseTrackOrder`* | reverse the order the focused track window shows |
| `S l a` / `S l r` | `SortLibraryAlphabetically`* / `SortLibraryByRecent`* | on the library page: sort its three windows by name, or back to recently added first |
| `z` | `Queue` | open the queue page |
| `g l` | `LibraryPage` | open the library |
| `g y` | `LikedTrackPage` | open [Collected Tracks](#the-library-and-collected-tracks) |
| `g s` | `SearchPage` | open the [search](#search) page (on a search page: back to its input) |
| `g m` | `MixesPage` | open your [mixes](#mixes-and-radio) |
| `g b` | `BrowsePage` | open the [browse](#browse) page: what Tidal picks (home, genres, moods, decades) |
| `l`, `g L` | `LyricsPage` | open the [lyrics](#lyrics) of the playing track |
| `g o` | `OpenLogs` | open the [logs](#logs) page |
| `e` | `ExportLogs` | on the logs page: [export](#logs) the lines it holds to a file |
| `g p` | `OpenSpotifyLinkFromClipboard` | open the Tidal link in the [clipboard](#links-and-the-clipboard) |
| `r` | `GoToRadio` (an `[[actions]]` entry) | open the [radio](#mixes-and-radio) of the selected track or artist |
| `/` | `Search` | [filter](#filtering-a-list) the rows of the focused window or the queue |
| `backspace`, `C-q` | `PreviousPage` | back to the previous page |
| `tab`, `backtab` | `FocusNextWindow`, `FocusPreviousWindow` | focus the next, previous pane of a page (on the artist page, the left or right half) |
| `[`, `]` | `PreviousTab`, `NextTab` | show the previous, next tab of the focused pane (the artist page's *Top tracks* / *All tracks* and *Albums* / *Appears on*; a [browse](#browse) page's sections) |
| `g a`, `C-space` | `ShowActionsOnSelectedItem` | the [actions](#actions) on the selected row |
| `a` | `ShowActionsOnCurrentTrack` | the actions on the playing track |
| `f` | `RoleFilter` | in an artist's *All tracks*: the [role filter](#the-role-filter) |
| `N` | `CreatePlaylist` | in the library: [a new playlist](#editing-your-playlists) |
| `C-k` / `C-j` | `MovePlaylistItemUp` / `MovePlaylistItemDown` | on your own playlist's page: [move the track](#editing-your-playlists) up / down |
| `esc` | `ClosePopup` | close a popup or the open prompt, or cancel a list that is loading; on a page: clear the focused window's kept [filter](#filtering-a-list), or else its [selection](#selecting-rows); on the lyrics page: follow the current line again; on the logs page: follow the newest line again |
| `?`, `C-h` | `OpenCommandHelp` | the [keys help](#the-keys-help) |
| `q`, `C-c` | `Quit` | quit (an attached TUI detaches; the player keeps playing) |

`g g` is two presses of `g`; `g l`, `g y`, `g s`, `g m`, `g L` and `g a` are `g` and the second key. `s` starts the [selection](#selecting-rows) keys and `S` the [sort](#sorting-a-list) keys the same way. A `g` followed by any other key does what that key does. Wait after `g` and a [hint](#key-hints) lists the second keys. With an empty queue only the volume, mute and mode keys (and `o`/`O`, `q`) do something on the queue; the modes and the volume then apply to what you add next.

While a popup is open, only its own keys act (see [Actions](#actions)); `space`, `n`, `q` and the others do not reach the player. Text inputs (the `o`/`O` prompt, the search input, the playlist name, a [filter](#filtering-a-list) while you type it) take every printable key whatever the keymap says.

The steps are `volume_step` (1–25 %, default 5) and `seek_duration_secs` (1–600 s, default 5) in `app.toml`, or `TIDAL_PLAYER_VOLUME_STEP` and `TIDAL_PLAYER_SEEK_STEP`; see [Settings](playback.md#settings). An attached TUI uses its own `keymap.toml` and steps, not the daemon's.

### The keys help

`?` (or `C-h`) opens a popup titled `Keys` anywhere except in a text input, listing the keys that act **where you are**: the open popup's or the focused window's keys first (`Queue`, `Library · Albums`, `Search · Tracks`, …), then `Lists`, `Pages`, `Playback`, `Actions` (your `[[actions]]` bindings) and `App`. The keys shown are the effective ones, after `keymap.toml`, in the file's syntax, so they can be pasted into it. A key that would do nothing right now (playback keys on an empty queue, anything while disconnected) is dimmed.

```
┌Keys────────────────────────────────────────────────────────┐
│ Library · Albums                                           │
│   enter           open the album                           │
│   Z  C-z          add to the end of the queue              │
│   g a  C-space    actions on the selected row              │
│ Lists                                                      │
│   j  down  C-n    move down                                │
│   …                                                        │
│ / filter · enter run · esc close                           │
└────────────────────────────────────────────────────────────┘
```

- The list keys (`j`, `k`, `C-f`, `G`, …) move the highlight over the keys
- `/` starts a **filter**: type to keep the keys whose keys, command name or text contain what you typed (ignoring case); `backspace` deletes, `enter` stops typing and keeps the filter, `esc` clears it. Nothing matches: `No keys match "xyz"`
- `enter` closes the help and **runs** the highlighted key, as if you had pressed it where you opened the help
- `esc` (with no filter), `?` or `q` close it. While it is open no other key acts

### Key hints

When you press the first key of a sequence (`g`) and wait, a **hint** box opens at the bottom of the page after a second, titled with the keys pressed so far (`g …`), listing the keys that can follow and what each does here:

```
│┌g …─────────────────────────────────────────────────────────────────────────┐│
││a  actions on the selected row     y  Collected Tracks                       ││
││g  move to the top                 s  the search page (on one: its…         ││
││l  the library                     m  your mixes                            ││
│└────────────────────────────────────────────────────────────────────────────┘│
```

- Only keys that act where you are are listed, with the [keys help](#the-keys-help)'s texts and in its order; a key that would do nothing right now is dimmed. Your `keymap.toml`'s sequences are listed too, and a key that starts a longer sequence shows how many bindings it leads to (`l  +2`): press it to see the next level
- The hint changes nothing about the keys: press the next key whether it is shown or not. Typed faster than the delay, a sequence never shows it. It closes when the sequence completes, when a key starts nothing (`esc` cancels) or when the keys help opens
- When the entries do not fit, the last one reads `… +N more`; `?` lists them all. It is not drawn while the keys help is open, during a whole-list load, or in a terminal too small for the page
- `key_hints = false` in `app.toml` (or `TIDAL_PLAYER_KEY_HINTS=off`) turns it off; `key_hints_delay_ms` (0–10 000, default `1000`; `0` shows it at once, or `TIDAL_PLAYER_KEY_HINTS_DELAY_MS`) sets the wait. An attached TUI uses its own settings; see [`app.toml`](config.md#apptoml)

## Pages

The area below the playback window shows one page at a time. Opening a page puts it on top of a **history**; `Backspace` (or `Ctrl-q`) goes back to the page under it, exactly as you left it (its rows, cursors and focus), without fetching again. Opening a page always fetches it fresh. The TUI starts on the library, with the queue under it (`Backspace` or `z` shows it). The queue is always at the bottom of the history and cannot be closed; opening the page that is already on top does nothing, and the history keeps the last 50 pages.

| Page | Opened with | Windows (`Tab` moves between panes) |
|---|---|---|
| Queue | `z`; `Backspace` from the library at start | the queue |
| Library | `g l`; the page at start | Playlists, Albums, Artists |
| Collected Tracks | `g y`; `Enter` on the pinned row of the library's Playlists | the tracks |
| Search | `g s` | the input, the top hit, Tracks, Albums, Artists, Playlists (see [Search](#search)) |
| Mixes | `g m` | your mixes (see [Mixes and radio](#mixes-and-radio)) |
| Browse | `g b`; `Enter` on a link | what Tidal picks, and the pages it leads to (see [Browse](#browse)) |
| Mix | `Enter` on a mix | the mix's tracks |
| Lyrics | `l`, `g L` | the lyrics of the playing track (see [Lyrics](#lyrics)) |
| Logs | `g o` | the player's log lines (see [Logs](#logs)) |
| Radio | `r` on a track or an artist; *Go to radio* | the radio's tracks |
| Album | `Enter` on an album; *Go to album* | the album's tracks |
| Playlist | `Enter` on a playlist | the playlist's tracks |
| Artist | `Enter` on an artist; *Go to artist* | two panes of two tabs: Top tracks \| All tracks, and Albums \| Appears on (`[` `]` switch a pane's tab) |

Each page has a title row above its windows: `Library`, `Collected Tracks · 362 tracks`, `<album> · <artists> · <year> · 17 tracks · 1:02:15`, `<playlist> · 39 tracks · 2:41:07`, `Mixes · 7 mixes`, `<mix> · 10 tracks`, `<track> Radio · <artists>`, `<artist> Radio`, `Lyrics · <track> · <artists>`, or the artist's name. The counts are Tidal's totals, shown as soon as the first rows arrive.

```
┌tidal-player──────────────────────────────────────────────────────────────────┐
│▶ Hell Above · Pierce The Veil                     shuffle  repeat: queue  80%│
│  Collide With The Sky                                                        │
│  LOSSLESS FLAC 16-bit 44.1 kHz → hw:1,0 · not bit-perfect: volume below 100% │
│  ━━━━━━━━━━━━━━━━━━━━━━━━━──────────────────────────────────────  1:23 / 3:32│
│Library                                                                       │
│┌Playlists (22)───────────────┐┌Albums (14)──────────────────┐┌Artists (196)─┐│
││  Collected Tracks        362││Collide With Th…  Pierce The…││Pierce The Ve…││
││  Running                  42││Misadventures     Pierce The…││Sleeping With…││
││♥ Late night               17││Hold On Till May  Pierce The…││Bring Me The… ││
│…                                                                             │
```

### Windows

A page with several windows draws them side by side when the frame is at least 60 columns wide inside:

- **Library**: Playlists 40 %, Albums 40 %, Artists 20 % (`[layout] library = { playlist_percent, album_percent }` in [`app.toml`](config.md#apptoml) changes the first two; Artists takes the rest)
- **Artist**: the left pane (60 %) has the tabs *Top tracks* and *All tracks*, the right pane (40 %) *Albums* (albums, then EPs and singles) and *Appears on*; a pane shows its active tab and its title lists the pane's tabs with the active one highlighted, then `[ ]`: `Top tracks (91) │ All tracks  [ ]` (a title too narrow for the other tab's name drops it)

Below 60 columns only the focused window is drawn, its title followed by `‹Tab›` (on the artist page the tab list and `[ ]` come first, then `‹Tab›` for the other pane). `Tab` focuses the next pane and `Shift-Tab` the previous, wrapping, each on the tab it last showed; `[` and `]` switch the focused pane's tab (*All tracks* is fetched the first time it shows); they do nothing on pages whose panes have one tab. Every window keeps its own cursor; the focused window's is highlighted and the others' are dimmed. Playlist rows show the number of tracks and a `♥` for playlists you follow; album rows the artists and the year (and `EP` or `Single`, when the window has room); tracks that Tidal does not stream in your country are dimmed, as the player will skip them.

### The library and Collected Tracks

What you favorite on Tidal is your **collection**, and the player says *collection* where Tidal does: tracks go to *Collected Tracks*, albums, artists and playlists to your *collection* (the commands keep spotify-player's names, `AddToLiked`, `DeleteFromLiked`, `LikedTrackPage`).

The library's Playlists window starts with a **pinned row**, *Collected Tracks*, with the number of tracks you collected, then your playlists. It is drawn as a playlist of yours (no `♥`), is always first whatever the order of the playlists, and the cursor starts on it:

```
┌Playlists (22)───────────────┐
│  Collected Tracks        362│
│  Running                  42│
│♥ Late night               17│
```

The window's title counts the playlists only. A player that does not send the total (an older daemon) leaves the count off.

| Key / action | On the pinned row |
|---|---|
| `Enter` | opens the Collected Tracks page (as `g y`) |
| `Z`, `C-z`, *Add to queue* | adds every collected track at the end of the queue |
| *Play next* | adds every collected track after the playing one |
| *Add to playlist…* | adds every collected track to the chosen playlist, as for an album |
| `g a`, `C-space` (the actions popup) | *Open*, *Add to queue*, *Play next*, *Add to playlist…*: no collection, rename, description, public or delete actions |
| `/` | matched by its name, `Collected Tracks`, like a playlist's title, and counted in the matches |
| `s c`, `s <N> j`/`k`, `s m` | cannot be selected: `s c` on it does nothing, and a count or motion that covers it selects the playlists only |
| `d d`, `d s` | do nothing to it |
| `r`, *Go to radio* | nothing |

*Add to queue*, `Z`, *Play next* and *Add to playlist…* need every track, so they fetch the remaining pages first (`Loading 300 of 1 234…`, `Esc` cancels with nothing sent; above 40 000 tracks they are refused, as in [Playing and queueing from a page](#playing-and-queueing-from-a-page)). With no collected tracks nothing is sent and the message row says `Collected Tracks is empty`.

The Collected Tracks page (`g y`, or `Enter` on the pinned row) lists your collected tracks like any track list. Adding or removing a track's collection from anywhere fetches the library again when it is in the history, so the pinned row's count follows.

### Lists load as you scroll

Every list is fetched a page at a time: the first page when the page opens, then the next when the cursor comes within one window height of the last loaded row. Meanwhile the last row says `Loading more…`; if that fails, the message takes its place, and the next cursor move near the end tries again. The total in a window's title is Tidal's, known from the start, so `Collected Tracks (362)` shows its size before the rows are all there. `G` goes to the last row loaded so far (and so loads the next page). A window's rows load while the music plays and never delay a key.

The page size is `page_size` in `app.toml` or `TIDAL_PLAYER_PAGE_SIZE` (1–10 000, default 100; the playlists and credits lists are fetched in pages of at most 50); see [Settings](playback.md#settings).

While a page is being fetched its windows say `Loading…`. A failed fetch shows its message in the page (`Could not load the library: Could not reach Tidal: …`, `Could not load Collected Tracks: <reason>`, `Album 123 was not found`, the session-expired message); `Backspace` goes back, and opening the page again tries again. An empty list says so: `No playlists yet`, `No albums in your collection yet`, `No artists in your collection yet`, `No collected tracks yet`, `This album has no tracks`, `This playlist has no tracks`, `No top tracks`, `No albums`, `No credits` (`No credits (37 hidden)` when the filters left nothing).

While the player is unreachable (an attached TUI whose player went away) the loaded pages can still be browsed and the history used, but nothing new is fetched: a page opened then shows `Disconnected from the player: reconnecting…` and is fetched again when the player is back.

### The artist's *All tracks*

*All tracks* is Tidal's "Credits for <artist>": every track the artist is credited on, as performer, songwriter, producer or engineer, most popular first. It is fetched when you first focus it. Wide windows show the artist's role categories on each track (`Performer, Songwriter`) next to the album.

Left out, with the number hidden in the window's title (`All tracks (548 · 37 hidden)`): copies without a stereo mix (Dolby Atmos only, which the player cannot decode) and **alternate versions**: a track whose version, or a bracketed part or ` - …` suffix of its title, is one of the hidden words, such as `Instrumental`, `TV Size`, `Sped Up` or `Slowed + Reverb`. `Acoustic`, `Live` and remixes stay. The words are `TIDAL_PLAYER_HIDE_VERSIONS`; see [Settings](playback.md#settings). The other windows show every version.

#### The role filter

`f` in *All tracks* opens a popup with the four role categories (Performer, Songwriter, Producer, Engineer) as check boxes, all checked at first. `j`/`k` move, `Space` toggles one, `Enter` applies, `Esc` cancels. Only tracks where the artist has a checked role are shown, and the title says which are (`All tracks (548 · Performer, Songwriter · 37 hidden)`). More rows load as usual while you scroll. The filter lasts as long as the page is in the history.

## Filtering a list

`/` filters the focused window, or the queue: type, and the window keeps only the rows that contain what you typed, ignoring case. It works on every list: the library's windows, Collected Tracks, an album's or a playlist's tracks, the artist page's four windows, the search page's results, mixes, a mix and a radio.

```
│┌Collected Tracks (548 · /love▏ · 12 matches)───────────────────────────────┐│
││  1    Love Song               The Cure           Disintegration      3:29││
││  2    Lovely                  Billie Eilish      Lovely              3:20││
│…                                                                           │
```

**Typing.** After `/` every key types into the filter (`q`, `n`, `g` and `?` included, whatever `keymap.toml` binds them to), and the rows narrow as you type. Paste works too.

| Key | While typing |
|---|---|
| characters, `space`, paste | add to the filter (at most 100 characters) |
| `backspace` | delete the last character |
| `C-u` | clear the text (you keep typing) |
| `enter` | stop typing; the filter stays |
| `esc` | stop typing and clear the filter |
| `up`, `down`, `page_up`, `page_down` | move over the matching rows |
| `C-c` | quit |

**What matches.** What you typed, spaces included, must appear as it is in one of the row's fields: a track's title, version, artists or album; an album's title, artists or year; a playlist's title; an artist's name; a mix's title or subtitle. Case does not matter (`RÓS` finds `Rós`), accents do (`ros` does not). So `hell ab` finds *Hell Above* and `the veil` every *Pierce The Veil* track, but `pierce hell` finds nothing, as no single field holds it.

**A kept filter.** After `enter` the keys work as usual on the rows shown: `enter` on a track plays **the matching tracks**, from that one (on a list not fully loaded, the whole list is loaded first, as without a filter); `Z`, `g a`, `r`, `d d` on the queue and on lists of yours, and the actions act on the selected row. `esc` clears the filter (and only the filter: a [selection](#selecting-rows) stays) and `/` edits it. Each window has its own filter, kept when you switch windows, go back through the history or the page is fetched again; a newly opened page and a new search start without one. In *All tracks* the role filter and the text filter both apply.

**The title** shows the filter and how many rows match: `Collected Tracks (548 · /love · 12 matches)`, `Queue (40 · /veil · 9 matches)`; while you type, a cursor follows the text. When nothing matches, the window says `No rows match "xyz"`. On the queue the entries keep their queue positions, and `Suggested` shows only when a suggested entry matches.

**Lists that load as you scroll.** A filter looks at the rows loaded so far, and loads more on its own: while fewer matches than a window's height lie below the cursor, the next page is fetched, one at a time, until enough rows match or the list is complete (`Loading more…` under the matches meanwhile). `esc` stops it.

## Sorting a list

`S` and a second key sorts the focused window of tracks; `S l a` and `S l r` sort the library. A sort is only the order the window shows its rows in: it changes nothing on Tidal, in the queue or in another client, and each window has its own.

| Keys | Command | Orders by |
|---|---|---|
| `S t` | `SortTrackByTitle` | title, then version, A to Z |
| `S a` | `SortTrackByArtists` | artist names as shown, then title, A to Z |
| `S A` | `SortTrackByAlbum` | album title, A to Z (tracks of one album keep their order) |
| `S d` | `SortTrackByDuration` | shortest first (tracks without a duration last) |
| `S D` | `SortTrackByAddedDate` | the date the track was added, newest first |
| `S r` | `ReverseTrackOrder` | reverses what the window shows |
| `S l a` | `SortLibraryAlphabetically` | on the library page: playlists and albums by title (albums then by artists), artists by name |
| `S l r` | `SortLibraryByRecent` | on the library page: back to recently added first |

```
│┌Collected Tracks (548 · by title, reversed)─────────────────────────────────┐│
││  1    Zombie                  The Cranberries    No Need to Argue    5:06││
││  2    Yellow                  Coldplay           Parachutes          4:29││
│…                                                                           │
```

**Where it works.** The track sorts act on a window of tracks: Collected Tracks, an album's or a playlist's tracks, the artist page's *Top tracks* and *All tracks*, the search page's *Tracks*, a mix's and a radio's tracks. On any other window (albums, playlists, artists, mixes, the queue, a page still loading) they do nothing, and the [keys help](#the-keys-help) dims them. `S D` needs dates, which only Collected Tracks and a playlist's tracks have: elsewhere the message row says `This list has no added dates`. The library sorts act from any window of the library page, sort its Playlists, Albums and Artists windows at once, and do nothing on other pages; Collected Tracks stays first in Playlists.

**Order and Tidal's order.** Text is compared ignoring case (`abba` and `ABBA` are equal; `Ásgeir` comes after `Zola`, as accents are not folded), and rows with equal keys keep Tidal's order. `S r` on a sorted window flips it between ascending and reversed; on a window in Tidal's order it shows that order reversed (the oldest favorites first, a playlist from its end). Press the active key again (`S t` on a window sorted by title) and the window returns to Tidal's order; another key replaces the sort.

**Lists that load as you scroll.** A sort needs the whole list, so on a list that is not complete it first loads it all (`Loading 300 of 1 234…` in the message row; `Esc` cancels, and nothing is sorted), then sorts. A failed load sorts nothing.

**The rows.** The cursor stays on its track, wherever it moves to. A [filter](#filtering-a-list) and the [role filter](#the-role-filter) apply to the sorted rows, and row numbers count the rows shown. `Enter` on a track plays **the rows as shown**, so a sorted list plays in its sorted order; `Z` and *Add to playlist…* on a whole list still send it in Tidal's order. A [selection](#selecting-rows) keeps its rows through a sort, and `s a` plays or queues them in the order shown. A removal (`d d`, `d s`) acts on the row you see. `C-k`/`C-j` refuse to move tracks in a sorted window and say `Clear the sort to move tracks`: press the active sort key again first.

**The title** says how the window is sorted: `Collected Tracks (548 · by title)`, `Collected Tracks (548 · by title, reversed)`, `Tracks (12 · reversed)` (Tidal's order reversed), and with a kept filter `Collected Tracks (548 · by artists · /love · 12 matches)`. The names are `by title`, `by artists`, `by album`, `by duration`, `by added date`, and `by name` in the library.

**How long it lasts.** A track window's sort belongs to its page, as a filter does: going back and forward keeps it, a page fetched again (a reconnect, a playlist edit) keeps it and sorts the new rows, a newly opened page starts in Tidal's order and a new search clears the search page's. The library's sort lasts for the run: `g l` opens the library as you left it. Nothing is remembered across runs.

The keys are the defaults; bind them in `keymap.toml` as any command ([Configuration](config.md#commands)). A spotify-player `keymap.toml` that binds the sorts under `s` still loads: its `s a` (`SortTrackByArtists`) replaces the default `s a` (`SelectionActions`), with no notice, as any binding of a default's own keys does.

## Selecting rows

Every window that lists rows (a page's lists, the search page's four windows, the queue) has a **selection**: rows you mark, which the `s` keys then act on together. There is no mode to enter: the keys below add rows to the selection or take them out, and the keys that act on the row under the cursor (`enter`, `a`, `d d`, `g a`) keep doing so, whatever is selected.

```
│┌Tracks (12 · 2 selected)────────────────────────────────────────────────────┐│
││+   1  Collide With The Sky      Pierce The Veil    Collide With The Sky 4:01││
││+   2  Hell Above                Pierce The Veil    Collide With The Sky 3:32││
││    3  A Match Into Water        Pierce The Veil    Collide With The Sky 4:22││
```

A selected row has a `+ ` before it (the other rows get two spaces, so the columns stay where they are; a window with nothing selected has no marker column, and a window narrower than 10 columns shows the selection by its style alone) and is drawn in the theme's `selected_row` ([Components](config.md#components); `Bold` by default), under the cursor row's own `selection` style. The window's title counts them after the filter's parts: `Tracks (12 · 2 selected)`, `Collected Tracks (548 · /love · 12 matches · 3 selected, 1 hidden)`, and `· motion` while motion mode is on. Each window keeps its own selection when you move the focus to another.

| Keys | Command | Does |
|---|---|---|
| `s c` | `SelectCurrent` | select the row under the cursor, or unselect it if it is selected; the cursor stays |
| `s j`, `s 5 j` | `SelectDown` | select 1 row (the cursor's), or `N` rows, from the cursor down; the cursor ends on the last |
| `s k`, `s 5 k` | `SelectUp` | the same upwards |
| `s m` | `SelectMotion` | start motion mode at the cursor row; `s m` again ends it |
| `s a` | `SelectionActions` | open the [selection actions](#the-selection-actions) |
| `d s` | `RemoveSelection` | [remove the selection](#confirming-removals) from its list |

`s` alone does nothing; wait after it and a [hint](#key-hints) lists the keys that can follow. `N` is one or more digit keys typed after `s`: `s 5 j` selects 5 rows, `s 1 2 k` 12. Only `SelectDown` and `SelectUp` take a count, and a count of 0, or digits followed by any other key, cancels the sequence. Selecting a row that is selected keeps it selected, and rows past the end of the list are not there (`s 9 j` on the third-last row selects three). In a list that loads as you scroll, rows not loaded yet are not selected; moving the cursor to the end loads the next page as usual.

**Motion mode.** `s m` marks the cursor row as the anchor; while the mode is on, every row from the anchor to the cursor (either way) shows as selected, however the cursor moves (`j`, `k`, `G`, `g g`, `C-f`, …). `s m` again ends the mode and adds those rows to the selection; rows selected before stay selected. `s a` and `d s` act on the selection with the range in it and end the mode. `s c` does nothing in it (the cursor row is always in the range), and the keys help dims it. With a filter set, the range holds the rows shown between the anchor and the cursor. Moving the focus to another window adds the range to the selection.

**Clearing.** `esc` with no popup, prompt or filter input open clears the focused window's selection (and motion mode, range included). On a window with a kept [filter](#filtering-a-list), the first `esc` clears only the filter and the selection stays, so you can filter, select, and press `esc` to see the whole list with your rows still selected; the next `esc` clears the selection. Changing page clears every selection of the page left, and coming back through the history does not bring it back. An action that succeeds clears the window's selection; one that fails leaves it, and a window whose list is fetched again (after a write) loses its selection, except the rows of an action that failed: those are found again in the reloaded list by what they are (the track, album, artist or playlist), also when you scroll to them, until you clear the selection or change it yourself. A queue entry that leaves the queue leaves the selection with it.

**Filters.** A row the [filter](#filtering-a-list) hides stays selected and is acted on; the title says how many are hidden (`2 selected, 1 hidden`), and clearing the filter shows them still selected. Selecting through a filter selects the rows shown.

### The selection actions

`s a` with a selection opens a popup titled `N selected` with the actions that apply to every selected row (with nothing selected it does nothing, and the keys help dims it). They act on the rows in the list's order, hidden rows included:

| Action | Key | Listed when |
|---|---|---|
| *Play* | `p` | always (not for artists): the rows replace the queue and the first plays |
| *Play next* | `N` | always (not for artists) |
| *Add to queue* | `a` | always (not for artists) |
| *Add to playlist…* | | the rows are tracks |
| *Add to Collected Tracks* | | every selected row is a track, and some is not collected, as far as the list knows |
| *Remove from Collected Tracks* | | every selected row is a track, where `d s` removes from Collected Tracks |
| *Add to collection* | | any other selection (albums, artists, playlists), some selected row not in your collection, as far as the list knows |
| *Remove from collection* | | any other selection, where `d s` removes from your collection |
| *Remove from this playlist* | | your playlist's tracks |
| *Remove from queue* | | the queue |

`j`/`k`, `enter` and `esc` work as in any popup, and `p`, `N` and `a` run their action at once, so `s a p` plays the selection. Navigation actions (*Open*, *Go to album*, *Go to artist*, *Go to radio*) are never listed: they act on one row. *Add to playlist…* opens the playlist picker, and the selection clears once the tracks are added (`esc` on the picker keeps it).

## Search

`g s` opens the search page: a one-row input (`Search: `) with the cursor in it, a **top hit** row, and four windows, *Tracks* and *Albums* over *Artists* and *Playlists*.

```
│Search · "pierce the veil"                                                    │
│Search: pierce the veil                                                       │
│Top hit: Pierce The Veil · artist                                             │
│┌Tracks (223)──────────────────────┐┌Albums (55)──────────────────────────────┐│
││King For A Day    Pierce The Veil ││Collide With The Sky  Pierce The Veil 2012││
││Hell Above        Pierce The Veil ││The Jaws Of Life      Pierce The Veil 2023││
│┌Artists (7)───────────────────────┐┌Playlists (3)────────────────────────────┐│
││Pierce The Veil                   ││Pierce The Veil Essentials          15   ││
│…                                                                             │
```

**Typing.** While the input has the cursor every key types into it, so `q`, `n`, `Space` and `g` do not reach the player; paste works too. `Backspace` deletes the last character (on an empty input it does nothing), `Ctrl-u` clears the input, and a query stops at 200 characters. `Ctrl-c` still quits and `Ctrl-q` still goes back.

**Searching.** `Enter` searches (an empty input does nothing). The windows say `Loading…`, then show Tidal's results with their totals, and the cursor moves to the top hit (else the first window with results). A new search on the same page replaces the results. Tidal's **top hit** is its best match, of any kind: `Pierce The Veil · artist`, `Collide With The Sky · album`, a track or a playlist; there is no top-hit row when Tidal names none.

**Moving around.** `Tab` and `Shift-Tab` go input → top hit → Tracks → Albums → Artists → Playlists → input. On a window every key works as on any page (cursor keys, `Enter`, `Z`, `g a`, `Backspace`, …), `/` [filters](#filtering-a-list) the window's results, and `g s` goes back to the input. `Esc` in the input moves to the results. Going back to a search page through the history shows its query and results as you left them; `g s` from another page opens a new, empty search page.

**Results load as you scroll**, 20 at a time (`TIDAL_PLAYER_SEARCH_PAGE_SIZE`, 1–1000; see [Settings](playback.md#settings)), until the window holds all of Tidal's results (Tidal has a few hundred at most for a query). Tracks that exist only in Dolby Atmos are left out, as the player cannot play them, so a title's total can be a little higher than its rows.

**Playing.** `Enter` on a result track plays it with the tracks **already loaded** in *Tracks* queued around it, in result order: right after a search that is 20 tracks; scroll further first to queue more. Nothing more is fetched for that queue. `Enter` on the top hit does the same for a track (a top-hit track that is not among the loaded rows plays first, the loaded rows after it) and opens the page of an album, artist or playlist. Albums, artists and playlists open their pages; `Z` and the [actions](#actions) work as on other pages (search playlists are never your own).

Nothing matches: `No tracks found`, `No albums found`, `No artists found`, `No playlists found`. A failed search shows `Could not search: <reason>` in the page.

## Mixes and radio

`g m` opens your **mixes**: the daily mixes, *My Daily Discovery* and the others Tidal builds for you, in Tidal's order, each row its title and then its subtitle (`My Mix 1  Pierce The Veil, Sleeping With Sirens and more`), cut with `…` when it does not fit. `Enter` on a mix opens its page: the mix's title in the title row, its subtitle under it in dim (when the page is at least 8 rows tall), and its tracks. A mix is a list of tracks like an album's: `Enter` on a track plays it with the rest of the mix queued; `Z` on a mix does nothing (open it first), and its actions popup has *Open* only.

`r` on a selected track or artist (on any page, the queue included) opens its **radio**: `<track> Radio · <artists>` or `<artist> Radio`, up to 100 tracks Tidal suggests. Nothing plays and the queue stays as it is until you press `Enter` on a track (it plays with the rest of the radio queued) or `Z`. *Go to radio* in the [actions](#actions) popup does the same, and so does an `[[actions]]` entry bound to another key (see [config](config.md#actions)); albums, playlists and mixes have no radio.

The pages arrive whole, so they have no scroll loading, and each is fetched fresh when opened; `Backspace` goes back to a page as you left it. Messages in the page: `No mixes yet`, `This mix has no tracks`, `No radio for this track`, `No radio for this artist` (Tidal has none for it, not a failure), and for failures `Could not load the mixes: <reason>`, `Mix <id> was not found`, `Track 1 was not found`, `Artist 1 was not found`. Track rows are the usual ones, a track you cannot stream dimmed.

## Browse

`g b` opens the **browse** page: what Tidal picks for you, as opposed to what you already have. It is one pane of four tabs, switched with `[` and `]`:

| Tab | Rows |
|---|---|
| *Discover* | *Home*, *Staff picks*, *For you*, then *New*, *Top*, *HiRes* and *Clean Content* |
| *Genres* | Hip-Hop, Pop, … |
| *Moods & Activities* | the moods and activities Tidal lists |
| *Decades* | the decades |

Every row of the root page is a **link**: `Enter` opens the page it names, with that page's title in the title row. *Home* is Tidal's personal home (your recently played, recommendations); *Staff picks* is the editorial home; *For you* is Tidal's own `for_you` page. The tab names other than *Discover* are Tidal's, so they follow its wording.

A page a link opens has one **tab per section**, in Tidal's order, named by the section's title (`New Albums`, `Essentials`; an untitled one by what it holds: `Tracks`, `Albums`, `Playlists`, `Artists`, `Mixes`, `More`). A page with one section shows no tab strip and looks like a list. The strip shows as many tabs as fit, always with the active one highlighted, and `…` on a side with more; below 60 columns it is the active tab's name and `[ ]`, as on the artist page. A section title too long for the strip is cut there and whole in the window's title.

```
┌Discover (7) │ Genres │ Moods & Activities │ Decades  [ ]───────────────────┐
│Home                                                                        │
│Staff picks                                                                 │
│For you                                                                     │
```

- Rows are drawn as on any other page: a track as in a playlist, an album as in the library, and so on. A section of **several kinds** (only *Home* has them) puts the kind first on each row: `Track`, `Album`, `Playlist`, `Artist`, `Mix`
- `Enter` on an album, playlist, artist or mix opens that page; `Enter` on a track plays it with the tracks of the section after it (in a section of several kinds, only the tracks are queued); `Z`, the [actions](#actions), the [selection](#selecting-rows), `/` and `g a` work on a row as anywhere. A link has no actions and cannot be selected
- A section loads as you scroll, like any list. A section of *Home* shows a preview first and fetches its whole list the first time its tab is shown: the tab's name ends in `…` until it arrives, the cursor stays where it is, and if the fetch fails the preview stays and the message row says so
- `Backspace` goes back to the page as you left it, tab and cursor included, with nothing fetched; `g b` from another page fetches the root again
- Videos are never shown: video lists, video mixes and playlists made of videos are left out, and so are tracks that are not stereo. A page left with nothing says `Nothing to show here`
- *Home* comes from a Tidal feed that is not documented; if it fails, the page says `Home is not available: Tidal answered <status>` and the rest of browse keeps working. A page Tidal does not know says `Page <path> was not found`

`hide_browse_pages` in [`app.toml`](config.md#apptoml) lists the pages whose links are not shown, by the name after `pages/`; the default, `["videos", "tidal_magazine"]`, hides the two pages that have nothing to show after the rules above. Spec: [0024](specs/0024-browse.md).

## Lyrics

`l` (or `g L`) opens the **lyrics** of the track that is playing, in one window titled `Lyrics`. The page follows the player: when the current track changes (you press `n`, autoplay moves on) the page shows `Loading…` and then the new track's lyrics, as long as it is on top; coming back to it after other pages shows what it had, fetched again only if the track changed meanwhile. A paused or stopped track keeps its lyrics and its highlight.

```
┌Lyrics (synced)───────────────────────────────┐
│Lantern 5 drifts down the river               │  dim: played
│Lantern 6 drifts down the river               │
│Lantern 7 drifts down the river               │
│Lantern 8 drifts down the river               │
│Lantern 9 drifts down the river               │
│Lantern 10 drifts down the river              │  cyan, bold: the current line
│Lantern 11 drifts down the river              │
└──────────────────────────────────────────────┘
```

- **Synced lyrics** (Tidal has timed lines for the track): the window is titled `Lyrics (synced)`. The line being sung is drawn in `lyrics_playing`, the lines before it in `lyrics_played`, the rest in the screen's style (see [Components](config.md#components)). The window scrolls so that the current line stays at its middle row; at the top of the song it stays at the top. A timed line with no text is an empty row, drawn as `♪` while it is the current one. Seeking moves the highlight along
- **Scrolling by hand**: the list keys (`j`, `k`, `C-f`, `C-b`, `g g`, `G`, the arrows) scroll the lyrics. For synced lyrics the first of them stops following: the title says `Lyrics (synced) · scrolled` and the view stays where you put it while the highlight keeps moving. `Esc` jumps back to the current line (with a popup open it closes the popup first). A new track follows again
- **Plain lyrics** (no timed lines): the text as Tidal gives it, from the top, scrolled with the same keys, nothing highlighted
- A line wider than the window wraps by display width (CJK characters take two columns) and is highlighted on all its rows. Lyrics Tidal marks as right-to-left are right-aligned; the characters are sent in their logical order and the terminal orders them, so a terminal without bidirectional text support may show them reversed
- The other keys that act on a row (`Enter`, `Z`, the actions) do nothing here, and there is no cursor
- Messages in the window: `Loading…`, `No lyrics for this track` (an instrumental, or Tidal has none), `Nothing playing` (no current track), and for failures `Could not load the lyrics: <reason>` (for example `Tidal answered 429: try again in a moment`)

## Logs

`g o` opens the **logs** page: the log lines of the player, and of this TUI itself, oldest at the top and newest at the bottom, in one window titled `Logs`. It is where to look when something goes wrong that the message row does not explain: a refresh token that was rejected, a card that could not be reserved, a stream that was reconnected, a state file that was corrupt. Design: [spec 0027](specs/0027-logs-page.md).

```
┌Logs──────────────────────────────────────────────────────────────────────────┐
│13:04:08 INFO  tidal_player::player::runtime: client connected client=3       │
│13:04:09 WARN  tidal_player::player::reserve: cannot reserve card 1: busy     │  yellow
│13:04:11 ERROR tidal_player_api::auth: refresh token rejected: run            │  red
│"tidal-player login"                                                          │
└──────────────────────────────────────────────────────────────────────────────┘
```

- **Lines**: `HH:MM:SS LEVEL target: text`, in local time. The target is the module that logged it (`tidal_player::player::reserve`), so it says where a line came from, the player or this TUI (`tidal_player::tui::…`). A line wider than the window wraps by display width. `ERROR` lines are drawn in the `error` component's style, `WARN` lines in the theme's palette `yellow`, the rest in the screen's style
- **Whose lines**: a TUI attached to a [daemon](daemon.md#attaching-a-tui) shows the daemon's log, asked of it through the player's protocol, merged by time with its own few lines. A standalone TUI has one log. The page keeps the last 1000 lines
- **Following**: the page opens on the newest lines and follows them: they appear within about a second, scrolling the view, and the page asks for them only while it is on top. The list keys (`j`, `k`, the arrows, `C-f`, `C-b`, `page_down`, `page_up`, `g g`, `G`) scroll by log lines. A view that is not at the bottom stays on the lines it shows while new ones arrive, and the title says `Logs · scrolled`. Reaching the bottom (`G`) or `Esc` follows again
- **Filtering**: `/` filters the lines as it filters a list (see [Filtering a list](#filtering-a-list)): only the lines whose text contains what you type, ignoring case, stay, and the title shows `Logs · /reserve · 3 matches`. `Enter` keeps the filter, `Esc` clears it (a kept filter first, then following)
- **Exporting**: `e` writes the lines the page holds (only the matching ones while a filter is kept, all of them, not only the rows in view) to a new file `tidal-player-logs-YYYYMMDD-HHMMSS.log` in the cache directory (`$TIDAL_PLAYER_CACHE_DIR`, else `$XDG_CACHE_HOME/tidal-player`, else `~/.cache/tidal-player`), private to you (mode `0600`), and the message row says `Exported 42 log lines to <path>`. A name taken in the same second gets `-2`, `-3`, … and nothing is overwritten. It works while disconnected with the lines already shown; with nothing to write it says `No log lines to export`
- The keys that act on a row (`Enter`, `Z`, the actions, `s …`, `d …`, `r`) do nothing here, and there is no cursor
- Messages in the window: `Loading…`, `No log lines yet`, `Logging is off: set log_level in app.toml`, `Could not load the log: <reason>` (the lines already shown stay, and it asks again a second later), and the disconnected message while the player is gone

### What is logged and where

Every player (standalone, [daemon](daemon.md#the-log), `play`) writes `tidal-player.log` in its state directory. `log_level` in [`app.toml`](config.md#apptoml) (default `info`; `off`, `error`, `warn`, `info`, `debug`, `trace`) is the lowest level kept from this program's crates; other crates' lines (`reqwest`, `zbus`, …) are kept at `warn` and above whatever it says, because an HTTP crate's lower levels can hold the session's headers. With `off` nothing is kept and no file is created. A TUI attached to a player keeps only its own lines, in memory.

What the log holds, by group (the text after the message is `name=value` fields):

- **A run's life**, at `info`: `starting version=… mode=… log_level=… config=…` (the first line of every process that keeps a log; `mode` is `standalone`, `daemon`, `play` or `client`); `device opened device=… format=… rate=… channels=… bit_perfect=…` when the output device is opened (the first track, after the device was given up while paused, after a device change); `device released device=…`; `playing track=… title=… quality=… requested=…` for each track that starts, the quality Tidal granted next to the one you asked for; `stopped`; `login required` (a warning) and `login restored`; `shutting down reason=…` (`quit`, `shutdown command`, `signal` or `player gone`). At `debug` a player also logs `client connected` and `client disconnected`: a status bar that runs `tidal-player playback status` every second would otherwise fill the log
- **What you were told**, at `warn`, so that a message the screen has since replaced can still be found: `request failed request=… reason=…` when the player answers a request with an error, naming the request (`SetDevice`, `Page`, …) and giving the reason; `message text=…` when the playback window's message changes (`Could not save the playback state: …`, a failed hook command, a device that would not open); and, from the TUI, `disconnected reason=…` (the connection was lost, or the versions differ), `reconnected`, `notice text=…` (entries skipped in `keymap.toml` or `theme.toml` at start) and `export failed reason=…`
- **A panic**: one `ERROR` line, `panic location=<file:line:column> message=<the panic's message>`, written to the log file before the terminal is restored and the report printed. If the log was busy at that moment (the panic happened while it was writing) the line is skipped
- **Never logged**: a token or the `Authorization` header, a stream or cover URL (only its host name), your account's name, e-mail or ID, and what a request carried: a request is named, never quoted

## Playing and queueing from a page

| Key | On | Does |
|---|---|---|
| `Enter` | a track on a page | Replaces the queue with **every track of that list**, in the order shown, and plays the one you chose, so the queue goes on after it |
| `Enter` | a track in the queue | Plays that entry |
| `Enter` | an album, playlist, artist or mix | Opens its page (nothing plays) |
| `Z`, `Ctrl-z` | a track | Adds it to the end of the queue; with nothing playing it starts |
| `Z`, `Ctrl-z` | an album or playlist | Adds all its tracks to the end of the queue |
| `Z`, `Ctrl-z` | an artist or a mix | Nothing |
| `d d` | a row of a list of yours | Asks first (see [Confirming removals](#confirming-removals)); `y` removes it from the queue (removing the playing one moves on), your playlist, Collected Tracks or your collection |

`Enter` on a track needs the whole list, so a list that is only partly loaded is first fetched to its end: the playback window's message row says `Loading 300 of 1 234…`, and `Esc` cancels it with nothing sent. A list of more than 40 000 tracks is refused (`Too many tracks to queue at once (N)`).

## Actions

`g a` or `Ctrl-Space` opens a small popup of actions on the selected row, titled with its name; `a` opens it for the playing track (nothing happens when nothing plays). `j`/`k` move, `Enter` runs the action and closes the popup, `Esc` closes it.

| On | Actions, in this order |
|---|---|
| A track on a page | *Go to album*, *Go to artist: <name>* (one per artist), *Go to radio*, *Add to queue*, *Play next*, *Add to Collected Tracks*, *Remove from Collected Tracks*, *Add to playlist…*, and on a page of your own playlist *Remove from this playlist*, *Copy link* |
| A queue entry, or the playing track | *Go to album*, *Go to artist: …*, *Go to radio*, *Play next* (not for the playing track), *Remove from queue*, *Add to Collected Tracks*, *Remove from Collected Tracks*, *Add to playlist…*, *Copy link* |
| An album | *Open*, *Go to artist: …*, *Add to queue*, *Play next*, *Add to collection*, *Remove from collection*, *Add to playlist…*, *Copy link* |
| A playlist | *Open*, *Add to queue*, *Play next*, *Add to collection*, *Remove from collection* (not your own playlists), on your own playlists the [editing](#editing-your-playlists) and [tracking](#artist-tracking-playlists) actions and *Delete playlist*, *Copy link* |
| An artist | *Open*, *Go to radio*, *Track in playlist…* ([tracking](#artist-tracking-playlists)), *Add to collection*, *Remove from collection*, *Copy link* |
| A mix | *Open*, *Copy link* |
| The pinned *Collected Tracks* row of the library's Playlists | *Open*, *Add to queue*, *Play next*, *Add to playlist…* (the last three load every collected track first) |

*Go to album* is left out for a track without an album. A track goes to *Collected Tracks*, an album, an artist or a playlist to your *collection* ([why](#the-library-and-collected-tracks)). Tidal's collection cannot be queried for one item yet, so both *Add to Collected Tracks* and *Remove from Collected Tracks* (or *Add to collection* and *Remove from collection*) are offered; the one that does not apply is harmless.

### Collection and playlists

The result shows in the playback window's message row: `Added to Collected Tracks`, `Removed from Collected Tracks` (`Added to collection`, `Removed from collection` for an album, an artist or a playlist), `Added 12 tracks to <playlist>`, `Removed from <playlist>`, `Created <playlist>`, `Deleted <playlist>`, or the error. A page that shows what changed (Collected Tracks, the library, the playlist) is fetched again after a change.

- **Add to playlist…** opens a second popup listing your own playlists (newest first) under *New playlist…*; `Enter` adds the track, or all the tracks of the album, at the end of the playlist. If a track is already in the playlist (as far as the loaded copy shows) it asks `Already in <playlist>: add again? (y/n)`
- **New playlist…** asks `Playlist name: `, then `Description (optional): `, in the top row of the page; `Enter` goes on, then creates a private playlist and adds the tracks to it; `Esc` cancels; an empty name does nothing
- **Remove from this playlist** asks `Remove <title> from <playlist>? (y/n)`; `y` removes the track at that position. If the playlist was changed elsewhere in the meantime, nothing is removed (`The playlist changed: nothing was changed, try again`) and the page is fetched again
- **Delete playlist** asks `Delete <playlist>? (y/n)`; `y` deletes it, `n` or `Esc` cancels

### Editing your playlists

`N` in the library creates a private playlist, with the same two prompts as *New playlist…*.

The actions popup of one of your own playlists in the library adds:

- **Rename…** asks `Playlist name: ` holding the current name; `Enter` saves, `Esc` cancels. An empty or unchanged name changes nothing
- **Edit description…** asks `Description: ` holding the current description; `Enter` saves, and an empty text clears it, `Esc` cancels. The prompt is one line, so line breaks become spaces if you change the text. On a playlist that [tracks artists](#artist-tracking-playlists) it edits your text only and keeps the tracking block below it
- **Make public** or **Make private** changes it at once

Tidal does not check these three against changes made elsewhere: the last one saved wins.

On the page of one of your own playlists, `C-k` and `C-j` move the track under the cursor up and down, and the cursor stays on it. The row moves at once and the change is saved in the background, so you can hold the key. On the last row loaded, `C-j` loads the next page first. Moving does not change the queue. It is refused while the window has a kept filter (`Clear the filter to move tracks`) or in motion mode (`Leave motion mode to move tracks`). If the move fails, for instance because the playlist changed elsewhere, the message says so and the page reloads in Tidal's order.

A public playlist says `public` in the page's title, and a description shows on the row under it.

### Confirming removals

*Remove from Collected Tracks*, *Remove from collection*, *Remove from this playlist* and *Remove from queue* ask before they act, with the question of *Delete playlist*: `Remove <title> from Collected Tracks? (y/n)`, `Remove <title> from your collection? (y/n)`, `Remove <title> from <playlist>? (y/n)` and `Remove <title> from the queue? (y/n)`. `y` does it; `n` or `Esc` closes the question and nothing is sent. The question is about the row you chose, even if the list moves while it is open.

`d d` (`RemoveSelectedItem`) removes the row under the cursor (the filtered row when a filter is kept) from the list it is in, through the same question:

| Window | `d d` |
|---|---|
| The queue | *Remove from queue* |
| Your playlist's tracks | *Remove from this playlist* |
| Collected Tracks (`g y`) | *Remove from Collected Tracks* |
| The library's Albums and Artists | *Remove from collection* |
| The library's Playlists: one you follow | *Remove from collection* |
| The library's Playlists: the pinned *Collected Tracks* row | nothing |
| The library's Playlists: one of yours | *Delete playlist*: `Delete <playlist>? (y/n)`, asked even with `confirm_removals` off |
| Any other list (an album's or a followed playlist's tracks, an artist page, search results, mixes, a mix, a radio) | nothing: the list is not yours |

- `d s` (`RemoveSelection`) removes the [selected rows](#selecting-rows) from the same lists, with the same question, which names the count and lists every row below it, hidden ones included; a list longer than the popup scrolls with `j`/`k`:

  ```
  Remove 3 tracks from Road trip? (y/n)
    Collide With The Sky
    Bloom
    Holocene
  ```

  `y` removes them (from your playlist in one write), and the message says how many: `Removed 3 tracks from Road trip`; if some of several writes fail it says so (`Removed 2 albums from collection; 1 failed`) and keeps those rows selected, also after the list is fetched again, so `d s` tries them again. In the library's Playlists, your own playlists among the selection are deleted and the followed ones removed from your collection, in one question (`Delete 2 playlists and remove 1 from your collection? (y/n)`, with the two lists under `Delete:` and `Remove from your collection:`) that is asked even with `confirm_removals` off. With nothing selected, or in another window, `d s` does nothing
- It asks the same from the actions popup, from an [`[[actions]]` binding](config.md#actions) (`DeleteFromLiked`, `DeleteFromPlaylist`, `RemoveFromQueue`) and from `d d`
- `d` alone does nothing; with [key hints](#key-hints) a `d` held for the delay shows the box `d …` with `d  remove from the list` where `d d` acts
- `confirm_removals = false` in `app.toml` (or `TIDAL_PLAYER_CONFIRM_REMOVALS=off`) makes the three act at once; *Delete playlist* and the *add again?* question still ask. It does not change the keys: `RemoveSelectedItem` stays on `d d`. An attached TUI uses its own setting; see [`app.toml`](config.md#apptoml)

## Artist-tracking playlists

One of your own playlists can **track artists**: *Update contents…* then finds the tracks those artists released since each artist's last update, or over their whole catalogue, and lets you pick which to add. Nothing is added on its own.

### Starting and changing

- **Track artists…** (actions popup of a playlist of yours that does not track artists) opens the **Tracked artists** popup: the playlist's tracked artists, checked, then your favorite artists, unchecked. `space` checks or unchecks, `/` filters, `Enter` saves (`Tracking 3 artists in <title>`), `Esc` closes without saving
- **Edit tracked artists…** (on a playlist that tracks artists) opens the same popup. Saving with nothing checked is *Stop tracking*
- **Track in playlist…** (actions popup of an artist's row or page) opens the playlist picker titled `Track <artist> in`: a playlist that does not track artists starts tracking this one, one that does gets it added (`Tracking <artist> in <title>`, or `<title> already tracks <artist>`). *New playlist…* creates a playlist named after the artist that tracks it
- **Stop tracking** asks `Stop tracking artists in <title>? Its update date is forgotten. (y/n)` (not with `confirm_removals = false`, see [Confirming removals](#confirming-removals)); the playlist keeps its tracks and your description

An artist added by any of these starts at `never` (below); the artists already tracked keep their dates. A playlist tracks at most 50 artists, and its whole description (yours and the block below) is at most 4000 characters: a change past either says so (`Too many artists to track in <title> (at most 50)`, `The description of <title> would be too long`) and sends nothing. Only your own playlists can track artists; a followed playlist and *Collected Tracks* cannot.

### Where it is kept

The tracked artists live in the playlist's description on Tidal, so every device and Tidal's own apps see the same: below your text, a block that starts with a `[tidal-player]` line:

```
Songs I like from these artists.

[tidal-player] New tracks by the artists below are added by tidal-player. Edit them there, not here.
artist: 5003258 2026-12-08 TryHardNinja
artist: 9320271 never Nico Collins
```

Each artist has its own date: the day of the last update confirmed or skipped for this artist, or `never` for one not updated yet. The player shows your text only: in the library's Playlists window the playlist's row starts with `↻ `, and its page title ends with `tracking <names>` (`tracking 7 artists` past three). A block edited by hand so that it no longer reads (a bad date, a line it does not know) is not an error: the playlist simply no longer tracks artists, and its whole description shows as text. That is also how a playlist tracked by an earlier release (its block has a `since:` line) shows: use *Track artists…* to track again; the artists start at `never`.

### Updating

An update of an artist reads:

- **from its date**, the releases since that day
- **from the start**, when its date is `never`: the artist's whole catalogue, every page of its albums, EPs and singles and of the releases it *appears on*. With [`tracking_first_months`](config.md#apptoml) set, only that many months back instead. The playlist's contents play no part: a track you already have is dropped from what is offered, but it does not shorten the range

**Update contents…** (on a playlist that tracks artists) opens the **Update** popup, titled `Update <title>`: a first row *All artists*, then the tracked artists in the block's order, each with its date on the right (`since 2026-12-08`, `never`):

- `space` checks or unchecks the artist under the cursor (not *All artists*), `/` filters, `Esc` closes without updating
- `Enter` updates the checked artists; with none checked, the row under the cursor: that artist, or every artist on *All artists*
- A playlist that tracks one artist opens no popup: the action updates that artist at once

**Update contents from the start…** opens the same popup, titled `Update <title> from the start`, where every row says `from the start`: the chosen artists are read over their whole catalogue (or `tracking_first_months`) this once. The block is not changed until you confirm or skip the update.

The update says `Looking for new tracks for <title>…`, then `Looking for new tracks for <title>… <done>/<total> releases` as the releases are found and read (`total` grows while the lists are read), and keeps working in the background; other keys still work, and pages you open meanwhile load as usual. A whole catalogue is hundreds of requests, so a first update of a large artist takes minutes: the player starts at most 4 requests at a time and 4 a second, and when Tidal answers that it is asked too often it waits (up to 30 seconds) and tries again; an artist that still fails is named below.

It keeps the tracks the artist is credited on (main or featured), drops versions hidden by [`hide_versions`](config.md#apptoml), tracks the playlist already has (also as another release of the same recording) and repeats, and shows what is left, newest release first, on a **New tracks** page:

- titled `New tracks for <title> · <N> tracks · since <date>`, or `· all releases` when an artist was read over its whole catalogue; with several artists, `<date>` is the earliest of their start days. Each row shows its release date
- a list like any other: play, queue, the actions popup, [filter](#filtering-a-list), [sort](#sorting-a-list) and [select](#selecting-rows)
- **`u`** (`ConfirmUpdate`) adds the selected tracks, in the order shown, to the playlist, and then moves the dates. With nothing selected it asks `Add all <N> tracks to <title>, skip them all, or cancel? (a/s/n)` for the rows shown: `a` adds them, `s` adds nothing and only moves the dates (`Skipped <N> tracks for <title>`), `n` or `Esc` does nothing. The question is asked even with `confirm_removals = false`
- **The dates** of the artists the update read move to the day the tracks were looked up (`Added <N> tracks to <title>`, and the page closes). An artist that could not be loaded, one that was not asked, and one added meanwhile keep theirs, so the next update reads them again. Tracks you did not pick are not offered again for the dates that moved
- leaving the page adds nothing and moves nothing: the next update offers the same tracks again

With nothing new it says `No new tracks for <title> since <date>` (or `in all releases`) and opens no page. An artist that cannot be loaded is named (`Could not load <names>`) and the others are still offered.

## Adding tracks

`o` opens a prompt over the top of the queue, `Add to queue: `; `O` opens `Play next: `. Type or paste (the terminal's paste, `Ctrl-Shift-v` in most terminals) a track ID or a Tidal track, album or playlist link, as on the [command line](playback.md#items), then:

- `Enter` sends the item to the player, which fetches the tracks and adds them at the end of the queue (`o`) or right after the playing track (`O`). If nothing is playing (an empty queue, or a stopped player with no current track), the first added track starts. The queue shows them once the player has added them
- `Backspace` deletes the last character; `Esc` closes the prompt without adding anything (`Esc` otherwise does nothing: `q` quits)

While the prompt is open every key types into it: `Space`, `q` and the other keys do not reach the player. An invalid item (`Not a Tidal track, album or playlist: …`) or a failed fetch (`Album 123 was not found`) closes the prompt and shows the message in the playback window; the queue is unchanged.

## Links and the clipboard

*Copy link*, the last entry of the [actions popup](#actions) on a track, an album, an artist, a playlist or a mix, puts its Tidal link on the clipboard (`https://tidal.com/browse/album/10`) and says `Link copied: …`. In `keymap.toml` it is the `CopyLink` action, with no key by default (see [Actions](config.md#actions)).

`g p` (`OpenSpotifyLinkFromClipboard`, spotify-player's name) opens the Tidal link in the clipboard, as the [prompts](#adding-tracks) read links, artist and mix links too:

- an album, playlist, artist or mix link opens its page; nothing plays until `Enter` on a track
- a track link or a track ID goes to the end of the queue, as `o` would
- anything else says `Not a Tidal link: …`, and an empty clipboard `The clipboard is empty`

The TUI uses the clipboard of the machine it runs on, attached to a daemon or not:

| Session | Copies with | Reads with |
|---|---|---|
| Wayland (`WAYLAND_DISPLAY` set) | `wl-copy` | `wl-paste` (both in `wl-clipboard`) |
| X11 (`DISPLAY` set) | `xclip`, or `xsel` | `xclip`, or `xsel` |
| neither (a console, SSH) | OSC 52: the terminal's clipboard escape, which kitty, foot, WezTerm, iTerm2 and xterm (with `allowWindowOps`) honour; in tmux, `set -g set-clipboard on` | nothing: `g p` says what it needs |

A missing tool is named in the message row (`Copying the link needs wl-copy: install wl-clipboard`); a tool that takes longer than 2 seconds is stopped.

## Playback

- **Previous** (`p`) goes back to the start of the track when more than 3 seconds have played, otherwise to the previous track (`TIDAL_PLAYER_PREVIOUS_RESTART`, 0–60 s; `0` makes previous always go back). On the first track it goes back to the start
- **Next** (`n`) at the end of the queue (and repeat off, autoplay off) stops on the last track at 0:00; `Space` then plays it again
- **Seeking** past the end ends the track, which then moves on as it would at its natural end; before 0:00 it stops at 0:00. Seeking while a track loads sets where it starts
- **Pause while loading**: the track keeps loading but starts only when you press `Space` again
- Tracks follow each other without a gap when their formats match (the next track is prepared 30 seconds before the end)

### Shuffle, repeat and autoplay

- **Shuffle** (`Ctrl-s`) puts the playing track first and shuffles the rest; the queue shows the new order. Turning it off restores the original order. The playing track keeps playing either way. Tracks added while shuffle is on go where you add them; they are not shuffled in
- **Repeat** (`Ctrl-r`): `queue` starts over at the first track after the last one; `track` plays the same track again at its end (`n` still moves on)
- **Autoplay** (`A`, off by default; `TIDAL_PLAYER_AUTOPLAY=on` turns it on at start) keeps the music going when the queue runs out: near the end of the last track, Tidal is asked for tracks related to it, and they are added to the queue (under `Suggested`, without tracks already queued) and play on without a gap. Repeat `queue` or `track` takes precedence. When Tidal has nothing to suggest, the queue stops at its end with `Autoplay: no suggestions (…)`

### Volume

From 0 to 100 %, **100 % by default**, in steps of the volume step. At 100 % the samples are not touched, so a bit-perfect output stays bit-perfect; below 100 % (or muted) the third row says `not bit-perfect: volume below 100%` (or `muted`). The volume follows a curve that matches how loudness is heard (50 % is about −18 dB). Mute (`_`) keeps the volume, so unmuting restores it; changing the volume unmutes. The volume and mute are remembered across runs, with the queue and the modes (see [Resuming the last session](playback.md#resuming-the-last-session)).

## Output device

`D` opens the **Devices** popup from any page: the player's output devices, read from the player's machine each time it opens (a DAC plugged in since shows up), with `●` on the device the player uses now:

```
┌Devices─────────────────────────────────────────┐
│● default   shared, through the system mixer    │
│  hw:0,0    HDA Intel PCH: ALC892 Analog        │
│  hw:1,0    E30 II: USB Audio                   │
└────────────────────────────────────────────────┘
```

| Key | Does |
|---|---|
| `j`, `k` (and the arrow keys) | move the cursor (it starts on the device in use) |
| `Enter` | switch to that device and close the popup; on the device in use it just closes |
| `r` | read the list again |
| `esc`, `q` | close without changing anything (`q` does not quit here) |

- `Loading devices…` shows until the list arrives; `Cannot list devices: <reason>` when it cannot be read. While an attached TUI is disconnected the popup says so, and `D` is dimmed in the [keys help](#the-keys-help)
- A device in use that the list does not have (`plughw:1,0`, a custom PCM, an unplugged DAC) comes first, marked `●`, as `not found`
- **Playing**, the track moves to the new device at its position, with nothing lost or played twice; the third row shows the new output (`hw:1,0 (exclusive) …, bit-perfect`) as soon as it is open. **Paused**, the new device is opened paused: nothing plays until `space`. **Stopped**, loading or with the device [released](daemon.md#releasing-the-device-while-paused), nothing is opened: the next play opens the new device
- If the new device cannot be opened (busy, missing, refused), the player goes back to the device it was using and carries on there, with the message `Cannot switch to hw:1,0: Output hw:1,0 is busy (used by …): …; staying on default`. Nothing is skipped and the queue is unchanged
- The choice is the **player's**, so every attached TUI and `tidal-player playback status` show it; `tidal-player playback device` lists and switches from a shell (see [One-shot commands](daemon.md#one-shot-commands))
- It lasts for the run: a restarted player starts on the configured device again (`output_device` in `app.toml`, `--device` or `TIDAL_PLAYER_DEVICE`; see [Settings](playback.md#settings)). Put the device there to keep it

## Themes

The TUI draws in the terminal's own colours unless a theme says otherwise. `T` opens the **Themes** popup from any page: every theme, `default` first and then the ones in `theme.toml` (see [Configuration](config.md#themetoml)), with `●` on the theme in use:

```
┌Themes──────────────────────────────────────────┐
│● default                                       │
│  dracula                                       │
│  gruvbox_dark                                  │
└────────────────────────────────────────────────┘
```

| Key | Does |
|---|---|
| `j`, `k` (and the arrow keys) | move the cursor (it starts on the theme in use); the whole TUI is drawn in the theme under the cursor at once |
| `Enter` | keep the theme under the cursor and close the popup |
| `esc`, `q` | go back to the theme marked `●` and close the popup (`q` does not quit here) |

- It lasts for the run of that TUI: a restarted TUI uses `theme` in `app.toml` (or `TIDAL_PLAYER_THEME`, or `-t`) again. Put the theme there to keep it; nothing is written
- The theme is the TUI's own: two TUIs attached to one daemon may use different themes, and the daemon never knows
- With no `theme.toml`, the popup lists `default` alone, the look the TUI has without themes
- `T` types `T` in a text input and does nothing while another popup is open

## Failures

The message shows in the playback window, in place of the format row, until the next track starts or another message replaces it.

| What failed | Examples | What happens |
|---|---|---|
| The track only | not available in your country, preview only, not found, not decodable | The message shows and the next track plays. After 5 such tracks in a row (or the whole queue, if shorter) playback stops: `Stopped: 5 tracks in a row could not be played` |
| The network or Tidal | the connection dropped after retries, `429`, `5xx` | Stops on that track, where it was. Never skips. `Space` tries again |
| The output | `Output hw:1,0 is busy …`, `No such output device …`, `Output hw:1,0 was lost` | Stops on that track; the queue is kept. `Space` tries again on the same device |
| The session | Tidal no longer accepts the login | Stops; the last row shows the session-expired status. After `tidal-player login` in another terminal, `Space` resumes |

The messages are the same as for `play`: see [Errors](playback.md#errors).
