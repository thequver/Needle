use super::{
    catalog::{Filter, SavedSearch, LIMIT},
    query::{Options, Query},
    search::Sort,
    Config,
};
use crate::os::portable::PortableFile;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
#[derive(Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct State {
    version: u32,
    roots: Vec<PathBuf>,
    all_drives: bool,
    query: String,
    options: Options,
    watch: bool,
    refresh_on_start: bool,
    max_entries: usize,
    content_limit: usize,
    history: Vec<SavedSearch>,
    bookmarks: Vec<SavedSearch>,
    filters: Vec<Filter>,
    filter: Option<Filter>,
    sort: Sort,
    columns: [u16; 3],
    column_types: [super::search::Column; 4],
    window: [u32; 2],
}
impl Default for State {
    fn default() -> Self {
        let mut state = Self::from_config(&Config::default());
        state.all_drives = false;
        state
    }
}
impl State {
    fn from_config(c: &Config) -> Self {
        Self {
            version: 2,
            roots: c.roots.clone(),
            all_drives: c.all_drives,
            query: c.query.clone(),
            options: c.options,
            watch: c.watch,
            refresh_on_start: c.refresh_on_start,
            max_entries: c.max_entries,
            content_limit: c.content_limit,
            history: c.history.clone(),
            bookmarks: c.bookmarks.clone(),
            filters: c.filters.clone(),
            filter: c.filter.clone(),
            sort: c.sort,
            columns: c.columns,
            column_types: c.column_types,
            window: c.window,
        }
    }
    fn validate(&self) -> Result<(), String> {
        if self.version != 2 {
            return Err("Unsupported needle.toml schema version; expected 2 (automatic migration is disabled)".into());
        }
        if !(1024 * 1024..=256 * 1024 * 1024).contains(&self.content_limit) {
            return Err("Content limit must be 1..256 MiB".into());
        }
        if self.roots.is_empty() || self.roots.len() > 64 || self.max_entries == 0 {
            return Err("Invalid roots or entry cap in needle.toml".into());
        }
        if self.window[0] < 860
            || self.window[1] < 420
            || self.window[0] as u64 * self.window[1] as u64 > 40_000_000
        {
            return Err("Invalid window size in needle.toml".into());
        }
        if self.columns.iter().any(|v| !(60..=940).contains(v))
            || self.columns.windows(2).any(|x| x[1] < x[0] + 60)
        {
            return Err("Invalid column positions in needle.toml".into());
        }
        if self.history.len() > LIMIT || self.bookmarks.len() > LIMIT || self.filters.len() > LIMIT
        {
            return Err("Too many saved searches (maximum 100 per list)".into());
        }
        Query::compile(&self.query, self.options)?;
        for entry in self.history.iter().chain(&self.bookmarks) {
            valid_name(&entry.name)?;
            Query::compile(&entry.query, entry.options)?;
            if let Some(filter) = &entry.filter {
                valid_filter(filter)?;
            }
        }
        for filter in &self.filters {
            valid_filter(filter)?;
        }
        if let Some(filter) = &self.filter {
            valid_filter(filter)?;
        }
        Ok(())
    }
}
fn valid_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
        Err("Saved-search names must contain 1..100 printable characters".into())
    } else {
        Ok(())
    }
}
pub fn valid_filter(filter: &Filter) -> Result<(), String> {
    valid_name(&filter.name)?;
    Query::compile(&filter.query, filter.options)?;
    Ok(())
}
pub fn load() -> Result<Config, String> {
    let file = PortableFile::beside_executable()?;
    let Some(bytes) = file.contents() else {
        return Ok(Config {
            portable: Some(file),
            ..Config::default()
        });
    };
    let text = std::str::from_utf8(bytes).map_err(|_| "needle.toml must be UTF-8")?;
    let state: State = toml::from_str(text).map_err(|e| format!("needle.toml: {e}"))?;
    state.validate()?;
    Ok(Config {
        roots: state
            .roots
            .into_iter()
            .map(|p| {
                if p.is_absolute() {
                    p
                } else {
                    file.directory().join(p)
                }
            })
            .collect(),
        all_drives: state.all_drives,
        query: state.query,
        options: state.options,
        watch: state.watch,
        refresh_on_start: state.refresh_on_start,
        max_entries: state.max_entries,
        content_limit: state.content_limit,
        history: state.history,
        bookmarks: state.bookmarks,
        filters: state.filters,
        filter: state.filter,
        sort: state.sort,
        columns: state.columns,
        column_types: state.column_types,
        window: state.window,
        portable: Some(file),
        ..Config::default()
    })
}
pub fn save(config: &mut Config) -> Result<(), String> {
    if config.memory_only {
        return Err("Persistence disabled by --memory-only".into());
    }
    let state = State::from_config(config);
    state.validate()?;
    let text = toml::to_string_pretty(&state).map_err(|e| e.to_string())?;
    if let Some(file) = config.portable.as_mut() {
        file.save(&text)
    } else {
        let mut file = PortableFile::beside_executable()?;
        file.save(&text)?;
        config.portable = Some(file);
        Ok(())
    }
}
