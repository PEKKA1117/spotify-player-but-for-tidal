//! The keymap (spec 0008 "`keymap.toml`", "Commands and their default
//! keys"): spotify-player's key syntax, the UI commands and the actions a
//! key can be bound to, the default bindings, and building the keymap from
//! the file's entries (already deserialised: no TOML here).
//!
//! Dispatch (which command acts where) lives in [`super`]; this module only
//! says which binding a sequence of keys names.

use std::collections::BTreeMap;
use std::fmt;

use serde::Deserialize;
use serde::de::{self, IgnoredAny, MapAccess, Visitor};

use super::Key;

/// A key without a modifier, as `M-` and `C-` (on a named key) take it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BaseKey {
    Char(char),
    Enter,
    Esc,
    Backspace,
    Up,
    Down,
    Left,
    Right,
    Tab,
    BackTab,
    PageUp,
    PageDown,
    Home,
    End,
    Insert,
    Delete,
    /// `f1`–`f12`.
    F(u8),
}

impl BaseKey {
    /// The key pressed alone.
    pub fn key(self) -> Key {
        match self {
            Self::Char(c) => Key::Char(c),
            Self::Enter => Key::Enter,
            Self::Esc => Key::Esc,
            Self::Backspace => Key::Backspace,
            Self::Up => Key::Up,
            Self::Down => Key::Down,
            Self::Left => Key::Left,
            Self::Right => Key::Right,
            Self::Tab => Key::Tab,
            Self::BackTab => Key::BackTab,
            Self::PageUp => Key::PageUp,
            Self::PageDown => Key::PageDown,
            Self::Home => Key::Home,
            Self::End => Key::End,
            Self::Insert => Key::Insert,
            Self::Delete => Key::Delete,
            Self::F(n) => Key::F(n),
        }
    }

    /// A key name of the file's syntax (`enter`, `f5`), or a single
    /// non-space character.
    fn parse(text: &str) -> Option<Self> {
        let mut chars = text.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            return (c != ' ').then_some(Self::Char(c));
        }
        Some(match text {
            "enter" => Self::Enter,
            "space" => Self::Char(' '),
            "tab" => Self::Tab,
            "backtab" => Self::BackTab,
            "backspace" => Self::Backspace,
            "esc" => Self::Esc,
            "left" => Self::Left,
            "right" => Self::Right,
            "up" => Self::Up,
            "down" => Self::Down,
            "insert" => Self::Insert,
            "delete" => Self::Delete,
            "home" => Self::Home,
            "end" => Self::End,
            "page_up" => Self::PageUp,
            "page_down" => Self::PageDown,
            _ => {
                let n: u8 = text.strip_prefix('f')?.parse().ok()?;
                // `f01` is not a name.
                if !(1..=12).contains(&n) || text != format!("f{n}") {
                    return None;
                }
                Self::F(n)
            }
        })
    }
}

impl fmt::Display for BaseKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = match self {
            Self::Char(' ') => "space",
            Self::Char(c) => return write!(f, "{c}"),
            Self::Enter => "enter",
            Self::Esc => "esc",
            Self::Backspace => "backspace",
            Self::Up => "up",
            Self::Down => "down",
            Self::Left => "left",
            Self::Right => "right",
            Self::Tab => "tab",
            Self::BackTab => "backtab",
            Self::PageUp => "page_up",
            Self::PageDown => "page_down",
            Self::Home => "home",
            Self::End => "end",
            Self::Insert => "insert",
            Self::Delete => "delete",
            Self::F(n) => return write!(f, "f{n}"),
        };
        f.write_str(name)
    }
}

impl Key {
    /// The key pressed alone, if it has no modifier.
    pub fn base(self) -> Option<BaseKey> {
        Some(match self {
            Self::Char(c) => BaseKey::Char(c),
            Self::Enter => BaseKey::Enter,
            Self::Esc => BaseKey::Esc,
            Self::Backspace => BaseKey::Backspace,
            Self::Up => BaseKey::Up,
            Self::Down => BaseKey::Down,
            Self::Left => BaseKey::Left,
            Self::Right => BaseKey::Right,
            Self::Tab => BaseKey::Tab,
            Self::BackTab => BaseKey::BackTab,
            Self::PageUp => BaseKey::PageUp,
            Self::PageDown => BaseKey::PageDown,
            Self::Home => BaseKey::Home,
            Self::End => BaseKey::End,
            Self::Insert => BaseKey::Insert,
            Self::Delete => BaseKey::Delete,
            Self::F(n) => BaseKey::F(n),
            Self::Ctrl(_) | Self::Alt(_) | Self::CtrlKey(_) => return None,
        })
    }

    /// Control + `base`: a character as [`Key::Ctrl`] (lower case:
    /// terminals report Control-letters without case), a named key as
    /// [`Key::CtrlKey`].
    pub fn ctrl(base: BaseKey) -> Self {
        match base {
            BaseKey::Char(c) => Self::Ctrl(c.to_ascii_lowercase()),
            named => Self::CtrlKey(named),
        }
    }

    /// One key of the file's syntax: a name or a character, optionally
    /// after `C-` or `M-`; `None` if it is none of these.
    pub fn parse(text: &str) -> Option<Self> {
        if let Some(rest) = text.strip_prefix("C-") {
            return BaseKey::parse(rest).map(Self::ctrl);
        }
        if let Some(rest) = text.strip_prefix("M-") {
            return BaseKey::parse(rest).map(Self::Alt);
        }
        BaseKey::parse(text).map(BaseKey::key)
    }
}

