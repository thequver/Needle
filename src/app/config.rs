use super::{
    catalog::{Filter, SavedSearch},
    query::Options,
    search::Sort,
};
use crate::os::portable::PortableFile;
use std::path::PathBuf;
#[derive(Debug, Clone)]
pub struct Config {
    pub roots: Vec<PathBuf>,
    pub all_drives: bool,
    pub excluded_mounts: Vec<PathBuf>,
    pub diagnose: Option<PathBuf>,
    pub query: String,
    pub options: Options,
    pub watch: bool,
    pub refresh: bool,
    pub refresh_on_start: bool,
    pub max_entries: usize,
    pub content_limit: usize,
    pub headless: bool,
    pub memory_only: bool,
    pub portable: Option<PortableFile>,
    pub history: Vec<SavedSearch>,
    pub bookmarks: Vec<SavedSearch>,
    pub filters: Vec<Filter>,
    pub filter: Option<Filter>,
    pub sort: Sort,
    pub columns: [u16; 3],
    pub column_types: [super::search::Column; 4],
    pub window: [u32; 2],
}
impl Default for Config {
    fn default() -> Self {
        let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        Self {
            roots: vec![home],
            all_drives: cfg!(windows),
            excluded_mounts: Vec::new(),
            diagnose: None,
            query: String::new(),
            options: Options::default(),
            watch: true,
            refresh: false,
            refresh_on_start: false,
            max_entries: 2_000_000,
            content_limit: crate::os::content::DEFAULT_LIMIT,
            headless: false,
            memory_only: false,
            portable: None,
            history: Vec::new(),
            bookmarks: Vec::new(),
            filters: Vec::new(),
            filter: None,
            sort: Sort::default(),
            columns: [350, 710, 820],
            column_types: [
                super::search::Column::Name,
                super::search::Column::Path,
                super::search::Column::Size,
                super::search::Column::Modified,
            ],
            window: [1100, 700],
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Roots {
    roots: Vec<PathBuf>,
}
pub fn parse_roots(text: &str) -> Result<Vec<PathBuf>, String> {
    if text.trim_start().starts_with('[') {
        let parsed: Roots = toml::from_str(&format!("roots = {}", text.trim()))
            .map_err(|e| format!("Root array: {e}"))?;
        super::index::normalize_roots(&parsed.roots)
    } else {
        super::index::normalize_roots(&[PathBuf::from(text)])
    }
}
pub fn root_text(roots: &[PathBuf]) -> String {
    if roots.len() == 1 {
        return crate::os::paths::display(&roots[0]).to_string();
    }
    toml::to_string(&Roots {
        roots: roots
            .iter()
            .map(|path| PathBuf::from(crate::os::paths::display(path).into_owned()))
            .collect(),
    })
    .ok()
    .and_then(|s| s.strip_prefix("roots = ").map(|s| s.trim().to_owned()))
    .unwrap_or_default()
}

impl Config {
    pub fn refresh_scope(&mut self) -> Result<(), String> {
        if self.all_drives {
            let scope = crate::os::roots::local()?;
            self.roots = super::index::normalize_discovered_roots(scope.roots)?;
            self.excluded_mounts = scope.excluded;
        } else {
            self.roots = super::index::normalize_roots(&self.roots)?;
            self.excluded_mounts.clear();
        }
        Ok(())
    }
}
