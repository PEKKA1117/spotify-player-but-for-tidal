//! Artist-tracking updates (spec 0032): what an artist's new releases offer
//! a playlist.

use tidal_player_core::ArtistRef;
use tidal_player_core::library::Updates;
use tidal_player_core::tracking::Date;

use super::{LibraryClient, Result};

impl LibraryClient {
    /// Stub (red): answers nothing and asks nothing.
    pub(super) async fn artist_updates(
        &self,
        _uuid: &str,
        _artists: &[ArtistRef],
        since: Option<Date>,
        _hidden_words: &[String],
        _first_months: u32,
    ) -> Result<Updates> {
        let day = Date::from_unix_secs(0);
        Ok(Updates {
            fetched: day,
            range_start: since.unwrap_or(day),
            candidates: Vec::new(),
            failed: Vec::new(),
        })
    }
}
