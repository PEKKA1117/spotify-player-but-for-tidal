//! `tidal-player` binary: CLI parsing and terminal wiring. Logic lives in the
//! library (see docs/specs/0001-architecture.md).

use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{self, Stdout, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result};
use clap::Parser;
use crossterm::{
    event::{self, DisableBracketedPaste, EnableBracketedPaste},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{Terminal, backend::CrosstermBackend};
use tidal_player::{
    cli::{
        daemon::{forward_signals, notify_ready},
        oneshot::{self, PlaybackCommand},
        play::{PlayOptions, read_devices},
    },
    client::{
        self, Connector, FindError, InProcess, Session, SocketConnector, SystemClock, startup_open,
    },
    config::{self, AppConfig},
    ipc::{
        self, ClaimError,
        client::{ConnectError, Connection},
        lock::{LockError, PlayerLock},
        paths::current_uid,
        server,
    },
    logging::{
        self, LogHandle, Mode as LogMode,
        events::{self, Shutdown},
    },
    panic_hook::install_panic_hook,
    player::{
        hook, mpris, notify,
        persist::Persister,
        playback::{
            HAS_ALSA, HttpOpener, NO_ALSA, PlayRequest, PlayerSocket, play_items, spawn_output,
        },
        report,
        runtime::{PlayerRuntime, TokioJobs, parse_items, spawn_runtime, time_seed},
    },
    session::{
        login::{LoginOutcome, run_login},
        setup::StorePlan,
    },
    settings::{
        asound_dir, configured_device_with, resolve_play_config_with, resolve_player_config_with,
        resolve_settings_with, with_device,
    },
    tui::{
        clipboard,
        cover::{self, Cover, Loader},
        input::event_to_action,
        render::{CoverFrame, CoverGeometry, CoverImage, HintTimer, render_with_cover},
    },
};
use tidal_player_api::auth::{
    AuthConfig, Authenticator, SessionStore, StoreError, SystemClock as AuthClock,
};
use tidal_player_api::library::LibraryClient;
use tidal_player_api::metadata::MetadataClient;
use tidal_player_audio::devices::parse_devices;
use tidal_player_core::Item;
use tidal_player_core::protocol::{InsertAt, RepeatMode};
use tidal_player_core::ui::theme::Envy;
use tidal_player_core::ui::{
    self as tui_model, Action, CopiedVia, Effect, Keymap, State, Themes, update,
};

/// Terminal Tidal player.
#[derive(Debug, Parser)]
#[command(
    name = "tidal-player",
    version,
    about,
    args_conflicts_with_subcommands = true
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
    /// Tidal track IDs, or track, album or playlist links, to load into the
    /// queue (the first one plays).
    #[arg(value_name = "ITEM")]
    items: Vec<String>,
    /// Add the items at the end of the queue instead of replacing it.
    #[arg(long, conflicts_with = "play_next", requires = "items")]
    add_to_queue: bool,
    /// Add the items right after the current entry instead of replacing
    /// the queue.
    #[arg(long, requires = "items")]
    play_next: bool,
    /// Read app.toml, keymap.toml and theme.toml from this directory
    /// instead of $TIDAL_PLAYER_CONFIG_DIR or ~/.config/tidal-player.
    #[arg(short = 'c', long, global = true, value_name = "DIR")]
    config_folder: Option<PathBuf>,
    /// The TUI's theme: one of theme.toml's, or default
    /// [env: TIDAL_PLAYER_THEME] [default: app.toml's theme, else default].
    #[arg(short = 't', long, value_name = "NAME")]
    theme: Option<String>,
}

/// Where `--add-to-queue` / `--play-next` add the items; `None` replaces
/// the queue (spec 0004 "Commands").
fn queue_mode(cli: &Cli) -> Option<InsertAt> {
    if cli.add_to_queue {
        Some(InsertAt::End)
    } else if cli.play_next {
        Some(InsertAt::Next)
    } else {
        None
    }
}

#[derive(Debug, clap::Subcommand)]
enum Command {
    /// Log in to Tidal with the device flow.
    Login,
    /// Delete the stored session from this machine.
    Logout,
    /// Run the player headless, for clients to attach to.
    Daemon(DaemonArgs),
    /// Control the running player: one command, then exit.
    Playback {
        #[command(subcommand)]
        command: PlaybackCommand,
    },
    /// Manage your playlists through the running player.
    Playlist {
        #[command(subcommand)]
        command: tidal_player::cli::playlist::PlaylistCommand,
    },
    /// Play tracks, albums or playlists in the foreground, headless, as one
    /// queue, and exit when it ends.
    Play(PlayArgs),
    /// List this machine's playback devices; `*` marks a running player's
    /// device, else the configured one (the player's own list: "tidal-player
    /// playback device").
    Devices,
}

#[derive(Debug, clap::Args)]
struct DaemonArgs {
    #[command(subcommand)]
    action: Option<DaemonAction>,
}

#[derive(Debug, clap::Subcommand)]
enum DaemonAction {
    /// Ask the running player to shut down, and wait until it is gone.
    Stop,
    /// Print a systemd user unit for the daemon (see https://github.com/PEKKA1117/spotify-player-but-for-tidal/wiki/Daemon).
    Unit,
}