impl fmt::Display for Key {
    /// The key in the file's syntax (`C-s`, `M-enter`, `space`, `G`).
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ctrl(c) => write!(f, "C-{}", BaseKey::Char(*c)),
            Self::CtrlKey(base) => write!(f, "C-{base}"),
            Self::Alt(base) => write!(f, "M-{base}"),
            plain => match plain.base() {
                Some(base) => write!(f, "{base}"),
                None => Ok(()),
            },
        }
    }
}

/// Keys pressed one after another (`g g`); never empty once parsed.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct KeySequence(pub Vec<Key>);

/// Why a key sequence does not parse.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeyError {
    #[error("empty key sequence")]
    Empty,
    #[error("unknown key \"{key}\" in \"{sequence}\"")]
    UnknownKey { key: String, sequence: String },
}

impl KeySequence {
    /// Keys separated by single spaces (spotify-player's syntax).
    pub fn parse(text: &str) -> Result<Self, KeyError> {
        if text.is_empty() {
            return Err(KeyError::Empty);
        }
        text.split(' ')
            .map(|key| {
                Key::parse(key).ok_or_else(|| KeyError::UnknownKey {
                    key: key.to_owned(),
                    sequence: text.to_owned(),
                })
            })
            .collect::<Result<Vec<_>, _>>()
            .map(Self)
    }

    pub fn keys(&self) -> &[Key] {
        &self.0
    }
}

impl fmt::Display for KeySequence {
    /// The label the help and the docs use: the file's syntax.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, key) in self.0.iter().enumerate() {
            if i > 0 {
                f.write_str(" ")?;
            }
            write!(f, "{key}")?;
        }
        Ok(())
    }
}

/// A command a key can be bound to (spec 0008 "Commands and their default
/// keys"); where it acts is decided by dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiCommand {
    ResumePause,
    NextTrack,
    PreviousTrack,
    /// Seconds, 1–600; `None`: the configured seek step.
    SeekForward {
        duration: Option<u16>,
    },
    SeekBackward {
        duration: Option<u16>,
    },
    SeekStart,
    Shuffle,
    Repeat,
    ToggleAutoplay,
    /// The devices popup (spec 0014).
    SwitchDevice,
    VolumeUp,
    VolumeDown,
    /// Percent, −25…25, not 0.
    VolumeChange {
        offset: i8,
    },
    Mute,
    AddToQueuePrompt,
    PlayNextPrompt,
    SelectNextOrScrollDown,
    SelectPreviousOrScrollUp,
    PageSelectNextOrScrollDown,
    PageSelectPreviousOrScrollUp,
    SelectFirstOrScrollToTop,
    SelectLastOrScrollToBottom,
    /// Selects the row under the cursor, or unselects it (spec 0020); ours.
    SelectCurrent,
    /// Selects rows from the cursor down; a count before its last key
    /// (`s 5 j`) says how many (spec 0020); ours.
    SelectDown,
    /// The same, upwards; ours.
    SelectUp,
    /// Motion mode on or off (spec 0020); ours.
    SelectMotion,
    /// The selection actions popup (spec 0020); ours.
    SelectionActions,
    /// Removes the selected rows from their list, asking first (spec
    /// 0020); ours.
    RemoveSelection,
    /// Spec 0031: sorts the focused track window by title.
    SortTrackByTitle,
    /// By the artists as shown.
    SortTrackByArtists,
    /// By the album.
    SortTrackByAlbum,
    /// By the duration.
    SortTrackByDuration,
    /// By the date added, newest first.
    SortTrackByAddedDate,
    /// Reverses the order the window shows.
    ReverseTrackOrder,
    /// Sorts the library's three windows by title or name.
    SortLibraryAlphabetically,
    /// Returns the library's windows to Tidal's order (recently added).
    SortLibraryByRecent,
    ChooseSelected,
    AddSelectedItemToQueue,
    /// Removes the row under the cursor from the list it is in (spec
    /// 0019 AC10); ours.
    RemoveSelectedItem,
    RemoveFromQueue,
    ShowActionsOnSelectedItem,
    ShowActionsOnCurrentTrack,
    FocusNextWindow,
    FocusPreviousWindow,
    NextTab,
    PreviousTab,
    RoleFilter,
    /// Spec 0022: a new playlist, from the library.
    CreatePlaylist,
    /// Spec 0022: moves the track under the cursor in an own playlist.
    MovePlaylistItemUp,
    MovePlaylistItemDown,
    /// Spec 0032: adds the tracks of a *New tracks* page to its playlist.
    ConfirmUpdate,
    Queue,
    LibraryPage,
    LikedTrackPage,
    SearchPage,
    MixesPage,
    /// The browse page (spec 0024).
    BrowsePage,
    /// The lyrics page (spec 0021).
    LyricsPage,
    /// The logs page (spec 0027).
    OpenLogs,
    /// Writes the logs page's lines to a file (spec 0027); ours.
    ExportLogs,
    Search,
    PreviousPage,
    ClosePopup,
    /// The Themes popup (spec 0017).
    SwitchTheme,
    /// Opens the Tidal link in the clipboard (spec 0030).
    OpenSpotifyLinkFromClipboard,
    OpenCommandHelp,
    Quit,
}

