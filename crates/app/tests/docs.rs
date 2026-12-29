//! Spec 0008 AC17: `docs/config.md` documents every command and action of
//! the keymap, each command with its default keys, in the file's syntax.
//! Spec 0010 AC17 adds rows: MPRIS's settings in `docs/config.md`, the new
//! one-shot commands in `docs/daemon.md`, and `docs/mpris.md` with its
//! zh-TW copy. Spec 0013 AC7: the key hints' settings and their section
//! in `docs/tui.md`, in English and in the zh-TW copies. Spec 0017 AC15:
//! every theme component in `docs/config.md`. Spec 0031 AC11: sorting.

use std::path::Path;

use tidal_player_core::ui::keymap::{ACTIONS, Binding, COMMANDS, defaults};

fn doc(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn config_md() -> String {
    doc("config.md")
}

/// The table rows (lines starting with `|`) whose first cell names
/// `name` in backticks.
fn rows<'a>(doc: &'a str, name: &str) -> Vec<&'a str> {
    let code = format!("`{name}`");
    doc.lines()
        .filter(|line| {
            line.starts_with('|')
                && line
                    .split('|')
                    .nth(1)
                    .is_some_and(|cell| cell.contains(&code))
        })
        .collect()
}

/// AC17: every command is in a table row of `docs/config.md` that lists
/// each of its default key sequences (as `` `label` ``); every action is in
/// a table row too.
#[test]
fn ac17_every_command_documented() {
    let doc = config_md();
    let defaults = defaults();
    for command in COMMANDS {
        let name = command.name();
        let labels: Vec<String> = defaults
            .iter()
            .filter(|(_, binding)| *binding == Binding::Command(command))
            .map(|(sequence, _)| format!("`{sequence}`"))
            .collect();
        let found = rows(&doc, name);
        assert!(
            found
                .iter()
                .any(|row| labels.iter().all(|label| row.contains(label.as_str()))),
            "{name}: no table row with {labels:?}: {found:?}"
        );
    }
    for action in ACTIONS {
        let name = action.name();
        assert!(!rows(&doc, name).is_empty(), "{name}: no table row");
    }
}

/// 0029 AC16: the four settings in `docs/config.md`'s table (with their
/// variables), and its "Desktop notifications" section with the
/// placeholders, the cover and what happens without a server.
#[test]
fn ac16_notify_documented() {
    let config = config_md();
    for (key, var) in [
        ("enable_notify", Some("TIDAL_PLAYER_ENABLE_NOTIFY")),
        ("notify_format", None),
        (
            "notify_timeout_in_secs",
            Some("TIDAL_PLAYER_NOTIFY_TIMEOUT_IN_SECS"),
        ),
        ("notify_transient", Some("TIDAL_PLAYER_NOTIFY_TRANSIENT")),
    ] {
        let found = rows(&config, key);
        assert!(!found.is_empty(), "{key}: no table row");
        if let Some(var) = var {
            assert!(
                found.iter().any(|row| row.contains(var)),
                "{key}: no table row naming {var}: {found:?}"
            );
        }
    }
    let section = config
        .split("\n## ")
        .find(|s| s.starts_with("Desktop notifications"))
        .expect("docs/config.md: a \"Desktop notifications\" section");
    for needed in [
        "{track}",
        "{artists}",
        "{album}",
        "max_cover_arts",
        "notification server",
        "enable_notify = false",
    ] {
        assert!(section.contains(needed), "Desktop notifications: {needed}");
    }
    let readme = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../README.md");
    let readme = std::fs::read_to_string(readme).expect("README.md");
    assert!(
        readme.contains("enable_notify"),
        "README.md: desktop notifications"
    );
}

