//! Pages, their windows and rows (spec 0006 "Pages", "Lists load as you
//! scroll", "Lists and the cursor"): pure data and the text a renderer
//! shows for it (titles, empty-list messages). No key handling here.

use std::time::Duration;

use crate::item::Item;
use crate::library::{
    AlbumSummary, BrowseMore, BrowseRef, BrowseSection, Candidate, CreditedTrack, ListItems,
    ListPage, ListRef, MixSummary, MixedRow, PageData, PageLink, PageRequest, PlaylistSummary,
    RadioSeed, RoleCategory, TopHit,
};
use crate::track::{ArtistRef, EntryId, Track};
use crate::tracking::Date;

use super::filter::{self, Filter};
use super::logs::LogsView;
use super::lyrics::LyricsView;
use super::search::{Search, SearchFocus};
use super::select::Selection;
use super::sort::{self, Sort};

/// The history keeps at most this many pages above the queue (the queue at
/// the bottom is never dropped).
pub const MAX_HISTORY: usize = 50;
/// `Enter` on a track refuses a list longer than this (spec 0006 "The
/// whole list is needed").
pub const MAX_WHOLE_LIST: u32 = 40_000;
/// The default page size of every list request (spec 0006 "Page size").
pub const DEFAULT_PAGE_SIZE: u32 = 100;
/// The role categories of the *All tracks* filter, in the popup's order.
pub const ROLE_CATEGORIES: [RoleCategory; 4] = [
    RoleCategory::Performer,
    RoleCategory::Songwriter,
    RoleCategory::Producer,
    RoleCategory::Engineer,
];

/// Which page: the queue or one of the library's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageKind {
    Queue,
    Library,
    FavoriteTracks,
    Album(u64),
    Playlist(String),
    Artist(u64),
    /// The search page (spec 0007) and the query it last sent; empty
    /// until the first search.
    Search(String),
    /// The user's mixes (spec 0011).
    Mixes,
    /// One mix, by Tidal's mix ID.
    Mix(String),
    /// A track's radio, by track ID.
    TrackRadio(u64),
    /// An artist's radio, by artist ID.
    ArtistRadio(u64),
    /// The lyrics of the player's current track (spec 0021); the track
    /// the page shows is in [`Page::lyrics`], so the kind alone names the
    /// page.
    Lyrics,
    /// The logs page (spec 0027): the player's log lines; they live in
    /// [`State::logs`](super::State::logs).
    Logs,
    /// A browse page (spec 0024): its sections are the tabs of one pane.
    Browse(BrowseRef),
    /// The new tracks an update of the artist-tracking playlist with this
    /// UUID found (spec 0032): no request, its rows come with the answer.
    NewTracks(String),
}

impl PageKind {
    /// The request that fetches this page; `None` for the queue (it comes
    /// with the player's snapshots).
    pub fn request(&self) -> Option<PageRequest> {
        Some(match self {
            Self::Queue => return None,
            // The track is the page's own (`Page::request`).
            Self::Lyrics | Self::Logs | Self::NewTracks(_) => return None,
            Self::Library => PageRequest::Library,
            Self::FavoriteTracks => PageRequest::FavoriteTracks,
            Self::Album(id) => PageRequest::Album(*id),
            Self::Playlist(uuid) => PageRequest::Playlist(uuid.clone()),
            Self::Artist(id) => PageRequest::Artist(*id),
            Self::Search(query) if query.is_empty() => return None,
            Self::Search(query) => PageRequest::Search(query.clone()),
            Self::Mixes => PageRequest::Mixes,
            Self::Mix(id) => PageRequest::Mix(id.clone()),
            Self::TrackRadio(id) => PageRequest::TrackRadio(*id),
            Self::ArtistRadio(id) => PageRequest::ArtistRadio(*id),
            Self::Browse(target) => PageRequest::Browse(target.clone()),
        })
    }
}

/// A fetch's state: of a whole page (`Page::load`) or of a window's next
/// list page (`Window::load`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Load {
    #[default]
    Idle,
    /// Waiting for the reply with this request ID.
    Loading { id: u64 },
    /// The fetch failed: the message to show.
    Failed(String),
}

/// What a page's header holds, once fetched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Header {
    Album(AlbumSummary),
    Playlist {
        playlist: PlaylistSummary,
        /// Sent back with a removal (spec 0006 "Playlist edits and the
        /// ETag").
        etag: Option<String>,
    },
    Artist(ArtistRef),
    Mix(MixSummary),
    Radio(RadioSeed),
    /// A browse page's own title (spec 0024).
    Browse(String),
    /// A *New tracks* page (spec 0032): the playlist's title, the range's
    /// first day and the day the candidates were fetched, which a confirm
    /// writes as the baseline.
    NewTracks {
        title: String,
        /// `None` when a range has no lower bound.
        since: Option<Date>,
        fetched: Date,
        /// The IDs of the artists the update read, which a confirm moves to
        /// `fetched` (spec 0034).
        read: Vec<u64>,
    },
}

/// Which list a window shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowKind {
    /// The library's own and favorite playlists.
    Playlists,
    /// The library's favorite albums.
    Albums,
    /// The library's favorite artists.
    Artists,
    FavoriteTracks,
    AlbumTracks,
    PlaylistTracks,
    TopTracks,
    /// The artist's albums, then EPs and singles.
    ArtistAlbums,
    AppearsOn,
    /// The artist's credits (*All tracks*).
    AllTracks,
    /// The search page's result lists (spec 0007).
    SearchTracks,
    SearchAlbums,
    SearchArtists,
    SearchPlaylists,
    /// The mixes page's list (spec 0011).
    Mixes,
    /// A mix page's tracks.
    MixTracks,
    /// A track radio page's tracks.
    RadioTracks,
    /// An artist radio page's tracks.
    ArtistRadioTracks,
    /// One section of a browse page (spec 0024); the window's own name is
    /// the section's title ([`Window::heading`]).
    BrowseSection,
    /// The tracks of a *New tracks* page (spec 0032).
    NewTracks,
}

impl WindowKind {
    /// The window's name in its title.
    pub fn name(self) -> &'static str {
        match self {
            Self::Playlists | Self::SearchPlaylists => "Playlists",
            Self::Albums | Self::ArtistAlbums | Self::SearchAlbums => "Albums",
            Self::Artists | Self::SearchArtists => "Artists",
            Self::FavoriteTracks => COLLECTED_TRACKS,
            Self::AlbumTracks
            | Self::PlaylistTracks
            | Self::SearchTracks
            | Self::MixTracks
            | Self::RadioTracks
            | Self::ArtistRadioTracks
            | Self::NewTracks => "Tracks",
            Self::Mixes => "Mixes",
            Self::TopTracks => "Top tracks",
            Self::AppearsOn => "Appears on",
            Self::AllTracks => "All tracks",
            Self::BrowseSection => "Section",
        }
    }

    /// What an empty window says (spec 0006 "Pages").
    pub fn empty_message(self) -> &'static str {
        match self {
            Self::Playlists => "No playlists yet",
            Self::Albums => "No albums in your collection yet",
            Self::Artists => "No artists in your collection yet",
            Self::FavoriteTracks => "No collected tracks yet",
            Self::AlbumTracks => "This album has no tracks",
            Self::PlaylistTracks => "This playlist has no tracks",
            Self::TopTracks => "No top tracks",
            Self::ArtistAlbums | Self::AppearsOn => "No albums",
            Self::AllTracks => "No credits",
            Self::SearchTracks => "No tracks found",
            Self::SearchAlbums => "No albums found",
            Self::SearchArtists => "No artists found",
            Self::SearchPlaylists => "No playlists found",
            Self::Mixes => "No mixes yet",
            Self::MixTracks => "This mix has no tracks",
            Self::RadioTracks => "No radio for this track",
            Self::ArtistRadioTracks => "No radio for this artist",
            Self::BrowseSection => "Nothing to show here",
            Self::NewTracks => "No new tracks",
        }
    }
}

