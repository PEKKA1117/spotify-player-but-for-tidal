English | [正體中文](zh-TW/login.md)

# Logging in

`tidal-player` signs in to Tidal with the OAuth2 device flow: you approve a short code on a Tidal web page, and the player never sees your password. Design: [spec 0002](specs/0002-auth.md).

## Commands

### `tidal-player login`

Prints a link and a code, and tries to open the link in your browser:

```
To log in, open this link and approve the code:

  https://link.tidal.com

Code: ABCDE   (expires in 5 min)
Waiting for approval… (Ctrl-C to cancel)
```

Open the link (if the browser did not open by itself), enter the code and approve. The player then prints `Logged in as user <id> (<country>)` and exits 0. A new login replaces any stored session.

- The code expires after a few minutes: `Login code expired, run "tidal-player login" again` (exit 1)
- You deny it on the Tidal page: `Login was denied` (exit 1)
- Ctrl-C cancels: nothing is stored, exit 130
- `Warning: Could not switch this session to the PKCE client: CD-quality tracks will stream as AAC instead of FLAC`: the login worked, but switching the session to the client that gets 16-bit FLAC failed (Tidal refused it, or it was unreachable), so it keeps the login's own token; hi-res tracks are not affected. Logging in again may fix it

Running plain `tidal-player` without a stored session prints `Not logged in.` and runs the same flow before the TUI starts.

### `tidal-player logout`

Deletes the stored session from every store on this machine and prints `Logged out` (or `Not logged in` when there was none). It exits 0 either way and never asks for a passphrase, so it also clears a session whose passphrase you forgot.

`logout` also deletes the remembered playback state (`playback.json`, see [Resuming the last session](playback.md#resuming-the-last-session)), so the next account does not start with the last one's queue, and the plays not yet [reported to Tidal](playback.md#reporting-plays-to-tidal) (`plays.json`). A player that is running keeps its queue and writes the file again on its next save.

`logout` cannot revoke the login on Tidal's side: Tidal refuses revocation for this client. The login stays valid server-side until Tidal expires it, but no copy of it remains on this machine.

### `tidal-player daemon`

Never starts a login. Without a stored session it exits 1 with `Not logged in: run "tidal-player login"`. Running it, and as a systemd user service: [The daemon and clients](daemon.md). Clients of a running player (`tidal-player playback …`, an attached TUI) need no login of their own.

## Where the session is stored

The session is an access token and a refresh token, never your password. The player refreshes the access token before it expires (or when Tidal rejects it) and saves the new session at once, so a daemon and a TUI on the same machine pick up each other's refreshes.

1. The system keyring (Secret Service), service `tidal-player`, account `session`.
2. If there is no Secret Service (no D-Bus session bus, no provider running, locked), an age-encrypted file: `$XDG_STATE_HOME/tidal-player/session.age`, by default `~/.local/state/tidal-player/session.age`. It is created with mode `0600` in a `0700` directory.

Reads look in the keyring first, then the file; `logout` deletes from both.

## The passphrase

The encrypted file needs a passphrase. The player asks for it once per process and keeps it in memory. It looks for it in this order:

1. `TIDAL_PLAYER_PASSPHRASE_FILE`: path to a file whose first line is the passphrase (a warning is printed if other users can read it)
2. A systemd credential named `tidal-player-passphrase`, i.e. `$CREDENTIALS_DIRECTORY/tidal-player-passphrase`
3. An interactive prompt (`Passphrase for the tidal-player session:`), only when stdin and stderr are terminals. A new file asks twice; a wrong passphrase re-prompts up to 3 times

There is deliberately no environment variable holding the passphrase itself: environment variables leak through `/proc/<pid>/environ` and into child processes.

### Giving the passphrase to the daemon

A daemon has no terminal, so use a file or a systemd credential. Without either, it exits 1 with `Session file is encrypted and no passphrase is available: set TIDAL_PLAYER_PASSPHRASE_FILE or a systemd credential`. With an out-of-date passphrase it exits 1 with `Wrong passphrase for the session file` (it never overwrites the file).

```sh
install -m 600 /dev/null ~/.config/tidal-player-passphrase
printf '%s\n' 'my passphrase' > ~/.config/tidal-player-passphrase
TIDAL_PLAYER_PASSPHRASE_FILE=~/.config/tidal-player-passphrase tidal-player daemon
```

In a systemd user unit, use a credential instead:

```ini
[Service]
LoadCredential=tidal-player-passphrase:%h/.config/tidal-player-passphrase
```

(`LoadCredentialEncrypted=` works the same way. `tidal-player daemon unit` prints a whole unit with this line ready to uncomment: see [Running the daemon under systemd](daemon.md#running-the-daemon-under-systemd).)

## How safe the stored session is

What protects it:

- The tokens are never written to disk in clear: they sit in the keyring or in the age-encrypted file (scrypt passphrase encryption), written to a temporary file and renamed so a crash never leaves half a file
- Logs, error messages and panic reports show the tokens as `<redacted>`, and the player wipes the decoded session and the passphrase from memory when it is done with them
- `logout` removes every copy on this machine (it cannot revoke the login on Tidal's side, see [`tidal-player logout`](#tidal-player-logout))
- The client ID and secret in the source are Tidal's public app credentials, not yours

What it does not protect against:

- **Programs running as you.** Once the keyring is unlocked (usually when you log in to the desktop), any program running as your user on the session bus can read the entry: Secret Service on Linux has no per-application access control. The same is true of every application that keeps secrets in the keyring. It keeps the session from other users and from someone who has only your disk, not from malware in your own account
- **A weak passphrase.** scrypt makes guessing slow, but the encrypted file is only as strong as its passphrase
- **A readable passphrase file.** The file `TIDAL_PLAYER_PASSPHRASE_FILE` points to holds the passphrase in clear. The player warns when other users can read it but still uses it: keep it at mode `600`, or use a systemd credential (`LoadCredentialEncrypted=` keeps it encrypted at rest)
- **A running player's memory.** While the player runs, the tokens are in its memory, as they must be to call Tidal

## Environment variables

| Variable | Effect |
|---|---|
| `TIDAL_PLAYER_PASSPHRASE_FILE` | Passphrase file for the encrypted session file (see above) |
| `TIDAL_PLAYER_STATE_DIR` | Replaces the state directory; the session file is `<dir>/session.age` |
| `TIDAL_PLAYER_NO_KEYRING=1` | Skips the keyring entirely and uses only the encrypted file (for machines without a Secret Service) |

## "Session expired"

Tidal can reject the stored refresh token (for example after a long time unused, or when the login is invalidated on Tidal's side). The player then cannot refresh and shows `Session expired — run "tidal-player login" in another terminal`; API calls fail until you log in again.

To recover, run `tidal-player login` from any terminal, even while the TUI or daemon is running. Within a few seconds the running process notices the new session in storage, clears the message and carries on; you do not need to restart it.

Short network failures or Tidal server errors are not "session expired": the player keeps the session and retries.