/// 0010 AC17: `mpris` and `max_cover_arts` in the `app.toml` table (with
/// their variables) and the cache directory; the new one-shot setters in
/// `docs/daemon.md`'s table; `docs/mpris.md` and its zh-TW copy.
#[test]
fn ac17_mpris_documented() {
    let config = config_md();
    for (key, var) in [
        ("mpris", "TIDAL_PLAYER_MPRIS"),
        ("max_cover_arts", "TIDAL_PLAYER_MAX_COVER_ARTS"),
    ] {
        let found = rows(&config, key);
        assert!(
            found.iter().any(|row| row.contains(var)),
            "{key}: no table row naming {var}: {found:?}"
        );
    }
    assert!(
        config.contains("TIDAL_PLAYER_CACHE_DIR"),
        "the cache directory"
    );

    let daemon = doc("daemon.md");
    for command in [
        "play",
        "pause",
        "stop",
        "shuffle on",
        "shuffle off",
        "repeat off",
        "repeat queue",
        "repeat track",
    ] {
        assert!(
            !rows(&daemon, command).is_empty(),
            "docs/daemon.md: no table row for `{command}`"
        );
    }
    assert!(daemon.contains("playerctl"), "docs/daemon.md: playerctl");

    let mpris = doc("mpris.md");
    for needed in [
        "org.mpris.MediaPlayer2.tidal_player",
        "playerctl",
        "mpris = false",
        "max_cover_arts",
        "bindsym XF86AudioPlay",
        "bindl = , XF86AudioPlay",
    ] {
        assert!(mpris.contains(needed), "docs/mpris.md: {needed}");
    }
    let zh = doc("zh-TW/mpris.md");
    assert!(
        zh.contains("org.mpris.MediaPlayer2.tidal_player"),
        "docs/zh-TW/mpris.md"
    );
    assert!(
        zh.contains("<a id=\"media-keys\"></a>"),
        "docs/zh-TW/mpris.md: anchors"
    );
}

/// 0013 AC7: `key_hints` and `key_hints_delay_ms` in the `app.toml` table
/// of `docs/config.md` (with their variables) and of its zh-TW copy; the
/// "Key hints" section of `docs/tui.md` and its zh-TW copy.
#[test]
fn ac7_key_hints_documented() {
    for name in ["config.md", "zh-TW/config.md"] {
        let config = doc(name);
        for (key, var) in [
            ("key_hints", "TIDAL_PLAYER_KEY_HINTS"),
            ("key_hints_delay_ms", "TIDAL_PLAYER_KEY_HINTS_DELAY_MS"),
        ] {
            let found = rows(&config, key);
            assert!(
                found.iter().any(|row| row.contains(var)),
                "docs/{name}: {key}: no table row naming {var}: {found:?}"
            );
        }
    }
    let tui = doc("tui.md");
    assert!(
        tui.contains("## Key hints"),
        "docs/tui.md: Key hints section"
    );
    for needed in ["key_hints", "key_hints_delay_ms", "g …"] {
        assert!(tui.contains(needed), "docs/tui.md: {needed}");
    }
    let zh = doc("zh-TW/tui.md");
    assert!(
        zh.contains("<a id=\"key-hints\"></a>"),
        "docs/zh-TW/tui.md: the key-hints anchor"
    );
    assert!(zh.contains("key_hints_delay_ms"), "docs/zh-TW/tui.md");
}

