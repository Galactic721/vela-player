//! Core playback engine, playlist, persistence, and OpenGL synchronization for Vela.

#[cfg(any(feature = "libvlc", feature = "mock"))]
pub mod engine;
pub mod gl;
pub mod playlist;
pub mod state;
pub mod types;

#[cfg(all(feature = "libvlc", feature = "mock"))]
compile_error!("Enable either `libvlc` or `mock` feature on `player-core`, not both.");

#[cfg(feature = "libvlc")]
pub use engine::GlCallbacks;
#[cfg(any(feature = "libvlc", feature = "mock"))]
pub use engine::PlayerEngine;
pub use gl::TripleBufferState;
pub use playlist::{is_media_file, is_subtitle_file, Playlist, PlaylistItem};
pub use state::{AppState, Preferences, RecentEntry, ThemePreference};
pub use types::{
    format_time_us, AspectRatio, PlaybackState, PlayerError, PlayerEvent, TrackInfo, TrackKind,
};
