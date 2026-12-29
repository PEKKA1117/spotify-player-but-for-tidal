//! See docs/specs/0001-architecture.md.

pub mod hook;
pub mod item;
pub mod library;
pub mod log;
pub mod lyrics;
pub mod notify;
pub mod player;
pub mod playlog;
pub mod protocol;
pub mod quality;
pub mod track;
pub mod tracking;
pub mod ui;

pub use item::{Item, ItemError};
pub use player::{PlayerConfig, PlayerEffect, PlayerInput, PlayerState, SavedPlayback};
pub use quality::{AudioQuality, ParseQualityError};
pub use track::{AlbumRef, ArtistRef, EntryId, Track, TrackId, cover_url};