/// 0019 AC8: `confirm_removals` (with its variable) in the `app.toml`
/// table of `docs/config.md` and of its zh-TW copy; `docs/tui.md` and its
/// zh-TW copy describe the question and `d d`, and no longer bind `d`.
#[test]
fn ac8_confirm_removals_documented() {
    for name in ["config.md", "zh-TW/config.md"] {
        let config = doc(name);
        let found = rows(&config, "confirm_removals");
        assert!(
            found
                .iter()
                .any(|row| row.contains("TIDAL_PLAYER_CONFIRM_REMOVALS")),
            "docs/{name}: confirm_removals: no table row naming its variable: {found:?}"
        );
        let remove = rows(&config, "RemoveSelectedItem");
        assert!(
            remove.iter().any(|row| row.contains("`d d`")),
            "docs/{name}: RemoveSelectedItem is not `d d`: {remove:?}"
        );
        let queue = rows(&config, "RemoveFromQueue");
        assert!(
            !queue.is_empty() && queue.iter().all(|row| !row.contains("`d d`")),
            "docs/{name}: RemoveFromQueue still has a default key: {queue:?}"
        );
    }
    for name in ["tui.md", "zh-TW/tui.md"] {
        let tui = doc(name);
        for needed in ["confirm_removals", "`d d`", "(y/n)", "RemoveSelectedItem"] {
            assert!(tui.contains(needed), "docs/{name}: {needed}");
        }
        assert!(
            !tui.lines().any(|line| line.starts_with("| `d` |")),
            "docs/{name}: a key table still binds `d`"
        );
    }
    // AC9: the keymap section says a file binding beats a default it
    // conflicts with, and what the notice says.
    for name in ["config.md", "zh-TW/config.md"] {
        let config = doc(name);
        for needed in ["replaces the default", "`d d`"] {
            assert!(config.contains(needed), "docs/{name}: {needed}");
        }
    }
    for name in ["playback.md", "zh-TW/playback.md"] {
        let playback = doc(name);
        assert!(
            playback.contains("TIDAL_PLAYER_CONFIRM_REMOVALS"),
            "docs/{name}: the settings table"
        );
    }
}

/// 0016 AC10: the cover's three settings (with their variables) in the
/// `app.toml` table of `docs/config.md` and of its zh-TW copy; the "Album
/// cover" section of `docs/tui.md` with tmux's `allow-passthrough`, in both
/// copies; `docs/mpris.md` says the player caches covers with MPRIS off.
#[test]
fn ac10_cover_documented() {
    for name in ["config.md", "zh-TW/config.md"] {
        let config = doc(name);
        for (key, var) in [
            ("cover_img", "TIDAL_PLAYER_COVER_IMG"),
            ("cover_img_rows", "TIDAL_PLAYER_COVER_IMG_ROWS"),
            ("cover_img_protocol", "TIDAL_PLAYER_COVER_IMG_PROTOCOL"),
        ] {
            let found = rows(&config, key);
            assert!(
                found.iter().any(|row| row.contains(var)),
                "docs/{name}: no {key} row with {var}: {found:?}"
            );
        }
    }
    let tui = doc("tui.md");
    assert!(
        tui.contains("### Album cover"),
        "docs/tui.md: Album cover section"
    );
    for needed in [
        "allow-passthrough",
        "cover_img_protocol",
        "halfblocks",
        "max_cover_arts",
    ] {
        assert!(tui.contains(needed), "docs/tui.md: {needed}");
    }
    let zh = doc("zh-TW/tui.md");
    assert!(
        zh.contains("<a id=\"album-cover\"></a>"),
        "docs/zh-TW/tui.md: the album-cover anchor"
    );
    assert!(zh.contains("allow-passthrough"), "docs/zh-TW/tui.md");
    for name in ["mpris.md", "zh-TW/mpris.md"] {
        let mpris = doc(name);
        assert!(
            mpris.contains("mpris = false") && mpris.contains("0016"),
            "docs/{name}: covers cached with MPRIS off (0016)"
        );
    }
}

/// 0014 AC12: the output device is documented: `D` and its popup in
/// `docs/tui.md`, `SwitchDevice` in `docs/config.md`, `playback device` in
/// `docs/daemon.md` and `docs/playback.md`, in English and in the zh-TW
/// copies, and the README mentions it.
#[test]
fn ac12_device_selection_documented() {
    for prefix in ["", "zh-TW/"] {
        let tui = doc(&format!("{prefix}tui.md"));
        for needed in ["`D`", "SwitchDevice", "playback device", "Devices"] {
            assert!(tui.contains(needed), "docs/{prefix}tui.md: {needed}");
        }
        let config = doc(&format!("{prefix}config.md"));
        assert!(
            !rows(&config, "SwitchDevice").is_empty(),
            "docs/{prefix}config.md: a SwitchDevice row"
        );
        assert!(
            config.contains("output_device"),
            "docs/{prefix}config.md: output_device"
        );
        let daemon = doc(&format!("{prefix}daemon.md"));
        assert!(
            !rows(&daemon, "device").is_empty() && daemon.contains("playback device"),
            "docs/{prefix}daemon.md: playback device"
        );
        let playback = doc(&format!("{prefix}playback.md"));
        for needed in ["playback device", "tidal-player devices", "output_device"] {
            assert!(
                playback.contains(needed),
                "docs/{prefix}playback.md: {needed}"
            );
        }
    }
    for readme in ["README.md", "README.zh-TW.md"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(readme);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("playback device"), "{readme}");
    }
    if let Some(row) = rows(&doc("tui.md"), "D").first() {
        assert!(row.contains("Devices") || row.contains("device"), "{row}");
    }
}