/// Every command, with its default parameters, in the table's order.
pub const COMMANDS: [UiCommand; 67] = [
    UiCommand::ResumePause,
    UiCommand::NextTrack,
    UiCommand::PreviousTrack,
    UiCommand::SeekForward { duration: None },
    UiCommand::SeekBackward { duration: None },
    UiCommand::SeekStart,
    UiCommand::Shuffle,
    UiCommand::Repeat,
    UiCommand::ToggleAutoplay,
    UiCommand::SwitchDevice,
    UiCommand::VolumeUp,
    UiCommand::VolumeDown,
    UiCommand::VolumeChange { offset: 1 },
    UiCommand::Mute,
    UiCommand::AddToQueuePrompt,
    UiCommand::PlayNextPrompt,
    UiCommand::SelectNextOrScrollDown,
    UiCommand::SelectPreviousOrScrollUp,
    UiCommand::PageSelectNextOrScrollDown,
    UiCommand::PageSelectPreviousOrScrollUp,
    UiCommand::SelectFirstOrScrollToTop,
    UiCommand::SelectLastOrScrollToBottom,
    UiCommand::SelectCurrent,
    UiCommand::SelectDown,
    UiCommand::SelectUp,
    UiCommand::SelectMotion,
    UiCommand::SelectionActions,
    UiCommand::RemoveSelection,
    UiCommand::SortTrackByTitle,
    UiCommand::SortTrackByArtists,
    UiCommand::SortTrackByAlbum,
    UiCommand::SortTrackByDuration,
    UiCommand::SortTrackByAddedDate,
    UiCommand::ReverseTrackOrder,
    UiCommand::SortLibraryAlphabetically,
    UiCommand::SortLibraryByRecent,
    UiCommand::ChooseSelected,
    UiCommand::AddSelectedItemToQueue,
    UiCommand::RemoveSelectedItem,
    UiCommand::RemoveFromQueue,
    UiCommand::ShowActionsOnSelectedItem,
    UiCommand::ShowActionsOnCurrentTrack,
    UiCommand::FocusNextWindow,
    UiCommand::FocusPreviousWindow,
    UiCommand::NextTab,
    UiCommand::PreviousTab,
    UiCommand::RoleFilter,
    UiCommand::CreatePlaylist,
    UiCommand::MovePlaylistItemUp,
    UiCommand::MovePlaylistItemDown,
    UiCommand::ConfirmUpdate,
    UiCommand::Queue,
    UiCommand::LibraryPage,
    UiCommand::LikedTrackPage,
    UiCommand::SearchPage,
    UiCommand::MixesPage,
    UiCommand::BrowsePage,
    UiCommand::LyricsPage,
    UiCommand::OpenLogs,
    UiCommand::ExportLogs,
    UiCommand::OpenSpotifyLinkFromClipboard,
    UiCommand::Search,
    UiCommand::PreviousPage,
    UiCommand::ClosePopup,
    UiCommand::SwitchTheme,
    UiCommand::OpenCommandHelp,
    UiCommand::Quit,
];