/// A window's loaded rows, in the order Tidal returned them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Rows {
    Tracks(Vec<Track>),
    Albums(Vec<AlbumSummary>),
    Playlists(Vec<PlaylistSummary>),
    Artists(Vec<ArtistRef>),
    Credits(Vec<CreditedTrack>),
    Mixes(Vec<MixSummary>),
    /// A browse section of links (spec 0024).
    Links(Vec<PageLink>),
    /// A browse section of several kinds (spec 0024).
    Mixed(Vec<MixedRow>),
    /// The tracks an artist-tracking update offers, each with its
    /// release's date (spec 0032).
    Candidates(Vec<Candidate>),
}

impl Rows {
    /// The number of loaded rows.
    pub fn len(&self) -> usize {
        match self {
            Self::Tracks(v) => v.len(),
            Self::Albums(v) => v.len(),
            Self::Playlists(v) => v.len(),
            Self::Artists(v) => v.len(),
            Self::Credits(v) => v.len(),
            Self::Mixes(v) => v.len(),
            Self::Links(v) => v.len(),
            Self::Mixed(v) => v.len(),
            Self::Candidates(v) => v.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Row `index`.
    pub fn get(&self, index: usize) -> Option<Row<'_>> {
        Some(match self {
            Self::Tracks(v) => Row::Track(v.get(index)?),
            Self::Albums(v) => Row::Album(v.get(index)?),
            Self::Playlists(v) => match v.get(index)? {
                p if p.uuid == COLLECTED_UUID => Row::Collected(p.tracks),
                p => Row::Playlist(p),
            },
            Self::Artists(v) => Row::Artist(v.get(index)?),
            Self::Credits(v) => Row::Credit(v.get(index)?),
            Self::Mixes(v) => Row::Mix(v.get(index)?),
            Self::Links(v) => Row::Link(v.get(index)?),
            Self::Mixed(v) => match v.get(index)? {
                MixedRow::Track(t) => Row::Track(t),
                MixedRow::Album(a) => Row::Album(a),
                MixedRow::Playlist(p) => Row::Playlist(p),
                MixedRow::Artist(a) => Row::Artist(a),
                MixedRow::Mix(m) => Row::Mix(m),
            },
            Self::Candidates(v) => Row::Track(&v.get(index)?.track),
        })
    }

    /// The release date of row `index` of a *New tracks* window (spec
    /// 0032); `None` for any other row.
    pub fn released(&self, index: usize) -> Option<Date> {
        match self {
            Self::Candidates(v) => Some(v.get(index)?.released),
            _ => None,
        }
    }

    /// No rows, of the kind `items` holds.
    fn empty_like(items: &ListItems) -> Self {
        match items {
            ListItems::Tracks(_) => Self::Tracks(Vec::new()),
            ListItems::Albums(_) => Self::Albums(Vec::new()),
            ListItems::Playlists(_) => Self::Playlists(Vec::new()),
            ListItems::Artists(_) => Self::Artists(Vec::new()),
            ListItems::Credits(_) => Self::Credits(Vec::new()),
            ListItems::Mixes(_) => Self::Mixes(Vec::new()),
            ListItems::Links(_) => Self::Links(Vec::new()),
            ListItems::Mixed(_) => Self::Mixed(Vec::new()),
        }
    }

    /// Whether the rows are of several kinds (a mixed browse section).
    pub fn is_mixed(&self) -> bool {
        matches!(self, Self::Mixed(_))
    }

    /// The kind of row `index` of a mixed section, as the section shows
    /// it (`Album`, `Artist`, `Mix`, `Playlist`, `Track`); `None` for
    /// other rows.
    pub fn kind_label(&self, index: usize) -> Option<&'static str> {
        match self {
            Self::Mixed(v) => Some(match v.get(index)? {
                MixedRow::Track(_) => "Track",
                MixedRow::Album(_) => "Album",
                MixedRow::Playlist(_) => "Playlist",
                MixedRow::Artist(_) => "Artist",
                MixedRow::Mix(_) => "Mix",
            }),
            _ => None,
        }
    }

    /// An empty list of the same row type.
    fn emptied(&self) -> Self {
        match self {
            Self::Tracks(_) => Self::Tracks(Vec::new()),
            Self::Albums(_) => Self::Albums(Vec::new()),
            Self::Playlists(_) => Self::Playlists(Vec::new()),
            Self::Artists(_) => Self::Artists(Vec::new()),
            Self::Credits(_) => Self::Credits(Vec::new()),
            Self::Mixes(_) => Self::Mixes(Vec::new()),
            Self::Links(_) => Self::Links(Vec::new()),
            Self::Mixed(_) => Self::Mixed(Vec::new()),
            Self::Candidates(_) => Self::Candidates(Vec::new()),
        }
    }
}

/// The name of the favorite tracks (spec 0028): the pinned row's and the
/// page's.
pub const COLLECTED_TRACKS: &str = "Collected Tracks";

/// The UUID of the pinned row's stand-in in the library's Playlists rows
/// (spec 0028): not a UUID, so no playlist has it.
const COLLECTED_UUID: &str = "collected-tracks";

