//! Artist-tracking updates (spec 0032 "*Update contents*"): the new releases
//! of the tracked artists, their tracks, and the playlist they are offered
//! for. The pure part (which tracks are offered) is
//! [`tidal_player_core::tracking::candidates`].
//!
//! Choices the spec leaves open:
//!
//! - **"Today"** is the UTC day of the [`Authenticator`]'s clock, so a test
//!   sets it with the clock it already sets.
//! - **An artist's three lists** are read in parallel, each in pages of 50;
//!   an artist's releases are fetched one after the other, so the 4 artists
//!   at a time are also at most 4 album requests at a time.
//! - **A release in several lists or of several artists** is fetched once
//!   for the whole update, its failure included: the artists that share it
//!   fail together.
//! - **A page that is shorter than 50, or reaches the list's total,** is
//!   the list's last, as one whose last release is before the range.
//! - **A release whose day the stop rule cannot read** (no `releaseDate`
//!   on the page's last row) does not stop the paging.
//! - **Every artist failing** fails the request with the first artist's
//!   error (in the order asked); some failing is an answer with `failed`.
//! - **A failed artist's tracks** are not offered under another artist's
//!   release: only the artists that were read are the tracked artists
//!   `candidates` looks for.
//! - **Progress** (spec 0034 AC7): `total` grows by one the first time a
//!   new release is found, whichever artist or list finds it; `done` grows
//!   when the last page of a release's tracks is read. A release that fails
//!   is never done, so the last report of a partial update can have
//!   `done < total`.
//!
//! [`Authenticator`]: crate::auth::Authenticator

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

use tidal_player_core::library::Updates;
use tidal_player_core::tracking::{Date, Release, Tracked, candidates, is_new, range_start};
use tidal_player_core::{ArtistRef, Track};
use tokio::sync::{OnceCell, Semaphore};
use tokio::task::JoinSet;

use super::Subject;
use super::{
    AlbumDto, LARGEST, LARGEST_ITEMS, LibraryClient, LibraryError, Progress, RawPage, Result,
};

/// The page of an artist's list (Tidal's credits caps at 50 too).
const LIST_PAGE: u32 = 50;
/// Artists read at the same time.
const ARTISTS_AT_ONCE: usize = 4;

/// An album's tracks, asked once for the whole update.
type AlbumTracks = Arc<OnceCell<Result<Arc<Vec<Track>>>>>;

/// What the artists of one update share: each album's tracks, asked once,
/// and the count of releases found and read (spec 0034 AC7).
#[derive(Default)]
struct Shared {
    albums: Mutex<HashMap<u64, AlbumTracks>>,
    tally: Mutex<Tally>,
    progress: Option<Progress>,
}

#[derive(Default)]
struct Tally {
    found: HashSet<u64>,
    done: u32,
}

type Cache = Arc<Shared>;

impl Shared {
    /// A release is new for some artist; counted once however many find it.
    fn found(&self, release: u64) {
        let mut tally = self.tally.lock().unwrap_or_else(|e| e.into_inner());
        if tally.found.insert(release) {
            self.report(&tally);
        }
    }

    /// A release's tracks were read.
    fn read(&self) {
        let mut tally = self.tally.lock().unwrap_or_else(|e| e.into_inner());
        tally.done += 1;
        self.report(&tally);
    }

    /// Under the tally's lock, so the reports come in order.
    fn report(&self, tally: &Tally) {
        if let Some(progress) = &self.progress {
            progress(
                tally.done,
                u32::try_from(tally.found.len()).unwrap_or(u32::MAX),
            );
        }
    }
}

/// A new release: its ID and its `releaseDate`.
type Found = (u64, Date);