impl UiCommand {
    /// The name in `keymap.toml` (spotify-player's where it has one).
    pub fn name(self) -> &'static str {
        match self {
            Self::ResumePause => "ResumePause",
            Self::NextTrack => "NextTrack",
            Self::PreviousTrack => "PreviousTrack",
            Self::SeekForward { .. } => "SeekForward",
            Self::SeekBackward { .. } => "SeekBackward",
            Self::SeekStart => "SeekStart",
            Self::Shuffle => "Shuffle",
            Self::Repeat => "Repeat",
            Self::ToggleAutoplay => "ToggleAutoplay",
            Self::SwitchDevice => "SwitchDevice",
            Self::VolumeUp => "VolumeUp",
            Self::VolumeDown => "VolumeDown",
            Self::VolumeChange { .. } => "VolumeChange",
            Self::Mute => "Mute",
            Self::AddToQueuePrompt => "AddToQueuePrompt",
            Self::PlayNextPrompt => "PlayNextPrompt",
            Self::SelectNextOrScrollDown => "SelectNextOrScrollDown",
            Self::SelectPreviousOrScrollUp => "SelectPreviousOrScrollUp",
            Self::PageSelectNextOrScrollDown => "PageSelectNextOrScrollDown",
            Self::PageSelectPreviousOrScrollUp => "PageSelectPreviousOrScrollUp",
            Self::SelectFirstOrScrollToTop => "SelectFirstOrScrollToTop",
            Self::SelectLastOrScrollToBottom => "SelectLastOrScrollToBottom",
            Self::SelectCurrent => "SelectCurrent",
            Self::SelectDown => "SelectDown",
            Self::SelectUp => "SelectUp",
            Self::SelectMotion => "SelectMotion",
            Self::SelectionActions => "SelectionActions",
            Self::RemoveSelection => "RemoveSelection",
            Self::SortTrackByTitle => "SortTrackByTitle",
            Self::SortTrackByArtists => "SortTrackByArtists",
            Self::SortTrackByAlbum => "SortTrackByAlbum",
            Self::SortTrackByDuration => "SortTrackByDuration",
            Self::SortTrackByAddedDate => "SortTrackByAddedDate",
            Self::ReverseTrackOrder => "ReverseTrackOrder",
            Self::SortLibraryAlphabetically => "SortLibraryAlphabetically",
            Self::SortLibraryByRecent => "SortLibraryByRecent",
            Self::ChooseSelected => "ChooseSelected",
            Self::AddSelectedItemToQueue => "AddSelectedItemToQueue",
            Self::RemoveSelectedItem => "RemoveSelectedItem",
            Self::RemoveFromQueue => "RemoveFromQueue",
            Self::ShowActionsOnSelectedItem => "ShowActionsOnSelectedItem",
            Self::ShowActionsOnCurrentTrack => "ShowActionsOnCurrentTrack",
            Self::FocusNextWindow => "FocusNextWindow",
            Self::FocusPreviousWindow => "FocusPreviousWindow",
            Self::NextTab => "NextTab",
            Self::PreviousTab => "PreviousTab",
            Self::RoleFilter => "RoleFilter",
            Self::CreatePlaylist => "CreatePlaylist",
            Self::MovePlaylistItemUp => "MovePlaylistItemUp",
            Self::MovePlaylistItemDown => "MovePlaylistItemDown",
            Self::ConfirmUpdate => "ConfirmUpdate",
            Self::Queue => "Queue",
            Self::LibraryPage => "LibraryPage",
            Self::LikedTrackPage => "LikedTrackPage",
            Self::SearchPage => "SearchPage",
            Self::MixesPage => "MixesPage",
            Self::BrowsePage => "BrowsePage",
            Self::LyricsPage => "LyricsPage",
            Self::OpenLogs => "OpenLogs",
            Self::ExportLogs => "ExportLogs",
            Self::Search => "Search",
            Self::PreviousPage => "PreviousPage",
            Self::ClosePopup => "ClosePopup",
            Self::SwitchTheme => "SwitchTheme",
            Self::OpenSpotifyLinkFromClipboard => "OpenSpotifyLinkFromClipboard",
            Self::OpenCommandHelp => "OpenCommandHelp",
            Self::Quit => "Quit",
        }
    }

    /// Whether this is one of the list commands (they act in lists and
    /// popups).
    pub fn is_list_move(self) -> bool {
        matches!(
            self,
            Self::SelectNextOrScrollDown
                | Self::SelectPreviousOrScrollUp
                | Self::PageSelectNextOrScrollDown
                | Self::PageSelectPreviousOrScrollUp
                | Self::SelectFirstOrScrollToTop
                | Self::SelectLastOrScrollToBottom
        )
    }

    /// Whether a binding of this command takes a count: digits typed
    /// before the last key of its sequence (spec 0020 "Counts").
    pub fn is_counted(self) -> bool {
        matches!(self, Self::SelectDown | Self::SelectUp)
    }

    /// Whether this is one of the eight sorts (spec 0031).
    pub fn is_sort(self) -> bool {
        matches!(
            self,
            Self::SortTrackByTitle
                | Self::SortTrackByArtists
                | Self::SortTrackByAlbum
                | Self::SortTrackByDuration
                | Self::SortTrackByAddedDate
                | Self::ReverseTrackOrder
                | Self::SortLibraryAlphabetically
                | Self::SortLibraryByRecent
        )
    }

    /// The command named `name` with `params` (the inline table's, `None`
    /// for a plain name); `Ok(None)` when no command has that name.
    fn from_name(
        name: &str,
        params: Option<&BTreeMap<String, i64>>,
    ) -> Result<Option<Self>, String> {
        let Some(command) = COMMANDS.iter().find(|c| c.name() == name).copied() else {
            return Ok(None);
        };
        let empty = BTreeMap::new();
        let given = params.unwrap_or(&empty);
        let allowed: &[&str] = match command {
            Self::VolumeChange { .. } => &["offset"],
            Self::SeekForward { .. } | Self::SeekBackward { .. } => &["duration"],
            _ if params.is_some() => return Err(format!("{name} takes no parameters")),
            _ => &[],
        };
        if let Some(unknown) = given.keys().find(|k| !allowed.contains(&k.as_str())) {
            return Err(format!("unknown parameter \"{unknown}\" of {name}"));
        }
        Ok(Some(match command {
            Self::VolumeChange { .. } => {
                let offset = given
                    .get("offset")
                    .ok_or_else(|| format!("{name} needs an offset"))?;
                match i8::try_from(*offset) {
                    Ok(offset) if offset != 0 && (-25..=25).contains(&offset) => {
                        Self::VolumeChange { offset }
                    }
                    _ => {
                        return Err(format!(
                            "{name} offset must be from -25 to 25 and not 0, got {offset}"
                        ));
                    }
                }
            }
            Self::SeekForward { .. } | Self::SeekBackward { .. } => {
                let duration = match given.get("duration") {
                    None => None,
                    Some(d) => match u16::try_from(*d) {
                        Ok(d) if (1..=600).contains(&d) => Some(d),
                        _ => {
                            return Err(format!(
                                "{name} duration must be from 1 to 600 seconds, got {d}"
                            ));
                        }
                    },
                };
                if matches!(command, Self::SeekForward { .. }) {
                    Self::SeekForward { duration }
                } else {
                    Self::SeekBackward { duration }
                }
            }
            other => other,
        }))
    }
}

/// An entry of the actions popup a key can run directly (`[[actions]]`,
/// spec 0006 "Actions").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActionKind {
    GoToAlbum,
    /// The first artist (the popup lists each).
    GoToArtist,
    /// The radio of the selected track or artist (spec 0011).
    GoToRadio,
    AddToQueue,
    PlayNext,
    AddToLiked,
    DeleteFromLiked,
    AddToPlaylist,
    DeleteFromPlaylist,
    RemoveFromQueue,
    DeletePlaylist,
    /// Copies the item's Tidal link (spec 0030).
    CopyLink,
}

/// Every action, in the spec's order.
pub const ACTIONS: [ActionKind; 12] = [
    ActionKind::GoToAlbum,
    ActionKind::GoToArtist,
    ActionKind::GoToRadio,
    ActionKind::AddToQueue,
    ActionKind::PlayNext,
    ActionKind::AddToLiked,
    ActionKind::DeleteFromLiked,
    ActionKind::AddToPlaylist,
    ActionKind::DeleteFromPlaylist,
    ActionKind::RemoveFromQueue,
    ActionKind::DeletePlaylist,
    ActionKind::CopyLink,
];

impl ActionKind {
    /// The name in `keymap.toml`.
    pub fn name(self) -> &'static str {
        match self {
            Self::GoToAlbum => "GoToAlbum",
            Self::GoToArtist => "GoToArtist",
            Self::GoToRadio => "GoToRadio",
            Self::AddToQueue => "AddToQueue",
            Self::PlayNext => "PlayNext",
            Self::AddToLiked => "AddToLiked",
            Self::DeleteFromLiked => "DeleteFromLiked",
            Self::AddToPlaylist => "AddToPlaylist",
            Self::DeleteFromPlaylist => "DeleteFromPlaylist",
            Self::RemoveFromQueue => "RemoveFromQueue",
            Self::DeletePlaylist => "DeletePlaylist",
            Self::CopyLink => "CopyLink",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        ACTIONS.iter().find(|a| a.name() == name).copied()
    }
}

