//! The popups over a page (spec 0006 "Actions popup", "Role filter"): the
//! actions list, *Add to playlist…*, the new-playlist name prompt, a `y/n`
//! question and the role filter; the devices (spec 0014) and the themes
//! (spec 0017). Pure data and the actions per item.

use crate::item::{Item, Link};
use crate::library::{AlbumSummary, FavoriteKind, MixSummary, PlaylistSummary};
use crate::protocol::{DeviceEntry, InsertAt};
use crate::track::{ArtistRef, EntryId, Track};
use crate::tracking::Tracking;

use super::page::{PageKind, Rows, Window};
use super::select::{Held, Origin};
use super::tracking::{self, NewTracksAdd, TrackedPicker, TrackedPlaylist, UpdatePicker};

/// The first row of *Add to playlist…*.
pub const NEW_PLAYLIST: &str = "New playlist…";
/// The name prompt's label.
pub const PLAYLIST_NAME: &str = "Playlist name: ";
/// The description prompt of a new playlist (spec 0022).
pub const NEW_DESCRIPTION: &str = "Description (optional): ";
/// The description prompt of *Edit description…* (spec 0022).
pub const DESCRIPTION: &str = "Description: ";

/// The tracks an *Add to playlist…* adds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrackSource {
    /// Known tracks (a track row, a queue entry, the playing track).
    Tracks(Vec<Track>),
    /// An album's tracks, fetched whole first.
    Album(u64),
    /// The favorite tracks (the pinned *Collected Tracks* row, spec 0028),
    /// fetched whole first.
    Collected,
    /// *Track in playlist…* (spec 0032): the picker is for tracking this
    /// artist in the playlist chosen, and no track is added.
    Tracking(ArtistRef),
}

impl TrackSource {
    /// The picker's title (spec 0032: `Track <artist> in`).
    pub fn picker_title(&self) -> String {
        match self {
            Self::Tracking(artist) => format!("Track {} in", artist.name),
            _ => "Add to playlist".to_owned(),
        }
    }
}

/// What [`Popup::EditPlaylist`] edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaylistField {
    Title,
    Description,
}

/// One row of the actions popup, with what it acts on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuAction {
    /// *Open* (an album, playlist or artist row).
    Open(PageKind),
    /// *Go to album*.
    GoToAlbum(u64),
    /// *Go to artist: <name>*.
    GoToArtist(ArtistRef),
    /// *Go to radio* (spec 0011): the page to open.
    GoToRadio(PageKind),
    /// *Add to queue*: `Open { [item], Some(End) }`.
    AddToQueue(Item),
    /// *Play next*: `Open { [item], Some(Next) }`.
    PlayNext(Item),
    /// *Add to queue* (`End`) or *Play next* (`Next`) on the pinned
    /// *Collected Tracks* row (spec 0028): every favorite track, fetched
    /// whole first.
    QueueCollected(InsertAt),
    /// *Add to Collected Tracks* (a track) or *Add to collection* (the
    /// ID as [`crate::library::LibraryRequest`] takes it).
    AddFavorite(FavoriteKind, String),
    /// *Remove from Collected Tracks* or *Remove from collection*.
    RemoveFavorite(FavoriteKind, String),
    /// *Add to playlist…*: opens [`Popup::AddToPlaylist`].
    AddToPlaylist(TrackSource),
    /// *Remove from this playlist*: the row's position and the ETag the
    /// list was loaded with.
    RemoveFromPlaylist {
        uuid: String,
        title: String,
        index: u32,
        etag: Option<String>,
    },
    /// *Remove from queue*.
    RemoveFromQueue(EntryId),
    /// *Delete playlist*: asks first.
    DeletePlaylist { uuid: String, title: String },
    /// *Rename…*: opens [`Popup::EditPlaylist`].
    RenamePlaylist { uuid: String, title: String },
    /// *Edit description…*: opens [`Popup::EditPlaylist`].
    EditDescription {
        uuid: String,
        title: String,
        description: String,
    },
    /// *Make public* (`public`) or *Make private*.
    SetPublic {
        uuid: String,
        title: String,
        public: bool,
    },
    /// *Copy link* (spec 0030): the row's Tidal link.
    CopyLink(Link),
    /// *Track artists…* (spec 0032): an own playlist that is not tracking.
    TrackArtists(TrackedPlaylist),
    /// *Update contents…* (specs 0032, 0034): opens the Update popup.
    UpdateContents(TrackedPlaylist),
    /// *Update contents from the start…* (spec 0034): the same popup, every
    /// chosen artist read from `never` for this update only.
    UpdateFromStart(TrackedPlaylist),
    /// *Edit tracked artists…* (spec 0032).
    EditTracked(TrackedPlaylist),
    /// *Stop tracking* (spec 0032): asks first.
    StopTracking(TrackedPlaylist),
    /// *Track in playlist…* (spec 0032): opens the playlist picker.
    TrackInPlaylist(ArtistRef),
}

