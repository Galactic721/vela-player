use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const MAX_RECENTS: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ThemePreference {
    #[default]
    Dark,
    System,
    Light,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub theme: ThemePreference,
    pub hardware_decoding: bool,
    pub resume_playback: bool,
    pub auto_load_siblings: bool,
    pub max_volume_percent: u32,
    pub default_volume_percent: u32,
    pub seek_step_seconds: u32,
    pub preferred_audio_lang: String,
    pub preferred_subtitle_lang: String,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: ThemePreference::Dark,
            hardware_decoding: true,
            resume_playback: true,
            auto_load_siblings: true,
            max_volume_percent: 150,
            default_volume_percent: 100,
            seek_step_seconds: 10,
            preferred_audio_lang: String::new(),
            preferred_subtitle_lang: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RecentEntry {
    pub location: String,
    pub title: String,
    pub last_position_us: i64,
    pub duration_us: i64,
    pub last_played_epoch_s: u64,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppState {
    pub preferences: Preferences,
    pub recents: Vec<RecentEntry>,
    pub resume_positions_us: HashMap<String, i64>,
}

impl AppState {
    pub fn config_path() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("vela").join("state.json"))
    }

    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        Self::load_from(&path)
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(raw) = std::fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(path) = Self::config_path() {
            let _ = self.save_to(&path);
        }
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(path, json)
    }

    pub fn record_playback(&mut self, location: &str, title: &str, pos_us: i64, duration_us: i64) {
        // Ignore tiny positions or finished videos (last 3% or < 5s) when resuming.
        let near_end = duration_us > 0 && pos_us > (duration_us as f64 * 0.97) as i64;
        if near_end || pos_us < 5_000_000 {
            self.resume_positions_us.remove(location);
        } else {
            self.resume_positions_us.insert(location.to_string(), pos_us);
        }

        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);

        self.recents.retain(|r| r.location != location);
        self.recents.insert(
            0,
            RecentEntry {
                location: location.to_string(),
                title: title.to_string(),
                last_position_us: if near_end { 0 } else { pos_us },
                duration_us,
                last_played_epoch_s: now,
            },
        );
        self.recents.truncate(MAX_RECENTS);
    }

    pub fn resume_position_for(&self, location: &str) -> Option<i64> {
        if !self.preferences.resume_playback {
            return None;
        }
        self.resume_positions_us.get(location).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resume_logic_skips_start_and_end() {
        let mut st = AppState::default();
        st.record_playback("/v.mp4", "v.mp4", 2_000_000, 100_000_000);
        assert_eq!(st.resume_position_for("/v.mp4"), None);

        st.record_playback("/v.mp4", "v.mp4", 45_000_000, 100_000_000);
        assert_eq!(st.resume_position_for("/v.mp4"), Some(45_000_000));

        st.record_playback("/v.mp4", "v.mp4", 98_500_000, 100_000_000);
        assert_eq!(st.resume_position_for("/v.mp4"), None);
    }

    #[test]
    fn roundtrip_save_and_load() {
        let tmp = std::env::temp_dir().join("vela-state-test.json");
        let mut st = AppState::default();
        st.preferences.seek_step_seconds = 15;
        st.record_playback("/a.mkv", "a.mkv", 30_000_000, 120_000_000);
        st.save_to(&tmp).unwrap();
        let loaded = AppState::load_from(&tmp);
        assert_eq!(loaded.preferences.seek_step_seconds, 15);
        assert_eq!(loaded.recents.len(), 1);
        let _ = std::fs::remove_file(&tmp);
    }
}