/// What an `[[actions]]` binding acts on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Deserialize)]
pub enum Target {
    /// The selected row (the queue entry under the cursor on the queue).
    #[default]
    SelectedItem,
    /// The playing track (what `a` opens the popup on).
    PlayingTrack,
}

/// An `[[actions]]` binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ActionBinding {
    pub action: ActionKind,
    pub target: Target,
}

/// What a key sequence is bound to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Binding {
    Command(UiCommand),
    Action(ActionBinding),
}

impl Binding {
    /// The command's or the action's name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Command(command) => command.name(),
            Self::Action(binding) => binding.action.name(),
        }
    }
}

/// What a sequence of collected keys names (spec 0008 "Sequences", spec
/// 0020 "Counts").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lookup {
    /// A binding, with the count typed in it (`None`: no count).
    Bound(Binding, Option<usize>),
    /// The start of a longer binding, or of a count.
    Starts,
    /// Digits of a count followed by a key that does not finish it, or a
    /// count of 0: the sequence is cancelled, and nothing runs.
    Cancel,
    /// Nothing: no binding is or starts with these keys.
    Unbound,
}

/// The value of a digit key (`0`–`9`).
fn digit(key: Key) -> Option<usize> {
    match key {
        Key::Char(c) => c.to_digit(10).map(|d| d as usize),
        _ => None,
    }
}

/// spotify-player commands without a counterpart here: skipped with a
/// notice (spec 0008 decision 3).
pub const UNSUPPORTED_COMMANDS: [&str; 12] = [
    "PlayRandom",
    "RefreshPlayback",
    "RestartIntegratedClient",
    "ShowActionsOnCurrentContext",
    "JumpToHighlightTrackInContext",
    "JumpToCurrentTrackInContext",
    "BrowseUserPlaylists",
    "BrowseUserFollowedArtists",
    "BrowseUserSavedAlbums",
    "CurrentlyPlayingContextPage",
    "TopTrackPage",
    "RecentlyPlayedTrackPage",
];

/// spotify-player actions without a counterpart here: skipped with a
/// notice.
pub const UNSUPPORTED_ACTIONS: [&str; 9] = [
    "GoToShow",
    "AddToLibrary",
    "DeleteFromLibrary",
    "ShowActionsOnAlbum",
    "ShowActionsOnArtist",
    "ShowActionsOnShow",
    "ToggleLiked",
    "Follow",
    "Unfollow",
];

/// `command = "None"`: removes whatever the sequence is bound to.
pub const NONE: &str = "None";

// --- the file's entries ------------------------------------------------------

/// `keymap.toml`, deserialised.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeymapFile {
    #[serde(default)]
    pub keymaps: Vec<KeymapEntry>,
    #[serde(default)]
    pub actions: Vec<ActionEntry>,
}

/// A `[[keymaps]]` entry.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct KeymapEntry {
    pub command: CommandEntry,
    pub key_sequence: String,
}

/// An `[[actions]]` entry.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionEntry {
    pub action: String,
    pub key_sequence: String,
    #[serde(default)]
    pub target: Target,
}

/// A `[[keymaps]]` entry's `command`, as written: a name, or a one-entry
/// table of a name and its parameters (`{ VolumeChange = { offset = 1 } }`).
/// Validated by [`build`], so an unknown name gets its entry's index and a
/// spotify-player name becomes a notice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandEntry {
    pub name: String,
    /// The parameters, when written as a table. A table's values are kept
    /// only for the commands that take parameters; any other name's are
    /// skipped (left empty), whatever they hold.
    pub params: Option<BTreeMap<String, i64>>,
}

impl CommandEntry {
    /// A plain name.
    pub fn name(name: &str) -> Self {
        Self {
            name: name.to_owned(),
            params: None,
        }
    }
}

impl<'de> Deserialize<'de> for CommandEntry {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct CommandVisitor;

        impl<'de> Visitor<'de> for CommandVisitor {
            type Value = CommandEntry;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(
                    "a command name or a one-entry table such as { VolumeChange = { offset = 1 } }",
                )
            }

            fn visit_str<E: de::Error>(self, name: &str) -> Result<CommandEntry, E> {
                Ok(CommandEntry::name(name))
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<CommandEntry, A::Error> {
                let Some(name) = map.next_key::<String>()? else {
                    return Err(de::Error::invalid_length(0, &self));
                };
                let takes_params = COMMANDS
                    .iter()
                    .any(|c| c.name() == name && Self::takes_params(*c));
                let params = if takes_params {
                    map.next_value::<BTreeMap<String, i64>>()?
                } else {
                    map.next_value::<IgnoredAny>()?;
                    BTreeMap::new()
                };
                if map.next_key::<IgnoredAny>()?.is_some() {
                    return Err(de::Error::invalid_length(2, &self));
                }
                Ok(CommandEntry {
                    name,
                    params: Some(params),
                })
            }
        }

        impl CommandVisitor {
            fn takes_params(command: UiCommand) -> bool {
                matches!(
                    command,
                    UiCommand::VolumeChange { .. }
                        | UiCommand::SeekForward { .. }
                        | UiCommand::SeekBackward { .. }
                )
            }
        }

        deserializer.deserialize_any(CommandVisitor)
    }
}

// --- building ----------------------------------------------------------------

/// Which list of the file an entry is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Keymaps,
    Actions,
}

/// An entry of the file: `keymaps[3]` (indices from 0, as written in the
/// messages).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntryRef {
    pub section: Section,
    pub index: usize,
}

