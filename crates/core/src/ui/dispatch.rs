//! Keys to commands (spec 0008 "Key sequences and where keys act"): the
//! fixed keys of text inputs and questions first, then the keymap, with
//! spotify-player's sequence rule; a command acts only where it does (the
//! "Acts in" column), popups keep "only its own keys act".

use std::time::Duration;

use crate::item::parse_item;
use crate::library::BrowseRef;
use crate::protocol::{Command, InsertAt};

use super::keymap::{Binding, Lookup, UiCommand};
use super::popup::{Removal, RemoveFrom, Removed, RemovedTarget};
use super::{
    Effect, Key, PageKind, Prompt, State, browse, clipboard, filter, help, logs, lyrics, search,
    select, sort, theme, tracking,
};

/// A key press: what it does, wherever the UI is.
pub(super) fn key(state: &mut State, key: Key) -> Vec<Effect> {
    if state.help.is_some() {
        return help::key(state, key);
    }
    if let Some(effects) = fixed_key(state, key) {
        set_pending(state, Vec::new());
        return effects;
    }
    match resolve_counted(state, key) {
        Some((Binding::Command(command), Some(count))) => counted(state, command, count),
        Some((binding, _)) => run_binding(state, binding),
        None => Vec::new(),
    }
}

/// The keys the keymap never sees (spec 0008 decision 6): text inputs take
/// every key (a window's filter while typing too, spec 0012), a question
/// its `y`/`n`, the role filter its `Space`. `None`: the key goes to the
/// keymap.
fn fixed_key(state: &mut State, key: Key) -> Option<Vec<Effect>> {
    if state.popup.is_some() {
        return browse::popup_fixed_key(state, key);
    }
    if let Some(at) = state.prompt.as_ref().map(|p| p.at) {
        return Some(prompt_key(state, at, key));
    }
    if state.whole_list.is_none() && search::input_focused(state) {
        return Some(search::input_key(state, key));
    }
    if state.whole_list.is_none() && filter::typing(state) {
        return Some(filter::key(state, key));
    }
    None
}

/// Sets the collected keys (and the flag 0004 reads).
pub(super) fn set_pending(state: &mut State, pending: Vec<Key>) {
    state.pending_g = !pending.is_empty();
    state.pending = pending;
}

/// Adds `key` to the collected keys: the binding they now name, if any.
/// Keys that start no binding restart with `key` alone; there is no
/// timeout (spotify-player's rule).
pub(super) fn resolve(state: &mut State, key: Key) -> Option<Binding> {
    resolve_counted(state, key).map(|(binding, _)| binding)
}

/// [`resolve`], with the count typed in the sequence (spec 0020
/// "Counts"): digits after the start of a `SelectDown`/`SelectUp`
/// binding are collected; a key that does not finish it, or a count of 0,
/// cancels the sequence, and nothing runs.
fn resolve_counted(state: &mut State, key: Key) -> Option<(Binding, Option<usize>)> {
    let mut keys = std::mem::take(&mut state.pending);
    keys.push(key);
    let keymap = &state.keymap;
    let mut found = keymap.lookup(&keys);
    if found == Lookup::Unbound {
        keys = vec![key];
        found = keymap.lookup(&keys);
    }
    let (pending, binding) = match found {
        Lookup::Bound(binding, count) => (Vec::new(), Some((binding, count))),
        Lookup::Starts => (keys, None),
        Lookup::Cancel | Lookup::Unbound => (Vec::new(), None),
    };
    set_pending(state, pending);
    binding
}

/// A command with a count (`s 5 j`): it acts on a page only, as the
/// selection keys do.
fn counted(state: &mut State, command: UiCommand, count: usize) -> Vec<Effect> {
    if state.popup.is_some() || state.prompt.is_some() || state.whole_list.is_some() {
        return run_command(state, command);
    }
    select::command(state, command, count)
}

/// Runs a binding where the UI is.
fn run_binding(state: &mut State, binding: Binding) -> Vec<Effect> {
    match binding {
        Binding::Command(command) => run_command(state, command),
        // An action acts on a page, never over a popup, a prompt or a load.
        Binding::Action(action)
            if state.popup.is_none() && state.prompt.is_none() && state.whole_list.is_none() =>
        {
            browse::run_action(state, action)
        }
        Binding::Action(_) => Vec::new(),
    }
}