impl MenuAction {
    /// The row's text.
    pub fn label(&self) -> String {
        match self {
            Self::Open(_) => "Open".into(),
            Self::GoToAlbum(_) => "Go to album".into(),
            Self::GoToArtist(artist) => format!("Go to artist: {}", artist.name),
            Self::GoToRadio(_) => "Go to radio".into(),
            Self::AddToQueue(_) => "Add to queue".into(),
            Self::PlayNext(_) => "Play next".into(),
            Self::QueueCollected(InsertAt::Next) => "Play next".into(),
            Self::QueueCollected(_) => "Add to queue".into(),
            Self::AddFavorite(kind, _) => format!("Add to {}", collection(*kind)),
            Self::RemoveFavorite(kind, _) => format!("Remove from {}", collection(*kind)),
            Self::AddToPlaylist(_) => "Add to playlist…".into(),
            Self::RemoveFromPlaylist { .. } => "Remove from this playlist".into(),
            Self::RemoveFromQueue(_) => "Remove from queue".into(),
            Self::DeletePlaylist { .. } => "Delete playlist".into(),
            Self::RenamePlaylist { .. } => "Rename…".into(),
            Self::EditDescription { .. } => "Edit description…".into(),
            Self::SetPublic { public: true, .. } => "Make public".into(),
            Self::SetPublic { public: false, .. } => "Make private".into(),
            Self::CopyLink(_) => "Copy link".into(),
            Self::TrackArtists(_) => "Track artists…".into(),
            Self::UpdateContents(_) => "Update contents…".into(),
            Self::UpdateFromStart(_) => "Update contents from the start…".into(),
            Self::EditTracked(_) => "Edit tracked artists…".into(),
            Self::StopTracking(_) => "Stop tracking".into(),
            Self::TrackInPlaylist(_) => "Track in playlist…".into(),
        }
    }
}

/// Where a favorite of `kind` is kept, in the TUI's words (spec 0028):
/// Tidal calls it the collection; a track's is *Collected Tracks*.
pub fn collection(kind: FavoriteKind) -> &'static str {
    match kind {
        FavoriteKind::Track => "Collected Tracks",
        _ => "collection",
    }
}

/// What a `y` answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Confirmed {
    /// Add `tracks` to the playlist although some are in it already.
    AddToPlaylist {
        uuid: String,
        title: String,
        tracks: Vec<Track>,
    },
    DeletePlaylist {
        uuid: String,
        title: String,
    },
    /// Remove what the question named (spec 0019).
    Remove(Removal),
    /// Remove a window's or the queue's selection (spec 0020 "Removing
    /// the selection").
    RemoveSelection(SelectionRemoval),
    /// Stop tracking (spec 0032): writes `user_text` alone as the
    /// description.
    StopTracking {
        uuid: String,
        title: String,
        user_text: String,
    },
    /// Add all the rows of a *New tracks* page (spec 0032); `a` of the
    /// `a/s/n` question (spec 0034), whose `s` skips them.
    AddNew(NewTracksAdd),
    /// The same, although a track is in a loaded copy of the playlist.
    AddNewAgain(NewTracksAdd),
}

/// What `d s` asks about (spec 0020): one [`Removal`] per list the rows
/// leave (two in the library's Playlists: the own ones deleted first, the
/// followed ones removed from favorites), each item with the row it was,
/// and the window or queue whose selection it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionRemoval {
    pub origin: Origin,
    pub parts: Vec<SelectionPart>,
}

/// One list of a [`SelectionRemoval`]: the removal, and per item the
/// selected row it is (`held[i]` is `removal.items[i]`'s).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectionPart {
    pub removal: Removal,
    pub held: Vec<Held>,
}