impl fmt::Display for EntryRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let section = match self.section {
            Section::Keymaps => "keymaps",
            Section::Actions => "actions",
        };
        write!(f, "{section}[{}]", self.index)
    }
}

/// Why `keymap.toml` is refused (the binary puts `<path>: ` in front).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeymapError {
    #[error("{entry}: {error}")]
    Key { entry: EntryRef, error: KeyError },
    #[error("{entry}: unknown command \"{name}\"")]
    UnknownCommand { entry: EntryRef, name: String },
    #[error("{entry}: unknown action \"{name}\"")]
    UnknownAction { entry: EntryRef, name: String },
    /// A parameter out of range, missing, unknown or given to a command
    /// without parameters.
    #[error("{entry}: {message}")]
    Parameter { entry: EntryRef, message: String },
    /// `prefix` is bound and starts each of `longer` (sequence, binding
    /// name).
    #[error(
        "\"{prefix}\" is bound to {bound_to} and is the start of {}; unbind those with command = \"None\" first",
        longer.iter().map(|(s, b)| format!("\"{s}\" ({b})")).collect::<Vec<_>>().join(", ")
    )]
    PrefixConflict {
        prefix: String,
        bound_to: String,
        longer: Vec<(String, String)>,
    },
    #[error("Quit has no key left")]
    NoQuitKey,
}

/// A sequence the file binds and the default bindings it dropped because
/// one starts the other (spec 0019 AC9), in the defaults' order.
type Replaced = (KeySequence, Vec<(KeySequence, Binding)>);

/// The effective bindings: the defaults with the file's entries merged in,
/// the defaults the file's sequences replaced, and the spotify-player names
/// the file used that this player does not have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keymap {
    bindings: Vec<(KeySequence, Binding)>,
    replaced: Vec<Replaced>,
    unsupported: Vec<String>,
}

impl Default for Keymap {
    /// The defaults of spec 0008 "Commands and their default keys".
    fn default() -> Self {
        Self {
            bindings: defaults(),
            replaced: Vec::new(),
            unsupported: Vec::new(),
        }
    }
}

impl Keymap {
    /// Every binding, the defaults' order first, then the file's additions.
    pub fn bindings(&self) -> &[(KeySequence, Binding)] {
        &self.bindings
    }

    /// The skipped spotify-player commands and actions, in file order,
    /// each once.
    pub fn unsupported(&self) -> &[String] {
        &self.unsupported
    }

    /// The binding of exactly `keys`.
    pub fn get(&self, keys: &[Key]) -> Option<Binding> {
        self.bindings
            .iter()
            .find(|(s, _)| s.0 == keys)
            .map(|(_, b)| *b)
    }

    /// What `keys` name: a binding (with the count a `SelectDown` or
    /// `SelectUp` binding's sequence has in it), the start of one, a
    /// cancelled count, or nothing (spec 0020 "Counts").
    ///
    /// A bound sequence or the start of one wins over a count; a count
    /// goes after the first key of a sequence at least, so a digit typed
    /// alone is never one.
    pub fn lookup(&self, keys: &[Key]) -> Lookup {
        if let Some(binding) = self.get(keys) {
            return Lookup::Bound(binding, None);
        }
        if self.starts(keys) {
            return Lookup::Starts;
        }
        let mut found = Lookup::Unbound;
        for (sequence, binding) in &self.bindings {
            let Binding::Command(command) = binding else {
                continue;
            };
            let Some((last, prefix)) = sequence.0.split_last() else {
                continue;
            };
            if !command.is_counted() || prefix.is_empty() || !keys.starts_with(prefix) {
                continue;
            }
            let rest = &keys[prefix.len()..];
            let digits = rest.iter().take_while(|k| digit(**k).is_some()).count();
            if digits == 0 {
                continue;
            }
            match &rest[digits..] {
                [] => return Lookup::Starts,
                [key] if key == last => {
                    let count = rest[..digits].iter().fold(0usize, |n, k| {
                        n.saturating_mul(10)
                            .saturating_add(digit(*k).unwrap_or_default())
                    });
                    if count == 0 {
                        found = Lookup::Cancel;
                    } else {
                        return Lookup::Bound(*binding, Some(count));
                    }
                }
                _ => found = Lookup::Cancel,
            }
        }
        found
    }

    /// Whether `keys` is the start of a longer binding.
    pub fn starts(&self, keys: &[Key]) -> bool {
        self.bindings
            .iter()
            .any(|(s, _)| s.0.len() > keys.len() && s.0.starts_with(keys))
    }

    /// The sequences bound to `binding`, in order.
    pub fn sequences(&self, binding: Binding) -> Vec<&KeySequence> {
        self.bindings
            .iter()
            .filter(|(_, b)| *b == binding)
            .map(|(s, _)| s)
            .collect()
    }

    /// The message row's lines about the defaults the file replaced (spec
    /// 0019 AC9) and the skipped names (spec 0008 decision 3), joined by
    /// ` · `, if there are any.
    pub fn notice(&self) -> Option<String> {
        let mut parts = Vec::new();
        if !self.replaced.is_empty() {
            let clauses: Vec<String> = self
                .replaced
                .iter()
                .map(|(sequence, dropped)| {
                    let list = dropped
                        .iter()
                        .map(|(s, b)| format!("\"{s}\" ({})", b.name()))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let plural = if dropped.len() == 1 { "" } else { "s" };
                    format!("\"{sequence}\" replaces the default{plural} {list}")
                })
                .collect();
            parts.push(format!("keymap.toml: {}", clauses.join("; ")));
        }
        let names = &self.unsupported;
        match names.len() {
            0 => {}
            1 => parts.push(format!(
                "keymap.toml: 1 spotify-player command not supported here: {}",
                names[0]
            )),
            n => parts.push(format!(
                "keymap.toml: {n} spotify-player commands not supported here: {}",
                names.join(", ")
            )),
        }
        (!parts.is_empty()).then(|| parts.join(" · "))
    }