/// Runs `command` where the UI is: in the open popup, prompt or whole-list
/// load if there is one, else on the page; nothing where it does not act.
pub(crate) fn run_command(state: &mut State, command: UiCommand) -> Vec<Effect> {
    // The help opens over a page or a popup; a prompt and a load keep
    // their keys.
    if command == UiCommand::OpenCommandHelp && state.prompt.is_none() && state.whole_list.is_none()
    {
        return help::open(state);
    }
    if state.popup.is_some() {
        return browse::popup_command(state, command);
    }
    if state.prompt.is_some() {
        if command == UiCommand::ClosePopup {
            state.prompt = None;
        }
        return Vec::new();
    }
    if state.whole_list.is_some() {
        return browse::whole_list_command(state, command);
    }
    page_command(state, command)
}

/// Where a list command moves a cursor at `i` of `len` rows (`len` > 0);
/// any other command leaves it.
pub(super) fn step(command: UiCommand, i: usize, len: usize, height: usize) -> usize {
    let last = len.saturating_sub(1);
    match command {
        UiCommand::SelectNextOrScrollDown => (i + 1).min(last),
        UiCommand::SelectPreviousOrScrollUp => i.saturating_sub(1),
        UiCommand::PageSelectNextOrScrollDown => (i + height).min(last),
        UiCommand::PageSelectPreviousOrScrollUp => i.saturating_sub(height),
        UiCommand::SelectFirstOrScrollToTop => 0,
        UiCommand::SelectLastOrScrollToBottom => last,
        _ => i,
    }
}

/// A command on the page shown (no popup, prompt or load).
fn page_command(state: &mut State, command: UiCommand) -> Vec<Effect> {
    use UiCommand as C;
    let volume = i8::try_from(state.steps.volume).unwrap_or(i8::MAX);
    let seek = |duration: Option<u16>| match duration {
        Some(secs) => i64::from(secs) * 1000,
        None => i64::try_from(state.steps.seek.as_millis()).unwrap_or(i64::MAX),
    };
    // Pages, focus and popups; volume and modes (they apply to the next
    // load too); the lists; playback (it needs a queue).
    let send = match command {
        C::Quit => return vec![Effect::Quit],
        // `Esc` on a page clears the focused window's kept filter (spec
        // 0012), or else its selection (spec 0020).
        C::ClosePopup => {
            if state.page().kind == PageKind::Lyrics {
                return lyrics::follow(state);
            }
            if state.page().kind == PageKind::Logs {
                return logs::escape(state);
            }
            if !filter::kept(state) {
                select::clear_focused(state);
            }
            return filter::clear(state);
        }
        C::OpenCommandHelp => return Vec::new(),
        C::SwitchDevice => return browse::open_devices(state),
        C::SwitchTheme => return theme::open(state),
        C::OpenSpotifyLinkFromClipboard => return clipboard::open(state),
        C::Queue => return browse::open(state, PageKind::Queue),
        C::LibraryPage => return browse::open(state, PageKind::Library),
        C::LikedTrackPage => return browse::open(state, PageKind::FavoriteTracks),
        C::SearchPage => return search::open(state),
        C::MixesPage => return browse::open(state, PageKind::Mixes),
        C::BrowsePage => return browse::open(state, PageKind::Browse(BrowseRef::Root)),
        C::LyricsPage => return browse::open(state, PageKind::Lyrics),
        C::OpenLogs => return logs::open(state),
        C::ExportLogs => return logs::export(state),
        C::Search => return filter::start(state),
        C::PreviousPage => return browse::back(state),
        C::ShowActionsOnSelectedItem => return browse::actions_on_selected(state),
        C::ShowActionsOnCurrentTrack => return browse::actions_on_playing(state),
        C::SelectCurrent
        | C::SelectDown
        | C::SelectUp
        | C::SelectMotion
        | C::SelectionActions
        | C::RemoveSelection => return select::command(state, command, 1),
        C::FocusNextWindow | C::FocusPreviousWindow => {
            let forward = command == C::FocusNextWindow;
            if state.page().search.is_some() {
                return search::cycle(state, forward);
            }
            return browse::cycle_focus(state, forward);
        }
        C::NextTab => return browse::cycle_tab(state, true),
        C::PreviousTab => return browse::cycle_tab(state, false),
        C::AddToQueuePrompt | C::PlayNextPrompt => {
            state.prompt = Some(Prompt {
                at: if command == C::AddToQueuePrompt {
                    InsertAt::End
                } else {
                    InsertAt::Next
                },
                text: String::new(),
            });
            return Vec::new();
        }
        C::CreatePlaylist => {
            browse::create_playlist(state);
            return Vec::new();
        }
        C::SortTrackByTitle
        | C::SortTrackByArtists
        | C::SortTrackByAlbum
        | C::SortTrackByDuration
        | C::SortTrackByAddedDate
        | C::ReverseTrackOrder
        | C::SortLibraryAlphabetically
        | C::SortLibraryByRecent => return sort::command(state, command),
        C::ConfirmUpdate => return tracking::confirm(state),
        C::MovePlaylistItemUp => return browse::move_item(state, false),
        C::MovePlaylistItemDown => return browse::move_item(state, true),
        C::Shuffle => Command::ToggleShuffle,
        C::Repeat => Command::CycleRepeat,
        C::ToggleAutoplay => Command::ToggleAutoplay,
        C::VolumeUp => Command::ChangeVolume(volume),
        C::VolumeDown => Command::ChangeVolume(-volume),
        C::VolumeChange { offset } => Command::ChangeVolume(offset),
        C::Mute => Command::ToggleMute,
        C::ChooseSelected
        | C::AddSelectedItemToQueue
        | C::RemoveFromQueue
        | C::RemoveSelectedItem
        | C::RoleFilter
        | C::SelectNextOrScrollDown
        | C::SelectPreviousOrScrollUp
        | C::PageSelectNextOrScrollDown
        | C::PageSelectPreviousOrScrollUp
        | C::SelectFirstOrScrollToTop
        | C::SelectLastOrScrollToBottom => {
            return if state.page().kind == PageKind::Lyrics {
                lyrics::command(state, command)
            } else if state.page().kind == PageKind::Logs {
                logs::command(state, command)
            } else if state.page().kind == PageKind::Queue {
                queue_command(state, command)
            } else if command == C::ChooseSelected && state.page().search.is_some() {
                search::enter(state)
            } else {
                browse::list_command(state, command)
            };
        }
        C::ResumePause
        | C::NextTrack
        | C::PreviousTrack
        | C::SeekForward { .. }
        | C::SeekBackward { .. }
        | C::SeekStart => {
            if state.queue().is_empty() {
                return Vec::new();
            }
            match command {
                C::ResumePause => Command::TogglePause,
                C::NextTrack => Command::Next,
                C::PreviousTrack => Command::Previous,
                C::SeekForward { duration } => Command::SeekBy(seek(duration)),
                C::SeekBackward { duration } => Command::SeekBy(-seek(duration)),
                _ => Command::SeekTo(Duration::ZERO),
            }
        }
    };
    vec![Effect::Send(send)]
}