/// The question `d s` asks (spec 0020): 0019's text for one list
/// ([`question`]), `Delete N playlists and remove M from your collection? (y/n)`
/// for own and followed playlists together.
pub fn selection_question(removal: &SelectionRemoval) -> String {
    match removal.parts.as_slice() {
        [one] => question(&one.removal),
        parts => {
            let count = |from: fn(&RemoveFrom) -> bool| -> usize {
                parts
                    .iter()
                    .filter(|p| from(&p.removal.from))
                    .map(|p| p.removal.items.len())
                    .sum()
            };
            let deleted = count(|f| *f == RemoveFrom::OwnPlaylists);
            let removed = count(|f| matches!(f, RemoveFrom::Favorites(_)));
            let plural = if deleted == 1 { "" } else { "s" };
            format!(
                "Delete {deleted} playlist{plural} and remove {removed} from your collection? (y/n)"
            )
        }
    }
}

/// One line of the target list under a removal question (spec 0020): a
/// heading (`Delete:`, `Remove from favorites:`) or a target's title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetLine {
    pub text: String,
    pub heading: bool,
}

/// The target list a question shows under its first line, in the list's
/// order (spec 0020): every title of a [`Confirmed::RemoveSelection`],
/// under a heading per list when there are two; nothing for the other
/// questions.
pub fn target_lines(on_yes: &Confirmed) -> Vec<TargetLine> {
    let Confirmed::RemoveSelection(removal) = on_yes else {
        return Vec::new();
    };
    let headed = removal.parts.len() > 1;
    let mut lines = Vec::new();
    for part in &removal.parts {
        if headed {
            let heading = match part.removal.from {
                RemoveFrom::OwnPlaylists => "Delete:".to_owned(),
                RemoveFrom::Favorites(FavoriteKind::Track) => {
                    "Remove from Collected Tracks:".to_owned()
                }
                _ => "Remove from your collection:".to_owned(),
            };
            lines.push(TargetLine {
                text: heading,
                heading: true,
            });
        }
        lines.extend(part.removal.items.iter().map(|item| TargetLine {
            text: item.title.clone(),
            heading: false,
        }));
    }
    lines
}

/// What a removal question asks about (spec 0019): the items hold what
/// to remove, not a cursor, so the answer is the same however the list
/// moved meanwhile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removal {
    pub from: RemoveFrom,
    pub items: Vec<Removed>,
}

/// Where a [`Removal`] removes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoveFrom {
    /// The favorites of one kind.
    Favorites(FavoriteKind),
    /// An own playlist, with the ETag its page had when the question was
    /// asked.
    Playlist {
        uuid: String,
        title: String,
        etag: Option<String>,
    },
    /// The play queue.
    Queue,
    /// The user's own playlists, deleted (spec 0020: `d s` in the
    /// library's Playlists).
    OwnPlaylists,
}

/// One item of a [`Removal`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removed {
    /// The row's title, as the list shows it.
    pub title: String,
    pub target: RemovedTarget,
}

/// What identifies a [`Removed`] item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemovedTarget {
    /// A favorite's ID, as [`crate::library::LibraryRequest`] takes it.
    Favorite(String),
    /// A playlist track's position.
    Position(u32),
    /// A queue entry.
    Entry(EntryId),
    /// A playlist's UUID (one deleted).
    Playlist(String),
}

/// The question a [`Removal`] asks (spec 0019 "Several items").
pub fn question(removal: &Removal) -> String {
    let (title, count) = match removal.items.as_slice() {
        [one] => (Some(one.title.as_str()), 1),
        items => (None, items.len()),
    };
    // `Remove <title>` for one item, `Remove N <things>` for several.
    let what = |things: &str| match title {
        Some(title) => title.to_owned(),
        None => format!("{count} {things}"),
    };
    match &removal.from {
        RemoveFrom::Favorites(kind) => {
            let things = match kind {
                FavoriteKind::Track => "tracks",
                FavoriteKind::Album => "albums",
                FavoriteKind::Artist => "artists",
                FavoriteKind::Playlist => "playlists",
            };
            let from = match kind {
                FavoriteKind::Track => "Collected Tracks",
                _ => "your collection",
            };
            format!("Remove {} from {from}? (y/n)", what(things))
        }
        RemoveFrom::Playlist {
            title: playlist, ..
        } => {
            format!("Remove {} from {playlist}? (y/n)", what("tracks"))
        }
        RemoveFrom::Queue => format!("Remove {} from the queue? (y/n)", what("tracks")),
        RemoveFrom::OwnPlaylists => format!("Delete {}? (y/n)", what("playlists")),
    }
}

