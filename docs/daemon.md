English | [正體中文](zh-TW/daemon.md)

# The daemon and clients

`tidal-player` can run as a **player** on its own (`tidal-player daemon`, for example as a systemd user service) and be controlled by any number of **clients**: TUIs, one-shot commands such as `tidal-player playback next`, or a second `tidal-player --add-to-queue <link>`. Design: [spec 0005](specs/0005-daemon-and-clients.md).

## Players and clients

A **player** plays: it holds the queue, the modes, the session and the audio device. A **client** only sends commands to a player and shows what it sends back. There is at most one player per user at a time.

| You run | No player running | A player running |
|---|---|---|
| `tidal-player [ITEM]...` | Becomes the player and shows the [TUI](tui.md) (standalone) | **Attaches** a TUI to it; with items, first sends them to it (below) |
| `tidal-player daemon` | Becomes the player, headless | Exits 3: `Another player is running (pid N)` |
| `tidal-player play ITEM...` | Becomes the player, headless, in the foreground ([`play`](playback.md#commands)) | Exits 3: `Another player is running (pid N): use "tidal-player playback load"` |
| `tidal-player playback …` | Exits 1: `No player is running: start "tidal-player" or "tidal-player daemon"` | Sends one command, prints the answer, exits |
| `tidal-player daemon stop` | Exits 1, same message | Asks the player to shut down and waits until it is gone (at most 5 s) |

Every player (the standalone TUI, `daemon` and `play`) accepts clients, so `playback` and attached TUIs work with any of them.

**Quitting** (`q`) an attached TUI only detaches it: the player keeps playing. Quitting the TUI of a standalone player stops that player, as before; its other clients show `The player shut down: waiting for it to come back…` and attach to the next player that starts.

### Attaching a TUI

`tidal-player` looks for a running player first. If it finds one, the TUI attaches to it instead of starting a second player. With items, they are sent to the player before the TUI opens:

| Command | The player |
|---|---|
| `tidal-player ITEM...` | replaces its queue with the items and plays the first |
| `tidal-player --add-to-queue ITEM...` | adds them at the end of its queue |
| `tidal-player --play-next ITEM...` | adds them right after the current track |

When the player had nothing playing (an empty queue, or stopped with no current track), the first added track starts. The player fetches the items (`Album 123 was not found` shows in the playback window); the client needs no login of its own: it never reads the session, the keyring or the passphrase, and never opens the audio device.

An attached TUI looks and works like the standalone one ([The TUI](tui.md)), with its own keys and TUI settings: it reads its own `keymap.toml` and `app.toml` (volume and seek steps, page sizes, library layout), not the daemon's (see [Configuration](config.md)). It shows only what the player sends: an `o` add appears in the queue once the player has added it. If the connection is lost, the last screen stays, the message row says `Disconnected from the player: reconnecting…` (or `The player shut down: waiting for it to come back…`), the playback keys do nothing, and the TUI tries again every second. When it gets back in, the screen shows the player as it is now. The cursor keys and `q` work all the while.

## Running the daemon under systemd

`tidal-player daemon unit` prints a systemd user unit that starts the daemon from wherever this `tidal-player` is installed. Install and start it:

```sh
mkdir -p ~/.config/systemd/user
tidal-player daemon unit > ~/.config/systemd/user/tidal-player.service
systemctl --user daemon-reload
systemctl --user enable --now tidal-player
```

The program never writes the unit or runs `systemctl` itself. The unit looks like this:

```ini
[Unit]
Description=tidal-player daemon
Documentation=https://github.com/PEKKA1117/spotify-player-but-for-tidal/blob/main/docs/daemon.md
StartLimitIntervalSec=300
StartLimitBurst=5

[Service]
Type=notify
ExecStart=/home/you/.cargo/bin/tidal-player daemon
Restart=on-failure
RestartSec=5
# 1: not logged in or the session store is unusable; 2: bad settings;
# 3: another player is running. Restarting fixes none of them.
RestartPreventExitStatus=1 2 3
# Settings (docs/playback.md#settings), e.g.:
#Environment=TIDAL_PLAYER_DEVICE=hw:1,0
# Passphrase for an encrypted session file (docs/login.md):
#LoadCredential=tidal-player-passphrase:%h/.config/tidal-player/passphrase

[Install]
WantedBy=default.target
```

- **Settings** come from [`app.toml`](config.md#apptoml), as for the TUI: `~/.config/tidal-player/app.toml` (for another directory, `ExecStart=… daemon -c DIR`). The environment still works and beats the file: uncomment and edit the `Environment=` line, one line per variable ([Settings](playback.md#settings)). The daemon reads the file once, at start: after changing it, `systemctl --user restart tidal-player`. A broken `app.toml` or `keymap.toml` stops it with exit 2 and the message in the journal
- **The passphrase**: a daemon cannot ask for one. If your session is in the encrypted file rather than the keyring, give it as a credential (uncomment the `LoadCredential=` line, see [Logging in](login.md#giving-the-passphrase-to-the-daemon))
- **Log in first** with `tidal-player login`. The daemon never starts a login
- **Exit codes 1, 2 and 3 are not restarted**: not logged in or an unusable session store (1), a bad setting (2), another player running (3). Trying again every few seconds would not fix any of them, so systemd leaves the unit failed. Fix the cause (`systemctl --user status tidal-player` and `journalctl --user -u tidal-player` show the message), then `systemctl --user restart tidal-player`. Any other failure is restarted after 5 s, at most 5 times in 5 minutes
- With a standalone TUI open, the service cannot start (exit 3, not restarted). Quit the TUI first, or attach the TUI to the daemon instead (`tidal-player` does that once the daemon runs)

The daemon tells systemd it is ready once clients can connect (`Type=notify`). On `systemctl --user stop` (`SIGTERM`), `SIGINT`, or `tidal-player daemon stop`, it tells its clients, stops playback, releases the device and exits 0. Messages go to stderr, which is the journal under systemd. A restarted daemon resumes the queue it had, stopped at the same position, and stays silent until something plays it (see [Resuming the last session](playback.md#resuming-the-last-session)).

After `tidal-player login` in any terminal, a running daemon picks up the new session within a few seconds (see ["Session expired"](login.md#session-expired)).

## One-shot commands

`tidal-player playback <command>` sends one command to the running player and exits:

| Command | Does |
|---|---|
| `play-pause` | play/pause |
| `play` | play, or resume; nothing when already playing |
| `pause` | pause; nothing when already paused |
| `stop` | stop and release the device; the current track stays, at `0:00` |
| `next`, `previous` | next / previous track (as `n` / `p` in the TUI) |
| `seek S`, `seek +S`, `seek -S` | seek to `S` seconds into the track, or `S` seconds forward / back (`seek 90`, `seek +5`, `seek -2.5`) |
| `volume N`, `volume +N`, `volume -N` | set the volume to `N` % (0–100), or change it by `N` points |
| `mute`, `shuffle`, `repeat`, `autoplay` | toggle mute, shuffle, autoplay; cycle repeat off → queue → track |
| `shuffle on`, `shuffle off` | turn shuffle on or off (nothing when it already is) |
| `repeat off`, `repeat queue`, `repeat track` | set the repeat mode |
| `load ITEM...` | replace the queue with the [items](playback.md#items) and play the first |
| `add ITEM...`, `add --next ITEM...` | add the items at the end of the queue, or right after the current track |
| `device` | list the player's output devices, `*` on the one it uses (see [Choosing the output device](playback.md#choosing-the-output-device)) |
| `device NAME` | switch the player to the output device `NAME` (an ALSA PCM name: `hw:1,0`, `default`, …), as `D` in the TUI |
| `status`, `status --json` | print what is playing |

It prints nothing and exits 0 when the player did it. Otherwise:

- a bad argument or item (`volume 101`, `seek x`, `shuffle maybe`, an artist link, an empty device name) exits 2 and sends nothing
- no player running exits 1 with `No player is running: start "tidal-player" or "tidal-player daemon"`
- the player's error (`Album 123 was not found`) is printed on stderr, exit 1
- no answer within 5 s: `The player did not answer`, exit 1

`status` prints three lines, with the TUI's symbols and modes:

```
$ tidal-player playback status
▶ Hell Above · Pierce The Veil · Collide With The Sky
1:23 / 3:32 · shuffle · repeat: queue · 80% · hw:1,0
Queue: 2 of 12
```

`Nothing playing` alone when nothing is current. A fourth line shows the player's message, if any (`Output hw:1,0 is busy …`), or `Session expired: run "tidal-player login"`. The second line ends with the output device the player uses (`hw:1,0`), then `· device released` while the device is released. `status --json` prints the player's whole state as one JSON line, for scripts.

`playback device` asks the running player, so it lists the devices of the player's machine and marks the player's device, even one chosen at runtime; it prints like [`tidal-player devices`](playback.md#tidal-player-devices), which reads this machine's list and takes only its marks from the running player (the configured device, when no player answers). `playback device hw:1,0` exits 0 once the player has taken the new device; it does not wait for the device to open: a device that cannot be opened shows in `playback status` and the TUI like any output failure, and the player stays on the previous one (see [Output device](tui.md#output-device)).

`playback add` makes a simple handler for links: for example `tidal-player playback add --next "$1"`.

### Desktop controls and `playerctl`

The daemon is also an MPRIS media player on your session bus: GNOME's and KDE's media controls, the keyboard's media keys and `playerctl -p tidal_player play-pause` control it with no TUI open. See [Desktop controls and media keys](mpris.md).

### Stopping the daemon

`tidal-player daemon stop` asks the player to shut down and returns once it is gone (exit 0), at most 5 s later. It works for any player, a standalone TUI included. Under systemd, prefer `systemctl --user stop tidal-player`: `daemon stop` makes the daemon exit 0, which systemd does not restart, but leaves the unit stopped until the next `start`.

## Playlists from a shell

`tidal-player playlist <command>` manages your playlists through the running player, as `playback` does:

| Command | Does | Prints |
|---|---|---|
| `list`, `list --json` | list your playlists and the ones you follow | one line each, or a JSON array |
| `new NAME [-d DESCRIPTION] [--public] [--track ARTIST]…` | create a playlist, private unless `--public`; with `--track`, one that [tracks those artists](#tracking-artists) | its UUID |
| `edit PLAYLIST [--name NAME] [--description TEXT] [--public \| --private]` | change what you give; `--description ""` clears the description | nothing |
| `delete PLAYLIST [--yes]` | delete a playlist | nothing |
| `fork PLAYLIST [--name NAME]` | copy the tracks and description into a new private playlist, named `<title> (copy)` unless you say | its UUID |
| `import FROM TO [--duplicates]` | add `FROM`'s tracks at the end of `TO`, skipping those it has | `Added 12 tracks to <title>, skipped 3` |

`PLAYLIST`, `FROM` and `TO` are a playlist's UUID, as `list` prints it, or its Tidal link. `edit`, `delete` and the `TO` of `import` work on your own playlists only: anything else stops with `<title> is not your playlist`.

`list` prints the UUID, `own` or `followed`, the number of tracks and the title, separated by tabs:

```
$ tidal-player playlist list
a5f9389f-ab20-4d4a-937a-a21ec2559abb	own	39	Late night
edad2071-060a-4392-870b-4dc9c5c6ac66	followed	25	Linkin Park Essentials
```

`delete` asks `Delete <title>? (y/n)` first. `--yes` does not ask, and without a terminal, as in a script, `--yes` is required.

`fork` and `import` copy tracks only: a playlist's videos stay behind, and stderr says `Skipped 2 videos`. Running `import` twice adds nothing the second time; `--duplicates` adds every track. If adding stops halfway, stderr says how far it got (`Added 300 of 1 234 tracks to <title>: <reason>`), what was added stays, and `fork` still prints the new UUID.

The exit codes are those of [`playback`](#one-shot-commands): 2 for a bad argument, with nothing sent; 1 for no player, the player's error or no answer.

### Tracking artists

One of your own playlists can [track artists](tui.md#artist-tracking-playlists): each tracked artist and the date it was last updated are kept in a block at the end of the playlist's Tidal description, and an update finds what the artists released since. These commands set up and update a tracking playlist from a shell or a timer, with no TUI (picking only some of the new tracks stays in the TUI). `ARTIST` is an artist's Tidal ID (`5003258`) or its link (`https://tidal.com/artist/5003258`); a bare number is an artist here. `track` and `update` work on your own playlists only (`<title> is not your playlist`).

| Command | Does | Prints |
|---|---|---|
| `new NAME [-d DESCRIPTION] [--public] [--track ARTIST]…` | create a playlist that tracks these artists | its UUID |
| `track PLAYLIST [--json]` | show what the playlist tracks | one line per artist, below |
| `track PLAYLIST ARTIST…` | track these artists too; a playlist not tracking starts | nothing |
| `track PLAYLIST --remove ARTIST…` | stop tracking these artists | nothing |
| `track PLAYLIST --stop [--yes]` | stop tracking; the update dates are forgotten | nothing |
| `update PLAYLIST [ARTIST…] --list [--json] [--from-start]` | list the new tracks; adds nothing | the tracks, below |
| `update PLAYLIST [ARTIST…] --all [--from-start]` | add every new track and move the artists' update dates | `Added 7 tracks to <title>` |
| `update PLAYLIST [ARTIST…] --skip [--from-start]` | add nothing and move the artists' update dates | `Skipped 7 tracks for <title>` |

`track PLAYLIST` prints one line per tracked artist, separated by tabs: its ID, the date it was last updated (`YYYY-MM-DD`, or `never` before its first update) and its name, as the block holds it (tabs and line breaks in it printed as spaces). `--json` prints `{"artists": [{"id": 5003258, "name": "TryHardNinja", "since": "2026-12-08"}, {"id": 9320271, "name": "Nico Collins", "since": null}]}`. A playlist that does not track artists prints nothing and exits 1 with `<title> does not track artists`, so `if tidal-player playlist track … >/dev/null` tells the two apart:

```
$ tidal-player playlist track a5f9389f-ab20-4d4a-937a-a21ec2559abb
5003258	2026-12-08	TryHardNinja
9320271	never	Nico Collins
```

Every artist you add starts at `never`. Adding an artist that is already tracked (it keeps its date), removing one that is not, and stopping a playlist that does not track are not errors: they say so on stderr and exit 0, so a script can repeat them. `new --track` reads each artist's name first and creates nothing if one cannot be found (`Artist 123 was not found`, exit 1). `--stop` asks `Stop tracking artists in <title>? Its update dates are forgotten. (y/n)` on a terminal; without one, `--yes` is required (exit 2 otherwise). Removing every tracked artist counts as `--stop`: it asks the same question on a terminal, and without one it exits 1 with `Use --stop --yes to stop tracking without a terminal` and nothing written; use `track PLAYLIST --stop --yes` there. `--remove` on a playlist that tracks no artists exits 1 with `<title> does not track artists` and sends nothing. At most 50 artists are tracked, and the description (your text and the block) at most 4000 characters: over either, the command stops with nothing sent, exit 1, saying `Too many artists to track in <title> (at most 50)` or `The description of <title> would be too long`.

#### Updating

`update` needs exactly one of `--all`, `--skip` and `--list`, so a typo cannot add tracks or move dates. It looks for what the artists released since each one's own update date, without the tracks the playlist already has and the versions you hide. An artist at `never` is read whole, its entire catalogue, unless the player's `tracking_first_months` ([settings](config.md)) caps it to the last months. `--from-start` reads every chosen artist as if it were at `never`, for this update only.

By default every tracked artist is updated. Name some `ARTIST`s after the playlist to update only those; the others are not read and keep their dates. An artist the playlist does not track stops the command before anything is sent (`<title> does not track artist 123`, exit 1).

- `--list` writes nothing and prints one line per new track, newest release first: the release date, the track ID, its artists and its title with the version; tabs and line breaks in names and titles are printed as spaces. `--json` prints an array of `{"id", "title", "version", "artists": [{"id", "name"}], "album", "released", "isrc"}`, where `version`, `album` and `isrc` are `null` when unknown. stderr ends with `<N> new tracks for <title> since <date>`, or `in all releases` instead of a date when an artist was read whole (`No new tracks for <title> …` when there are none):

  ```
  $ tidal-player playlist update a5f9389f-ab20-4d4a-937a-a21ec2559abb --list
  2026-11-28	512345678	TryHardNinja, Nico Collins	Fight Song (Remix)
  2026-11-14	498765432	TryHardNinja	Night Shift
  ```

- `--all` adds those tracks to the playlist, then moves the update date of every artist that was read to the day the player looked
- `--skip` adds nothing and moves the dates the same way, for when you have seen the new tracks and do not want them

With no new tracks, `--all` and `--skip` write nothing and no date moves, so the next update reads the same range again. An add that fails stops with `Added N of M tracks to <title>: <reason>`, the dates are not moved and the exit code is 1; the next update offers the rest again. If only the dates cannot be saved, `--all` says `Added <N> tracks to <title>, but its update date was not saved` and `--skip` says `The update date of <title> was not saved`, both exit 1. If the playlist stopped tracking artists meanwhile (its block is gone or broken when the dates are rewritten), the added tracks stay and stderr says `Added <N> tracks to <title>; it no longer tracks artists` (`Skipped <N> tracks for <title>; it no longer tracks artists` for `--skip`), exit 0.

When some artists cannot be loaded, the others still count: their tracks are added (`--all`) and their dates move, but **the failed artists keep theirs**, so the next update reads their days again. stderr says `Could not load <names>; their update dates were kept` and the exit code is 1, so a timer shows the failure; with `--list` the tracks are printed and the names are on stderr, also exit 1. With nothing new and some artists failed, nothing is written and stderr says `No new tracks for <title> <range>; could not load <names>`, exit 1. When every artist fails, or the playlist cannot be loaded, it is the player's error, exit 1, with nothing written.

A first update of many artists from `never` can take minutes. On a terminal, stderr shows `Looking for new tracks for <title>…` and how many releases are done, rewritten in place; without one (a script, a timer) nothing is shown until the outcome, so a log holds only that. The command keeps waiting as long as the player reports progress and gives up after 2 minutes of silence (`The player did not answer`, exit 1, nothing written).

`edit --description` on a tracking playlist changes your text only and keeps the tracking block (`--description ""` clears just your text); `fork` copies your text only, so the copy does not track. `list --json` gains a `tracking` object (the same as `track --json`, or `null`) for each playlist.

#### Updating on a schedule

The player does not update on its own, but a systemd user timer can run `update --all`. It needs the player running, so use [the daemon under systemd](#running-the-daemon-under-systemd). Use one unit pair per playlist: two updates of one playlist at the same time can add the same tracks twice. `~/.config/systemd/user/tidal-player-tracking.service`:

```ini
[Unit]
Description=Add new tracks of the artists a playlist tracks
After=tidal-player.service
Wants=tidal-player.service

[Service]
Type=oneshot
ExecStart=/home/you/.cargo/bin/tidal-player playlist update <uuid> --all
```

and `~/.config/systemd/user/tidal-player-tracking.timer`:

```ini
[Unit]
Description=Update the tracking playlist every day

[Timer]
OnCalendar=daily
Persistent=true

[Install]
WantedBy=timers.target
```

```sh
systemctl --user daemon-reload
systemctl --user enable --now tidal-player-tracking.timer
```

Replace `<uuid>` with the playlist's UUID and the path with where `tidal-player` is installed. Leave `TimeoutStartSec` alone: a long first update must not be cut off. A run that exits 1 (a failed artist, no player) shows in `systemctl --user status tidal-player-tracking.service` and the journal. When a run finds nothing new it writes nothing, so naming only the artists that matter (`update <uuid> 5003258 --all`) keeps each run short.

<a id="the-log"></a>
## The log

Every player writes a log, whichever way it runs (this daemon, a standalone TUI, `play`): `tidal-player.log` in the **state directory** (`$TIDAL_PLAYER_STATE_DIR`, else `$XDG_STATE_HOME/tidal-player`, else `~/.local/state/tidal-player`, where the remembered session is), one line per event with its local time:

```
2026-11-10T21:04:05.123+08:00  WARN tidal_player::player::reserve: cannot reserve card 1: busy
```

- The file is private to you (mode `0600`) and holds at most about 2 MiB: when it would pass 1 MiB it becomes `tidal-player.log.old` (replacing the one there) and a new file starts, so the end of the previous run is always in one of the two. `logout` leaves them, since they hold no session
- A file that cannot be written (no directory, read-only, full disk) is given up for the rest of the run with one `cannot write <path>: <reason>` line in the log page; the player keeps playing
- The daemon also writes the lines to **stderr**, as `LEVEL target: text` without the time, which under systemd is the journal: `journalctl --user -u tidal-player`
- `log_level` in [`app.toml`](config.md#apptoml) sets the lowest level kept (default `info`; `off` keeps nothing and creates no file). The daemon reads its own
- An attached TUI shows the daemon's lines on its [logs page](tui.md#logs) (`g o`); it asks the player for them and never reads the file, so a second TUI shows the same

## Releasing the device while paused

While paused, the player lets go of the audio device so other applications can use your DAC:

- After being paused for the **release delay** (10 s by default), it closes the device and, for an exclusive (`hw:`) output, gives the card back to PipeWire or PulseAudio. The track, its position and what was buffered are kept. The TUI's third row then ends with `· device released`, and `playback status` says so too
- When another application asks for the card (through PipeWire's device reservation) while paused, it is released at once, whatever the delay. While playing or loading the player refuses, as before
- **Resuming** reopens the device and continues exactly where it stopped: nothing is skipped or played twice. If the device is now busy or gone, the player stays paused with the message (`Output hw:1,0 is busy (used by …)`) and never skips; `Space` (or `playback play-pause`) tries again
- Seeking while released moves the position; the new position plays on resume

| Setting | `app.toml` | Environment | Accepted | Default |
|---|---|---|---|---|
| Release the device after pausing for (s) | `release_paused_secs` | `TIDAL_PLAYER_RELEASE_PAUSED` | integer 0–3600, or `never` | `10` |

`0` releases at once on pause; `never` keeps the device open while paused (another application asking for it still gets it). The setting applies to every player: the TUI, `play` and the daemon (`release_paused_secs = 0` in `app.toml`, or in the unit `Environment=TIDAL_PLAYER_RELEASE_PAUSED=0`).

## Where clients find the player

Players and clients meet in the **runtime directory**: `$TIDAL_PLAYER_RUNTIME_DIR` if set, else `$XDG_RUNTIME_DIR/tidal-player`, else `/tmp/tidal-player-<uid>`. It holds the player's socket (`player.sock`) and its lock (`player.lock`, with the player's pid in it). The directory is created private (mode `0700`); one that another user owns or others can read is refused, so no one else can reach your player.

`XDG_RUNTIME_DIR` is set by your login session. Where it is not (some SSH sessions, no logind), a shell and a daemon under systemd may look in different places and not find each other: set `XDG_RUNTIME_DIR=/run/user/$(id -u)` (or the same `TIDAL_PLAYER_RUNTIME_DIR`) in both.

## Troubleshooting

| Message | Meaning |
|---|---|
| `Another player is running (pid N)` | `daemon` or `play` found a player already running (a TUI, another daemon, a `play`). Use it as a client (`tidal-player`, `tidal-player playback …`), or stop it first (`tidal-player daemon stop`, or quit its TUI). Exit 3 |
| `The running player is tidal-player X, this is Y: restart it ("tidal-player daemon stop", or "systemctl --user restart tidal-player")` | The player is another version of the program, typically an old daemon after an upgrade. Restart it so both are the same version. A TUI shows this and does not retry |
| `A player is running (pid N) but not answering on <socket>` | A process holds the lock but nothing answered on the socket within 2 s: a player still starting (try again), or one that is stuck (`kill N`). Exit 1 |
| `Runtime directory <path> is not private: …` | The runtime directory is not a directory, belongs to another user, or others can access it. It is never changed for you: remove it, or fix its owner and mode (`chmod 700`). Exit 1 |
| `No player is running: start "tidal-player" or "tidal-player daemon"` | `playback` or `daemon stop` found no player. If one is running, check it uses the same runtime directory (above) |
| `Disconnected from the player: reconnecting…` | An attached TUI lost its player (it crashed, or was restarted); it reconnects by itself |