/// One row, borrowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row<'a> {
    Track(&'a Track),
    Credit(&'a CreditedTrack),
    Album(&'a AlbumSummary),
    Playlist(&'a PlaylistSummary),
    Artist(&'a ArtistRef),
    Mix(&'a MixSummary),
    /// A row that opens a browse page (spec 0024).
    Link(&'a PageLink),
    /// The pinned *Collected Tracks* row of the library's Playlists (spec
    /// 0028) with Tidal's number of favorite tracks.
    Collected(Option<u32>),
}

impl<'a> Row<'a> {
    /// The row a search's top hit acts as (spec 0007 decision 6).
    pub fn top_hit(hit: &'a TopHit) -> Self {
        match hit {
            TopHit::Track(t) => Self::Track(t),
            TopHit::Album(a) => Self::Album(a),
            TopHit::Artist(a) => Self::Artist(a),
            TopHit::Playlist(p) => Self::Playlist(p),
        }
    }

    /// The track of a track or credit row.
    pub fn track(self) -> Option<&'a Track> {
        match self {
            Self::Track(t) => Some(t),
            Self::Credit(c) => Some(&c.track),
            _ => None,
        }
    }

    /// What `Z` and the popup's queue actions send for this row; `None`
    /// for an artist and a mix (spec 0011 decision 5: a mix is not an
    /// item).
    pub fn item(self) -> Option<Item> {
        match self {
            Self::Track(t) => Some(Item::Track(t.id)),
            Self::Credit(c) => Some(Item::Track(c.track.id)),
            Self::Album(a) => Some(Item::Album(a.id)),
            Self::Playlist(p) => Some(Item::Playlist(p.uuid.clone())),
            Self::Artist(_) | Self::Mix(_) | Self::Link(_) | Self::Collected(_) => None,
        }
    }

    /// The page `Enter` opens on this row; `None` for a track.
    pub fn page(self) -> Option<PageKind> {
        match self {
            Self::Track(_) | Self::Credit(_) => None,
            Self::Album(a) => Some(PageKind::Album(a.id)),
            Self::Playlist(p) => Some(PageKind::Playlist(p.uuid.clone())),
            Self::Artist(a) => Some(PageKind::Artist(a.id)),
            Self::Mix(m) => Some(PageKind::Mix(m.id.clone())),
            Self::Link(l) => Some(PageKind::Browse(l.target.clone())),
            Self::Collected(_) => Some(PageKind::FavoriteTracks),
        }
    }

    /// The ID that makes a row "already loaded" (spec 0006: track ID,
    /// album ID, artist ID or playlist UUID).
    pub fn key(self) -> RowKey {
        match self {
            Self::Track(t) => RowKey::Id(t.id.0),
            Self::Credit(c) => RowKey::Id(c.track.id.0),
            Self::Album(a) => RowKey::Id(a.id),
            Self::Artist(a) => RowKey::Id(a.id),
            Self::Playlist(p) => RowKey::Uuid(p.uuid.clone()),
            Self::Mix(m) => RowKey::Uuid(m.id.clone()),
            Self::Link(l) => RowKey::Uuid(format!("{:?}", l.target)),
            Self::Collected(_) => RowKey::Uuid(COLLECTED_UUID.to_owned()),
        }
    }
}

/// What a row is, whatever its place: its track, album or artist ID, its
/// playlist or mix UUID.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum RowKey {
    Id(u64),
    Uuid(String),
}

/// Whether a browse section still waits for its whole list (spec 0024
/// "Lists"): the v2 feed's sections hold a preview and a `viewAll` path.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ViewAll {
    /// No `viewAll`, or it was answered (or failed): never asked again.
    #[default]
    Done,
    /// The preview is all there is yet: asked when the tab is first shown.
    Waiting,
}

/// One focusable list of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    pub kind: WindowKind,
    /// The window's own name, where its kind has none (a browse section's
    /// title); `None`: the kind's.
    pub heading: Option<String>,
    /// A browse section's `viewAll` (spec 0024).
    pub view_all: ViewAll,
    /// The list `More` asks for.
    pub list: ListRef,
    /// The loaded rows.
    pub rows: Rows,
    /// Each loaded row's position in Tidal's list, dropped videos counted
    /// ([`ListPage::position`]): a playlist removal is addressed by it.
    pub positions: Vec<u32>,
    /// Tidal's total, known from the first page; `None` before it.
    pub total: Option<u32>,
    /// Rows the player left out (*All tracks*: Atmos-only copies and
    /// alternate versions), summed over the loaded pages.
    pub hidden: u32,
    /// The `offset` of the next `More`: advanced by the page size asked,
    /// not by the rows received.
    pub next_offset: u32,
    /// The cursor, by position among the visible rows.
    pub cursor: usize,
    /// The next list page's fetch.
    pub load: Load,
    /// The role filter (*All tracks* only), checked per
    /// [`ROLE_CATEGORIES`]; all checked by default.
    pub roles: [bool; 4],
    /// Whether the list arrived whole (spec 0011: mixes, a mix's and a
    /// radio's tracks): it is never asked for more.
    pub whole: bool,
    /// The text filter (spec 0012); set through [`Window::set_filter`]
    /// so the rows shown follow.
    pub filter: Filter,
    /// The rows shown while the text filter is active (indices into
    /// `rows`, both filters applied), matched once per filter edit or
    /// page arrival rather than per drawn row; `None` without one.
    shown: Option<Vec<usize>>,
    /// The rows selected (spec 0020), by index into `rows`; lost when the
    /// list is reloaded.
    pub selection: Selection<usize>,
    /// The rows of a failed selection write still to be selected again,
    /// each once a row of its identity loads (spec 0020 "Failed rows and
    /// reloads"); kept through a reload.
    pub reselect: Vec<RowKey>,
    /// Each loaded row's added date ([`ListPage::added`], spec 0031),
    /// `None` where it has none; one per loaded row.
    pub added: Vec<Option<i64>>,
    /// The order the rows show in (spec 0031); `None`: Tidal's. Set
    /// through [`Window::set_sort`] so the rows shown follow.
    pub sort: Option<Sort>,
    /// Every loaded row (indices into `rows`) in the sort's order, sorted
    /// once per sort change or page arrival; `None` without a sort. The
    /// rows shown (`shown`) are taken from it.
    order: Option<Vec<usize>>,
    /// The row the cursor was on when a sorted window was reloaded: the
    /// cursor goes back to it when it loads again (spec 0031 "Edge
    /// cases").
    keep: Option<RowKey>,
}

impl Window {
    /// An empty window of `kind` over `list`.
    pub fn new(kind: WindowKind, list: ListRef) -> Self {
        let rows = match kind {
            WindowKind::Playlists | WindowKind::SearchPlaylists => Rows::Playlists(Vec::new()),
            WindowKind::Albums
            | WindowKind::ArtistAlbums
            | WindowKind::AppearsOn
            | WindowKind::SearchAlbums => Rows::Albums(Vec::new()),
            WindowKind::Artists | WindowKind::SearchArtists => Rows::Artists(Vec::new()),
            WindowKind::AllTracks => Rows::Credits(Vec::new()),
            WindowKind::FavoriteTracks
            | WindowKind::AlbumTracks
            | WindowKind::PlaylistTracks
            | WindowKind::TopTracks
            | WindowKind::SearchTracks
            | WindowKind::MixTracks
            | WindowKind::RadioTracks
            | WindowKind::ArtistRadioTracks => Rows::Tracks(Vec::new()),
            WindowKind::Mixes => Rows::Mixes(Vec::new()),
            WindowKind::BrowseSection => Rows::Mixes(Vec::new()),
            WindowKind::NewTracks => Rows::Candidates(Vec::new()),
        };
        Self {
            kind,
            heading: None,
            view_all: ViewAll::Done,
            list,
            rows,
            positions: Vec::new(),
            added: Vec::new(),
            total: None,
            hidden: 0,
            next_offset: 0,
            cursor: 0,
            load: Load::Idle,
            roles: [true; 4],
            whole: false,
            filter: Filter::default(),
            shown: None,
            selection: Selection::default(),
            reselect: Vec::new(),
            sort: None,
            order: None,
            keep: None,
        }
    }

    /// An empty window of `kind` over a list that arrives whole (spec
    /// 0011). It has no list to ask `More` of: `list` is an inert
    /// placeholder that is never sent.
    pub fn whole(kind: WindowKind) -> Self {
        Self {
            whole: true,
            ..Self::new(kind, ListRef::FavoriteTracks)
        }
    }

    /// A browse section's window (spec 0024), holding the rows the page
    /// came with. A section that is whole is never asked for more; a
    /// paged one (`dataApiPath`) is asked for the rest by `More`, from
    /// the offset after what the page held, rows left out included; one
    /// with a `viewAll` waits to be replaced by it.
    pub(super) fn section(section: &BrowseSection) -> Self {
        let list = match &section.more {
            BrowseMore::None => ListRef::FavoriteTracks,
            BrowseMore::Data(path) => ListRef::BrowseData(path.clone()),
            BrowseMore::ViewAll(path) => ListRef::BrowseViewAll(path.clone()),
        };
        let mut window = Self::new(WindowKind::BrowseSection, list);
        window.heading = Some(section.title.clone());
        window.rows = Rows::empty_like(&section.rows);
        window.whole = !matches!(section.more, BrowseMore::Data(_));
        if matches!(section.more, BrowseMore::ViewAll(_)) {
            window.view_all = ViewAll::Waiting;
        }
        let asked = items_len(&section.rows);
        window.append(section.rows.clone(), asked);
        window
    }

    /// The window's name: a browse section's title (ending in `…` while
    /// its whole list is on its way), else its kind's.
    pub fn tab_name(&self) -> String {
        let name = self
            .heading
            .clone()
            .unwrap_or_else(|| self.kind.name().to_owned());
        if self.view_all == ViewAll::Waiting && matches!(self.load, Load::Loading { .. }) {
            format!("{name}…")
        } else {
            name
        }
    }

    /// Whether the role filter hides anything.
    pub fn filtered(&self) -> bool {
        self.roles.iter().any(|checked| !checked)
    }

    /// Whether the text filter (spec 0012) narrows the window.
    pub fn filtering(&self) -> bool {
        self.filter.active()
    }

    /// Whether row `index` (into `rows`) has a checked role category (every
    /// row but in a role-filtered *All tracks*).
    fn role_shown(&self, index: usize) -> bool {
        match &self.rows {
            Rows::Credits(credits) if self.filtered() => credits.get(index).is_some_and(|c| {
                c.roles.iter().any(|role| {
                    ROLE_CATEGORIES
                        .iter()
                        .zip(self.roles)
                        .any(|(category, checked)| checked && category == role)
                })
            }),
            _ => true,
        }
    }

    /// Whether the window shows its rows in another order than Tidal's
    /// (spec 0031).
    pub fn sorted(&self) -> bool {
        self.sort.is_some()
    }

    /// The sort in the window's title (`by title, reversed`, spec 0031
    /// "Drawing"); `None` in Tidal's order.
    pub fn sort_label(&self) -> Option<String> {
        self.sort.map(Sort::label)
    }

    /// Each loaded row's place in the order shown, the rows a filter
    /// hides included (indexed like `rows`): its index in Tidal's order.
    pub fn ranks(&self) -> Vec<usize> {
        match &self.order {
            Some(order) => {
                let mut ranks = vec![0; order.len()];
                for (rank, &row) in order.iter().enumerate() {
                    ranks[row] = rank;
                }
                ranks
            }
            None => (0..self.rows.len()).collect(),
        }
    }

    /// The indices (into `rows`) of the rows shown: all of them, or those
    /// with a checked role category (*All tracks*) and matching the text
    /// filter, in the sort's order (spec 0031).
    pub fn visible(&self) -> Vec<usize> {
        if let Some(shown) = &self.shown {
            return shown.clone();
        }
        (0..self.rows.len())
            .filter(|&i| self.role_shown(i))
            .collect()
    }

    /// Recomputes the rows shown (after the rows, the role filter, the
    /// text filter or the sort changed), in the sort's order.
    pub(super) fn refilter(&mut self) {
        let filtering = self.filtering();
        if !filtering && self.order.is_none() {
            self.shown = None;
            return;
        }
        let all: Vec<usize> = match &self.order {
            Some(order) => order.clone(),
            None => (0..self.rows.len()).collect(),
        };
        self.shown = Some(
            all.into_iter()
                .filter(|&i| {
                    self.role_shown(i)
                        && (!filtering
                            || self
                                .rows
                                .get(i)
                                .is_some_and(|row| filter::matches(row, &self.filter.text)))
                })
                .collect(),
        );
    }

    /// Sorts the rows again (after the rows or the sort changed), then
    /// recomputes the rows shown.
    fn resort(&mut self) {
        self.order = self
            .sort
            .map(|s| sort::order(&self.rows, &self.added, s.key, s.reversed));
        self.refilter();
    }

    /// The place among the rows shown of loaded row `row`.
    fn shown_at(&self, row: usize) -> Option<usize> {
        match &self.shown {
            Some(shown) => shown.iter().position(|&i| i == row),
            None => self.visible().iter().position(|&i| i == row),
        }
    }

    /// Sets the sort (spec 0031): the cursor stays on its row, or at the
    /// top with none.
    pub(super) fn set_sort(&mut self, sort: Option<Sort>) {
        let under = self.index(self.cursor);
        self.sort = sort;
        self.keep = None;
        self.resort();
        self.cursor = under.and_then(|row| self.shown_at(row)).unwrap_or(0);
    }

    /// Sets the text filter's text: the cursor stays on its row when it is
    /// still shown, else goes to the first row shown (spec 0012 AC4).
    pub(super) fn set_filter(&mut self, text: String) {
        let under = self.index(self.cursor);
        self.filter.text = text;
        self.refilter();
        self.cursor = under
            .and_then(|row| self.visible().iter().position(|&i| i == row))
            .unwrap_or(0);
    }

    /// Sets the role filter (*All tracks*); the cursor is clamped to the
    /// rows shown.
    pub(super) fn set_roles(&mut self, roles: [bool; 4]) {
        self.roles = roles;
        self.refilter();
        self.cursor = self.cursor.min(self.len().saturating_sub(1));
    }

    /// The index into `rows` of shown row `index`.
    pub fn index(&self, index: usize) -> Option<usize> {
        match &self.shown {
            Some(shown) => shown.get(index).copied(),
            None if self.filtered() => self.visible().get(index).copied(),
            None => (index < self.rows.len()).then_some(index),
        }
    }

    /// The number of visible rows.
    pub fn len(&self) -> usize {
        match &self.shown {
            Some(shown) => shown.len(),
            None if self.filtered() => self.visible().len(),
            None => self.rows.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Visible row `index`.
    pub fn row(&self, index: usize) -> Option<Row<'_>> {
        self.rows.get(self.index(index)?)
    }

    /// The row under the cursor.
    pub fn selected(&self) -> Option<Row<'_>> {
        self.row(self.cursor)
    }

    /// The visible tracks, in list order (a track or credits window).
    pub fn tracks(&self) -> Vec<Track> {
        self.visible()
            .into_iter()
            .filter_map(|i| self.rows.get(i)?.track().cloned())
            .collect()
    }

    /// The place among [`Window::tracks`] of the row shown at `cursor`
    /// (the cursor itself where every row is a track; a mixed section's
    /// other rows are not queued, spec 0024 AC10).
    pub fn track_position(&self, cursor: usize) -> usize {
        if !self.rows.is_mixed() {
            return cursor;
        }
        (0..cursor.min(self.len()))
            .filter(|&i| self.row(i).is_some_and(|row| row.track().is_some()))
            .count()
    }

    /// Whether every page of the list has been asked for and answered.
    pub fn complete(&self) -> bool {
        self.total
            .is_some_and(|total| self.whole || self.next_offset >= total)
    }

    /// The window's title: its name and Tidal's total, for *All tracks*
    /// the role filter and the hidden count (`All tracks (548 · Performer,
    /// Songwriter · 37 hidden)`), and the text filter with its match count
    /// (`Collected Tracks (548 · /love · 12 matches)`, spec 0012), the sort
    /// after the count (`Collected Tracks (548 · by title)`, spec 0031).
    pub fn title(&self) -> String {
        let name = &self.tab_name();
        let filter = self.filter.title_parts(self.len());
        let sort = self.sort_label();
        let Some(total) = self.total else {
            let parts: Vec<String> = sort.into_iter().chain(filter).collect();
            if parts.is_empty() {
                return name.to_owned();
            }
            return format!("{name} ({})", parts.join(" · "));
        };
        let mut parts = vec![group(total)];
        parts.extend(sort);
        if self.filtered() {
            let checked: Vec<String> = ROLE_CATEGORIES
                .iter()
                .zip(self.roles)
                .filter(|(_, checked)| *checked)
                .map(|(category, _)| format!("{category:?}"))
                .collect();
            parts.push(checked.join(", "));
        }
        if self.hidden > 0 {
            parts.push(format!("{} hidden", group(self.hidden)));
        }
        parts.extend(filter);
        format!("{name} ({})", parts.join(" · "))
    }

    /// What the window says when it has no visible rows: its empty-list
    /// message, with the hidden count when rows were hidden (`No credits
    /// (37 hidden)`).
    pub fn empty_message(&self) -> String {
        let message = self.kind.empty_message();
        if self.hidden > 0 {
            format!("{message} ({} hidden)", group(self.hidden))
        } else {
            message.to_owned()
        }
    }

    /// Puts the pinned *Collected Tracks* row first (spec 0028), before
    /// the playlists load: a stand-in playlist that [`Rows::get`] reads
    /// as [`Row::Collected`]. `rows` and `positions` hold it, `total` and
    /// `next_offset` count the playlists only.
    fn pin_collected(&mut self, count: Option<u32>) {
        if let Rows::Playlists(rows) = &mut self.rows {
            rows.insert(
                0,
                PlaylistSummary {
                    uuid: COLLECTED_UUID.to_owned(),
                    title: COLLECTED_TRACKS.to_owned(),
                    tracks: count,
                    duration: None,
                    own: false,
                    description: None,
                    public: false,
                },
            );
            self.positions.insert(0, 0);
            self.added.insert(0, None);
        }
    }

    /// Forgets the loaded rows (before a page is fetched again) and the
    /// selection of them (spec 0020); the cursor, the role filter, the
    /// text filter and the rows waiting to be selected again stay.
    pub(super) fn reset(&mut self) {
        if self.sorted() && self.keep.is_none() {
            self.keep = self.selected().map(Row::key);
        }
        self.rows = self.rows.emptied();
        self.selection = Selection::default();
        self.positions.clear();
        self.added.clear();
        self.total = None;
        self.hidden = 0;
        self.next_offset = 0;
        self.load = Load::Idle;
        self.resort();
    }

    /// Moves loaded row `row` to its neighbour's place `to`, as Tidal moves
    /// the item: see spec 0022 "What the player fetches and sends".
    pub(super) fn move_row(&mut self, row: usize, to: usize) {
        if let Rows::Tracks(rows) = &mut self.rows {
            rows.swap(row, to);
        }
        self.added.swap(row, to);
        let (from_at, to_at) = (self.positions[row], self.positions[to]);
        self.positions[row] = if from_at < to_at {
            to_at - 1
        } else {
            to_at + 1
        };
    }

    /// Appends one list page asked with `limit`: rows already loaded are
    /// skipped (by ID; for a playlist's tracks by position, as a playlist
    /// can hold a track twice: spec 0006 "Bugs"); `next_offset` advances by
    /// what was asked. A page of another row type is ignored.
    pub(super) fn append(&mut self, items: ListItems, limit: u32) {
        let loaded = self.rows.len();
        let under = self.index(self.cursor);
        fn add<T: Clone>(
            rows: &mut Vec<T>,
            (positions, added): (&mut Vec<u32>, &mut Vec<Option<i64>>),
            page: &ListPage<T>,
            key: impl Fn(&T) -> RowKey,
        ) {
            let mut known: std::collections::HashSet<RowKey> = rows.iter().map(&key).collect();
            for (i, item) in page.items.iter().enumerate() {
                if known.insert(key(item)) {
                    rows.push(item.clone());
                    positions.push(page.offset + i as u32);
                    added.push(page.added.get(i).copied().flatten());
                }
            }
        }
        fn add_by_position<T: Clone>(
            rows: &mut Vec<T>,
            (positions, added): (&mut Vec<u32>, &mut Vec<Option<i64>>),
            page: &ListPage<T>,
        ) {
            for (i, item) in page.items.iter().enumerate() {
                let position = page.position(i);
                if !positions.contains(&position) {
                    rows.push(item.clone());
                    positions.push(position);
                    added.push(page.added.get(i).copied().flatten());
                }
            }
        }
        let at = (&mut self.positions, &mut self.added);
        let by_position = matches!(self.list, ListRef::PlaylistTracks(_));
        let (offset, total, hidden) = match (&mut self.rows, &items) {
            (Rows::Tracks(rows), ListItems::Tracks(page)) if by_position => {
                add_by_position(rows, at, page);
                (page.offset, page.total, page.hidden)
            }
            (Rows::Tracks(rows), ListItems::Tracks(page)) => {
                add(rows, at, page, |t| Row::Track(t).key());
                (page.offset, page.total, page.hidden)
            }
            (Rows::Albums(rows), ListItems::Albums(page)) => {
                add(rows, at, page, |a| Row::Album(a).key());
                (page.offset, page.total, page.hidden)
            }
            (Rows::Playlists(rows), ListItems::Playlists(page)) => {
                add(rows, at, page, |p| Row::Playlist(p).key());
                (page.offset, page.total, page.hidden)
            }
            (Rows::Artists(rows), ListItems::Artists(page)) => {
                add(rows, at, page, |a| Row::Artist(a).key());
                (page.offset, page.total, page.hidden)
            }
            (Rows::Credits(rows), ListItems::Credits(page)) => {
                add(rows, at, page, |c| Row::Credit(c).key());
                (page.offset, page.total, page.hidden)
            }
            (Rows::Mixes(rows), ListItems::Mixes(page)) => {
                add(rows, at, page, |m| Row::Mix(m).key());
                (page.offset, page.total, page.hidden)
            }
            (Rows::Links(rows), ListItems::Links(page)) => {
                add(rows, at, page, |l| Row::Link(l).key());
                (page.offset, page.total, page.hidden)
            }
            (Rows::Mixed(rows), ListItems::Mixed(page)) => {
                add(rows, at, page, mixed_key);
                (page.offset, page.total, page.hidden)
            }
            // An empty page of another kind (the API cannot tell an empty
            // page's kind): the load ends, the rows stay, and the list is
            // taken as complete so it is not asked again (spec 0024).
            _ if items_len(&items) == 0 => {
                self.load = Load::Idle;
                self.whole = true;
                self.total = Some(u32::try_from(self.rows.len()).unwrap_or(u32::MAX));
                return;
            }
            _ => return,
        };
        self.total = Some(total);
        // A browse section does not report the rows Tidal's page lacks
        // (spec 0024): they only move the next `offset`.
        if self.kind != WindowKind::BrowseSection {
            self.hidden += hidden;
        }
        self.next_offset = self.next_offset.max(offset.saturating_add(limit));
        // A finished section counts what it shows: Tidal's total also
        // counts the rows left out.
        if self.kind == WindowKind::BrowseSection && self.complete() {
            self.total = Some(self.rows.len() as u32);
        }
        self.load = Load::Idle;
        self.resort();
        self.place_cursor(under);
        self.take_reselect(loaded);
    }

    /// After rows arrived: the cursor is clamped to the rows shown; in a
    /// sorted window it stays on its row `under` (or goes back to the row
    /// it was on before a reload, once that loads).
    fn place_cursor(&mut self, under: Option<usize>) {
        let last = self.len().saturating_sub(1);
        if !self.sorted() {
            self.cursor = self.cursor.min(last);
            return;
        }
        let kept = self.keep.as_ref().and_then(|key| {
            (0..self.rows.len()).find(|&i| self.rows.get(i).map(Row::key).as_ref() == Some(key))
        });
        if kept.is_some() || self.complete() {
            self.keep = None;
        }
        let row = if self.keep.is_some() {
            None
        } else {
            kept.or(under)
        };
        self.cursor = match row.and_then(|row| self.shown_at(row)) {
            Some(at) => at,
            None => self.cursor.min(last),
        };
    }

    /// Replaces the rows with `items`, whatever their kind (spec 0024
    /// "Lists": a `viewAll` answer is the whole list, of which the
    /// preview is the start): the cursor and the selection stay where they
    /// are, the list is whole and never asked for more.
    pub(super) fn replace(&mut self, items: ListItems) {
        self.rows = Rows::empty_like(&items);
        self.positions.clear();
        self.added.clear();
        self.whole = true;
        self.view_all = ViewAll::Done;
        self.load = Load::Idle;
        self.append(items, 0);
        self.total = Some(u32::try_from(self.rows.len()).unwrap_or(u32::MAX));
        let len = self.rows.len();
        self.selection.retain(|&row| row < len);
    }

    /// Fills a *New tracks* window with an update's candidates (spec 0032):
    /// the list is whole, so it is never asked for more.
    pub(super) fn fill_candidates(&mut self, candidates: Vec<Candidate>) {
        let len = candidates.len();
        self.rows = Rows::Candidates(candidates);
        self.positions = (0..len as u32).collect();
        self.added = vec![None; len];
        self.total = Some(len as u32);
        self.next_offset = len as u32;
        self.whole = true;
        self.load = Load::Idle;
        self.selection = Selection::default();
        self.resort();
        self.cursor = self.cursor.min(self.len().saturating_sub(1));
    }

    /// Selects the rows of `keys` again (spec 0020 "Failed rows and
    /// reloads"): the selection becomes those loaded now, and the same
    /// again after each reload and as more rows load.
    pub(super) fn reselect(&mut self, keys: Vec<RowKey>) {
        self.selection = Selection::default();
        self.reselect = keys;
        self.take_reselect(0);
    }

    /// Selects the rows from `from` on of the identities in `reselect`,
    /// while fewer rows of that identity are selected than it lists.
    fn take_reselect(&mut self, from: usize) {
        if self.reselect.is_empty() {
            return;
        }
        for index in from..self.rows.len() {
            let Some(key) = self.rows.get(index).map(Row::key) else {
                return;
            };
            let wanted = self.reselect.iter().filter(|k| **k == key).count();
            let selected = self
                .selection
                .rows()
                .iter()
                .filter(|&&row| self.rows.get(row).map(Row::key).as_ref() == Some(&key))
                .count();
            if selected < wanted {
                self.selection.insert(index);
            }
        }
    }
}

impl Window {
    /// Fills a mixes window with the whole list (spec 0011): a repeated
    /// mix ID is skipped; the list is whole, so it is never asked for
    /// more.
    pub(super) fn append_mixes(&mut self, page: ListPage<MixSummary>) {
        if let Rows::Mixes(rows) = &mut self.rows {
            let mut known: std::collections::HashSet<RowKey> =
                rows.iter().map(|m| Row::Mix(m).key()).collect();
            for (i, mix) in page.items.iter().enumerate() {
                if known.insert(Row::Mix(mix).key()) {
                    rows.push(mix.clone());
                    self.positions.push(page.offset + i as u32);
                    self.added.push(None);
                }
            }
            self.total = Some(page.total);
            self.hidden += page.hidden;
            self.next_offset = self.next_offset.max(page.total);
            self.load = Load::Idle;
            self.resort();
            self.cursor = self.cursor.min(self.len().saturating_sub(1));
        }
    }
}

/// The rows an answer holds, and the rows its page left out.
fn items_len(items: &ListItems) -> u32 {
    let (len, hidden) = match items {
        ListItems::Tracks(p) => (p.items.len(), p.hidden),
        ListItems::Albums(p) => (p.items.len(), p.hidden),
        ListItems::Playlists(p) => (p.items.len(), p.hidden),
        ListItems::Artists(p) => (p.items.len(), p.hidden),
        ListItems::Credits(p) => (p.items.len(), p.hidden),
        ListItems::Mixes(p) => (p.items.len(), p.hidden),
        ListItems::Links(p) => (p.items.len(), p.hidden),
        ListItems::Mixed(p) => (p.items.len(), p.hidden),
    };
    len as u32 + hidden
}

/// A mixed section's rows are told apart by kind as well as ID: a track
/// and an album may share a number.
fn mixed_key(row: &MixedRow) -> RowKey {
    let (kind, key) = match row {
        MixedRow::Track(t) => ("track", Row::Track(t).key()),
        MixedRow::Album(a) => ("album", Row::Album(a).key()),
        MixedRow::Playlist(p) => ("playlist", Row::Playlist(p).key()),
        MixedRow::Artist(a) => ("artist", Row::Artist(a).key()),
        MixedRow::Mix(m) => ("mix", Row::Mix(m).key()),
    };
    RowKey::Uuid(format!("{kind}:{key:?}"))
}

/// The largest page each list's endpoint accepts (spec 0006 "What the
/// player fetches"): a request asks `min(page size, this)`.
pub fn largest_page(list: &ListRef) -> u32 {
    match list {
        ListRef::Playlists | ListRef::Credits(_) => 50,
        ListRef::PlaylistTracks(_) => 100,
        // `pages/data/…` (spec 0024 "Requests").
        ListRef::BrowseData(_) => 50,
        _ => 1000,
    }
}

/// Whether `list` is one of a search's (sized by the search page size).
pub fn is_search_list(list: &ListRef) -> bool {
    matches!(
        list,
        ListRef::SearchTracks(_)
            | ListRef::SearchAlbums(_)
            | ListRef::SearchArtists(_)
            | ListRef::SearchPlaylists(_)
    )
}

/// One page of the history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub kind: PageKind,
    /// The album, playlist or artist, once fetched.
    pub header: Option<Header>,
    /// The page's own fetch (header and first pages): while `Loading` its
    /// windows show `Loading…`, when `Failed` the page shows the message.
    pub load: Load,
    /// The windows, in `Tab` order; none for the queue (drawn from the
    /// snapshot).
    pub windows: Vec<Window>,
    /// The focused window's index.
    pub focus: usize,
    /// The panes, in `Tab` order: the window indices of each pane's tabs.
    /// Every page but the artist's has one pane per window.
    pub panes: Vec<Vec<usize>>,
    /// Each pane's active tab (an index into its `panes` entry).
    pub tabs: Vec<usize>,
    /// The search page's input, top hit and focus (spec 0007); `None` on
    /// every other page.
    pub search: Option<Search>,
    /// The queue page's filter (spec 0012: it has no window); unused on
    /// the other pages, whose windows have their own.
    pub filter: Filter,
    /// The queue's selection (spec 0020), on the queue page at the bottom
    /// of the history; unused on the other pages.
    pub selection: Selection<EntryId>,
    /// The lyrics page's track, lyrics and scroll state (spec 0021);
    /// `Some` on that page only.
    pub lyrics: Option<LyricsView>,
    /// The logs page's follow state (spec 0027); `Some` on that page only.
    /// Its lines are in [`State::logs`](super::State::logs), its filter
    /// is [`Page::filter`].
    pub logs: Option<LogsView>,
}

impl Page {
    /// A page of `kind` with empty windows, not yet fetched.
    pub fn new(kind: PageKind) -> Self {
        let windows = match &kind {
            PageKind::Queue => vec![],
            PageKind::Library => vec![
                Window::new(WindowKind::Playlists, ListRef::Playlists),
                Window::new(WindowKind::Albums, ListRef::FavoriteAlbums),
                Window::new(WindowKind::Artists, ListRef::FavoriteArtists),
            ],
            PageKind::FavoriteTracks => vec![Window::new(
                WindowKind::FavoriteTracks,
                ListRef::FavoriteTracks,
            )],
            PageKind::Album(id) => vec![Window::new(
                WindowKind::AlbumTracks,
                ListRef::AlbumTracks(*id),
            )],
            PageKind::Playlist(uuid) => vec![Window::new(
                WindowKind::PlaylistTracks,
                ListRef::PlaylistTracks(uuid.clone()),
            )],
            PageKind::Artist(id) => vec![
                Window::new(WindowKind::TopTracks, ListRef::TopTracks(*id)),
                Window::new(WindowKind::ArtistAlbums, ListRef::ArtistAlbums(*id)),
                Window::new(WindowKind::AppearsOn, ListRef::ArtistAppearsOn(*id)),
                Window::new(WindowKind::AllTracks, ListRef::Credits(*id)),
            ],
            PageKind::Search(query) => vec![
                Window::new(
                    WindowKind::SearchTracks,
                    ListRef::SearchTracks(query.clone()),
                ),
                Window::new(
                    WindowKind::SearchAlbums,
                    ListRef::SearchAlbums(query.clone()),
                ),
                Window::new(
                    WindowKind::SearchArtists,
                    ListRef::SearchArtists(query.clone()),
                ),
                Window::new(
                    WindowKind::SearchPlaylists,
                    ListRef::SearchPlaylists(query.clone()),
                ),
            ],
            PageKind::Mixes => vec![Window::whole(WindowKind::Mixes)],
            PageKind::Mix(_) => vec![Window::whole(WindowKind::MixTracks)],
            PageKind::TrackRadio(_) => vec![Window::whole(WindowKind::RadioTracks)],
            PageKind::ArtistRadio(_) => vec![Window::whole(WindowKind::ArtistRadioTracks)],
            PageKind::NewTracks(_) => vec![Window::whole(WindowKind::NewTracks)],
            PageKind::Lyrics | PageKind::Logs | PageKind::Browse(_) => vec![],
        };
        // The artist page: Top tracks | All tracks, Albums | Appears on.
        let panes: Vec<Vec<usize>> = match &kind {
            PageKind::Artist(_) => vec![vec![0, 3], vec![1, 2]],
            _ => (0..windows.len()).map(|i| vec![i]).collect(),
        };
        let tabs = vec![0; panes.len()];
        let search = matches!(kind, PageKind::Search(_)).then(Search::default);
        let lyrics = (kind == PageKind::Lyrics).then(|| LyricsView::new(None));
        let logs = (kind == PageKind::Logs).then(LogsView::default);
        Self {
            search,
            lyrics,
            logs,
            kind,
            header: None,
            load: Load::Idle,
            focus: 0,
            panes,
            tabs,
            windows,
            filter: Filter::default(),
            selection: Selection::default(),
        }
    }

    /// The request that fetches this page; `None` for the queue, a search
    /// not yet sent and a lyrics page with nothing playing.
    pub fn request(&self) -> Option<PageRequest> {
        match (&self.kind, &self.lyrics) {
            (PageKind::Lyrics, Some(view)) => {
                view.track.as_ref().map(|t| PageRequest::Lyrics(t.id.0))
            }
            (PageKind::Lyrics, None) => None,
            (kind, _) => kind.request(),
        }
    }

    /// The focused pane.
    pub fn focused_pane(&self) -> usize {
        self.panes
            .iter()
            .position(|pane| pane.contains(&self.focus))
            .unwrap_or(0)
    }

    /// Focuses the next or previous pane, on its active tab, wrapping.
    pub fn cycle_pane(&mut self, forward: bool) {
        let count = self.panes.len();
        if count < 2 {
            return;
        }
        let at = self.focused_pane();
        let next = if forward {
            (at + 1) % count
        } else {
            (at + count - 1) % count
        };
        self.focus = self.panes[next][self.tabs[next]];
    }

    /// Shows the next or previous tab of the focused pane, wrapping.
    pub fn cycle_tab(&mut self, forward: bool) {
        let Some(at) = self.panes.iter().position(|p| p.contains(&self.focus)) else {
            return;
        };
        let count = self.panes[at].len();
        if count < 2 {
            return;
        }
        self.tabs[at] = if forward {
            (self.tabs[at] + 1) % count
        } else {
            (self.tabs[at] + count - 1) % count
        };
        self.focus = self.panes[at][self.tabs[at]];
    }

    /// The focused window; `None` on the queue, and on a search page
    /// while its input or top hit has the focus.
    pub fn focused(&self) -> Option<&Window> {
        if !self.windows_focused() {
            return None;
        }
        self.windows.get(self.focus)
    }

    /// Whether a window has the focus (always, but on a search page).
    pub fn windows_focused(&self) -> bool {
        self.search
            .as_ref()
            .is_none_or(|s| s.focus == SearchFocus::Windows)
    }

    /// The row under the focus on a loaded page: the focused window's row
    /// under its cursor, or a search's top hit.
    pub fn selected(&self) -> Option<Row<'_>> {
        if self.load != Load::Idle {
            return None;
        }
        if let Some(search) = &self.search
            && search.focus == SearchFocus::TopHit
        {
            return search.top_hit.as_ref().map(Row::top_hit);
        }
        self.focused()?.selected()
    }

    /// What a search's reply focuses (spec 0007 "Sending"): the top hit,
    /// else the first non-empty window; `None` when there is no result
    /// (or the page is loading or failed).
    pub fn result_focus(&self) -> Option<(SearchFocus, usize)> {
        let search = self.search.as_ref()?;
        if self.load != Load::Idle {
            return None;
        }
        if search.top_hit.is_some() {
            return Some((SearchFocus::TopHit, self.focus));
        }
        let window = self.windows.iter().position(|w| !w.rows.is_empty())?;
        Some((SearchFocus::Windows, window))
    }

    /// Gives the focus to `focus` (`window` when it is a window).
    pub(super) fn focus_on(&mut self, focus: SearchFocus, window: usize) {
        if let Some(search) = self.search.as_mut() {
            search.focus = focus;
        }
        self.focus = window;
    }

    /// The window of `kind`, if the page has one.
    pub fn window(&self, kind: WindowKind) -> Option<&Window> {
        self.windows.iter().find(|w| w.kind == kind)
    }

    /// The playlist's ETag, on a playlist page.
    pub fn etag(&self) -> Option<&str> {
        match &self.header {
            Some(Header::Playlist { etag, .. }) => etag.as_deref(),
            _ => None,
        }
    }

    /// The page's own playlist, when it is the user's (`own`).
    pub fn own_playlist(&self) -> Option<&PlaylistSummary> {
        match &self.header {
            Some(Header::Playlist { playlist, .. }) if playlist.own => Some(playlist),
            _ => None,
        }
    }

    /// The title row (spec 0006 "Pages"): `Library`, `Collected Tracks ·
    /// 362 tracks`, `<title> · <artists> · <year> · 17 tracks · 1:02:15`,
    /// `<title> · 39 tracks · 2:41:07`, `<name>`; the parts not known yet
    /// are left out.
    pub fn title(&self) -> String {
        let total = self.windows.first().and_then(|w| w.total);
        let tracks = total.map(|n| match n {
            1 => "1 track".to_owned(),
            n => format!("{} tracks", group(n)),
        });
        let parts: Vec<String> = match (&self.kind, &self.header) {
            (PageKind::Queue, _) => vec!["Queue".into()],
            (PageKind::Lyrics, _) => std::iter::once("Lyrics".to_owned())
                .chain(
                    self.lyrics
                        .as_ref()
                        .and_then(|v| v.track.as_ref())
                        .into_iter()
                        .flat_map(|track| {
                            let artists: Vec<&str> =
                                track.artists.iter().map(|a| a.name.as_str()).collect();
                            std::iter::once(track.title.clone())
                                .chain((!artists.is_empty()).then(|| artists.join(", ")))
                        }),
                )
                .collect(),
            (PageKind::Logs, _) => vec!["Logs".into()],
            (PageKind::Library, _) => vec!["Library".into()],
            (PageKind::FavoriteTracks, _) => std::iter::once(COLLECTED_TRACKS.into())
                .chain(tracks)
                .collect(),
            (_, Some(Header::Album(album))) => {
                let artists: Vec<&str> = album.artists.iter().map(|a| a.name.as_str()).collect();
                std::iter::once(album.title.clone())
                    .chain((!artists.is_empty()).then(|| artists.join(", ")))
                    .chain(album.year.map(|y| y.to_string()))
                    .chain(tracks.or(album.tracks.map(|n| format!("{n} tracks"))))
                    .chain(album.duration.map(clock))
                    .collect()
            }
            (_, Some(Header::Playlist { playlist, .. })) => std::iter::once(playlist.title.clone())
                .chain(tracks)
                .chain(playlist.duration.map(clock))
                .chain(playlist.public.then(|| "public".to_owned()))
                .chain(super::tracking::title_part(playlist))
                .collect(),
            (_, Some(Header::NewTracks { title, since, .. })) => {
                [format!("New tracks for {title}")]
                    .into_iter()
                    .chain(tracks)
                    .chain([since.map_or("all releases".to_owned(), |d| format!("since {d}"))])
                    .collect()
            }
            (_, Some(Header::Artist(artist))) => vec![artist.name.clone()],
            (_, Some(Header::Mix(mix))) => {
                std::iter::once(mix.title.clone()).chain(tracks).collect()
            }
            (_, Some(Header::Radio(RadioSeed::Track(track)))) => {
                let artists: Vec<&str> = track.artists.iter().map(|a| a.name.as_str()).collect();
                std::iter::once(format!("{} Radio", track.title))
                    .chain((!artists.is_empty()).then(|| artists.join(", ")))
                    .collect()
            }
            (_, Some(Header::Radio(RadioSeed::Artist(artist)))) => {
                vec![format!("{} Radio", artist.name)]
            }
            (PageKind::Mixes, _) => {
                let mixes = total.map(|n| match n {
                    1 => "1 mix".to_owned(),
                    n => format!("{} mixes", group(n)),
                });
                std::iter::once("Mixes".into()).chain(mixes).collect()
            }
            (_, Some(Header::Browse(title))) => vec![title.clone()],
            (PageKind::Browse(BrowseRef::Home), None) => vec!["Home".into()],
            (PageKind::Browse(_), None) => vec!["Browse".into()],
            (PageKind::Mix(_), None) => vec!["Mix".into()],
            (PageKind::TrackRadio(_) | PageKind::ArtistRadio(_), None) => vec!["Radio".into()],
            (PageKind::Album(_), None) => vec!["Album".into()],
            (PageKind::Playlist(_), None) => vec!["Playlist".into()],
            (PageKind::NewTracks(_), None) => vec!["New tracks".into()],
            (PageKind::Artist(_), None) => vec!["Artist".into()],
            (PageKind::Search(query), _) if query.is_empty() => vec!["Search".into()],
            (PageKind::Search(query), _) => vec!["Search".into(), format!("\"{query}\"")],
        };
        parts.join(" · ")
    }

    /// Applies a fetched page: header and first list pages. Data of
    /// another page kind is ignored.
    pub(super) fn apply(&mut self, data: PageData, page_size: u32) {
        let mut pinned = None;
        let lists: Vec<ListItems> = match (&self.kind, data) {
            (
                PageKind::Library,
                PageData::Library {
                    playlists,
                    albums,
                    artists,
                    collected_tracks,
                },
            ) => {
                pinned = Some(collected_tracks);
                vec![
                    ListItems::Playlists(playlists),
                    ListItems::Albums(albums),
                    ListItems::Artists(artists),
                ]
            }
            (PageKind::FavoriteTracks, PageData::FavoriteTracks { tracks }) => {
                vec![ListItems::Tracks(tracks)]
            }
            (PageKind::Album(_), PageData::Album { album, tracks }) => {
                self.header = Some(Header::Album(album));
                vec![ListItems::Tracks(tracks)]
            }
            (
                PageKind::Playlist(_),
                PageData::Playlist {
                    playlist,
                    etag,
                    tracks,
                },
            ) => {
                self.header = Some(Header::Playlist { playlist, etag });
                vec![ListItems::Tracks(tracks)]
            }
            (
                PageKind::Artist(_),
                PageData::Artist {
                    artist,
                    top_tracks,
                    albums,
                    appears_on,
                },
            ) => {
                self.header = Some(Header::Artist(artist));
                vec![
                    ListItems::Tracks(top_tracks),
                    ListItems::Albums(albums),
                    ListItems::Albums(appears_on),
                ]
            }
            (
                PageKind::Search(_),
                PageData::Search {
                    top_hit,
                    tracks,
                    albums,
                    artists,
                    playlists,
                },
            ) => {
                if let Some(search) = self.search.as_mut() {
                    search.top_hit = top_hit.map(|hit| *hit);
                }
                vec![
                    ListItems::Tracks(tracks),
                    ListItems::Albums(albums),
                    ListItems::Artists(artists),
                    ListItems::Playlists(playlists),
                ]
            }
            (PageKind::Mixes, PageData::Mixes { mixes }) => {
                self.load = Load::Idle;
                for window in &mut self.windows {
                    window.reset();
                    window.append_mixes(mixes.clone());
                }
                return;
            }
            (PageKind::Mix(_), PageData::Mix { mix, tracks }) => {
                self.header = Some(Header::Mix(mix));
                vec![ListItems::Tracks(tracks)]
            }
            (
                PageKind::TrackRadio(_) | PageKind::ArtistRadio(_),
                PageData::Radio { seed, tracks },
            ) => {
                self.header = Some(Header::Radio(seed));
                vec![ListItems::Tracks(tracks)]
            }
            (PageKind::Browse(_), PageData::Browse { title, sections }) => {
                self.header = Some(Header::Browse(title));
                self.windows = sections.iter().map(Window::section).collect();
                self.panes = if self.windows.is_empty() {
                    Vec::new()
                } else {
                    vec![(0..self.windows.len()).collect()]
                };
                self.tabs = vec![0; self.panes.len()];
                self.focus = 0;
                self.load = Load::Idle;
                return;
            }
            (PageKind::Lyrics, PageData::Lyrics { track, lyrics }) => {
                // An answer for another track than the page's is dropped.
                if let Some(view) = self.lyrics.as_mut()
                    && view.track.as_ref().is_some_and(|t| t.id.0 == track)
                {
                    view.lyrics = lyrics;
                    self.load = Load::Idle;
                }
                return;
            }
            _ => return,
        };
        self.load = Load::Idle;
        for window in &mut self.windows {
            window.reset();
        }
        if let Some(count) = pinned
            && let Some(window) = self.windows.first_mut()
        {
            window.pin_collected(count);
        }
        for (window, items) in self.windows.iter_mut().zip(lists) {
            let limit = page_size.min(largest_page(&window.list));
            window.append(items, limit);
        }
        // A search focuses its result, else its input (spec 0007).
        if self.search.is_some() {
            let (focus, window) = self
                .result_focus()
                .unwrap_or((SearchFocus::Input, self.focus));
            self.focus_on(focus, window);
        }
    }
}

