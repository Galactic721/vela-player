use std::path::{Path, PathBuf};

/// Supported local media file extensions for folder discovery & drag-and-drop.
pub const MEDIA_EXTENSIONS: &[&str] = &[
    "mp4", "mkv", "webm", "avi", "mov", "m4v", "wmv", "flv", "ts", "m2ts", "mpg", "mpeg", "ogv",
    "mp3", "flac", "ogg", "opus", "m4a", "wav", "aac", "wma",
];

/// Supported external subtitle file extensions.
pub const SUBTITLE_EXTENSIONS: &[&str] = &["srt", "ass", "ssa", "vtt", "sub", "idx"];

pub fn is_media_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| MEDIA_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

pub fn is_subtitle_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|ext| SUBTITLE_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlaylistItem {
    /// Local file path or URL string.
    pub location: String,
    pub title: String,
    pub is_local: bool,
}

impl PlaylistItem {
    pub fn from_path(path: impl AsRef<Path>) -> Self {
        let path = path.as_ref();
        let title = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("Untitled")
            .to_string();
        Self {
            location: path.to_string_lossy().into_owned(),
            title,
            is_local: true,
        }
    }

    pub fn from_url(url: impl Into<String>) -> Self {
        let location = url.into();
        let title = location
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or(&location)
            .to_string();
        Self {
            location,
            title,
            is_local: false,
        }
    }
}

/// Simple ordered playback queue.
#[derive(Debug, Default, Clone)]
pub struct Playlist {
    items: Vec<PlaylistItem>,
    current: Option<usize>,
}

impl Playlist {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn items(&self) -> &[PlaylistItem] {
        &self.items
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn current_index(&self) -> Option<usize> {
        self.current
    }

    pub fn current_item(&self) -> Option<&PlaylistItem> {
        self.current.and_then(|i| self.items.get(i))
    }

    pub fn push(&mut self, item: PlaylistItem) -> usize {
        self.items.push(item);
        self.items.len() - 1
    }

    pub fn set_current(&mut self, index: usize) -> Option<&PlaylistItem> {
        if index < self.items.len() {
            self.current = Some(index);
            self.items.get(index)
        } else {
            None
        }
    }

    pub fn replace_with_siblings(&mut self, path: &Path) -> Option<&PlaylistItem> {
        self.items.clear();
        let mut siblings = discover_siblings(path);
        if siblings.is_empty() {
            siblings.push(path.to_path_buf());
        }
        let target = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        let mut selected_idx = 0;
        for (i, sib) in siblings.iter().enumerate() {
            if sib.canonicalize().unwrap_or_else(|_| sib.clone()) == target {
                selected_idx = i;
            }
            self.items.push(PlaylistItem::from_path(sib));
        }
        self.current = Some(selected_idx);
        self.current_item()
    }

    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Option<&PlaylistItem> {
        let next_idx = self.current? + 1;
        if next_idx < self.items.len() {
            self.current = Some(next_idx);
            self.items.get(next_idx)
        } else {
            None
        }
    }

    pub fn previous(&mut self) -> Option<&PlaylistItem> {
        let cur = self.current?;
        if cur > 0 {
            self.current = Some(cur - 1);
            self.items.get(cur - 1)
        } else {
            None
        }
    }

    pub fn remove(&mut self, index: usize) {
        if index >= self.items.len() {
            return;
        }
        self.items.remove(index);
        self.current = match self.current {
            Some(_) if self.items.is_empty() => None,
            Some(c) if index < c => Some(c - 1),
            Some(c) if index == c => Some(c.min(self.items.len() - 1)),
            other => other,
        };
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.current = None;
    }

    pub fn move_item(&mut self, from: usize, to: usize) {
        if from >= self.items.len() || to >= self.items.len() || from == to {
            return;
        }
        let item = self.items.remove(from);
        self.items.insert(to, item);
        if let Some(c) = self.current {
            self.current = Some(if c == from {
                to
            } else if from < c && c <= to {
                c - 1
            } else if to <= c && c < from {
                c + 1
            } else {
                c
            });
        }
    }
}

/// Discovers sibling media files in the same directory, sorted naturally by name.
pub fn discover_siblings(path: &Path) -> Vec<PathBuf> {
    let Some(parent) = path.parent() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file() && is_media_file(p))
        .collect();
    files.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn queue_navigation_and_reorder() {
        let mut q = Playlist::new();
        q.push(PlaylistItem::from_url("https://example.com/a.mp4"));
        q.push(PlaylistItem::from_url("https://example.com/b.mp4"));
        q.push(PlaylistItem::from_url("https://example.com/c.mp4"));
        q.set_current(0);
        assert_eq!(q.current_item().unwrap().title, "a.mp4");
        assert_eq!(q.next().unwrap().title, "b.mp4");
        q.move_item(1, 2);
        assert_eq!(q.current_index(), Some(2));
        assert_eq!(q.current_item().unwrap().title, "b.mp4");
        assert_eq!(q.previous().unwrap().title, "c.mp4");
        q.remove(0);
        assert_eq!(q.current_index(), Some(0));
    }

    #[test]
    fn extension_detection() {
        assert!(is_media_file(Path::new("movie.MKV")));
        assert!(is_subtitle_file(Path::new("subs.srt")));
        assert!(!is_media_file(Path::new("notes.txt")));
    }
}