impl LibraryClient {
    /// What the tracked `artists`' new releases offer the playlist `uuid`,
    /// each over its own range: since its date; for `never`, `cap` months
    /// before today, or with no cap the whole catalogue. Every request goes
    /// through one pacer, and `progress` hears `(done, total)` releases as
    /// they are found and read.
    pub(super) async fn artist_updates(
        &self,
        uuid: &str,
        artists: &[Tracked],
        hidden_words: &[String],
        cap: Option<u32>,
        progress: Option<Progress>,
    ) -> Result<Updates> {
        let fetched = Date::from_unix_secs(
            self.auth
                .now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0)),
        );
        let starts: Vec<Option<Date>> = artists
            .iter()
            .map(|t| range_start(t.since, cap, fetched))
            .collect();
        // The earliest first day, `None` when one range has no lower bound.
        let earliest = starts
            .iter()
            .copied()
            .collect::<Option<Vec<Date>>>()
            .and_then(|days| days.into_iter().min());

        let cache = Cache::new(Shared {
            progress,
            ..Shared::default()
        });
        // One pacer for the whole update: its lists, its releases' tracks
        // and the playlist.
        let paced = self.paced();
        let gate = Arc::new(Semaphore::new(ARTISTS_AT_ONCE));
        let mut tasks = JoinSet::new();
        for (index, artist) in artists.iter().enumerate() {
            let client = paced.clone();
            let cache = Arc::clone(&cache);
            let gate = Arc::clone(&gate);
            let id = artist.artist.id;
            let start = starts[index];
            tasks.spawn(async move {
                let _turn = gate.acquire_owned().await;
                let releases = client.artist_releases(id, start, fetched, &cache).await;
                (index, releases)
            });
        }
        let outcomes = async {
            let mut done = Vec::with_capacity(artists.len());
            while let Some(joined) = tasks.join_next().await {
                done.push(joined.map_err(|_| LibraryError::Malformed("artist updates"))?);
            }
            Ok::<_, LibraryError>(done)
        };
        let (playlist, outcomes) = tokio::join!(paced.playlist_whole(uuid), outcomes);
        let playlist = playlist?;
        let mut outcomes = outcomes?;
        outcomes.sort_by_key(|(index, _)| *index);

        let mut read: Vec<ArtistRef> = Vec::new();
        let mut failed: Vec<ArtistRef> = Vec::new();
        let mut first_error: Option<LibraryError> = None;
        let mut releases: Vec<(u64, Release)> = Vec::new();
        for (index, outcome) in outcomes {
            let artist = artists[index].artist.clone();
            match outcome {
                Ok(found) => {
                    read.push(artist);
                    for (id, release) in found {
                        if !releases.iter().any(|(seen, _)| *seen == id) {
                            releases.push((id, release));
                        }
                    }
                }
                Err(error) => {
                    first_error.get_or_insert(error);
                    failed.push(artist);
                }
            }
        }
        // Every artist failing fails the request, as a failed page does.
        if read.is_empty()
            && let Some(error) = first_error
        {
            return Err(error);
        }
        let releases: Vec<Release> = releases.into_iter().map(|(_, r)| r).collect();
        Ok(Updates {
            fetched,
            range_start: earliest,
            candidates: candidates(&playlist, &releases, &read, hidden_words),
            failed,
        })
    }

    /// One artist's new releases, with their tracks.
    async fn artist_releases(
        &self,
        artist: u64,
        range_start: Option<Date>,
        fetched: Date,
        cache: &Cache,
    ) -> Result<Vec<(u64, Release)>> {
        let list = |filter| self.new_releases(artist, filter, range_start, fetched, cache);
        let (plain, eps, compilations) = tokio::try_join!(
            list(None),
            list(Some("EPSANDSINGLES")),
            list(Some("COMPILATIONS"))
        )?;
        let mut found: Vec<Found> = Vec::new();
        for release in plain.into_iter().chain(eps).chain(compilations) {
            if !found.iter().any(|(id, _)| *id == release.0) {
                found.push(release);
            }
        }
        let mut releases = Vec::with_capacity(found.len());
        for (id, released) in found {
            let tracks = self.album_once(cache, id).await?;
            releases.push((
                id,
                Release {
                    released,
                    tracks: tracks.as_ref().clone(),
                },
            ));
        }
        Ok(releases)
    }

    /// The new releases of one of an artist's lists: newest first by pages
    /// of [`LIST_PAGE`], until a page's last release is before the range or
    /// the list ends (spec 0032 "Releases").
    async fn new_releases(
        &self,
        artist: u64,
        filter: Option<&str>,
        range_start: Option<Date>,
        fetched: Date,
        shared: &Shared,
    ) -> Result<Vec<Found>> {
        let path = format!("artists/{artist}/albums");
        let extra: Vec<(&str, &str)> = filter.map(|f| ("filter", f)).into_iter().collect();
        let mut found = Vec::new();
        let mut offset = 0;
        loop {
            let page: RawPage<AlbumDto> = self
                .page_of(
                    &path,
                    &extra,
                    offset,
                    LIST_PAGE,
                    Some(Subject::Artist(artist)),
                    "albums",
                )
                .await?;
            let day = |text: &Option<String>| text.as_deref().and_then(Date::parse_tidal);
            let len = page.items.len();
            let before_range = page
                .items
                .last()
                .and_then(|a| day(&a.release_date))
                .is_some_and(|d| range_start.is_some_and(|start| d < start));
            for album in &page.items {
                let released = day(&album.release_date);
                if is_new(
                    released,
                    day(&album.stream_start_date),
                    range_start,
                    fetched,
                ) && let Some(released) = released
                {
                    found.push((album.id, released));
                    shared.found(album.id);
                }
            }
            offset += LIST_PAGE;
            if len < LIST_PAGE as usize || u64::from(offset) >= page.total || before_range {
                return Ok(found);
            }
        }
    }

    /// An album's tracks, asked once whoever wants them.
    async fn album_once(&self, cache: &Cache, album: u64) -> Result<Arc<Vec<Track>>> {
        let cell = {
            let mut albums = cache.albums.lock().unwrap_or_else(|e| e.into_inner());
            Arc::clone(albums.entry(album).or_default())
        };
        cell.get_or_init(|| async {
            let mut tracks = Vec::new();
            let mut offset = 0;
            loop {
                let page = self.album_tracks(album, offset, LARGEST).await?;
                let len = page.items.len();
                tracks.extend(page.items);
                offset += LARGEST;
                if len == 0 || offset >= page.total {
                    cache.read();
                    return Ok(Arc::new(tracks));
                }
            }
        })
        .await
        .clone()
    }

    /// Every track of the playlist, all its pages.
    async fn playlist_whole(&self, uuid: &str) -> Result<Vec<Track>> {
        let mut tracks = Vec::new();
        let mut offset = 0;
        loop {
            let page = self.playlist_tracks(uuid, offset, LARGEST_ITEMS).await?;
            tracks.extend(page.items);
            offset += LARGEST_ITEMS;
            if offset >= page.total {
                return Ok(tracks);
            }
        }
    }
}