/// 0012 AC10: the filter in `docs/tui.md` ("Filtering a list", the `/`
/// row of the keys table) and its zh-TW copy (the section's anchor), and
/// `Search`'s new text in the command table of `docs/config.md` and its
/// zh-TW copy.
#[test]
fn ac10_filter_documented() {
    let tui = doc("tui.md");
    assert!(
        tui.contains("## Filtering a list"),
        "docs/tui.md: Filtering a list section"
    );
    let slash = rows(&tui, "/");
    assert!(
        slash.iter().any(|row| row.contains("filter")),
        "docs/tui.md: the `/` row: {slash:?}"
    );
    for needed in ["No rows match", "matches)", "Loading more…"] {
        assert!(tui.contains(needed), "docs/tui.md: {needed}");
    }
    let zh = doc("zh-TW/tui.md");
    assert!(
        zh.contains("<a id=\"filtering-a-list\"></a>"),
        "docs/zh-TW/tui.md: the filtering-a-list anchor"
    );
    assert!(zh.contains("No rows match"), "docs/zh-TW/tui.md");
    for (name, text) in [("config.md", "filter the rows"), ("zh-TW/config.md", "/")] {
        let config = doc(name);
        let found = rows(&config, "Search");
        assert!(
            found
                .iter()
                .any(|row| row.contains(text) && !row.contains("search input")),
            "docs/{name}: the Search row: {found:?}"
        );
    }
}

/// 0015 AC6: where a user is sent to the docs, it is the wiki: both
/// READMEs, the daemon's unit, `daemon unit --help` and the "no
/// passphrase" error. None of them names a user doc in `docs/`.
#[test]
fn ac6_pointers_to_wiki() {
    const WIKI: &str = "https://github.com/PEKKA1117/spotify-player-but-for-tidal/wiki";
    let help = std::process::Command::new(env!("CARGO_BIN_EXE_tidal-player"))
        .args(["daemon", "unit", "--help"])
        .output()
        .expect("run tidal-player");
    let mut texts = vec![
        (
            "daemon unit --help".to_string(),
            String::from_utf8_lossy(&help.stdout).into_owned(),
        ),
        (
            "unit".to_string(),
            tidal_player::cli::daemon::unit(Path::new("/usr/bin/tidal-player")),
        ),
        (
            "passphrase error".to_string(),
            tidal_player::session::passphrase::PassphraseError::Unavailable.to_string(),
        ),
    ];
    for readme in ["README.md", "README.zh-TW.md"] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../..")
            .join(readme);
        texts.push((readme.to_string(), std::fs::read_to_string(&path).unwrap()));
    }
    let user_docs = ["tui", "config", "playback", "login", "daemon", "mpris"]
        .map(|page| format!("docs/{page}.md"));
    for (name, text) in &texts {
        assert!(text.contains(WIKI), "{name}: no link to the wiki:\n{text}");
        for doc in user_docs.iter().map(String::as_str).chain(["docs/zh-TW"]) {
            assert!(!text.contains(doc), "{name}: still names {doc}:\n{text}");
        }
    }
}