    /// Binds `sequence`, replacing its binding (in place) if it has one.
    fn bind(&mut self, sequence: KeySequence, binding: Binding) {
        match self.bindings.iter_mut().find(|(s, _)| *s == sequence) {
            Some(slot) => slot.1 = binding,
            None => self.bindings.push((sequence, binding)),
        }
    }

    fn unbind(&mut self, sequence: &KeySequence) {
        self.bindings.retain(|(s, _)| s != sequence);
    }

    fn skip(&mut self, name: &str) {
        if !self.unsupported.iter().any(|n| n == name) {
            self.unsupported.push(name.to_owned());
        }
    }
}

/// The default bindings, in the order of the spec's table.
pub fn defaults() -> Vec<(KeySequence, Binding)> {
    use BaseKey as B;
    use Key::{Char, Ctrl};
    use UiCommand as C;
    let one = |key: Key| KeySequence(vec![key]);
    let g = |c: char| KeySequence(vec![Char('g'), Char(c)]);
    let d = |c: char| KeySequence(vec![Char('d'), Char(c)]);
    let s = |c: char| KeySequence(vec![Char('s'), Char(c)]);
    let sort =
        |keys: &str| KeySequence(std::iter::once('S').chain(keys.chars()).map(Char).collect());
    let table: Vec<(Vec<KeySequence>, UiCommand)> = vec![
        (vec![one(Char(' '))], C::ResumePause),
        (vec![one(Char('n'))], C::NextTrack),
        (vec![one(Char('p'))], C::PreviousTrack),
        (vec![one(Char('>'))], C::SeekForward { duration: None }),
        (vec![one(Char('<'))], C::SeekBackward { duration: None }),
        (vec![one(Char('^'))], C::SeekStart),
        (vec![one(Ctrl('s'))], C::Shuffle),
        (vec![one(Ctrl('r'))], C::Repeat),
        (vec![one(Char('A'))], C::ToggleAutoplay),
        (vec![one(Char('D'))], C::SwitchDevice),
        (vec![one(Char('+'))], C::VolumeUp),
        (vec![one(Char('-'))], C::VolumeDown),
        (vec![one(Char('_'))], C::Mute),
        (vec![one(Char('o'))], C::AddToQueuePrompt),
        (vec![one(Char('O'))], C::PlayNextPrompt),
        (
            vec![one(Char('j')), one(Key::Down), one(Ctrl('n'))],
            C::SelectNextOrScrollDown,
        ),
        (
            vec![one(Char('k')), one(Key::Up), one(Ctrl('p'))],
            C::SelectPreviousOrScrollUp,
        ),
        (
            vec![one(Ctrl('f')), one(Key::PageDown)],
            C::PageSelectNextOrScrollDown,
        ),
        (
            vec![one(Ctrl('b')), one(Key::PageUp)],
            C::PageSelectPreviousOrScrollUp,
        ),
        (vec![g('g')], C::SelectFirstOrScrollToTop),
        (
            vec![one(Char('G')), one(B::End.key())],
            C::SelectLastOrScrollToBottom,
        ),
        // Spec 0020: the selection keys after `s` (`d s` is beside `d d`).
        (vec![s('c')], C::SelectCurrent),
        (vec![s('j')], C::SelectDown),
        (vec![s('k')], C::SelectUp),
        (vec![s('m')], C::SelectMotion),
        (vec![s('a')], C::SelectionActions),
        (vec![one(Key::Enter)], C::ChooseSelected),
        (
            vec![one(Char('Z')), one(Ctrl('z'))],
            C::AddSelectedItemToQueue,
        ),
        (vec![d('d')], C::RemoveSelectedItem),
        (vec![d('s')], C::RemoveSelection),
        // Spec 0031: the sorts after `S` (spotify-player's second keys).
        (vec![sort("t")], C::SortTrackByTitle),
        (vec![sort("a")], C::SortTrackByArtists),
        (vec![sort("A")], C::SortTrackByAlbum),
        (vec![sort("d")], C::SortTrackByDuration),
        (vec![sort("D")], C::SortTrackByAddedDate),
        (vec![sort("r")], C::ReverseTrackOrder),
        (vec![sort("la")], C::SortLibraryAlphabetically),
        (vec![sort("lr")], C::SortLibraryByRecent),
        (vec![g('a'), one(Ctrl(' '))], C::ShowActionsOnSelectedItem),
        (vec![one(Char('a'))], C::ShowActionsOnCurrentTrack),
        (vec![one(Key::Tab)], C::FocusNextWindow),
        (vec![one(Key::BackTab)], C::FocusPreviousWindow),
        (vec![one(Char(']'))], C::NextTab),
        (vec![one(Char('['))], C::PreviousTab),
        (vec![one(Char('f'))], C::RoleFilter),
        (vec![one(Char('N'))], C::CreatePlaylist),
        (vec![one(Ctrl('k'))], C::MovePlaylistItemUp),
        (vec![one(Ctrl('j'))], C::MovePlaylistItemDown),
        (vec![one(Char('u'))], C::ConfirmUpdate),
        (vec![one(Char('z'))], C::Queue),
        (vec![g('l')], C::LibraryPage),
        (vec![g('y')], C::LikedTrackPage),
        (vec![g('s')], C::SearchPage),
        (vec![g('m')], C::MixesPage),
        (vec![g('b')], C::BrowsePage),
        (vec![one(Char('l')), g('L')], C::LyricsPage),
        (vec![g('o')], C::OpenLogs),
        (vec![one(Char('e'))], C::ExportLogs),
        // Spec 0030: spotify-player's `O` is `PlayNextPrompt` here.
        (vec![g('p')], C::OpenSpotifyLinkFromClipboard),
        (vec![one(Char('/'))], C::Search),
        (vec![one(Key::Backspace), one(Ctrl('q'))], C::PreviousPage),
        (vec![one(Key::Esc)], C::ClosePopup),
        (vec![one(Char('T'))], C::SwitchTheme),
        (vec![one(Char('?')), one(Ctrl('h'))], C::OpenCommandHelp),
        (vec![one(Char('q')), one(Ctrl('c'))], C::Quit),
    ];
    // The default `[[actions]]` bindings (spec 0011): `r`, the radio of
    // the selected track or artist.
    let actions = [(
        vec![one(Char('r'))],
        ActionBinding {
            action: ActionKind::GoToRadio,
            target: Target::SelectedItem,
        },
    )];
    table
        .into_iter()
        .flat_map(|(sequences, command)| {
            sequences
                .into_iter()
                .map(move |s| (s, Binding::Command(command)))
        })
        .chain(actions.into_iter().flat_map(|(sequences, action)| {
            sequences
                .into_iter()
                .map(move |s| (s, Binding::Action(action)))
        }))
        .collect()
}

