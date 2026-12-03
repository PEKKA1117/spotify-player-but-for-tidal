//! Sorting a window (spec 0031): the order a window shows its rows in,
//! like the filter (spec 0012) is a choice of rows. The six track sorts
//! act on the focused track window, the two library sorts on the library
//! page's three windows at once; a list that is not complete is loaded
//! whole first (spec 0006's whole-list load). A sort changes nothing on
//! Tidal, in the queue or in another client.

use super::keymap::UiCommand;
use super::page::Rows;
use super::{Effect, State};

/// What `S D` says where the list has no added dates.
pub const NO_ADDED_DATES: &str = "This list has no added dates";
/// What `C-k`/`C-j` say in a sorted window (spec 0022).
pub const CLEAR_SORT_TO_MOVE: &str = "Clear the sort to move tracks";

/// What a window is sorted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SortKey {
    /// The title, then the version.
    Title,
    /// The artist names as shown (`A, B`), then the title.
    Artists,
    /// The album title.
    Album,
    /// The duration, tracks without one last.
    Duration,
    /// The date the track was added to the list, newest first.
    AddedDate,
    /// The library's windows by title or name (albums then by artists).
    Name,
}

/// A window's order other than Tidal's: a key (`None`: Tidal's order),
/// ascending or reversed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Sort {
    pub key: Option<SortKey>,
    pub reversed: bool,
}

/// The order (indices into `rows`) in which rows sorted by `key` show,
/// `added` holding each row's added date.
pub fn order(
    rows: &Rows,
    added: &[Option<i64>],
    key: Option<SortKey>,
    reversed: bool,
) -> Vec<usize> {
    let _ = (added, key, reversed);
    (0..rows.len()).collect()
}

/// A sort command on the page shown.
pub(super) fn command(state: &mut State, command: UiCommand) -> Vec<Effect> {
    let _ = (state, command);
    Vec::new()
}

#[cfg(test)]
mod tests;