/// 0017 AC15: every component of a theme is named in `docs/config.md`
/// (as `` `name` ``), with spotify-player's four skipped names,
/// `TIDAL_PLAYER_THEME` and `--theme`.
#[test]
fn ac15_every_component_documented() {
    use tidal_player_core::ui::theme::{COMPONENTS, SKIPPED_COMPONENTS};
    let config = config_md();
    for name in COMPONENTS
        .iter()
        .map(|c| c.name())
        .chain(SKIPPED_COMPONENTS)
        .chain(["theme.toml", "TIDAL_PLAYER_THEME", "--theme"])
    {
        assert!(
            config.contains(&format!("`{name}`")),
            "docs/config.md: `{name}` not documented"
        );
    }
}

/// 0020 AC13: the six selection commands and `selected_row` in
/// `docs/config.md`, "Selecting rows" in `docs/tui.md`, and the zh-TW
/// copies, `README.md` and `CLAUDE.md` say so.
#[test]
fn ac13_selection_documented() {
    for name in ["config.md", "zh-TW/config.md"] {
        let config = doc(name);
        for (command, keys) in [
            ("SelectCurrent", "`s c`"),
            ("SelectDown", "`s j`"),
            ("SelectUp", "`s k`"),
            ("SelectMotion", "`s m`"),
            ("SelectionActions", "`s a`"),
            ("RemoveSelection", "`d s`"),
        ] {
            let found = rows(&config, command);
            assert!(
                found.iter().any(|row| row.contains(keys)),
                "docs/{name}: {command}: no table row with {keys}: {found:?}"
            );
        }
        assert!(
            !rows(&config, "selected_row").is_empty(),
            "docs/{name}: selected_row: no table row"
        );
    }
    for name in ["tui.md", "zh-TW/tui.md"] {
        let tui = doc(name);
        assert!(
            tui.contains("<a id=\"selecting-rows\"></a>") || tui.contains("## Selecting rows"),
            "docs/{name}: no \"Selecting rows\" section"
        );
        for needed in [
            "`s c`",
            "`s j`",
            "`s k`",
            "`s m`",
            "`s a`",
            "`d s`",
            "motion",
            "selected_row",
        ] {
            assert!(tui.contains(needed), "docs/{name}: {needed}");
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (name, link) in [
        ("README.md", "wiki/TUI#selecting-rows"),
        ("README.zh-TW.md", "wiki/TUI-zh-TW#selecting-rows"),
    ] {
        let readme = std::fs::read_to_string(root.join(name)).unwrap();
        assert!(readme.contains(link), "{name}: {link}");
    }
    let claude = std::fs::read_to_string(root.join("CLAUDE.md")).unwrap();
    assert!(
        claude.contains("0020-multi-select.md") && claude.contains("tui.md#selecting-rows"),
        "CLAUDE.md: Features entry"
    );
}

/// Spec 0028 AC10: the user docs name Collected Tracks, the pinned row of
/// the library's Playlists window and the collection wording, in English
/// and in the zh-TW copies, and no longer say "Add to favorites",
/// "Remove from favorites" or "Favorite tracks".
#[test]
fn ac10_collected_tracks_documented() {
    for name in ["tui.md", "zh-TW/tui.md"] {
        let tui = doc(name);
        for needed in [
            "Collected Tracks",
            "pinned",
            "Add to Collected Tracks",
            "Add to collection",
            "No collected tracks yet",
        ] {
            assert!(tui.contains(needed), "docs/{name}: {needed}");
        }
    }
    for name in ["config.md", "zh-TW/config.md"] {
        let config = doc(name);
        assert!(
            config.contains("add to collection"),
            "docs/{name}: add to collection"
        );
    }
    for name in ["tui.md", "config.md", "zh-TW/tui.md", "zh-TW/config.md"] {
        let text = doc(name);
        for old in [
            "Add to favorites",
            "Remove from favorites",
            "Favorite tracks",
        ] {
            assert!(!text.contains(old), "docs/{name}: still says {old}");
        }
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let claude = std::fs::read_to_string(root.join("CLAUDE.md")).unwrap();
    assert!(
        claude.contains("0028-collected-tracks.md"),
        "CLAUDE.md: Library entry links spec 0028"
    );
}

/// 0031 AC11: sorting in `docs/tui.md` ("Sorting a list" and the `S` key
/// rows) and its zh-TW copy (the anchor), the eight commands in the
/// command tables of `docs/config.md` and its zh-TW copy and no longer
/// among the skipped names, bound in `examples/keymap.toml`, and both
/// READMEs mention sorting.
#[test]
fn ac11_sort_documented() {
    const SORTS: [&str; 8] = [
        "SortTrackByTitle",
        "SortTrackByArtists",
        "SortTrackByAlbum",
        "SortTrackByDuration",
        "SortTrackByAddedDate",
        "ReverseTrackOrder",
        "SortLibraryAlphabetically",
        "SortLibraryByRecent",
    ];
    let tui = doc("tui.md");
    assert!(
        tui.contains("## Sorting a list"),
        "docs/tui.md: Sorting a list section"
    );
    for needed in [
        "`S t`",
        "`S l a`",
        "by title, reversed",
        "This list has no added dates",
        "Clear the sort to move tracks",
    ] {
        assert!(tui.contains(needed), "docs/tui.md: {needed}");
    }
    let zh = doc("zh-TW/tui.md");
    assert!(
        zh.contains("<a id=\"sorting-a-list\"></a>"),
        "docs/zh-TW/tui.md: the sorting-a-list anchor"
    );
    for name in ["config.md", "zh-TW/config.md"] {
        let config = doc(name);
        for sort in SORTS {
            assert!(
                !rows(&config, sort).is_empty(),
                "docs/{name}: no table row for {sort}"
            );
            assert!(
                !config
                    .lines()
                    .any(|line| (line.contains("not supported here")
                        || line.starts_with("- Commands:"))
                        && line.contains(&format!("`{sort}`"))),
                "docs/{name}: {sort} still named as skipped"
            );
        }
    }
    let keymap = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/keymap.toml"),
    )
    .expect("examples/keymap.toml");
    for sort in SORTS {
        assert!(
            keymap.contains(&format!("command = \"{sort}\"")),
            "examples/keymap.toml: {sort}"
        );
    }
    for readme in ["../README.md", "../README.zh-TW.md"] {
        let text = doc(readme);
        assert!(
            text.contains("#sorting-a-list"),
            "{readme}: link to sorting"
        );
    }
}

/// 0032 AC16: `docs/tui.md` has "Artist-tracking playlists" with the
/// actions (and its zh-TW copy the anchor), `docs/config.md` and its copy
/// have `tracking_first_months` and `ConfirmUpdate`, the examples list them,
/// both READMEs link the section, and 0006's and 0022's "Out of scope" point
/// to 0032.
#[test]
fn ac16_tracking_documented() {
    let tui = doc("tui.md");
    assert!(
        tui.contains("## Artist-tracking playlists"),
        "docs/tui.md: Artist-tracking playlists section"
    );
    for needed in [
        "Track artists…",
        "Edit tracked artists…",
        "Update contents",
        "Stop tracking",
        "Track in playlist…",
        "New tracks for",
        "`u`",
        "[tidal-player]",
        "`↻ `",
    ] {
        assert!(tui.contains(needed), "docs/tui.md: {needed}");
    }
    let zh = doc("zh-TW/tui.md");
    assert!(
        zh.contains("<a id=\"artist-tracking-playlists\"></a>"),
        "docs/zh-TW/tui.md: the artist-tracking-playlists anchor"
    );
    for name in ["config.md", "zh-TW/config.md"] {
        let config = doc(name);
        assert!(
            !rows(&config, "tracking_first_months").is_empty(),
            "docs/{name}: no table row for tracking_first_months"
        );
        assert!(
            config.contains("TIDAL_PLAYER_TRACKING_FIRST_MONTHS"),
            "docs/{name}: the variable"
        );
        assert!(
            rows(&config, "ConfirmUpdate")
                .iter()
                .any(|row| row.contains("`u`")),
            "docs/{name}: no ConfirmUpdate row with `u`"
        );
    }
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    let keymap = std::fs::read_to_string(examples.join("keymap.toml")).expect("keymap.toml");
    assert!(
        keymap.contains("command = \"ConfirmUpdate\""),
        "examples/keymap.toml: ConfirmUpdate"
    );
    let app = std::fs::read_to_string(examples.join("app.toml")).expect("app.toml");
    assert!(
        app.contains("tracking_first_months"),
        "examples/app.toml: tracking_first_months"
    );
    for readme in ["../README.md", "../README.zh-TW.md"] {
        assert!(
            doc(readme).contains("#artist-tracking-playlists"),
            "{readme}: link to artist-tracking playlists"
        );
    }
    for spec in ["specs/0006-library.md", "specs/0022-playlist-editing.md"] {
        let text = doc(spec);
        let out = &text[text.find("## Out of scope").expect("Out of scope")..];
        assert!(
            out.contains("0032"),
            "docs/{spec}: Out of scope points to 0032"
        );
    }
}

/// 0034 AC13: the user docs describe tracking ranges: the per-artist block,
/// the Update popup and *from the start*, the `a/s/n` question, progress,
/// `tracking_first_months` as an optional cap; the zh-TW copies match, and
/// 0032 points at 0034 where it is replaced.
#[test]
fn ac13_tracking_ranges_documented() {
    for name in ["tui.md", "zh-TW/tui.md"] {
        let tui = doc(name);
        for needed in [
            "Update contents…",
            "Update contents from the start…",
            "All artists",
            "(a/s/n)",
            "all releases",
            "artist: 5003258 2026-12-08 TryHardNinja",
            "artist: 9320271 never Nico Collins",
            "Skipped <N> tracks for <title>",
            "<done>/<total> releases",
        ] {
            assert!(tui.contains(needed), "docs/{name}: {needed}");
        }
        assert!(
            !tui.contains("since: 2026-12-08"),
            "docs/{name}: a `since:` line is 0032's block"
        );
        assert!(
            !tui.contains("Add all <N> tracks to <title>? (y/n)"),
            "docs/{name}: the 0032 question"
        );
    }
    for name in ["config.md", "zh-TW/config.md"] {
        let config = doc(name);
        let row = rows(&config, "tracking_first_months");
        assert_eq!(row.len(), 1, "docs/{name}: the tracking_first_months row");
        assert!(
            row[0].contains("1–120") && !row[0].contains("`3`"),
            "docs/{name}: range, no default of 3: {}",
            row[0]
        );
        assert!(
            config.contains("TIDAL_PLAYER_TRACKING_FIRST_MONTHS"),
            "docs/{name}: the variable"
        );
    }
    for readme in ["../README.md", "../README.zh-TW.md"] {
        assert!(
            doc(readme).contains("Update contents…"),
            "{readme}: the Update contents… action"
        );
    }
    for spec in [
        "specs/0032-artist-tracking.md",
        "specs/zh-TW/0032-artist-tracking.md",
    ] {
        assert!(
            doc(spec).contains("0034-tracking-ranges.md"),
            "docs/{spec}: points to 0034"
        );
    }
}

/// Spec 0033 AC13: `docs/daemon.md` documents the tracking commands, the
/// per-artist dates, `--list`, `--all`, `--skip`, `--from-start`, choosing
/// artists, exit 1 on failed artists and a systemd timer; the README
/// mentions them; the zh-TW copies match; 0032 and 0034 point at 0033.
#[test]
fn ac13_tracking_commands_documented() {
    for name in ["daemon.md", "zh-TW/daemon.md"] {
        let daemon = doc(name);
        for needed in [
            "new NAME [-d DESCRIPTION] [--public] [--track ARTIST]…",
            "track PLAYLIST [--json]",
            "track PLAYLIST ARTIST…",
            "track PLAYLIST --remove ARTIST…",
            "track PLAYLIST --stop [--yes]",
            "update PLAYLIST [ARTIST…] --list",
            "update PLAYLIST [ARTIST…] --all",
            "update PLAYLIST [ARTIST…] --skip",
            "--from-start",
            "5003258\t2026-12-08\tTryHardNinja",
            "9320271\tnever\tNico Collins",
            "never",
            "tracking_first_months",
            "Could not load <names>; their update dates were kept",
            "Skipped 7 tracks for <title>",
            "does not track artists",
            "The player did not answer",
            "does not track artist ",
            "Type=oneshot",
            "[Timer]",
            "OnCalendar=",
            "WantedBy=timers.target",
            "tidal-player playlist update <uuid> --all",
        ] {
            assert!(daemon.contains(needed), "docs/{name}: {needed}");
        }
        let zh = name.starts_with("zh-TW");
        let heading = if zh {
            "<a id=\"tracking-artists\"></a>"
        } else {
            "### Tracking artists"
        };
        assert!(daemon.contains(heading), "docs/{name}: {heading}");
        let idle = if zh { "2 分鐘" } else { "2 minutes" };
        assert!(daemon.contains(idle), "docs/{name}: the idle wait {idle}");
        assert!(
            !daemon.contains("TimeoutStartSec=") && !daemon.contains("TimeoutStartSec ="),
            "docs/{name}: the timer example sets no TimeoutStartSec"
        );
        if zh {
            for anchor in ["updating", "updating-on-a-schedule"] {
                let a = format!("<a id=\"{anchor}\"></a>");
                assert!(daemon.contains(&a), "docs/{name}: {a}");
            }
        }
        assert!(
            !daemon.contains("--dry-run"),
            "docs/{name}: --dry-run is the earlier draft's --list"
        );
        assert!(
            daemon.contains("tui.md#artist-tracking-playlists"),
            "docs/{name}: links the TUI side"
        );
    }
    for readme in ["../README.md", "../README.zh-TW.md"] {
        let text = doc(readme);
        assert!(
            text.contains("`playlist track`"),
            "{readme}: mentions the tracking commands"
        );
        assert!(
            text.contains("`playlist update`"),
            "{readme}: mentions update"
        );
    }
    for spec in [
        "specs/0032-artist-tracking.md",
        "specs/zh-TW/0032-artist-tracking.md",
        "specs/0034-tracking-ranges.md",
        "specs/zh-TW/0034-tracking-ranges.md",
    ] {
        assert!(
            doc(spec).contains("0033-tracking-commands.md"),
            "docs/{spec}: points to 0033"
        );
    }
}

/// Spec 0035 AC13: `report_plays` in the settings tables and its section
/// in `docs/playback.md`, in both languages, saying that it is off by
/// default, what it sends and that this is no official client.
#[test]
fn ac13_report_plays_documented() {
    for (dir, statements) in [
        (
            "",
            [
                "off by default",
                "what you listen to",
                "operating system",
                "not an official Tidal client",
                "plays.json",
            ],
        ),
        (
            "zh-TW/",
            [
                "預設關閉",
                "你聽了什麼",
                "作業系統",
                "不是 Tidal 官方的客戶端",
                "plays.json",
            ],
        ),
    ] {
        let config = doc(&format!("{dir}config.md"));
        let found = rows(&config, "report_plays");
        assert!(
            found
                .iter()
                .any(|row| row.contains("`false`") && row.contains("TIDAL_PLAYER_REPORT_PLAYS")),
            "{dir}config.md: {found:?}"
        );
        let playback = doc(&format!("{dir}playback.md"));
        assert!(
            playback
                .lines()
                .any(|l| l.starts_with('|') && l.contains("TIDAL_PLAYER_REPORT_PLAYS")),
            "{dir}playback.md: no table row"
        );
        let heading = match dir {
            "" => "\n## Reporting plays to Tidal\n",
            _ => "<a id=\"reporting-plays-to-tidal\"></a>\n## ",
        };
        let start = playback
            .find(heading)
            .unwrap_or_else(|| panic!("{dir}playback.md: no section"));
        let section = &playback[start + heading.len()..];
        let section = &section[..section.find("\n## ").unwrap_or(section.len())];
        for statement in statements {
            assert!(section.contains(statement), "{dir}playback.md: {statement}");
        }
    }
}