/// The keymap: the defaults with `file`'s entries merged in (spec 0008
/// "`keymap.toml`"): an entry replaces the binding of its sequence only,
/// `None` removes it, later entries beat earlier ones (`[[keymaps]]`, then
/// `[[actions]]`); spotify-player names without a counterpart are skipped
/// and listed in [`Keymap::unsupported`]. A sequence the file binds beats
/// the defaults it conflicts with (either starts the other), which are
/// dropped (spec 0019 AC9); two sequences of the file in conflict are an
/// error.
pub fn build(file: &KeymapFile) -> Result<Keymap, KeymapError> {
    let mut keymap = Keymap::default();
    let mut from_file: Vec<KeySequence> = Vec::new();
    for (index, entry) in file.keymaps.iter().enumerate() {
        let at = EntryRef {
            section: Section::Keymaps,
            index,
        };
        let sequence = KeySequence::parse(&entry.key_sequence)
            .map_err(|error| KeymapError::Key { entry: at, error })?;
        let name = entry.command.name.as_str();
        if name == NONE {
            keymap.unbind(&sequence);
            continue;
        }
        if UNSUPPORTED_COMMANDS.contains(&name) {
            keymap.skip(name);
            continue;
        }
        let command = UiCommand::from_name(name, entry.command.params.as_ref())
            .map_err(|message| KeymapError::Parameter { entry: at, message })?
            .ok_or_else(|| KeymapError::UnknownCommand {
                entry: at,
                name: name.to_owned(),
            })?;
        from_file.push(sequence.clone());
        keymap.bind(sequence, Binding::Command(command));
    }
    for (index, entry) in file.actions.iter().enumerate() {
        let at = EntryRef {
            section: Section::Actions,
            index,
        };
        let sequence = KeySequence::parse(&entry.key_sequence)
            .map_err(|error| KeymapError::Key { entry: at, error })?;
        let name = entry.action.as_str();
        if UNSUPPORTED_ACTIONS.contains(&name) {
            keymap.skip(name);
            continue;
        }
        let action = ActionKind::from_name(name).ok_or_else(|| KeymapError::UnknownAction {
            entry: at,
            name: name.to_owned(),
        })?;
        from_file.push(sequence.clone());
        keymap.bind(
            sequence,
            Binding::Action(ActionBinding {
                action,
                target: entry.target,
            }),
        );
    }
    drop_conflicting_defaults(&mut keymap, &from_file);
    check_prefixes(&keymap)?;
    if keymap
        .sequences(Binding::Command(UiCommand::Quit))
        .is_empty()
    {
        return Err(KeymapError::NoQuitKey);
    }
    Ok(keymap)
}

/// Drops the default bindings that conflict with a sequence the file binds
/// (either starts the other), and records them in `keymap.replaced`, one
/// entry per file sequence in file order.
fn drop_conflicting_defaults(keymap: &mut Keymap, from_file: &[KeySequence]) {
    for sequence in from_file {
        if !keymap.bindings.iter().any(|(s, _)| s == sequence) {
            continue;
        }
        let conflicts = |other: &KeySequence| {
            other.0.starts_with(&sequence.0) || sequence.0.starts_with(&other.0)
        };
        let dropped: Vec<(KeySequence, Binding)> = keymap
            .bindings
            .iter()
            .filter(|(s, _)| !from_file.contains(s) && conflicts(s))
            .cloned()
            .collect();
        if dropped.is_empty() {
            continue;
        }
        keymap
            .bindings
            .retain(|(s, _)| !dropped.iter().any(|(d, _)| d == s));
        if !keymap.replaced.iter().any(|(s, _)| s == sequence) {
            keymap.replaced.push((sequence.clone(), dropped));
        }
    }
}

/// A bound sequence that starts a longer bound one could never be finished
/// (spec 0008 decision 4): the first such, with every sequence it starts.
fn check_prefixes(keymap: &Keymap) -> Result<(), KeymapError> {
    for (prefix, binding) in &keymap.bindings {
        let longer: Vec<(String, String)> = keymap
            .bindings
            .iter()
            .filter(|(s, _)| s.0.len() > prefix.0.len() && s.0.starts_with(&prefix.0))
            .map(|(s, b)| (s.to_string(), b.name().to_owned()))
            .collect();
        if !longer.is_empty() {
            return Err(KeymapError::PrefixConflict {
                prefix: prefix.to_string(),
                bound_to: binding.name().to_owned(),
                longer,
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
