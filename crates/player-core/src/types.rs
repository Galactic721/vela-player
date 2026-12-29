use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Errors returned by the playback core.
#[derive(Debug, Error)]
pub enum PlayerError {
    #[error("failed to initialize libvlc instance")]
    InitFailed,
    #[error("failed to create media player")]
    PlayerCreationFailed,
    #[error("failed to open media: {0}")]
    MediaOpenFailed(String),
    #[error("invalid path or string containing NUL byte")]
    InvalidString,
    #[error("playback command failed: {0}")]
    CommandFailed(&'static str),
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PlaybackState {
    #[default]
    Idle,
    Opening,
    Playing,
    Paused,
    Stopped,
    Ended,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackKind {
    Audio,
    Video,
    Subtitle,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackInfo {
    pub id: String,
    pub kind: TrackKind,
    pub name: String,
    pub language: Option<String>,
    pub description: Option<String>,
    pub selected: bool,
}

impl TrackInfo {
    /// Human-readable label shown in the track selector popover.
    pub fn display_label(&self) -> String {
        let mut parts = Vec::new();
        if !self.name.trim().is_empty() {
            parts.push(self.name.trim().to_string());
        } else if let Some(desc) = &self.description {
            if !desc.trim().is_empty() {
                parts.push(desc.trim().to_string());
            }
        }
        if let Some(lang) = &self.language {
            let lang = lang.trim();
            if !lang.is_empty() && !parts.iter().any(|p| p.to_lowercase().contains(&lang.to_lowercase())) {
                parts.push(format!("[{lang}]"));
            }
        }
        if parts.is_empty() {
            format!("Track {}", self.id)
        } else {
            parts.join(" ")
        }
    }
}

/// Supported aspect ratio and fill/crop modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AspectRatio {
    #[default]
    Default,
    Ratio16x9,
    Ratio16x10,
    Ratio4x3,
    Ratio21x9,
    Ratio1x1,
    Fill,
}

impl AspectRatio {
    pub fn as_libvlc_str(self) -> Option<&'static str> {
        match self {
            Self::Default | Self::Fill => None,
            Self::Ratio16x9 => Some("16:9"),
            Self::Ratio16x10 => Some("16:10"),
            Self::Ratio4x3 => Some("4:3"),
            Self::Ratio21x9 => Some("21:9"),
            Self::Ratio1x1 => Some("1:1"),
        }
    }

    pub fn target_ratio(self) -> Option<f64> {
        match self {
            Self::Default | Self::Fill => None,
            Self::Ratio16x9 => Some(16.0 / 9.0),
            Self::Ratio16x10 => Some(16.0 / 10.0),
            Self::Ratio4x3 => Some(4.0 / 3.0),
            Self::Ratio21x9 => Some(21.0 / 9.0),
            Self::Ratio1x1 => Some(1.0),
        }
    }

    pub fn is_fill(self) -> bool {
        matches!(self, Self::Fill)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Auto",
            Self::Ratio16x9 => "16:9",
            Self::Ratio16x10 => "16:10",
            Self::Ratio4x3 => "4:3",
            Self::Ratio21x9 => "21:9",
            Self::Ratio1x1 => "1:1",
            Self::Fill => "Fill",
        }
    }

    pub fn all() -> &'static [AspectRatio] {
        &[
            Self::Default,
            Self::Ratio16x9,
            Self::Ratio16x10,
            Self::Ratio4x3,
            Self::Ratio21x9,
            Self::Ratio1x1,
            Self::Fill,
        ]
    }

    pub fn next(self) -> Self {
        let all = Self::all();
        let idx = all.iter().position(|&r| r == self).unwrap_or(0);
        all[(idx + 1) % all.len()]
    }
}

/// Events emitted asynchronously by libvlc callbacks to the UI thread.
#[derive(Debug, Clone)]
pub enum PlayerEvent {
    StateChanged(PlaybackState),
    PositionChanged {
        time_us: i64,
        position: f64,
    },
    LengthChanged(i64),
    BufferingChanged(f32),
    RateChanged(f32),
    TracksChanged,
    EndOfStream,
    ErrorOccurred,
    VolumeChanged(f32),
    MuteChanged(bool),
    ScreenshotTaken(String),
}

/// Formats microseconds as `M:SS` or `H:MM:SS`.
pub fn format_time_us(us: i64) -> String {
    let total_secs = (us.max(0)) / 1_000_000;
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let seconds = total_secs % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_time_cleanly() {
        assert_eq!(format_time_us(-500), "0:00");
        assert_eq!(format_time_us(0), "0:00");
        assert_eq!(format_time_us(65_000_000), "1:05");
        assert_eq!(format_time_us(3_723_000_000), "1:02:03");
    }

    #[test]
    fn track_label_combines_name_and_language() {
        let track = TrackInfo {
            id: "audio/1".into(),
            kind: TrackKind::Audio,
            name: "Stereo".into(),
            language: Some("eng".into()),
            description: None,
            selected: true,
        };
        assert_eq!(track.display_label(), "Stereo [eng]");
    }
}