/// The open popup; while one is open no other key acts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Popup {
    /// The actions on one item.
    Actions {
        /// The item's title or name.
        title: String,
        actions: Vec<MenuAction>,
        cursor: usize,
    },
    /// *Add to playlist…*: row 0 is [`NEW_PLAYLIST`], then
    /// [`Popup::own_playlists`].
    AddToPlaylist {
        tracks: TrackSource,
        /// The user's playlists, fetched when the popup opens (boxed: a
        /// window is large, and most popups carry none).
        playlists: Box<Window>,
        cursor: usize,
    },
    /// The one-row prompts of a new playlist: [`PLAYLIST_NAME`], then
    /// [`NEW_DESCRIPTION`] once `description` is `Some` (spec 0022).
    /// `tracks`: added after, for *New playlist…*.
    NewPlaylist {
        tracks: Option<TrackSource>,
        name: String,
        description: Option<String>,
    },
    /// The one-row prompt of *Rename…* and *Edit description…*, holding
    /// `text`, which began as `original` (spec 0022).
    EditPlaylist {
        uuid: String,
        title: String,
        field: PlaylistField,
        original: String,
        text: String,
        /// The state block of a tracking playlist's description, kept
        /// after the text saved (spec 0032).
        block: Option<Tracking>,
    },
    /// A `y/n` question; `scroll` is the first line of its target list
    /// shown ([`target_lines`], spec 0020).
    Confirm {
        question: String,
        on_yes: Confirmed,
        scroll: usize,
    },
    /// The *All tracks* role filter: check boxes per
    /// [`super::page::ROLE_CATEGORIES`].
    Roles { checked: [bool; 4], cursor: usize },
    /// The output devices (spec 0014): the player's list, and the cursor
    /// over [`device_rows`].
    Devices { list: DeviceList, cursor: usize },
    /// The themes (spec 0017): the cursor over [`super::State::themes`],
    /// and the theme in use when it opened (`●`), which `Esc` goes back to.
    Themes { cursor: usize, active: usize },
    /// The actions on the selection (spec 0020): titled `N selected`,
    /// on the selection at `origin`.
    SelectionActions {
        title: String,
        actions: Vec<SelectionAction>,
        cursor: usize,
        origin: Origin,
    },
    /// The tracked artists of a playlist, as a checklist (spec 0032).
    TrackedArtists(Box<TrackedPicker>),
    /// The artists *Update contents…* reads, as a checklist (spec 0034).
    Update(Box<UpdatePicker>),
}

/// One row of [`Popup::SelectionActions`] (spec 0020 "The selection
/// actions popup"), with what it acts on, in the list's order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionAction {
    /// *Play* (`p`): `Open { items, at: None }`.
    Play(Vec<Item>),
    /// *Play next* (`N`): `Open { items, at: Some(Next) }`.
    PlayNext(Vec<Item>),
    /// *Add to queue* (`a`): `Open { items, at: Some(End) }`.
    AddToQueue(Vec<Item>),
    /// *Add to playlist…*: the picker for these tracks.
    AddToPlaylist(Vec<Track>),
    /// *Add to Collected Tracks* (every selected row a track) or *Add to
    /// collection*: the rows not known to be favorites, by kind and ID.
    AddFavorites {
        tracks_only: bool,
        rows: Vec<(FavoriteKind, Held, String)>,
    },
    /// *Remove from Collected Tracks* (every selected row a track) or
    /// *Remove from collection*, as `d s`.
    RemoveFavorites { tracks_only: bool },
    /// *Remove from this playlist*, as `d s`.
    RemoveFromPlaylist,
    /// *Remove from queue*, as `d s`.
    RemoveFromQueue,
}

impl SelectionAction {
    /// The row's text.
    pub fn label(&self) -> &'static str {
        match self {
            Self::Play(_) => "Play",
            Self::PlayNext(_) => "Play next",
            Self::AddToQueue(_) => "Add to queue",
            Self::AddToPlaylist(_) => "Add to playlist…",
            Self::AddFavorites {
                tracks_only: true, ..
            } => "Add to Collected Tracks",
            Self::AddFavorites { .. } => "Add to collection",
            Self::RemoveFavorites { tracks_only: true } => "Remove from Collected Tracks",
            Self::RemoveFavorites { .. } => "Remove from collection",
            Self::RemoveFromPlaylist => "Remove from this playlist",
            Self::RemoveFromQueue => "Remove from queue",
        }
    }

    /// The popup's own key for it (`p`, `N`, `a`), if it has one.
    pub fn key(&self) -> Option<char> {
        match self {
            Self::Play(_) => Some('p'),
            Self::PlayNext(_) => Some('N'),
            Self::AddToQueue(_) => Some('a'),
            _ => None,
        }
    }
}