/// A list command on the queue page: the cursor (by entry ID, over the
/// entries its filter shows), `Enter` plays the entry, `d d` asks to remove
/// it (spec 0019).
fn queue_command(state: &mut State, command: UiCommand) -> Vec<Effect> {
    let height = state.list_height;
    let selected = filter::queue_selected(state);
    let send = match command {
        UiCommand::ChooseSelected => selected.map(Command::PlayEntry),
        // On the queue both are `d d`'s question (spec 0019 AC3).
        UiCommand::RemoveFromQueue | UiCommand::RemoveSelectedItem => {
            let entry = selected.and_then(|id| state.queue().iter().find(|e| e.id == id));
            let removal = entry.map(|entry| Removal {
                from: RemoveFrom::Queue,
                items: vec![Removed {
                    title: entry.track.title.clone(),
                    target: RemovedTarget::Entry(entry.id),
                }],
            });
            return removal.map_or_else(Vec::new, |removal| browse::ask_removal(state, removal));
        }
        _ if command.is_list_move() => {
            filter::move_queue_cursor(state, |i, len| step(command, i, len, height));
            None
        }
        // `Z` and `f` act on browse pages only.
        _ => None,
    };
    match send {
        Some(send) if !state.queue().is_empty() => vec![Effect::Send(send)],
        _ => Vec::new(),
    }
}

/// A key while the prompt is open: it edits the prompt, nothing else.
fn prompt_key(state: &mut State, at: InsertAt, key: Key) -> Vec<Effect> {
    let Some(prompt) = state.prompt.as_mut() else {
        return Vec::new();
    };
    match key {
        Key::Char(c) => prompt.text.push(c),
        Key::Backspace => {
            prompt.text.pop();
        }
        Key::Esc => state.prompt = None,
        Key::Enter => {
            let text = std::mem::take(&mut prompt.text);
            state.prompt = None;
            if text.trim().is_empty() {
                return Vec::new();
            }
            return match parse_item(&text) {
                Ok(item) => vec![Effect::Send(Command::Open {
                    items: vec![item],
                    at: Some(at),
                })],
                Err(e) => {
                    state.message = Some(e.to_string());
                    Vec::new()
                }
            };
        }
        _ => {}
    }
    Vec::new()
}