/// `m:ss`, or `h:mm:ss` from an hour.
pub fn clock(duration: Duration) -> String {
    let secs = duration.as_secs();
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// A count with a space between thousands (`1 234`), as the spec writes
/// them.
pub fn group(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::track::{AlbumRef, TrackId};

    fn track(id: u64) -> Track {
        Track {
            id: TrackId(id),
            title: format!("T{id}"),
            version: None,
            artists: vec![ArtistRef {
                id: 20,
                name: "A".into(),
            }],
            album: Some(AlbumRef {
                id: 10,
                title: "Al".into(),
                cover: None,
            }),
            duration: None,
            streamable: true,
            isrc: None,
        }
    }

    fn page(offset: u32, ids: &[u64]) -> ListItems {
        ListItems::Tracks(ListPage {
            items: ids.iter().map(|&id| track(id)).collect(),
            offset,
            total: 3,
            hidden: 0,
            positions: Vec::new(),
            added: Vec::new(),
        })
    }

    fn ids(window: &Window) -> Vec<u64> {
        match &window.rows {
            Rows::Tracks(rows) => rows.iter().map(|t| t.id.0).collect(),
            other => panic!("not tracks: {other:?}"),
        }
    }

    /// Spec 0006 "Bugs": a playlist keeps a track it holds twice (skipped
    /// by position); other lists still skip a repeated ID.
    #[test]
    fn ac10_playlist_duplicates_kept() {
        let mut playlist = Window::new(
            WindowKind::PlaylistTracks,
            ListRef::PlaylistTracks("p".into()),
        );
        playlist.append(page(0, &[7, 7]), 2);
        playlist.append(page(0, &[7, 7]), 2); // the same page again
        playlist.append(page(2, &[8]), 2);
        assert_eq!(ids(&playlist), vec![7, 7, 8]);
        assert_eq!(playlist.positions, vec![0, 1, 2]);

        let mut favorites = Window::new(WindowKind::FavoriteTracks, ListRef::FavoriteTracks);
        favorites.append(page(0, &[7, 7]), 2);
        favorites.append(page(2, &[7]), 2);
        assert_eq!(ids(&favorites), vec![7]);
    }

    /// Spec 0022 AC8: positions after a move, a hidden video at the gaps.
    #[test]
    fn ac8_positions_after_a_move() {
        // (positions, row, neighbour, positions after)
        let rows: [(Vec<u32>, usize, usize, Vec<u32>); 4] = [
            (vec![0, 1, 2], 0, 1, vec![0, 1, 2]),
            (vec![0, 2, 3], 0, 1, vec![1, 2, 3]),
            (vec![0, 2, 3], 1, 0, vec![0, 1, 3]),
            (vec![5, 6, 9], 2, 1, vec![5, 6, 7]),
        ];
        for (at, row, to, want) in rows {
            let mut window = Window::new(
                WindowKind::PlaylistTracks,
                ListRef::PlaylistTracks("p".into()),
            );
            window.append(page(0, &[7, 8, 9]), 3);
            window.positions = at.clone();
            window.move_row(row, to);
            assert_eq!(window.positions, want, "{at:?} {row} to {to}");
            let mut ids_want = vec![7, 8, 9];
            ids_want.swap(row, to);
            assert_eq!(ids(&window), ids_want, "{at:?} {row} to {to}");
        }
    }

    /// Spec 0006 AC21: a page that names its positions (a video was
    /// dropped) keeps them, and a repeated page is still skipped by them.
    #[test]
    fn ac21_positions_count_dropped_videos() {
        let mut window = Window::new(
            WindowKind::PlaylistTracks,
            ListRef::PlaylistTracks("p".into()),
        );
        let with_video = || {
            let ListItems::Tracks(mut tracks) = page(0, &[7, 8]) else {
                panic!("not tracks");
            };
            tracks.total = 3;
            tracks.positions = vec![0, 2];
            ListItems::Tracks(tracks)
        };
        window.append(with_video(), 3);
        window.append(with_video(), 3); // the same page again
        assert_eq!(ids(&window), vec![7, 8]);
        assert_eq!(window.positions, vec![0, 2]);
    }
}