/// The device list of [`Popup::Devices`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeviceList {
    /// Asked with this request ID (`Loading devices…`).
    Loading { id: u64 },
    /// The player's answer.
    Loaded(Vec<DeviceEntry>),
    /// Why there is no list (`Cannot list devices: <reason>`).
    Failed(String),
}

/// The text shown while the list is asked for.
pub const LOADING_DEVICES: &str = "Loading devices…";
/// The description of a selected device the list does not have.
pub const DEVICE_NOT_FOUND: &str = "not found";

impl DeviceList {
    /// What the popup shows instead of rows: `Loading devices…`, or
    /// `Cannot list devices: <reason>`; `None` once loaded.
    pub fn status(&self) -> Option<String> {
        match self {
            Self::Loading { .. } => Some(LOADING_DEVICES.to_owned()),
            Self::Loaded(_) => None,
            Self::Failed(reason) => Some(format!("Cannot list devices: {reason}")),
        }
    }
}

/// One row of [`Popup::Devices`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceRow {
    pub name: String,
    pub description: String,
    /// The player's selected device (`●`).
    pub selected: bool,
}

/// The rows of the devices popup for `list` (spec 0014 "Listing
/// devices"): the selected device first as [`DEVICE_NOT_FOUND`] when the
/// list does not have it, then the list in its order; none until loaded.
pub fn device_rows(list: &DeviceList, selected: Option<&str>) -> Vec<DeviceRow> {
    let DeviceList::Loaded(devices) = list else {
        return Vec::new();
    };
    let missing = selected.filter(|s| !devices.iter().any(|d| d.name == *s));
    missing
        .map(|name| DeviceRow {
            name: name.to_owned(),
            description: DEVICE_NOT_FOUND.to_owned(),
            selected: true,
        })
        .into_iter()
        .chain(devices.iter().map(|d| DeviceRow {
            name: d.name.clone(),
            description: d.description.clone(),
            selected: Some(d.name.as_str()) == selected,
        }))
        .collect()
}

impl Popup {
    /// The own playlists *Add to playlist…* lists, in Tidal's order.
    pub fn own_playlists(&self) -> Vec<&PlaylistSummary> {
        match self {
            Self::AddToPlaylist { playlists, .. } => own(playlists),
            _ => Vec::new(),
        }
    }
}

/// The own playlists among a playlists window's rows.
pub(super) fn own(playlists: &Window) -> Vec<&PlaylistSummary> {
    match &playlists.rows {
        Rows::Playlists(rows) => rows.iter().filter(|p| p.own).collect(),
        _ => Vec::new(),
    }
}

/// The actions on a track of a browse page (spec 0006 "Actions popup"):
/// `own_playlist` is the playlist page's own playlist with the row's
/// position and the page's ETag.
pub fn track_actions(
    track: &Track,
    own_playlist: Option<(&PlaylistSummary, u32, Option<&str>)>,
) -> Vec<MenuAction> {
    let item = Item::Track(track.id);
    let mut actions = go_to(track);
    actions.extend([
        MenuAction::AddToQueue(item.clone()),
        MenuAction::PlayNext(item),
    ]);
    actions.extend(favorites(FavoriteKind::Track, track.id.to_string()));
    actions.push(MenuAction::AddToPlaylist(TrackSource::Tracks(vec![
        track.clone(),
    ])));
    if let Some((playlist, index, etag)) = own_playlist {
        actions.push(MenuAction::RemoveFromPlaylist {
            uuid: playlist.uuid.clone(),
            title: playlist.title.clone(),
            index,
            etag: etag.map(Into::into),
        });
    }
    actions.push(copy_link(Item::Track(track.id)));
    actions
}

/// The actions on a queue entry, or on the playing track (`playing`: no
/// *Play next*).
pub fn entry_actions(track: &Track, entry: EntryId, playing: bool) -> Vec<MenuAction> {
    let mut actions = go_to(track);
    if !playing {
        actions.push(MenuAction::PlayNext(Item::Track(track.id)));
    }
    actions.push(MenuAction::RemoveFromQueue(entry));
    actions.extend(favorites(FavoriteKind::Track, track.id.to_string()));
    actions.push(MenuAction::AddToPlaylist(TrackSource::Tracks(vec![
        track.clone(),
    ])));
    actions.push(copy_link(Item::Track(track.id)));
    actions
}