#[derive(Debug, clap::Args)]
struct PlayArgs {
    /// Tidal track IDs, or track, album or playlist links.
    #[arg(value_name = "ITEM", required = true)]
    items: Vec<String>,
    /// Shuffle the queue (the first item still plays first).
    #[arg(long)]
    shuffle: bool,
    /// Repeat mode.
    #[arg(long, value_enum, default_value_t = RepeatArg::Off)]
    repeat: RepeatArg,
    /// Keep going with Tidal's suggestions when the queue runs out
    /// [env: TIDAL_PLAYER_AUTOPLAY=on].
    #[arg(long)]
    autoplay: bool,
    /// Highest quality to ask for: hi-res, lossless or high
    /// [env: TIDAL_PLAYER_QUALITY] [default: hi-res].
    #[arg(long)]
    quality: Option<String>,
    /// Output device: any ALSA PCM name, see "tidal-player devices"
    /// [env: TIDAL_PLAYER_DEVICE] [default: default].
    #[arg(long)]
    device: Option<String>,
    /// Start this many seconds into the first track.
    #[arg(long, value_name = "SECONDS")]
    start: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum RepeatArg {
    Off,
    Queue,
    Track,
}

impl From<RepeatArg> for RepeatMode {
    fn from(repeat: RepeatArg) -> Self {
        match repeat {
            RepeatArg::Off => Self::Off,
            RepeatArg::Queue => Self::Queue,
            RepeatArg::Track => Self::Track,
        }
    }
}

/// Leaves bracketed paste, the alternate screen and raw mode; errors are
/// ignored because this also runs from the panic hook, where there is
/// nothing better to do.
fn restore_terminal() {
    let _ = execute!(io::stdout(), DisableBracketedPaste);
    let _ = disable_raw_mode();
    let _ = execute!(io::stdout(), LeaveAlternateScreen);
}

/// How long the loop waits for a key before it looks at the player's
/// messages again (and redraws).
const FRAME: Duration = Duration::from_millis(100);

/// The TUI, as a client of a player (spec 0005 "The TUI as a client"):
/// the standalone TUI's own player in-process, or another process's over
/// the socket. Keys become commands; the screen changes with the player's
/// messages only. `Some`: it ended on [`Effect::Envy`].
fn run<C: Connector>(
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    session: &mut Session<C>,
    mut state: State,
    hint_delay: Duration,
    mut cover: Option<TuiCover>,
    own_logs: Option<LogHandle>,
) -> Result<Option<Envy>> {
    let mut actions = Vec::new();
    // Spec 0027: the logs page's clock, and an attached TUI's own lines.
    let started = Instant::now();
    let mut own_seq = None;
    // Spec 0013: the hint shows once a sequence has been pending this long.
    let mut hint_timer = HintTimer::new(hint_delay);
    // Spec 0027: what the start-up showed (skipped keymap and theme entries).
    if let Some(text) = &state.notice {
        events::notice(text);
    }
    // A list window's height follows the terminal (spec 0006 "Lists load
    // as you scroll"): sent before the first frame and whenever the size
    // (or the session-expired line, which takes a row) changes, from the
    // same layout `render` draws.
    let mut list_height = None;
    loop {
        let size = terminal.size()?;
        let screen = ratatui::layout::Rect::new(0, 0, size.width, size.height);
        let geometry = cover.as_ref().map(|c| c.geometry);
        let height = tidal_player::tui::render::list_height(screen, state.login_required, geometry);
        if list_height != Some(height) {
            list_height = Some(height);
            actions.push(Action::Resize {
                list_height: height,
            });
        }
        actions.extend(session.poll(Instant::now()));
        // The clock first, so that what asks for the log lines is on time.
        actions.insert(0, Action::Clock(started.elapsed()));
        if let Some(own) = &own_logs {
            let lines = own.lines_after(own_seq);
            if let Some(last) = lines.last() {
                own_seq = Some(last.seq);
                actions.insert(1, Action::OwnLogs(lines));
            }
        }
        let mut exported = Vec::new();
        for action in actions.drain(..) {
            log_connection(&state, &action);
            for effect in update(&mut state, action) {
                match effect {
                    Effect::Quit => {
                        let gone = state.connection != tui_model::Connection::Connected;
                        events::shutting_down(if gone {
                            Shutdown::PlayerGone
                        } else {
                            Shutdown::Quit
                        });
                        return Ok(None);
                    }
                    Effect::Send(command) => session.send(command),
                    Effect::Library { id, request } => session.send_library(id, request),
                    Effect::Devices { id } => session.send_devices(id),
                    Effect::Logs { id, after } => session.send_logs(id, after),
                    // Spec 0027: the TUI writes the page's lines itself.
                    Effect::ExportLogs { lines } => {
                        let result = tidal_player::tui::logs_export::export(
                            &lines,
                            &tidal_player::player::cover_cache::process_cache_dir(),
                            SystemTime::now(),
                            &logging::Zone::system(),
                        );
                        if let Err(reason) = &result {
                            events::export_failed(reason);
                        }
                        exported.push(Action::LogsExported(result));
                    }
                    Effect::Envy(envy) => return Ok(Some(envy)),
                    // Spec 0030: the TUI's own clipboard, whatever the
                    // player's machine.
                    Effect::Copy(link) => {
                        let result = clipboard::copy(
                            &clipboard::Processes::default(),
                            clipboard::from_env(),
                            &link,
                        )
                        .and_then(|copied| match copied {
                            clipboard::Copied::Tool => Ok(CopiedVia::Tool),
                            clipboard::Copied::Osc52(sequence) => {
                                let mut out = io::stdout();
                                out.write_all(sequence.as_bytes())
                                    .and_then(|()| out.flush())
                                    .map(|()| CopiedVia::Osc52)
                                    .map_err(|e| format!("Could not copy the link: {e}"))
                            }
                        });
                        if let Err(reason) = &result {
                            events::clipboard_failed(reason);
                        }
                        exported.push(Action::Copied { link, result });
                    }
                    Effect::ReadClipboard => {
                        let result = clipboard::read(
                            &clipboard::Processes::default(),
                            clipboard::from_env(),
                        );
                        if let Err(reason) = &result {
                            events::clipboard_failed(reason);
                        }
                        exported.push(Action::ClipboardRead(result));
                    }
                }
            }
        }
        // The export's and the clipboard's results are the next frame's
        // first actions.
        actions.append(&mut exported);
        let hint = hint_timer.update(&state.pending, Instant::now());
        // Spec 0016: the loader follows the current cover and the cover
        // area; a ready image is drawn, nothing waits for one.
        if let Some(cover) = &mut cover {
            let area =
                tidal_player::tui::render::cover_area(screen, state.login_required, geometry);
            let current = state
                .current()
                .and_then(|entry| entry.track.album.as_ref())
                .and_then(|album| album.cover.as_deref());
            cover
                .cover
                .update(current, area.map(|a| a.as_size()), Instant::now());
        }
        let frame_cover = cover.as_ref().map(|c| CoverFrame {
            geometry: c.geometry,
            image: c
                .cover
                .image()
                .map(|(size, image)| (size, image as &dyn CoverImage)),
        });
        terminal.draw(|frame| render_with_cover(&state, frame, hint, frame_cover.as_ref()))?;
        if event::poll(FRAME)? {
            actions.extend(event_to_action(event::read()?));
        } else {
            actions.push(Action::Tick);
        }
    }
}

/// Spec 0027 "What the user was told": the connection's changes, as the
/// TUI is about to show them.
fn log_connection(state: &State, action: &Action) {
    match action {
        Action::Disconnected { shut_down } => events::disconnected(if *shut_down {
            tidal_player_core::ui::SHUT_DOWN
        } else {
            tidal_player_core::ui::DISCONNECTED
        }),
        Action::Refused(message) => events::disconnected(message),
        Action::Welcome { .. } if state.reconnecting() => events::reconnected(),
        _ => {}
    }
}

/// Reports a store failure the way the spec words it; returns exit code 1.
fn report_store_error(e: &StoreError) -> ExitCode {
    match e {
        StoreError::Unavailable(msg) => eprintln!("{msg}"),
        StoreError::WrongPassphrase => eprintln!("Wrong passphrase for the session file"),
        StoreError::Other(msg) => eprintln!("{msg}"),
    }
    ExitCode::from(1)
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Runtime::new().context("cannot start the async runtime")
}

fn login(store: &dyn SessionStore) -> Result<LoginOutcome> {
    Ok(runtime()?.block_on(run_login(store)))
}

fn logout(plan: &StorePlan) -> ExitCode {
    // Decided without a passphrase; `delete` never needs one either.
    let had_session = plan.has_stored_session();
    // Spec 0009: the next account does not inherit this one's queue. A
    // failure is reported but does not change the outcome.
    if let Err(e) = tidal_player::player::persist::forget(
        &tidal_player::player::persist::RealFs,
        &plan.state_dir,
    ) {
        eprintln!("Could not forget the playback state: {e}");
    }
    // Nor does it report this one's plays (spec 0035).
    if let Err(e) = report::forget(&tidal_player::player::persist::RealFs, &plan.state_dir) {
        eprintln!("Could not forget the plays to report: {e}");
    }
    if let Err(e) = plan.build_store().delete() {
        return report_store_error(&e);
    }
    println!(
        "{}",
        if had_session {
            "Logged out"
        } else {
            "Not logged in"
        }
    );
    ExitCode::SUCCESS
}

/// Becomes this user's player (spec 0005 "Transport"): the lock in the
/// runtime directory. `hint` follows "Another player is running (pid N)".
fn claim_player(hint: &str) -> Result<PlayerLock, ExitCode> {
    let uid = current_uid().map_err(|e| {
        eprintln!("Cannot tell this user's ID: {e}");
        ExitCode::from(1)
    })?;
    ipc::claim(env_var, uid).map_err(|e| {
        match &e {
            ClaimError::Lock(ipc::lock::LockError::Held { .. }) => eprintln!("{e}{hint}"),
            _ => eprintln!("{e}"),
        }
        ExitCode::from(e.exit_code())
    })
}

/// Binds the player's socket (after the lock).
fn bind_player(lock: &PlayerLock) -> Result<(std::os::unix::net::UnixListener, PathBuf), ExitCode> {
    ipc::bind(lock).map_err(|e| {
        eprintln!("{e}");
        ExitCode::from(e.exit_code())
    })
}

/// The config directory of this run, for the `starting` line.
static CONFIG_DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// [`logging::install`], and the `starting` line of the log it installed.
fn install_log(
    mode: LogMode,
    setting: tidal_player_core::log::LogSetting,
    state_dir: &std::path::Path,
) -> Option<LogHandle> {
    let logs = logging::install(mode, setting, state_dir);
    if logs.is_some() {
        let config = CONFIG_DIR
            .get()
            .map_or(std::path::Path::new(""), PathBuf::as_path);
        events::starting(env!("CARGO_PKG_VERSION"), mode, setting, config);
    }
    logs
}

/// The `log_level` this process keeps (spec 0027), read before the other
/// settings so that what they log is kept. A bad value is the default
/// here: the settings' own resolution reports it and exits 2.
fn log_setting(app: &AppConfig) -> tidal_player_core::log::LogSetting {
    resolve_player_config_with(app, env_var)
        .map(|settings| settings.log_level)
        .unwrap_or_default()
}

/// `tidal-player daemon` (spec 0005 "The daemon"): the lock, the session,
/// the settings, the socket; then the player serves its clients until one
/// asks it to shut down.
fn daemon(plan: &StorePlan, app: &AppConfig) -> Result<ExitCode> {
    let lock = match claim_player("") {
        Ok(lock) => lock,
        Err(code) => return Ok(code),
    };
    // Only the player writes the log file: from here, with the lock held.
    let logs = install_log(LogMode::Daemon, log_setting(app), &plan.state_dir);
    let store = plan.build_store();
    let session = match store.load() {
        Ok(Some(session)) => session,
        Ok(None) => {
            eprintln!("Not logged in: run \"tidal-player login\"");
            return Ok(ExitCode::from(1));
        }
        Err(e) => return Ok(report_store_error(&e)),
    };
    let settings = match resolve_settings_with(app, None, None, env_var) {
        Ok(settings) => settings,
        Err(e) => {
            eprintln!("{e}");
            return Ok(ExitCode::from(2));
        }
    };
    let player_settings = match resolve_player_config_with(app, env_var) {
        Ok(settings) => settings,
        Err(e) => {
            eprintln!("{e}");
            return Ok(ExitCode::from(2));
        }
    };
    let auth = match Authenticator::new(api_config(), store, session, Arc::new(AuthClock)) {
        Ok(auth) => Arc::new(auth),
        Err(e) => {
            eprintln!("{e}");
            return Ok(ExitCode::from(1));
        }
    };
    let runtime = runtime()?;
    let metadata = Arc::new(MetadataClient::new(Arc::clone(&auth)));
    let (_, country) = runtime.block_on(auth.account());
    let opener = match HttpOpener::new(Arc::clone(&auth), settings.quality, country.clone()) {
        Ok(opener) => Arc::new(opener),
        Err(message) => {
            eprintln!("{message}");
            return Ok(ExitCode::from(1));
        }
    };
    let (results, inputs) = std::sync::mpsc::channel();
    let jobs = TokioJobs::new(runtime.handle().clone(), opener, metadata, results.clone())
        .with_library(player_library(&auth), player_settings.library.clone());
    let mut config = with_device(player_settings.player.clone(), &settings);
    config.country = Some(country);
    let reporter = report::start(
        player_settings
            .report_plays
            .then_some(plan.state_dir.as_path()),
        &auth,
        runtime.handle(),
    );
    let engine = spawn_output(&config.device, player_settings.release_paused);
    // The remembered state is read before the socket is bound, so the
    // first `Welcome` carries it (spec 0009). The engine opens the device
    // only once something plays (0003).
    let player_runtime = PlayerRuntime::restored(
        config,
        time_seed(),
        &player_settings,
        Persister::new(plan.state_dir.clone(), player_settings.remember_playback),
        engine,
        jobs,
    )
    .with_requested(settings.quality)
    .with_hook(hook::start(
        player_settings.hook.as_ref(),
        results.clone(),
        hook::Stderr::Inherit,
    ))
    .with_notifier(notify::start(
        &notify::Settings::from_env(&player_settings),
        notify::tracing_log(),
    ))
    .with_reporter(reporter);
    let player_runtime = match logs {
        Some(logs) => player_runtime.with_logs(logs),
        None => player_runtime,
    };
    let (listener, socket) = match bind_player(&lock) {
        Ok(bound) => bound,
        Err(code) => return Ok(code),
    };
    let player = spawn_runtime(player_runtime, inputs, results);
    // On the session bus before the socket serves (spec 0010); without a
    // bus the daemon runs as before, its log says why.
    let mpris = mpris::start(
        &mpris::Settings::from_env(&player_settings),
        player.inputs(),
        runtime.handle(),
        mpris::stderr_log(),
    );
    server::forward_login(auth.status(), player.inputs(), runtime.handle());
    // Before READY=1: a SIGTERM from then on is a clean shutdown.
    forward_signals(runtime.handle(), player.inputs()).context("cannot handle signals")?;
    let server = server::serve(listener, socket, player.inputs());
    eprintln!("Listening on {}", server.path().display());
    // The socket was bound before: it accepts connections now.
    if let Err(e) = notify_ready(env_var) {
        eprintln!("Cannot tell systemd the daemon is ready: {e}");
    }
    // Until a `Shutdown` (a client's, or a signal's): every subscriber was
    // sent `ShuttingDown` and the engine is stopped and gone.
    player.wait();
    // The clients get their last messages, then the socket goes; then the
    // bus name (spec 0010 AC16).
    drop(server);
    if let Some(mpris) = mpris {
        mpris.close();
    }
    drop(lock);
    runtime.shutdown_timeout(Duration::from_millis(100));
    Ok(ExitCode::SUCCESS)
}

/// Who this TUI is (spec 0005 "Roles"): a client of the running player, or
/// the player itself (holding the lock).
enum Role {
    Client {
        connection: Connection,
        socket: PathBuf,
    },
    Player(PlayerLock),
}

/// Finds the running player, or becomes it. The socket is tried first, so
/// a client never takes (or even probes) the lock; when nothing answers,
/// this process tries to take the lock; a player that holds it but is
/// still starting is tried for 2 s.
fn choose_role() -> Result<Role, ExitCode> {
    let fail = |e: &dyn std::fmt::Display| {
        eprintln!("{e}");
        ExitCode::from(1)
    };
    let (_, socket) = client::locate(env_var).map_err(|e| fail(&e))?;
    match Connection::connect(&socket) {
        Ok(connection) => return Ok(Role::Client { connection, socket }),
        Err(ConnectError::Greeting(e)) => return Err(fail(&e)),
        Err(_) => {}
    }
    let uid = current_uid().map_err(|e| fail(&format!("Cannot tell this user's ID: {e}")))?;
    match ipc::claim(env_var, uid) {
        Ok(lock) => Ok(Role::Player(lock)),
        Err(ClaimError::Lock(LockError::Held { pid })) => {
            let connection = client::retry_connect(
                &mut || SocketConnector::new(socket.clone()).connect(),
                &mut SystemClock,
                pid,
                &socket,
            )
            .map_err(|e: FindError| fail(&e))?;
            Ok(Role::Client { connection, socket })
        }
        Err(e) => {
            eprintln!("{e}");
            Err(ExitCode::from(e.exit_code()))
        }
    }
}

/// The library the player answers clients' requests with (spec 0006),
/// sharing the player's `Authenticator`.
fn player_library(auth: &Arc<Authenticator>) -> Arc<dyn tidal_player::player::runtime::Library> {
    Arc::new(LibraryClient::new(Arc::clone(auth)))
}

/// `tidal-player [ITEM]...`: the TUI, as the player (standalone) or as a
/// client of the running one.
fn tui_main(
    plan: &StorePlan,
    app: &AppConfig,
    files: TuiFiles,
    args: &[String],
    mode: Option<InsertAt>,
) -> Result<ExitCode> {
    // Refused before anything starts (spec 0004 "Filling the queue").
    let items = match parse_items(args) {
        Ok(items) => items,
        Err(e) => {
            eprintln!("{e}");
            return Ok(ExitCode::from(e.exit_code()));
        }
    };
    let player_settings = match resolve_player_config_with(app, env_var) {
        Ok(settings) => settings,
        Err(e) => {
            eprintln!("{e}");
            return Ok(ExitCode::from(2));
        }
    };
    let state = configured_tui_state(&player_settings, files);
    let open = startup_open(items, mode);
    match choose_role() {
        Ok(Role::Client { connection, socket }) => attached(
            connection,
            socket,
            open,
            state,
            player_settings.key_hints_delay,
            cover::Settings::from_player(&player_settings),
            install_log(
                LogMode::Attached,
                player_settings.log_level,
                &plan.state_dir,
            ),
        ),
        Ok(Role::Player(lock)) => standalone(
            lock,
            plan.build_store(),
            plan.state_dir.clone(),
            app,
            player_settings,
            open,
            state,
        ),
        Err(code) => Ok(code),
    }
}

/// The TUI's model before it starts, for both roles: the page sizes are
/// resolved here, as an attached client asks the player's API through
/// them with the same environment (spec 0006 "Page size", 0007 "Search
/// page size"), and a standalone one is the player. It starts on the
/// library (spec 0006 "Pages").
fn tui_state(player_settings: &tidal_player::settings::PlayerSettings) -> State {
    let mut state = State::new(tui_model::Steps {
        volume: player_settings.steps.volume,
        seek: player_settings.steps.seek,
    });
    state.page_size = player_settings.library.page_size;
    state.search_page_size = player_settings.library.search_page_size;
    state.library_layout = player_settings.layout;
    state.key_hints = player_settings.key_hints;
    state.confirm_removals = player_settings.confirm_removals;
    state.hide_browse_pages = player_settings.hide_browse_pages.clone();
    tui_model::start_on_library(&mut state);
    state
}

/// What a TUI reads from its config directory besides `app.toml`: the
/// keymap (spec 0008), and the themes with the one in use (spec 0017).
#[derive(Debug)]
struct TuiFiles {
    keymap: Keymap,
    themes: Themes,
    theme: usize,
}

impl From<Keymap> for TuiFiles {
    /// `keymap`, and `default` alone.
    fn from(keymap: Keymap) -> Self {
        Self {
            keymap,
            themes: Themes::default(),
            theme: 0,
        }
    }
}

/// `theme.toml` from `dir` and the theme chosen by `flag`, the
/// environment's variable (`env`) and `app.toml`'s `theme` (spec 0017
/// "Choosing the theme"), with `keymap`; exit 2 on an error.
fn tui_files(
    dir: &std::path::Path,
    app: &AppConfig,
    keymap: Keymap,
    env: impl Fn(&str) -> Option<String>,
    flag: Option<&str>,
) -> Result<TuiFiles, config::ConfigError> {
    let themes = config::load_theme_toml(dir)?;
    let theme = config::select_theme(
        &themes,
        &config::app_toml_path(dir),
        app.theme.as_deref(),
        env(config::THEME_VAR).as_deref(),
        flag,
    )?;
    Ok(TuiFiles {
        keymap,
        themes,
        theme,
    })
}

/// The TUI's model from the resolved settings (`app.toml` under the
/// environment) and the client's own `keymap.toml` and `theme.toml` (spec
/// 0008 AC15, 0017 AC13): the steps, the page sizes, the library layout,
/// the keymap and the themes, whose notices show once the player has
/// answered.
fn configured_tui_state(
    player_settings: &tidal_player::settings::PlayerSettings,
    files: impl Into<TuiFiles>,
) -> State {
    let files = files.into();
    let mut state = tui_state(player_settings);
    tui_model::apply_keymap(&mut state, files.keymap);
    tui_model::apply_themes(&mut state, files.themes, files.theme);
    state
}

/// A TUI client (spec 0005 "The TUI as a client"): no session, no store,
/// no engine; only the connection. `open` goes first; quitting detaches.
fn attached(
    connection: Connection,
    socket: PathBuf,
    open: Option<tidal_player_core::protocol::Command>,
    state: State,
    hint_delay: Duration,
    cover: cover::Settings,
    own_logs: Option<LogHandle>,
) -> Result<ExitCode> {
    let mut session = Session::new(SocketConnector::new(socket), connection, open);
    let result = tui(&mut session, state, hint_delay, &cover, own_logs);
    restore_terminal();
    result.map(|envy| finish(envy.as_ref()))
}

/// The standalone player with its TUI (0004), holding `lock`: the TUI is
/// a client of it in-process, with the same messages as over the socket.
fn standalone(
    lock: PlayerLock,
    store: Arc<dyn SessionStore>,
    state_dir: PathBuf,
    app: &AppConfig,
    player_settings: tidal_player::settings::PlayerSettings,
    open: Option<tidal_player_core::protocol::Command>,
    state: State,
) -> Result<ExitCode> {
    // The lock is held: this process writes the log file (spec 0027).
    let logs = install_log(LogMode::Standalone, log_setting(app), &state_dir);
    let settings = match resolve_settings_with(app, None, None, env_var) {
        Ok(settings) => settings,
        Err(e) => {
            eprintln!("{e}");
            return Ok(ExitCode::from(2));
        }
    };
    match store.load() {
        Ok(Some(_)) => {}
        Ok(None) => {
            println!("Not logged in.");
            match login(store.as_ref())? {
                LoginOutcome::LoggedIn => {}
                other => return Ok(ExitCode::from(other.exit_code())),
            }
        }
        Err(e) => return Ok(report_store_error(&e)),
    }
    let auth =
        match Authenticator::from_store(api_config(), Arc::clone(&store), Arc::new(AuthClock)) {
            Ok(Some(auth)) => Arc::new(auth),
            Ok(None) => {
                eprintln!("Not logged in: run \"tidal-player login\"");
                return Ok(ExitCode::from(1));
            }
            Err(e) => {
                eprintln!("{e}");
                return Ok(ExitCode::from(1));
            }
        };

    let runtime = runtime()?;
    let metadata = Arc::new(MetadataClient::new(Arc::clone(&auth)));
    let (_, country) = runtime.block_on(auth.account());
    let opener = match HttpOpener::new(Arc::clone(&auth), settings.quality, country.clone()) {
        Ok(opener) => Arc::new(opener),
        Err(message) => {
            eprintln!("{message}");
            return Ok(ExitCode::from(1));
        }
    };
    let (results, inputs) = std::sync::mpsc::channel();
    let jobs = TokioJobs::new(runtime.handle().clone(), opener, metadata, results.clone())
        .with_library(player_library(&auth), player_settings.library.clone());
    let mut config = with_device(player_settings.player.clone(), &settings);
    config.country = Some(country);
    let reporter = report::start(
        player_settings.report_plays.then_some(state_dir.as_path()),
        &auth,
        runtime.handle(),
    );
    let engine = spawn_output(&config.device, player_settings.release_paused);
    // Restored before the socket is bound and before the TUI's first
    // frame; the startup items' `Open` then replaces the queue (spec 0009).
    let player_runtime = PlayerRuntime::restored(
        config,
        time_seed(),
        &player_settings,
        Persister::new(state_dir, player_settings.remember_playback),
        engine,
        jobs,
    )
    .with_requested(settings.quality)
    .with_hook(hook::start(
        player_settings.hook.as_ref(),
        results.clone(),
        hook::Stderr::Drop,
    ))
    .with_notifier(notify::start(
        &notify::Settings::from_env(&player_settings),
        notify::tracing_log(),
    ))
    .with_reporter(reporter);
    let player_runtime = match logs {
        Some(logs) => player_runtime.with_logs(logs),
        None => player_runtime,
    };
    let (listener, socket) = match bind_player(&lock) {
        Ok(bound) => bound,
        Err(code) => return Ok(code),
    };
    let player = spawn_runtime(player_runtime, inputs, results);
    let mpris = mpris::start(
        &mpris::Settings::from_env(&player_settings),
        player.inputs(),
        runtime.handle(),
        mpris::tracing_log(),
    );
    // The login status reaches the TUI as it reaches any client (0002
    // AC14): in the `Welcome`, then as events.
    server::forward_login(auth.status(), player.inputs(), runtime.handle());
    let server = server::serve(listener, socket, player.inputs());
    // The startup items go to the player as an `Open`, like the prompt's;
    // a failed expansion is the reply's message in the playback window.
    let mut connector = InProcess::new(player.inputs());
    let link = connector
        .connect()
        .map_err(|e| anyhow::anyhow!("cannot join the player: {e}"))?;
    let mut session = Session::new(connector, link, open);

    let cover = cover::Settings::from_player(&player_settings);
    // One buffer, the player's: its lines reach the page through `Logs`.
    let result = tui(
        &mut session,
        state,
        player_settings.key_hints_delay,
        &cover,
        None,
    );
    // Quit: the player stops and releases the device first; its other
    // clients are told it shut down.
    player.shutdown();
    drop(server);
    if let Some(mpris) = mpris {
        mpris.close();
    }
    drop(lock);
    restore_terminal();
    result.map(|envy| finish(envy.as_ref()))
}

/// The TUI's album cover (spec 0016): its geometry and its loader.
struct TuiCover {
    geometry: CoverGeometry,
    cover: Cover<ratatui_image::protocol::Protocol>,
}

/// Runs the TUI until the user quits (see [`run`]); the terminal is left
/// for the caller to restore.
fn tui<C: Connector>(
    session: &mut Session<C>,
    mut state: State,
    hint_delay: Duration,
    cover: &cover::Settings,
    own_logs: Option<LogHandle>,
) -> Result<Option<Envy>> {
    enable_raw_mode().context("cannot enable raw mode (is stdout a terminal?)")?;
    install_panic_hook(restore_terminal);
    execute!(io::stdout(), EnterAlternateScreen, EnableBracketedPaste)
        .context("cannot enter the alternate screen")?;
    let cover = start_cover(cover);
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    state.logs.utc_offset_secs = logging::local_offset_secs();
    run(&mut terminal, session, state, hint_delay, cover, own_logs)
}

/// Spec 0016 "Protocol": on the alternate screen and before the first
/// event is read, asks the terminal (only with `cover_img` on) and starts
/// the loader for the protocol chosen; `None`: no cover.
fn start_cover(settings: &cover::Settings) -> Option<TuiCover> {
    let mut queried = None;
    let choice = cover::protocol(settings.enabled, settings.protocol, || {
        let (picker, answer) = cover::query_terminal()?;
        queried = Some(picker);
        Some(answer)
    })?;
    let warn: cover::Warn = Arc::new(|line| tracing::warn!("{line}"));
    let loader = Loader::spawn(
        settings.cache_dir.clone(),
        cover::picker_for(choice, queried),
        warn,
    );
    Some(TuiCover {
        geometry: CoverGeometry {
            rows: settings.rows,
            cell: choice.cell,
        },
        cover: Cover::new(loader, settings.cache_on),
    })
}

/// The exit code and the stderr line of a TUI that ended on `envy` (spec
/// 0017 addendum 67055c40c1e2), or on `q` (`None`).
fn ending(envy: Option<&Envy>, seed: u64) -> (u8, Option<String>) {
    match envy {
        None => (0, None),
        Some(envy) => (2, Some(envy.line(seed))),
    }
}

/// The TUI's exit code for `envy` (see [`ending`]), its line printed; the
/// terminal is already restored.
fn finish(envy: Option<&Envy>) -> ExitCode {
    let seed = RandomState::new().build_hasher().finish();
    let (code, line) = ending(envy, seed);
    if let Some(line) = line {
        eprintln!("{line}");
    }
    ExitCode::from(code)
}

fn env_var(key: &str) -> Option<String> {
    std::env::var(key).ok()
}

/// Test-only: in debug builds, the API base URL comes from this variable
/// when set, so CLI tests reach a mock server. Release builds ignore it
/// (it would send the bearer token elsewhere).
const API_BASE_VAR: &str = "TIDAL_PLAYER_API_BASE";

fn api_config() -> AuthConfig {
    let mut config = AuthConfig::production();
    if cfg!(debug_assertions)
        && let Some(base) = env_var(API_BASE_VAR).filter(|b| !b.is_empty())
    {
        config.collector = format!("{}/event-batch", base.trim_end_matches('/'));
        config.api_base = base;
    }
    config
}

fn play(plan: &StorePlan, app: &AppConfig, args: &PlayArgs) -> ExitCode {
    let settings = match resolve_settings_with(
        app,
        args.quality.as_deref(),
        args.device.as_deref(),
        env_var,
    ) {
        Ok(settings) => settings,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    let start_at = match args.start.map(Duration::try_from_secs_f64) {
        None => Duration::ZERO,
        Some(Ok(start)) => start,
        Some(Err(_)) => {
            eprintln!("invalid --start: expected a number of seconds, 0 or more");
            return ExitCode::from(2);
        }
    };
    let items: Vec<Item> = match parse_items(&args.items) {
        Ok(items) => items,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(e.exit_code());
        }
    };
    let player = match resolve_play_config_with(app, args.autoplay, env_var) {
        Ok(settings) => settings,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    if !HAS_ALSA {
        eprintln!("{NO_ALSA}");
        return ExitCode::from(1);
    }
    let lock = match claim_player(": use \"tidal-player playback load\"") {
        Ok(lock) => lock,
        Err(code) => return code,
    };
    // The lock is held: this process writes the log file (spec 0027).
    let logs = install_log(LogMode::Play, player.log_level, &plan.state_dir);
    let store = plan.build_store();
    let session = match store.load() {
        Ok(Some(session)) => session,
        Ok(None) => {
            eprintln!("Not logged in: run \"tidal-player login\"");
            return ExitCode::from(1);
        }
        Err(e) => return report_store_error(&e),
    };
    let auth = match Authenticator::new(api_config(), store, session, Arc::new(AuthClock)) {
        Ok(auth) => Arc::new(auth),
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(1);
        }
    };
    let (listener, socket) = match bind_player(&lock) {
        Ok(bound) => bound,
        Err(code) => return code,
    };
    let mpris_settings = mpris::Settings::from_env(&player);
    let notify_settings = notify::Settings::from_env(&player);
    let needs_metadata = tidal_player::cli::play::needs_metadata(&player);
    play_items(
        auth,
        PlayerSocket {
            lock,
            listener,
            path: socket,
        },
        PlayRequest {
            items,
            player: with_device(player.player, &settings),
            settings,
            release_paused: player.release_paused,
            mpris: mpris_settings,
            hook: player.hook,
            notify: notify_settings,
            report_plays: player.report_plays.then(|| plan.state_dir.clone()),
            needs_metadata,
            logs,
            options: PlayOptions {
                shuffle: args.shuffle,
                repeat: args.repeat.into(),
                autoplay: args.autoplay,
                start_at,
            },
        },
    )
}

/// `tidal-player devices`: `/proc/asound` (or `TIDAL_PLAYER_ASOUND_DIR`).
fn devices(app: &AppConfig) -> ExitCode {
    // An unreadable list is shown as no card: `default` only.
    let listing = read_devices(&asound_dir(env_var)).unwrap_or_else(|_| parse_devices("", ""));
    // The marks come from a running player when one answers in time
    // (spec 0014 AC13); the list stays this machine's.
    let player = oneshot::player_device(oneshot::PLAYER_DEVICE_TIMEOUT);
    print!(
        "{}",
        oneshot::local_device_lines(
            &listing,
            player.as_deref(),
            &configured_device_with(app, env_var)
        )
    );
    ExitCode::SUCCESS
}

fn main() -> Result<ExitCode> {
    let cli = Cli::parse();
    let mode = queue_mode(&cli);
    let Cli {
        command,
        items,
        config_folder,
        theme,
        ..
    } = cli;
    let plan = StorePlan::from_env();
    // Every command that starts a player or a TUI validates the whole of
    // app.toml first (spec 0008 AC12): before the lock, the socket and raw
    // mode.
    let reads_config = matches!(
        command,
        None | Some(Command::Daemon(DaemonArgs { action: None }))
            | Some(Command::Play(_))
            | Some(Command::Devices)
    );
    let config_dir = config::process_config_dir(config_folder.as_deref());
    let _ = CONFIG_DIR.set(config_dir.clone());
    let app = if reads_config {
        match config::load_app_toml(&config_dir) {
            Ok(app) => app,
            Err(e) => {
                eprintln!("{e}");
                return Ok(ExitCode::from(2));
            }
        }
    } else {
        AppConfig::default()
    };
    // keymap.toml too, in every mode that starts a player or a TUI (spec
    // 0008 AC12): a broken file stops the daemon as well, though only a
    // TUI uses the keys. `devices` starts neither and does not read it.
    let keymap = if reads_config && !matches!(command, Some(Command::Devices)) {
        match config::load_keymap_toml(&config_dir) {
            Ok(keymap) => keymap,
            Err(e) => {
                eprintln!("{e}");
                return Ok(ExitCode::from(2));
            }
        }
    } else {
        Keymap::default()
    };
    match command {
        Some(Command::Logout) => Ok(logout(&plan)),
        Some(Command::Daemon(DaemonArgs { action: None })) => daemon(&plan, &app),
        Some(Command::Daemon(DaemonArgs {
            action: Some(DaemonAction::Stop),
        })) => Ok(tidal_player::cli::daemon::stop()),
        Some(Command::Daemon(DaemonArgs {
            action: Some(DaemonAction::Unit),
        })) => {
            let exe = std::env::current_exe().context("cannot tell where this program is")?;
            print!("{}", tidal_player::cli::daemon::unit(&exe));
            Ok(ExitCode::SUCCESS)
        }
        Some(Command::Playback { command }) => Ok(tidal_player::cli::oneshot::run(&command)),
        Some(Command::Playlist { command }) => Ok(tidal_player::cli::playlist::run(&command)),
        Some(Command::Login) => {
            let outcome = login(plan.build_store().as_ref())?;
            Ok(ExitCode::from(outcome.exit_code()))
        }
        Some(Command::Play(args)) => Ok(play(&plan, &app, &args)),
        Some(Command::Devices) => Ok(devices(&app)),
        None => {
            // theme.toml is the TUI's alone (spec 0017 decision 5): read
            // before the lock, the socket and raw mode.
            let files = match tui_files(&config_dir, &app, keymap, env_var, theme.as_deref()) {
                Ok(files) => files,
                Err(e) => {
                    eprintln!("{e}");
                    return Ok(ExitCode::from(2));
                }
            };
            // Spec 0017 addendum 67055c40c1e2.
            if let Some(envy) = files.themes.list().get(files.theme).and_then(|t| t.envy()) {
                return Ok(finish(Some(&envy)));
            }
            tui_main(&plan, &app, files, &items, mode)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Spec 0017 addendum 67055c40c1e2 AC19: the TUI's ending, as its exit
    /// code and its stderr line.
    #[test]
    fn ac19_envy_exit_code_and_message() {
        let envy = Envy {
            theme: "dracula".into(),
            hex: (0x50, 0xfa, 0x7b),
        };
        let line = "theme.toml: \"dracula\" (#50fa7b): Bombastine: Kermit wants his palette back, and even he is adored more than you.";
        // (the outcome, the seed, the exit code and the line)
        type Row<'a> = (Option<&'a Envy>, u64, (u8, Option<&'a str>));
        let rows: [Row; 4] = [
            (None, 10, (0, None)),
            (None, 0, (0, None)),
            (Some(&envy), 10, (2, Some(line))),
            (Some(&envy), 36, (2, Some(line))),
        ];
        for (outcome, seed, (code, message)) in rows {
            let (got, text) = ending(outcome, seed);
            assert_eq!(
                (got, text.as_deref()),
                (code, message),
                "{outcome:?} {seed}"
            );
        }
    }

    /// AC28: `--add-to-queue` and `--play-next` parse into the matching
    /// `at`, are mutually exclusive and need an item.
    #[test]
    fn ac28_queue_flags_parse() {
        let parse = |args: &[&str]| {
            Cli::try_parse_from(std::iter::once("tidal-player").chain(args.iter().copied()))
        };
        let rows: [(&[&str], Option<InsertAt>); 5] = [
            (&["123"], None),
            (&[], None),
            (&["--add-to-queue", "123"], Some(InsertAt::End)),
            (&["--play-next", "1", "2"], Some(InsertAt::Next)),
            (&["123", "--play-next"], Some(InsertAt::Next)),
        ];
        for (args, at) in rows {
            let cli = parse(args).unwrap_or_else(|e| panic!("{args:?}: {e}"));
            assert_eq!(queue_mode(&cli), at, "{args:?}");
        }
        let refused: [&[&str]; 4] = [
            &["--add-to-queue", "--play-next", "1"],
            &["--play-next", "--add-to-queue", "1"],
            &["--add-to-queue"],
            &["--play-next"],
        ];
        for args in refused {
            assert!(parse(args).is_err(), "{args:?} accepted");
        }
    }

    /// 0007 AC13 (wiring): every TUI, attached or standalone, sizes its
    /// requests with both resolved page sizes, and starts on the library.
    #[test]
    fn ac13_tui_state_page_sizes() {
        let mut settings = tidal_player::settings::PlayerSettings::default();
        settings.library.page_size = 33;
        settings.library.search_page_size = 7;
        let state = tui_state(&settings);
        assert_eq!(state.page_size, 33);
        assert_eq!(state.search_page_size, 7);
        assert_eq!(state.page().kind, tidal_player_core::ui::PageKind::Library);
    }
    /// 0013 AC7 (wiring): every TUI, attached or standalone, takes
    /// `key_hints` from the resolved settings.
    #[test]
    fn ac7_tui_state_key_hints() {
        for on in [true, false] {
            let settings = tidal_player::settings::PlayerSettings {
                key_hints: on,
                ..Default::default()
            };
            let state = configured_tui_state(&settings, Keymap::default());
            assert_eq!(state.key_hints, on);
        }
    }
    /// 0024 AC16 (wiring): every TUI, attached or standalone, takes
    /// `hide_browse_pages` from the resolved settings.
    #[test]
    fn ac16_tui_state_hide_browse_pages() {
        let names = |list: &[&str]| list.iter().map(|n| (*n).to_owned()).collect::<Vec<_>>();
        let default = tidal_player::settings::PlayerSettings::default();
        assert_eq!(
            configured_tui_state(&default, Keymap::default()).hide_browse_pages,
            names(&["videos", "tidal_magazine"])
        );
        for hidden in [names(&[]), names(&["a", "b"])] {
            let settings = tidal_player::settings::PlayerSettings {
                hide_browse_pages: hidden.clone(),
                ..Default::default()
            };
            let state = configured_tui_state(&settings, Keymap::default());
            assert_eq!(state.hide_browse_pages, hidden);
        }
    }
    /// 0019 AC7 (wiring): every TUI, attached or standalone, takes
    /// `confirm_removals` from the resolved settings.
    #[test]
    fn ac7_tui_state_confirm_removals() {
        for on in [true, false] {
            let settings = tidal_player::settings::PlayerSettings {
                confirm_removals: on,
                ..Default::default()
            };
            let state = configured_tui_state(&settings, Keymap::default());
            assert_eq!(state.confirm_removals, on);
        }
    }
    /// 0008 AC15: the TUI's state takes its steps, page sizes, library
    /// layout and keymap from the config directory, the environment over
    /// `app.toml` (table: defaults, a file, a variable over a file).
    #[test]
    fn ac15_tui_state_from_config() {
        use tidal_player_core::ui::keymap::{Binding, UiCommand};
        use tidal_player_core::ui::{Key, LibraryLayout};

        const APP: &str = "volume_step = 10\nseek_duration_secs = 30\npage_size = 50\n\
            search_page_size = 7\n[layout]\nlibrary = { playlist_percent = 30, album_percent = 50 }\n";
        const KEYMAP: &str = "[[keymaps]]\ncommand = \"Mute\"\nkey_sequence = \"n\"\n\n\
            [[keymaps]]\ncommand = \"PlayRandom\"\nkey_sequence = \"x\"\n";
        struct Row {
            name: &'static str,
            files: bool,
            env: &'static [(&'static str, &'static str)],
            volume: u8,
            seek: u64,
            page_size: u32,
            search_page_size: u32,
            layout: (u16, u16),
            n: UiCommand,
            message: Option<&'static str>,
        }
        let rows = [
            Row {
                name: "defaults",
                files: false,
                env: &[],
                volume: 5,
                seek: 5,
                page_size: 100,
                search_page_size: 20,
                layout: (40, 40),
                n: UiCommand::NextTrack,
                message: None,
            },
            Row {
                name: "a file",
                files: true,
                env: &[],
                volume: 10,
                seek: 30,
                page_size: 50,
                search_page_size: 7,
                layout: (30, 50),
                n: UiCommand::Mute,
                message: Some(
                    "keymap.toml: 1 spotify-player command not supported here: PlayRandom",
                ),
            },
            Row {
                name: "a variable over a file",
                files: true,
                env: &[
                    ("TIDAL_PLAYER_VOLUME_STEP", "3"),
                    ("TIDAL_PLAYER_PAGE_SIZE", "9"),
                ],
                volume: 3,
                seek: 30,
                page_size: 9,
                search_page_size: 7,
                layout: (30, 50),
                n: UiCommand::Mute,
                message: Some(
                    "keymap.toml: 1 spotify-player command not supported here: PlayRandom",
                ),
            },
        ];
        for row in rows {
            let dir = tempfile::tempdir().unwrap();
            if row.files {
                std::fs::write(config::app_toml_path(dir.path()), APP).unwrap();
                std::fs::write(config::keymap_toml_path(dir.path()), KEYMAP).unwrap();
            }
            let app = config::load_app_toml(dir.path()).unwrap();
            let keymap = config::load_keymap_toml(dir.path()).unwrap();
            let env = |key: &str| {
                row.env
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| (*v).to_owned())
            };
            let settings = resolve_player_config_with(&app, env).unwrap();
            let state = configured_tui_state(&settings, keymap);
            let name = row.name;
            assert_eq!(state.steps.volume, row.volume, "{name}");
            assert_eq!(state.steps.seek, Duration::from_secs(row.seek), "{name}");
            assert_eq!(state.page_size, row.page_size, "{name}");
            assert_eq!(state.search_page_size, row.search_page_size, "{name}");
            assert_eq!(
                state.library_layout,
                LibraryLayout {
                    playlist_percent: row.layout.0,
                    album_percent: row.layout.1,
                },
                "{name}"
            );
            assert_eq!(
                state.keymap.get(&[Key::Char('n')]),
                Some(Binding::Command(row.n)),
                "{name}"
            );
            assert_eq!(state.message(), row.message, "{name}");
            assert_eq!(state.page().kind, tidal_player_core::ui::PageKind::Library);
        }
    }

    /// 0017 AC13: every TUI, attached or standalone, takes its themes and
    /// the theme in use from its own config directory (`theme.toml`,
    /// `theme`, the variable over the file, the flag over both), and the
    /// notices of both its files.
    #[test]
    fn ac13_tui_state_theme() {
        const THEMES: &str = "[[themes]]\nname = \"dracula\"\n[themes.palette]\nbackground = \"#1e1f29\"\n\n\
            [[themes]]\nname = \"gruvbox_dark\"\n[themes.component_style]\nvisualization = { fg = \"Red\" }\n";
        const KEYMAP: &str = "[[keymaps]]\ncommand = \"PlayRandom\"\nkey_sequence = \"x\"\n";
        struct Row {
            name: &'static str,
            app: Option<&'static str>,
            themes: bool,
            keymap: bool,
            env: Option<&'static str>,
            flag: Option<&'static str>,
            list: &'static [&'static str],
            theme: &'static str,
            message: Option<&'static str>,
        }
        let all: &[&str] = &["default", "dracula", "gruvbox_dark"];
        let rows = [
            Row {
                name: "defaults",
                app: None,
                themes: false,
                keymap: false,
                env: None,
                flag: None,
                list: &["default"],
                theme: "default",
                message: None,
            },
            Row {
                name: "a theme.toml and theme",
                app: Some("theme = \"dracula\"\n"),
                themes: true,
                keymap: false,
                env: None,
                flag: None,
                list: all,
                theme: "dracula",
                message: Some("theme.toml: 1 spotify-player style not used here: visualization"),
            },
            Row {
                name: "the variable over the file",
                app: Some("theme = \"dracula\"\n"),
                themes: true,
                keymap: true,
                env: Some("gruvbox_dark"),
                flag: None,
                list: all,
                theme: "gruvbox_dark",
                message: Some(
                    "keymap.toml: 1 spotify-player command not supported here: PlayRandom \
                     · theme.toml: 1 spotify-player style not used here: visualization",
                ),
            },
            Row {
                name: "the flag over both",
                app: Some("theme = \"dracula\"\n"),
                themes: true,
                keymap: false,
                env: Some("gruvbox_dark"),
                flag: Some("default"),
                list: all,
                theme: "default",
                message: Some("theme.toml: 1 spotify-player style not used here: visualization"),
            },
        ];
        for row in rows {
            let dir = tempfile::tempdir().unwrap();
            if let Some(app) = row.app {
                std::fs::write(config::app_toml_path(dir.path()), app).unwrap();
            }
            if row.themes {
                std::fs::write(config::theme_toml_path(dir.path()), THEMES).unwrap();
            }
            if row.keymap {
                std::fs::write(config::keymap_toml_path(dir.path()), KEYMAP).unwrap();
            }
            let env = |key: &str| {
                (key == config::THEME_VAR)
                    .then(|| row.env.map(str::to_owned))
                    .flatten()
            };
            let app = config::load_app_toml(dir.path()).unwrap();
            let keymap = config::load_keymap_toml(dir.path()).unwrap();
            let files = tui_files(dir.path(), &app, keymap, env, row.flag).unwrap();
            let settings = resolve_player_config_with(&app, |_| None).unwrap();
            let state = configured_tui_state(&settings, files);
            let name = row.name;
            let list: Vec<&str> = state
                .themes
                .list()
                .iter()
                .map(|t| t.name.as_str())
                .collect();
            assert_eq!(list, row.list, "{name}");
            assert_eq!(state.theme().name, row.theme, "{name}");
            assert_eq!(state.message(), row.message, "{name}");
        }
    }
}
