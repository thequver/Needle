use super::query::Options;
use serde::{Deserialize, Serialize};

pub const LIMIT: usize = 100;
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Filter {
    pub name: String,
    pub query: String,
    #[serde(default)]
    pub options: Options,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedSearch {
    pub name: String,
    pub query: String,
    #[serde(default)]
    pub options: Options,
    #[serde(default)]
    pub filter: Option<Filter>,
}
impl SavedSearch {
    pub fn same_search(&self, other: &Self) -> bool {
        self.query == other.query && self.options == other.options && self.filter == other.filter
    }
}
pub fn remember(history: &mut Vec<SavedSearch>, entry: SavedSearch) {
    if entry.query.trim().is_empty() && entry.filter.is_none() {
        return;
    }
    history.retain(|old| !old.same_search(&entry));
    history.insert(0, entry);
    history.truncate(LIMIT);
}
pub const BUILTIN_FILTERS: [(&str, &str); 7] = [
    ("Everything", ""),
    ("Audio", "audio:"),
    ("Documents", "doc:"),
    ("Executables", "exe:"),
    ("Images", "image:"),
    ("Videos", "video:"),
    ("Archives", "zip:"),
];
pub const FILTER_DESCRIPTIONS: [&str; BUILTIN_FILTERS.len()] = [
    "No extra filter",
    "Audio extensions (MP3, WAV, FLAC, ...)",
    "Document extensions (PDF, TXT, DOCX, ...)",
    "Program and script extensions (EXE, BAT, SH, ...)",
    "Image extensions (PNG, JPG, SVG, ...)",
    "Video extensions (MP4, MKV, AVI, ...)",
    "Archive extensions (ZIP, 7Z, RAR, ...)",
];
pub fn active_filter_index(active: Option<&Filter>, custom: &[Filter]) -> Option<usize> {
    let Some(active) = active else {
        return Some(0);
    };
    BUILTIN_FILTERS
        .iter()
        .enumerate()
        .skip(1)
        .find(|(_, (name, query))| {
            active.name == *name && active.query == *query && active.options == Options::default()
        })
        .map(|(i, _)| i)
        .or_else(|| {
            custom
                .iter()
                .position(|f| f == active)
                .map(|i| i + BUILTIN_FILTERS.len())
        })
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    History,
    Bookmarks,
    Filters,
}
impl Tab {
    pub fn name(self) -> &'static str {
        match self {
            Self::History => "History",
            Self::Bookmarks => "Bookmarks",
            Self::Filters => "Filters",
        }
    }
}
#[derive(Clone, Copy)]
pub struct Library {
    pub tab: Tab,
    pub offset: usize,
}
impl Library {
    pub fn new(tab: Tab) -> Self {
        Self { tab, offset: 0 }
    }
}

#[derive(Clone, Copy)]
pub enum Action {
    Tab(Tab),
    Apply(usize),
    Delete(usize),
    Page(isize),
    Add(bool),
    ClearHistory,
    Close,
}