/// The actions on an album row.
pub fn album_actions(album: &AlbumSummary) -> Vec<MenuAction> {
    let item = Item::Album(album.id);
    let mut actions = vec![MenuAction::Open(PageKind::Album(album.id))];
    actions.extend(album.artists.iter().cloned().map(MenuAction::GoToArtist));
    actions.extend([
        MenuAction::AddToQueue(item.clone()),
        MenuAction::PlayNext(item),
    ]);
    actions.extend(favorites(FavoriteKind::Album, album.id.to_string()));
    actions.push(MenuAction::AddToPlaylist(TrackSource::Album(album.id)));
    actions.push(copy_link(Item::Album(album.id)));
    actions
}

/// The actions on the pinned *Collected Tracks* row (spec 0028): the list
/// actions of a playlist, none of its favorite or edit ones.
pub fn collected_actions() -> Vec<MenuAction> {
    vec![
        MenuAction::Open(PageKind::FavoriteTracks),
        MenuAction::QueueCollected(InsertAt::End),
        MenuAction::QueueCollected(InsertAt::Next),
        MenuAction::AddToPlaylist(TrackSource::Collected),
    ]
}

/// The actions on a playlist row.
pub fn playlist_actions(playlist: &PlaylistSummary) -> Vec<MenuAction> {
    let item = Item::Playlist(playlist.uuid.clone());
    let mut actions = vec![
        MenuAction::Open(PageKind::Playlist(playlist.uuid.clone())),
        MenuAction::AddToQueue(item.clone()),
        MenuAction::PlayNext(item),
    ];
    if playlist.own {
        let (uuid, title) = (playlist.uuid.clone(), playlist.title.clone());
        actions.push(MenuAction::RenamePlaylist {
            uuid: uuid.clone(),
            title: title.clone(),
        });
        actions.push(MenuAction::EditDescription {
            uuid: uuid.clone(),
            title: title.clone(),
            description: playlist.description.clone().unwrap_or_default(),
        });
        actions.push(MenuAction::SetPublic {
            uuid,
            title,
            public: !playlist.public,
        });
        actions.extend(tracking::playlist_actions(playlist));
        actions.push(MenuAction::DeletePlaylist {
            uuid: playlist.uuid.clone(),
            title: playlist.title.clone(),
        });
    } else {
        actions.extend(favorites(FavoriteKind::Playlist, playlist.uuid.clone()));
    }
    actions.push(copy_link(Item::Playlist(playlist.uuid.clone())));
    actions
}

/// The actions on an artist row.
pub fn artist_actions(artist: &ArtistRef) -> Vec<MenuAction> {
    let mut actions = vec![
        MenuAction::Open(PageKind::Artist(artist.id)),
        MenuAction::GoToRadio(PageKind::ArtistRadio(artist.id)),
    ];
    actions.extend(tracking::artist_actions(artist));
    actions.extend(favorites(FavoriteKind::Artist, artist.id.to_string()));
    actions.push(MenuAction::CopyLink(Link::Artist(artist.id)));
    actions
}

/// The actions on a mix row (spec 0011): a mix is not an item and is not
/// favorited, so *Open* and *Copy link* (spec 0030).
pub fn mix_actions(mix: &MixSummary) -> Vec<MenuAction> {
    vec![
        MenuAction::Open(PageKind::Mix(mix.id.clone())),
        MenuAction::CopyLink(Link::Mix(mix.id.clone())),
    ]
}

/// *Copy link* of an item (spec 0030), the last entry of its actions.
fn copy_link(item: Item) -> MenuAction {
    MenuAction::CopyLink(Link::Item(item))
}

/// *Go to album* (when the track has one), *Go to artist* per artist and
/// *Go to radio* (spec 0011).
fn go_to(track: &Track) -> Vec<MenuAction> {
    track
        .album
        .as_ref()
        .map(|album| MenuAction::GoToAlbum(album.id))
        .into_iter()
        .chain(track.artists.iter().cloned().map(MenuAction::GoToArtist))
        .chain([MenuAction::GoToRadio(PageKind::TrackRadio(track.id.0))])
        .collect()
}

/// Both favorite actions: whether the item is a favorite is not known
/// (spec 0006 "Favorite or not": `favorites/ids` is not verified).
fn favorites(kind: FavoriteKind, id: String) -> [MenuAction; 2] {
    [
        MenuAction::AddFavorite(kind, id.clone()),
        MenuAction::RemoveFavorite(kind, id),
    ]
}

#[cfg(test)]
mod tests;
