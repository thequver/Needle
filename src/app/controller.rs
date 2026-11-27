use crate::{
    app::{
        cache,
        catalog::{self, Filter, Library, SavedSearch, Tab, BUILTIN_FILTERS},
        desktop::{self, Command, Dialog, DialogKind},
        index::{self, Snapshot},
        layout::{self, FOOTER, HEADER, ROW, TABLE_TOP},
        persistence,
        query::Options,
        results_table::TableAction,
        search::{self, Job, Results, Sort},
        view::{self, Focus, View},
        Config,
    },
    os::{
        clipboard::Clipboard,
        events::EventSink,
        input::{Input, Key, ModifiersState, NamedKey},
        runtime::Client,
        watch,
    },
    rendering::{canvas::Canvas, kolibri::ui::Interaction},
    ui::{editor::Editor, selection::Selection},
};
use embedded_graphics::geometry::{Point, Size};
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
#[derive(Debug)]
pub enum Event {
    Scanned(u64, Arc<Snapshot>),
    Cache(cache::Event),
    Progress(u64, usize, usize),
    Found(Results),
    Dirty,
    WatchError(String),
    WatchFailure(String),
    ActionDone(Result<desktop::Completed, String>, bool),
}
pub struct App {
    config: Config,
    proxy: EventSink<Event>,
    redraw_requested: std::cell::Cell<bool>,
    canvas: Canvas,
    query: Editor,
    selection: Selection,
    clipboard: Clipboard,
    menu: Option<Point>,
    dialog: Option<Dialog>,
    root: Editor,
    focus: Focus,
    modifiers: ModifiersState,
    pointer: Point,
    interaction: Interaction,
    pointer_down: bool,
    pointer_inside: bool,
    options: Options,
    sort: Sort,
    index: Arc<Snapshot>,
    results: Option<Results>,
    selected: usize,
    scroll: usize,
    status: String,
    scanning: bool,
    loading: bool,
    scanned_count: usize,
    scan_id: u64,
    scan_cancel: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
    tx: mpsc::Sender<Job>,
    search_due: Option<Instant>,
    search_pending: bool,
    watcher: Option<watch::Watch>,
    watch_dirty: Arc<AtomicBool>,
    dirty_at: Option<Instant>,
    help: bool,
    coverage: bool,
    help_offset: usize,
    last_click: Option<(usize, Instant)>,
    ime: String,
    library: Option<Library>,
    history_cursor: Option<usize>,
    remember_due: Option<Instant>,
    column_drag: Option<usize>,
    column_picker: Option<usize>,
    close_save_failed: bool,
    cache: Option<cache::Worker>,
    cache_error: Option<String>,
    settings_error: Option<String>,
    cached: bool,
    save_check: Instant,
    poll_due: Instant,
}
impl App {
    pub fn new(config: Config, proxy: EventSink<Event>) -> Self {
        let (tx, rx) = mpsc::channel::<Job>();
        let generation = Arc::new(AtomicU64::new(0));
        let token = generation.clone();
        let target = proxy.clone();
        std::thread::spawn(move || {
            while let Ok(mut job) = rx.recv() {
                while let Ok(newer) = rx.try_recv() {
                    job = newer;
                }
                if let Some(result) = search::execute(job, &token) {
                    if target.send_event(Event::Found(result)).is_err() {
                        break;
                    }
                }
            }
        });
        let sort = config.sort;
        let (cache, cache_error) = if config.memory_only {
            (None, None)
        } else {
            let target = proxy.clone();
            match cache::Worker::start(move |event| {
                let _ = target.send_event(Event::Cache(event));
            }) {
                Ok(worker) => (Some(worker), None),
                Err(e) => (None, Some(e)),
            }
        };
        Self {
            query: Editor::new(config.query.clone()),
            selection: Selection::default(),
            clipboard: Clipboard::default(),
            menu: None,
            dialog: None,
            root: Editor::new(super::config::root_text(&config.roots)),
            options: config.options,
            config,
            proxy,
            redraw_requested: std::cell::Cell::new(false),
            canvas: Canvas::new(),
            focus: Focus::Search,
            modifiers: ModifiersState::default(),
            pointer: Point::zero(),
            interaction: Interaction::None,
            pointer_down: false,
            pointer_inside: false,
            sort,
            index: Arc::new(Snapshot::default()),
            results: None,
            selected: 0,
            scroll: 0,
            status: "Starting".into(),
            scanning: false,
            loading: false,
            scanned_count: 0,
            scan_id: 0,
            scan_cancel: Arc::new(AtomicBool::new(false)),
            generation,
            tx,
            search_due: None,
            search_pending: false,
            watcher: None,
            watch_dirty: Arc::new(AtomicBool::new(false)),
            dirty_at: None,
            help: false,
            coverage: false,
            help_offset: 0,
            last_click: None,
            ime: String::new(),
            library: None,
            history_cursor: None,
            remember_due: None,
            column_drag: None,
            column_picker: None,
            close_save_failed: false,
            cache,
            cache_error,
            settings_error: None,
            cached: false,
            save_check: Instant::now() + Duration::from_secs(2),
            poll_due: Instant::now() + Duration::from_secs(60),
        }
    }
    fn snapshot(&self, name: String) -> SavedSearch {
        SavedSearch {
            name,
            query: self.query.text.clone(),
            options: self.options,
            filter: self.config.filter.clone(),
        }
    }
    fn remember_current(&mut self) {
        if super::query::Query::compile(&self.query.text, self.options).is_err() {
            return;
        }
        if self.history_cursor.is_some()
            || self.search_pending
            || self.results.as_ref().is_some_and(|r| r.error.is_some())
        {
            return;
        }
        let name = if self.query.text.trim().is_empty() {
            self.config
                .filter
                .as_ref()
                .map_or("Everything".to_owned(), |f| f.name.clone())
        } else {
            self.query
                .text
                .chars()
                .filter(|c| !c.is_control())
                .take(70)
                .collect()
        };
        let entry = self.snapshot(name);
        catalog::remember(&mut self.config.history, entry);
    }
    fn save_settings(&mut self) -> bool {
        if self.config.memory_only {
            return true;
        }
        self.remember_current();
        // Keep unfinished/invalid expressions in the editor, not in a TOML
        // document which would make the next launch fail validation.
        if super::query::Query::compile(&self.query.text, self.options).is_ok() {
            self.config.query = self.query.text.clone();
        } else if super::query::Query::compile(&self.config.query, self.options).is_err() {
            self.config.query.clear();
        }
        self.config.options = self.options;
        self.config.sort = self.sort;
        match persistence::save(&mut self.config) {
            Ok(()) => {
                self.close_save_failed = false;
                if self.settings_error.take().is_some() {
                    self.redraw();
                }
                true
            }
            Err(e) => {
                self.settings_error = Some(format!("Settings autosave: {e}"));
                self.redraw();
                false
            }
        }
    }
    fn cache_key(&mut self) -> Option<cache::Key> {
        self.cache.as_ref()?;
        match cache::Key::new(&self.config) {
            Ok(key) => Some(key),
            Err(e) => {
                self.cache_error = Some(e);
                None
            }
        }
    }
    fn restore_search(&mut self, saved: SavedSearch) {
        self.query = Editor::new(saved.query);
        self.options = saved.options;
        self.config.filter = saved.filter;
        self.library = None;
        self.focus = Focus::Search;
        self.schedule_search();
    }
    fn browse_history(&mut self, older: bool) {
        if self.config.history.is_empty() {
            return;
        }
        let index = match (self.history_cursor, older) {
            (Some(i), true) => (i + 1).min(self.config.history.len() - 1),
            (Some(i), false) => i.saturating_sub(1),
            (None, true) => {
                self.remember_current();
                usize::from(
                    self.config
                        .history
                        .first()
                        .is_some_and(|e| e.same_search(&self.snapshot(String::new())))
                        && self.config.history.len() > 1,
                )
            }
            (None, false) => 0,
        };
        let saved = self.config.history[index].clone();
        self.restore_search(saved);
        self.history_cursor = Some(index);
    }
    fn library_count(&self, tab: Tab) -> usize {
        match tab {
            Tab::History => self.config.history.len(),
            Tab::Bookmarks => self.config.bookmarks.len(),
            Tab::Filters => BUILTIN_FILTERS.len() + self.config.filters.len(),
        }
    }
    fn library_action(&mut self, action: catalog::Action) {
        match action {
            catalog::Action::Tab(tab) => {
                self.menu = None;
                self.library = Some(Library::new(tab));
            }
            catalog::Action::Close => self.library = None,
            catalog::Action::Page(delta) => {
                if let Some(library) = self.library {
                    let end = self.library_count(library.tab).saturating_sub(1);
                    self.library = Some(Library {
                        tab: library.tab,
                        offset: library.offset.saturating_add_signed(delta).min(end),
                    });
                }
            }
            catalog::Action::Apply(index) => {
                let Some(library) = self.library else {
                    return;
                };
                match library.tab {
                    Tab::Filters => {
                        self.config.filter = if index == 0 {
                            None
                        } else if index < BUILTIN_FILTERS.len() {
                            let (name, query) = BUILTIN_FILTERS[index];
                            Some(Filter {
                                name: name.into(),
                                query: query.into(),
                                options: Default::default(),
                            })
                        } else {
                            self.config
                                .filters
                                .get(index - BUILTIN_FILTERS.len())
                                .cloned()
                        };
                        self.library = None;
                        self.focus = Focus::Search;
                        self.schedule_search();
                    }
                    Tab::History | Tab::Bookmarks => {
                        let saved = if library.tab == Tab::History {
                            self.config.history.get(index)
                        } else {
                            self.config.bookmarks.get(index)
                        }
                        .cloned();
                        if let Some(saved) = saved {
                            self.restore_search(saved);
                            if library.tab == Tab::History {
                                self.history_cursor = Some(index);
                            }
                        }
                    }
                }
            }
            catalog::Action::Delete(index) => {
                if let Some(library) = self.library {
                    match library.tab {
                        Tab::History if index < self.config.history.len() => {
                            self.config.history.remove(index);
                            self.history_cursor = None;
                        }
                        Tab::Bookmarks if index < self.config.bookmarks.len() => {
                            self.config.bookmarks.remove(index);
                        }
                        Tab::Filters
                            if index >= BUILTIN_FILTERS.len()
                                && index - BUILTIN_FILTERS.len() < self.config.filters.len() =>
                        {
                            self.config.filters.remove(index - BUILTIN_FILTERS.len());
                        }
                        _ => {}
                    }
                    let end = self.library_count(library.tab).saturating_sub(1);
                    self.library = Some(Library {
                        tab: library.tab,
                        offset: library.offset.min(end),
                    });
                }
            }
            catalog::Action::Add(filter) => self.add_saved_search(filter),
            catalog::Action::ClearHistory => {
                self.config.history.clear();
                self.history_cursor = None;
                self.library = Some(Library::new(Tab::History));
            }
        }
        self.redraw();
    }
    fn add_saved_search(&mut self, filter: bool) {
        self.menu = None;
        if let Err(e) = super::query::Query::compile(&self.query.text, self.options) {
            self.status = e;
            self.redraw();
            return;
        }
        self.library = None;
        let name = if self.query.text.trim().is_empty() {
            "Everything".into()
        } else {
            self.query
                .text
                .chars()
                .filter(|c| !c.is_control())
                .take(70)
                .collect()
        };
        let mut editor = Editor::new(name);
        editor.select_all();
        self.dialog=Some(Dialog{kind:DialogKind::SaveSearch{filter},editor,message:if filter{"Saves the current search text/options as a filter, without nesting the selected filter."}else{"Bookmarks include search options and the currently selected filter."}.into(),busy:false});
        self.redraw();
    }
    fn confirm_saved_search(&mut self, filter: bool) {
        let Some(dialog) = self.dialog.as_ref() else {
            return;
        };
        let name = dialog.editor.text.trim().to_owned();
        let error = if name.is_empty()
            || name.chars().count() > 100
            || name.chars().any(char::is_control)
        {
            Some("Use 1..100 printable characters".to_owned())
        } else if if filter {
            self.config.filters.len()
        } else {
            self.config.bookmarks.len()
        } >= catalog::LIMIT
        {
            Some("Saved-search limit reached (100)".into())
        } else if if filter {
            self.config.filters.iter().any(|e| e.name == name)
        } else {
            self.config.bookmarks.iter().any(|e| e.name == name)
        } {
            Some("Name already exists; choose a different name".into())
        } else {
            None
        };
        if let Some(error) = error {
            if let Some(d) = self.dialog.as_mut() {
                d.message = error;
            }
            self.redraw();
            return;
        }
        if filter {
            self.config.filters.push(Filter {
                name,
                query: self.query.text.clone(),
                options: self.options,
            });
        } else {
            let saved = self.snapshot(name);
            self.config.bookmarks.push(saved);
        }
        self.dialog = None;
        self.status = "Added saved search; saved automatically beside the executable.".into();
        self.redraw();
    }

    fn redraw(&self) {
        self.redraw_requested.set(true);
    }
    fn schedule_search(&mut self) {
        self.history_cursor = None;
        self.remember_due = Some(Instant::now() + Duration::from_millis(1000));
        self.generation.fetch_add(1, Ordering::Relaxed);
        self.search_due = Some(Instant::now() + Duration::from_millis(60));
        self.search_pending = true;
        self.selected = 0;
        self.selection.clear();
        self.scroll = 0;
        self.last_click = None;
        self.redraw();
    }
    fn start_scan(&mut self) {
        self.loading = false;
        if self.config.all_drives {
            let previous = self.config.roots.clone();
            if let Err(error) = self.config.refresh_scope() {
                self.status = error;
                self.redraw();
                return;
            }
            self.root = Editor::new(super::config::root_text(&self.config.roots));
            if previous != self.config.roots {
                self.setup_watcher();
            }
        }
        self.scan_cancel.store(true, Ordering::Relaxed);
        self.scan_cancel = Arc::new(AtomicBool::new(false));
        self.scan_id += 1;
        let id = self.scan_id;
        self.scanning = true;
        self.poll_due = Instant::now() + Duration::from_secs(60);
        self.scanned_count = 0;
        self.status = "Scanning (old results remain usable)...".into();
        let done_proxy = self.proxy.clone();
        let progress_proxy = self.proxy.clone();
        index::spawn_scan(
            self.config.roots.clone(),
            self.config.excluded_mounts.clone(),
            self.scan_cancel.clone(),
            self.config.max_entries,
            move |snapshot| {
                let _ = done_proxy.send_event(Event::Scanned(id, Arc::new(snapshot)));
            },
            move |n, e| {
                let _ = progress_proxy.send_event(Event::Progress(id, n, e));
            },
        );
        self.redraw();
    }
    fn setup_watcher(&mut self) {
        self.watcher = None;
        // notify's recursive Linux backend cannot prune virtual/network mount
        // boundaries. Do not silently watch outside the chosen local scope.
        if cfg!(target_os = "linux")
            && self.config.all_drives
            && !self.config.excluded_mounts.is_empty()
            && self.config.watch
        {
            self.status = "Automatic 60-second refresh (virtual/network mounts excluded)".into();
            return;
        }
        if !self.config.watch {
            self.dirty_at = None;
            self.watch_dirty.store(false, Ordering::Relaxed);
            return;
        }
        let proxy = self.proxy.clone();
        match watch::start(&self.config.roots, self.watch_dirty.clone(), move |event| {
            let message = match event {
                watch::Event::Dirty => Event::Dirty,
                watch::Event::Error(e) => Event::WatchFailure(e),
            };
            let _ = proxy.send_event(message);
        }) {
            Ok((watcher, errors)) => {
                if errors.is_empty() {
                    self.watcher = Some(watcher);
                } else {
                    self.status = format!(
                        "Watch incomplete; automatic polling active: {}",
                        errors.join("; ")
                    );
                }
            }
            Err(e) => self.status = format!("Watch unavailable; automatic polling active: {e}"),
        }
    }
    fn all_drives(&mut self) {
        let mut candidate = self.config.clone();
        candidate.all_drives = true;
        match candidate.refresh_scope() {
            Ok(()) => {
                self.menu = None;
                self.config = candidate;
                self.root = Editor::new(super::config::root_text(&self.config.roots));
                self.focus = Focus::Search;
                self.setup_watcher();
                self.start_scan();
            }
            Err(error) => {
                self.status = error;
                self.redraw();
            }
        }
    }
    fn reset_search(&mut self) {
        self.config.filter = None;
        self.options = Default::default();
        self.history_cursor = None;
        self.status = "Search restrictions cleared; use Path for parent-folder matches".into();
        self.schedule_search();
    }
    fn coverage_lines(&self) -> Vec<String> {
        let mut lines = super::coverage::lines(&self.config, &self.index, self.scanning);
        if self.cached {
            lines.insert(1, "Saved database snapshot: live changes are watched while open; F5 / --refresh checks changes made while closed.".into());
        }
        lines.insert(
            1,
            format!(
                "Query: {:?} | {:?} | {} | case={} regex={}",
                self.query.text,
                self.options.kind,
                if self.options.path { "PATH" } else { "NAME" },
                self.options.case,
                self.options.regex
            ),
        );
        lines.insert(
            2,
            format!(
                "Filter: {}",
                self.config
                    .filter
                    .as_ref()
                    .map_or("Everything", |f| f.name.as_str())
            ),
        );
        lines
    }
    fn help_limit(&self) -> usize {
        view::help_scroll_limit(
            self.canvas.height,
            if self.coverage {
                Some(self.coverage_lines().len())
            } else {
                None
            },
        )
    }
    fn apply_root(&mut self) {
        if self.root.text.trim() == "*" {
            self.all_drives();
            return;
        }
        match super::config::parse_roots(&self.root.text) {
            Ok(roots) => {
                self.config.roots = roots;
                self.config.all_drives = false;
                self.config.excluded_mounts.clear();
                self.focus = Focus::Search;
                self.setup_watcher();
                self.start_scan();
            }
            Err(e) => {
                self.status = e;
                self.redraw();
            }
        }
    }
    fn row_count(&self) -> usize {
        self.results.as_ref().map_or(0, |r| r.rows.len())
    }
    fn visible_rows(&self) -> usize {
        layout::visible_rows(self.canvas.height)
    }
    fn ensure_selection(&mut self) {
        let n = self.row_count();
        self.selected = self.selected.min(n.saturating_sub(1));
        if self.selected < self.scroll {
            self.scroll = self.selected;
        }
        let visible = self.visible_rows();
        if self.selected >= self.scroll + visible {
            self.scroll = self.selected.saturating_sub(visible - 1);
        }
    }
    fn open_selected(&mut self, parent: bool) {
        if self.search_pending {
            self.status = "Wait for current search before opening a result".into();
            self.redraw();
            return;
        }
        let path = self
            .results
            .as_ref()
            .and_then(|r| r.rows.get(self.selected).map(|i| r.index.entries[i].path()));
        if let Some(path) = path {
            let path = if parent {
                path.parent().unwrap_or(&path).to_path_buf()
            } else {
                path
            };
            let target = self.proxy.clone();
            std::thread::spawn(move || {
                if let Err(e) = crate::os::files::open(&path) {
                    let _ = target.send_event(Event::WatchError(format!("Open failed: {e}")));
                }
            });
        }
    }
    fn selected_paths(&self) -> Vec<PathBuf> {
        self.results.as_ref().map_or_else(Vec::new, |r| {
            self.selection
                .rows
                .iter()
                .filter_map(|row| r.rows.get(row).map(|i| r.index.entries[i].path()))
                .collect()
        })
    }
    fn copy(&mut self, names: bool) -> bool {
        let text = if let Some(e) = self.editor_mut() {
            e.text[e.range()].to_string()
        } else {
            self.selected_paths()
                .iter()
                .map(|p| {
                    if names {
                        crate::os::paths::display(
                            p.file_name().map(std::path::Path::new).unwrap_or(p),
                        )
                        .into_owned()
                    } else {
                        crate::os::paths::display(p).into_owned()
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        if text.is_empty() {
            return false;
        }
        let outcome = self.clipboard.set_text(text);
        let copied = outcome.is_ok();
        self.status = match outcome {
            Ok(()) => "Copied to clipboard (OS clipboard/history may persist it)".into(),
            Err(e) => format!("Clipboard: {e}"),
        };
        self.redraw();
        copied
    }
    fn paste(&mut self) {
        if self.editor_mut().is_none() {
            self.status = "Focus a text field to paste".into();
            self.redraw();
            return;
        }
        let old = self.query.text.clone();
        match self.clipboard.get_text() {
            Ok(text) => {
                if let Some(e) = self.editor_mut() {
                    e.insert(&text);
                }
            }
            Err(e) => self.status = format!("Clipboard: {e}"),
        }
        if old != self.query.text {
            self.schedule_search();
        }
        self.redraw();
    }
    fn command(&mut self, command: Command) {
        self.menu = None;
        if self.search_pending {
            self.status = "Wait for the current search before acting on results".into();
            self.redraw();
            return;
        }
        match command {
            Command::Open => self.open_selected(false),
            Command::Parent => self.open_selected(true),
            Command::CopyPaths => {
                self.focus = Focus::List;
                self.copy(false);
            }
            Command::CopyNames => {
                self.focus = Focus::List;
                self.copy(true);
            }
            Command::SelectAll => {
                self.focus = Focus::List;
                self.selection.all(self.row_count());
            }
            Command::Rename => {
                let paths = self.selected_paths();
                if paths.iter().any(|p| self.config.roots.contains(p)) {
                    self.status = "Active index roots are protected from rename".into();
                } else if paths.len() != 1 {
                    self.status = "Select exactly one item to rename".into();
                } else {
                    let path = paths[0].clone();
                    let mut editor = Editor::new(
                        path.file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                    );
                    editor.select_all();
                    self.dialog = Some(Dialog {
                        kind: DialogKind::Rename(path),
                        editor,
                        message: String::new(),
                        busy: false,
                    });
                }
            }
            Command::Recycle => {
                let paths = self.selected_paths();
                if paths.iter().any(|p| self.config.roots.contains(p)) {
                    self.status="Active index roots are protected. Deselect the root before moving items to trash.".into();
                } else if paths.is_empty() {
                    self.status = "Select at least one item".into();
                } else {
                    self.dialog = Some(Dialog {
                        kind: DialogKind::Recycle(paths),
                        editor: Editor::default(),
                        message: "Nothing is changed until you explicitly confirm below.".into(),
                        busy: false,
                    });
                }
            }
            Command::Export => {
                if let Some(r) = &self.results {
                    let target = std::env::current_dir()
                        .unwrap_or_default()
                        .join("needle-results.csv");
                    let mut editor = Editor::new(crate::os::paths::display(&target).into_owned());
                    editor.select_all();
                    self.dialog=Some(Dialog{kind:DialogKind::Export{index:r.index.clone(),rows:Arc::from(r.rows.clone())},editor,message:"Spreadsheet-safe CSV. Only the destination you confirm will be written.".into(),busy:false});
                }
            }
        }
        self.redraw();
    }
    fn confirm_dialog(&mut self) {
        if let Some(Dialog {
            kind: DialogKind::SaveSearch { filter },
            ..
        }) = self.dialog.as_ref()
        {
            let filter = *filter;
            self.confirm_saved_search(filter);
            return;
        }

        let Some(dialog) = &mut self.dialog else {
            return;
        };
        if dialog.busy {
            return;
        }
        dialog.busy = true;
        dialog.message = "Working…".into();
        let kind = dialog.kind.clone();
        let text = dialog.editor.text.clone();
        let rescan = !matches!(kind, DialogKind::Export { .. });
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let result=std::panic::catch_unwind(||desktop::perform(kind,text)).unwrap_or_else(|_|Err("File operation aborted unexpectedly; inspect the selected paths before retrying".into()));
            let _ = proxy.send_event(Event::ActionDone(result, rescan));
        });
        self.redraw();
    }
    fn editor_mut(&mut self) -> Option<&mut Editor> {
        if self.help || self.library.is_some() || self.column_picker.is_some() {
            return None;
        }
        if let Some(dialog) = &mut self.dialog {
            return if dialog.has_input() {
                Some(&mut dialog.editor)
            } else {
                None
            };
        }
        match self.focus {
            Focus::Search => Some(&mut self.query),
            Focus::Root => Some(&mut self.root),
            Focus::List => None,
        }
    }
    fn key(&mut self, key: Key, text: Option<&str>) {
        if self.column_picker.is_some() {
            if key == Key::Named(NamedKey::Escape) {
                self.column_picker = None;
                self.redraw();
            }
            return;
        }
        let ctrl = self.modifiers.control_key();
        let shift = self.modifiers.shift_key();
        if self.help
            && self.coverage
            && ctrl
            && matches!(&key,Key::Character(c) if c.eq_ignore_ascii_case("c"))
        {
            let text = self.coverage_lines().join("\n");
            self.status = match self.clipboard.set_text(text) {
                Ok(()) => "Copied coverage report".into(),
                Err(e) => e,
            };
            self.redraw();
            return;
        }
        if self.help && key != Key::Named(NamedKey::F1) {
            let limit = self.help_limit();
            self.help_offset = self.help_offset.min(limit);
            match key {
                Key::Named(NamedKey::Escape) => self.help = false,
                Key::Named(NamedKey::ArrowDown) => {
                    self.help_offset = (self.help_offset + 1).min(limit)
                }
                Key::Named(NamedKey::PageDown) => {
                    self.help_offset = (self.help_offset + 10).min(limit)
                }
                Key::Named(NamedKey::ArrowUp) => {
                    self.help_offset = self.help_offset.saturating_sub(1)
                }
                Key::Named(NamedKey::PageUp) => {
                    self.help_offset = self.help_offset.saturating_sub(10)
                }
                Key::Named(NamedKey::Home) => self.help_offset = 0,
                Key::Named(NamedKey::End) => self.help_offset = limit,
                _ => {}
            }
            self.redraw();
            return;
        }
        if self.library.is_some() {
            match key {
                Key::Named(NamedKey::Escape) => self.library_action(catalog::Action::Close),
                Key::Named(NamedKey::PageDown) => self.library_action(catalog::Action::Page(10)),
                Key::Named(NamedKey::PageUp) => self.library_action(catalog::Action::Page(-10)),
                _ => {}
            }
            return;
        }
        let in_dialog = self.dialog.is_some();
        if !in_dialog {
            if self.modifiers.alt_key()
                && matches!(key, Key::Named(NamedKey::ArrowLeft | NamedKey::ArrowRight))
            {
                self.browse_history(key == Key::Named(NamedKey::ArrowLeft));
                return;
            }
            if ctrl {
                if let Key::Character(ref key) = key {
                    match key.to_lowercase().as_str() {
                        "i" => {
                            self.menu = None;
                            self.coverage = true;
                            self.help = true;
                            self.help_offset = 0;
                            self.redraw();
                            return;
                        }
                        "o" if shift => {
                            self.all_drives();
                            return;
                        }
                        "f" if shift => {
                            self.reset_search();
                            return;
                        }
                        "h" => {
                            self.remember_current();
                            self.library_action(catalog::Action::Tab(Tab::History));
                            return;
                        }
                        "b" => {
                            self.library_action(catalog::Action::Tab(Tab::Bookmarks));
                            return;
                        }
                        "d" => {
                            self.add_saved_search(shift);
                            return;
                        }
                        _ => {}
                    }
                }
            }
        }
        if in_dialog {
            if self.dialog.as_ref().is_some_and(|d| d.busy) {
                return;
            }
            match key {
                Key::Named(NamedKey::Enter) => {
                    self.confirm_dialog();
                    return;
                }
                Key::Named(NamedKey::Escape) => {
                    self.dialog = None;
                    self.redraw();
                    return;
                }
                Key::Named(
                    NamedKey::F1
                    | NamedKey::F2
                    | NamedKey::F5
                    | NamedKey::ArrowUp
                    | NamedKey::ArrowDown
                    | NamedKey::PageUp
                    | NamedKey::PageDown
                    | NamedKey::Tab,
                ) => return,
                _ => {}
            }
        }
        if self.menu.is_some() {
            self.menu = None;
            if key == Key::Named(NamedKey::Escape) {
                self.redraw();
                return;
            }
        }
        if !in_dialog && self.focus == Focus::List {
            if key == Key::Named(NamedKey::F2) {
                self.command(Command::Rename);
                return;
            }
            if key == Key::Named(NamedKey::Delete) {
                self.command(Command::Recycle);
                return;
            }
            if key == Key::Named(NamedKey::ContextMenu)
                || (shift && key == Key::Named(NamedKey::F10))
            {
                self.menu = Some(Point::new(24, TABLE_TOP + HEADER as i32 + 4));
                self.redraw();
                return;
            }
        }
        if ctrl {
            if let Key::Character(ref c) = key {
                match c.to_lowercase().as_str() {
                    "c" => {
                        self.copy(shift);
                        return;
                    }
                    "v" => {
                        self.paste();
                        return;
                    }
                    "x" if self.editor_mut().is_some() => {
                        if !self.copy(false) {
                            return;
                        }
                        let old = self.query.text.clone();
                        if let Some(e) = self.editor_mut() {
                            if !e.range().is_empty() {
                                e.insert("");
                            }
                        }
                        if old != self.query.text {
                            self.schedule_search();
                        }
                        self.redraw();
                        return;
                    }
                    "z" | "y" => {
                        let old = self.query.text.clone();
                        if let Some(e) = self.editor_mut() {
                            if c.eq_ignore_ascii_case("y") || shift {
                                e.redo();
                            } else {
                                e.undo();
                            }
                        }
                        if old != self.query.text {
                            self.schedule_search();
                        }
                        self.redraw();
                        return;
                    }
                    "e" if !in_dialog => {
                        self.command(Command::Export);
                        return;
                    }
                    "l" | "f" | "o" if in_dialog => return,
                    _ => {}
                }
            }
        }
        if key == Key::Named(NamedKey::F1) {
            self.help = !self.help || self.coverage;
            self.coverage = false;
            self.help_offset = 0;
            self.redraw();
            return;
        }
        if self.help {
            if key == Key::Named(NamedKey::Escape) {
                self.help = false;
                self.redraw();
            }
            return;
        }
        if key == Key::Named(NamedKey::F5) {
            self.start_scan();
            return;
        }
        if ctrl {
            if let Key::Character(ref s) = key {
                match s.to_lowercase().as_str() {
                    "l" | "f" => {
                        self.focus = Focus::Search;
                        self.query.select_all();
                        self.redraw();
                        return;
                    }
                    "o" => {
                        self.focus = Focus::Root;
                        self.root.select_all();
                        self.redraw();
                        return;
                    }
                    "a" => {
                        if self.focus == Focus::List && !in_dialog {
                            self.selection.all(self.row_count());
                        } else if let Some(e) = self.editor_mut() {
                            e.select_all();
                        }
                        self.redraw();
                        return;
                    }
                    _ => {}
                }
            }
        }
        let old_query = self.query.text.clone();
        let list_nav = matches!(
            key,
            Key::Named(
                NamedKey::ArrowUp
                    | NamedKey::ArrowDown
                    | NamedKey::PageUp
                    | NamedKey::PageDown
                    | NamedKey::Home
                    | NamedKey::End
            )
        );
        match key {
            Key::Named(NamedKey::Escape) => {
                self.focus = Focus::Search;
                self.query.select_all();
                self.query.insert("");
                self.ime.clear();
            }
            Key::Named(NamedKey::Tab) => {
                self.focus = match (self.focus, shift) {
                    (Focus::Root, false) | (Focus::List, true) => Focus::Search,
                    (Focus::Search, false) | (Focus::Root, true) => Focus::List,
                    _ => Focus::Root,
                };
            }
            Key::Named(NamedKey::Enter) => {
                if self.focus == Focus::Root {
                    self.apply_root();
                } else {
                    self.open_selected(ctrl);
                }
            }
            Key::Named(NamedKey::ArrowDown) => {
                self.focus = Focus::List;
                self.selected = (self.selected + 1).min(self.row_count().saturating_sub(1));
                self.ensure_selection();
            }
            Key::Named(NamedKey::ArrowUp) => {
                self.focus = Focus::List;
                self.selected = self.selected.saturating_sub(1);
                self.ensure_selection();
            }
            Key::Named(NamedKey::PageDown) => {
                self.focus = Focus::List;
                self.selected = self.selected.saturating_add(self.visible_rows());
                self.ensure_selection();
            }
            Key::Named(NamedKey::PageUp) => {
                self.focus = Focus::List;
                self.selected = self.selected.saturating_sub(self.visible_rows());
                self.ensure_selection();
            }
            Key::Named(NamedKey::Home) if self.focus == Focus::List && !in_dialog => {
                self.selected = 0;
                self.ensure_selection();
            }
            Key::Named(NamedKey::End) if self.focus == Focus::List && !in_dialog => {
                self.selected = self.row_count().saturating_sub(1);
                self.ensure_selection();
            }
            Key::Named(NamedKey::ArrowLeft) => {
                if let Some(e) = self.editor_mut() {
                    e.left(shift);
                }
            }
            Key::Named(NamedKey::ArrowRight) => {
                if let Some(e) = self.editor_mut() {
                    e.right(shift);
                }
            }
            Key::Named(NamedKey::Home) => {
                if let Some(e) = self.editor_mut() {
                    e.home(shift);
                }
            }
            Key::Named(NamedKey::End) => {
                if let Some(e) = self.editor_mut() {
                    e.end(shift);
                }
            }
            Key::Named(NamedKey::Backspace) => {
                if let Some(e) = self.editor_mut() {
                    e.backspace();
                }
            }
            Key::Named(NamedKey::Delete) => {
                if let Some(e) = self.editor_mut() {
                    e.delete();
                }
            }
            _ if !ctrl && !self.modifiers.alt_key() => {
                if let Some(text) = text {
                    if self.focus == Focus::List && !in_dialog {
                        self.focus = Focus::Search;
                    }
                    if let Some(e) = self.editor_mut() {
                        e.insert(text);
                    }
                }
            }
            _ => {}
        }
        if list_nav
            && !in_dialog
            && self.focus == Focus::List
            && self.row_count() > 0
            && (!ctrl || shift)
        {
            self.selection.choose(self.selected, ctrl, shift);
        }
        if old_query != self.query.text {
            self.schedule_search();
        }
        self.redraw();
    }
    fn draw_frame(&mut self, size: Size) -> Result<&Canvas, String> {
        self.config.window = [size.width.max(860), size.height.max(420)];
        self.canvas.resize(size.width, size.height);
        let selected_path = self
            .results
            .as_ref()
            .and_then(|r| {
                r.rows
                    .get(self.selected)
                    .map(|i| crate::os::paths::display(&r.index.entries[i].path()).to_string())
            })
            .unwrap_or_default();
        let message =
            if let Some(error) = self.settings_error.as_ref().or(self.cache_error.as_ref()) {
                error.clone()
            } else if self.results.as_ref().is_some_and(|r| r.content_errors > 0) {
                let r = self.results.as_ref().unwrap();
                format!(
                    "INCOMPLETE: {} content reads skipped | {}",
                    r.content_errors,
                    r.samples.first().map_or("", String::as_str)
                )
            } else if !self.ime.is_empty() {
                format!("IME: {}", self.ime)
            } else if let Some(error) = self.results.as_ref().and_then(|r| r.error.as_ref()) {
                format!("Query error: {error}")
            } else {
                selected_path
            };
        let summary = if self.scanning {
            format!("Scanning: {} entries | {}", self.scanned_count, self.status)
        } else {
            format!(
                "{} results / {} indexed | {} ms{} | {}{}{}",
                self.row_count(),
                self.index.entries.len(),
                self.results.as_ref().map_or(0, |r| r.elapsed_ms),
                if self.search_pending {
                    " (search pending)"
                } else {
                    ""
                },
                self.status,
                if self.config.watch {
                    if self.watcher.is_some() {
                        " | auto refresh"
                    } else {
                        " | auto polling"
                    }
                } else {
                    " | manual refresh"
                },
                if self.index.truncated {
                    " | LIMIT REACHED"
                } else {
                    ""
                }
            )
        };
        let summary = format!(
            "{}{}{} | {} selected | {summary}",
            if self.config.memory_only {
                "RAM"
            } else {
                "auto"
            },
            if self.cached { " | saved database" } else { "" },
            self.config
                .filter
                .as_ref()
                .map_or(String::new(), |f| format!(" | {}", f.name)),
            self.selection.rows.len()
        );
        let summary = format!(
            "{summary}{}{}",
            self.settings_error
                .as_ref()
                .map_or(String::new(), |s| format!(" | {s}")),
            self.cache_error
                .as_ref()
                .map_or(String::new(), |s| format!(" | {s}"))
        );
        let summary = if !self.scanning && (self.index.errors > 0 || self.index.truncated) {
            format!(
                "INCOMPLETE: {} skipped{} | Ctrl+I coverage | {summary}",
                self.index.errors,
                if self.index.truncated {
                    " / ENTRY LIMIT"
                } else {
                    ""
                }
            )
        } else {
            summary
        };
        let empty_text = if self.scanning {
            "Scanning selected folders. Results appear when the scan completes."
        } else if self.search_pending {
            "Searching..."
        } else {
            "No matching files. Try another query or root folder."
        };
        let details = if self.help && self.coverage {
            Some(self.coverage_lines())
        } else {
            None
        };
        let details_ref = details
            .as_ref()
            .map(|v| v.iter().map(String::as_str).collect::<Vec<_>>());
        // Click/release are one-shot events. Hover and held-button state are
        // derived every frame, so asynchronous redraws cannot erase them or
        // replay a release into a control exposed by a closing menu.
        let interaction = match std::mem::replace(&mut self.interaction, Interaction::None) {
            Interaction::None if self.pointer_inside && self.column_drag.is_none() => {
                if self.pointer_down {
                    Interaction::Drag(self.pointer)
                } else {
                    Interaction::Hover(self.pointer)
                }
            }
            event => event,
        };
        let actions = view::draw(
            &mut self.canvas,
            View {
                query: &mut self.query,
                root: &mut self.root,
                options: &mut self.options,
                focus: self.focus,
                extend_selection: self.modifiers.shift_key(),
                results: self.results.as_ref(),
                selected: &mut self.selected,
                selection: &self.selection.rows,
                menu: self.menu,
                dialog: self.dialog.as_mut(),
                scroll: &mut self.scroll,
                sort: self.sort,
                message: &message,
                summary: &summary,
                empty_text,
                warning: self.index.truncated || self.index.errors > 0,
                details: details_ref.as_deref(),
                all_drives: self.config.all_drives,
                help: self.help,
                help_offset: self.help_offset,
                watch: &mut self.config.watch,
                columns: &self.config.columns,
                column_types: &self.config.column_types,
                column_picker: self.column_picker,
                library: self.library,
                history: &self.config.history,
                bookmarks: &self.config.bookmarks,
                filters: &self.config.filters,
                active_filter: self.config.filter.as_ref(),
            },
            interaction,
        )
        .map_err(|e| format!("Kolibri: {e:?}"))?;
        if let Some(column) = actions.pick_column {
            if let Some(slot) = self.column_picker.take() {
                self.config.column_types[slot] = column;
                self.redraw();
            }
        }
        if actions.close_columns {
            self.column_picker = None;
            self.redraw();
        }
        if let Some(focus) = actions.focus {
            self.focus = focus;
            self.redraw();
        }
        if actions.all_drives {
            self.all_drives();
        }
        if actions.watch_changed {
            self.setup_watcher();
        }
        if let Some(action) = actions.library {
            if matches!(action, catalog::Action::Tab(Tab::History)) {
                self.remember_current();
            }
            self.library_action(action);
        }
        if actions.rescan {
            self.start_scan();
        }
        if actions.options_changed {
            self.schedule_search();
        }
        match actions.table {
            Some(TableAction::ResizeStart(column)) => {
                self.column_drag = Some(column);
            }
            Some(TableAction::Sort(column)) => {
                self.sort = Sort {
                    column,
                    descending: self.sort.column == column && !self.sort.descending,
                };
                self.schedule_search();
            }
            Some(TableAction::Select(row)) => {
                self.selection.choose(
                    row,
                    self.modifiers.control_key(),
                    self.modifiers.shift_key(),
                );
                if !self.modifiers.control_key()
                    && !self.modifiers.shift_key()
                    && self.last_click.is_some_and(|(last, t)| {
                        last == row && t.elapsed() < Duration::from_millis(450)
                    })
                {
                    self.open_selected(false);
                    self.last_click = None;
                } else {
                    self.last_click = Some((row, Instant::now()));
                }
                self.redraw();
            }
            _ => {}
        }
        if actions.dismiss_menu {
            self.menu = None;
            self.redraw();
        }
        if let Some(command) = actions.command {
            self.command(command);
        }
        if actions.cancel {
            self.dialog = None;
            self.redraw();
        }
        if actions.confirm {
            self.confirm_dialog();
        }
        if actions.open {
            self.open_selected(false);
        }
        if actions.parent {
            self.open_selected(true);
        }
        Ok(&self.canvas)
    }
}

impl Client for App {
    type Message = Event;
    fn started(&mut self) {
        self.setup_watcher();
        if !self.config.refresh && !self.config.refresh_on_start {
            if let Some(key) = self.cache_key() {
                if let Some(cache) = &self.cache {
                    self.scan_id += 1;
                    self.loading = true;
                    self.status = "Loading saved database...".into();
                    cache.load(self.scan_id, key);
                    self.redraw();
                    return;
                }
            }
        }
        self.start_scan();
    }
    fn take_redraw_request(&self) -> bool {
        self.redraw_requested.replace(false)
    }
    fn draw(&mut self, size: Size) -> Result<&Canvas, String> {
        self.draw_frame(size)
    }
    fn message(&mut self, event: Event) {
        match event {
            Event::Scanned(id, index) if id == self.scan_id => {
                self.scanning = false;
                self.poll_due = Instant::now() + Duration::from_secs(60);
                self.status = format!(
                    "Scan {} ms, {} errors{}",
                    index.elapsed_ms,
                    index.errors,
                    index
                        .samples
                        .first()
                        .map(|s| format!(": {s}"))
                        .unwrap_or_default()
                );
                self.cached = false;
                if let Some(key) = self.cache_key() {
                    if let Some(cache) = &self.cache {
                        cache.save(key, index.clone());
                    }
                }
                self.index = index;
                self.schedule_search();
            }
            Event::Cache(cache::Event::Loaded(id, result))
                if id == self.scan_id && self.loading =>
            {
                self.loading = false;
                match result {
                    Ok(Some(index)) => {
                        self.index = index;
                        self.cached = true;
                        self.poll_due = Instant::now() + Duration::from_secs(60);
                        self.status =
                            "Database loaded. F5 checks changes made while closed.".into();
                        self.schedule_search();
                    }
                    missing => {
                        if let Err(error) = missing {
                            self.cache_error =
                                Some(format!("Database ignored; rebuilding: {error}"));
                        }
                        self.start_scan();
                    }
                }
            }
            Event::Cache(cache::Event::Saved(result)) => {
                self.cache_error = result.err().map(|e| format!("Index autosave: {e}"));
            }
            Event::Progress(id, n, e) if id == self.scan_id => {
                self.scanned_count = n;
                self.status = format!("{e} inaccessible/read errors");
            }
            Event::Found(result)
                if result.generation == self.generation.load(Ordering::Relaxed) =>
            {
                self.results = Some(result);
                self.search_pending = false;
                self.selected = 0;
                if self.row_count() > 0 {
                    self.selection.only(0);
                } else {
                    self.selection.clear();
                }
                self.scroll = 0;
                self.last_click = None;
            }
            Event::Dirty => {
                self.dirty_at = Some(Instant::now() + Duration::from_millis(750));
            }
            Event::ActionDone(result, rescan) => match result {
                Ok(done) => {
                    self.status = done.message;
                    self.dialog = None;
                    if done.rescan {
                        self.start_scan();
                    }
                }
                Err(e) => {
                    if let Some(d) = &mut self.dialog {
                        d.busy = false;
                        d.message = e.clone();
                    }
                    self.status = e;
                    if rescan {
                        self.start_scan();
                    }
                }
            },
            Event::WatchError(e) => {
                self.status = e;
            }
            Event::WatchFailure(e) => {
                self.watcher = None;
                self.poll_due = Instant::now() + Duration::from_secs(60);
                self.status = format!("Watch unavailable; automatic polling active: {e}");
            }
            _ => {}
        }
        self.redraw();
    }
    fn input(&mut self, event: Input) -> bool {
        let event = if let Input::PixelScroll(p) = event {
            Input::Scroll((p / ROW as f64) as f32)
        } else {
            event
        };
        match event {
            Input::Close => {
                if self.dialog.as_ref().is_some_and(|d| d.busy) {
                    self.status =
                        "Wait for the active file operation to finish before closing".into();
                    self.redraw();
                    return false;
                }
                let discard = self.close_save_failed;
                if !self.config.memory_only && !self.save_settings() && !discard {
                    self.close_save_failed = true;
                    self.status = format!(
                        "Not saved; close again to discard changes | {}",
                        self.settings_error.as_deref().unwrap_or(&self.status)
                    );
                    self.redraw();
                    return false;
                }
                self.scan_cancel.store(true, Ordering::Relaxed);
                self.generation.fetch_add(1, Ordering::Relaxed);
                return true;
            }
            Input::Repaint => self.redraw(),
            Input::ModifiersChanged(m) => self.modifiers = m,
            Input::Key { key, text } => self.key(key, text.as_deref()),
            Input::Commit(text) => {
                let old = self.query.text.clone();
                if let Some(e) = self.editor_mut() {
                    e.insert(&text);
                }
                self.ime.clear();
                if old != self.query.text {
                    self.schedule_search();
                }
                self.redraw();
            }
            Input::Preedit(text) => {
                self.ime = text;
                self.redraw();
            }
            Input::CursorEntered => {
                self.pointer_inside = true;
                self.redraw();
            }
            Input::CursorLeft => {
                self.pointer_inside = false;
                self.interaction = Interaction::None;
                self.redraw();
            }
            Input::CursorMoved(position) => {
                self.pointer = position;
                self.pointer_inside = position.x >= 0
                    && position.y >= 0
                    && (self.canvas.width == 0
                        || (position.x < self.canvas.width as i32
                            && position.y < self.canvas.height as i32));
                if let Some(column) = self.column_drag {
                    let width = self.canvas.width as i32;
                    if width > 0 {
                        // Enforce both the on-screen 60px minimum and TOML's 60-per-mille gaps.
                        let gap = ((60_000 + width - 1) / width).max(60);
                        let lo = if column == 0 {
                            0
                        } else {
                            self.config.columns[column - 1] as i32
                        } + gap;
                        let hi = if column == 2 {
                            1000 - (12_000 + width - 1) / width
                        } else {
                            self.config.columns[column + 1] as i32
                        } - gap;
                        if lo <= hi {
                            self.config.columns[column] =
                                (position.x.saturating_mul(1000) / width).clamp(lo, hi) as u16;
                        }
                    }
                    self.interaction = Interaction::None;
                    self.redraw();
                    return false;
                }
                self.interaction = if !self.pointer_inside {
                    Interaction::None
                } else if self.pointer_down {
                    Interaction::Drag(self.pointer)
                } else {
                    Interaction::Hover(self.pointer)
                };
                self.redraw();
            }
            Input::LeftButton(down) => {
                self.pointer_down = down;
                if !down && self.column_drag.take().is_some() {
                    self.interaction = Interaction::None;
                    self.redraw();
                    return false;
                }
                if !self.pointer_inside {
                    self.interaction = Interaction::None;
                    self.redraw();
                    return false;
                }
                if self.help {
                    if !self.pointer_down {
                        self.help = false;
                    }
                    self.interaction = Interaction::None;
                } else {
                    self.interaction = if self.pointer_down {
                        Interaction::Click(self.pointer)
                    } else {
                        Interaction::Release(self.pointer)
                    };
                }
                self.redraw();
            }
            Input::RightRelease
                if self.dialog.is_none() && self.library.is_none() && !self.help =>
            {
                let y = self.pointer.y;
                if (TABLE_TOP..TABLE_TOP + HEADER as i32).contains(&y)
                    && self.pointer.x >= 0
                    && self.pointer.x < self.canvas.width as i32 - 12
                {
                    let cuts = layout::column_cuts(self.canvas.width as i32, &self.config.columns);
                    self.column_picker = Some(
                        (1..4)
                            .find(|i| self.pointer.x < cuts[*i])
                            .map_or(3, |i| i - 1),
                    );
                    self.menu = None;
                    self.interaction = Interaction::None;
                }
                if self.column_picker.is_none()
                    && y >= TABLE_TOP + HEADER as i32
                    && y < (self.canvas.height as i32 - FOOTER)
                    && self.pointer.x < self.canvas.width as i32 - 12
                {
                    let row = self.scroll + ((y - TABLE_TOP - HEADER as i32) / ROW as i32) as usize;
                    if row < self.row_count() && row < self.scroll + self.visible_rows() {
                        self.selected = row;
                        if !self.selection.rows.contains(&row) {
                            self.selection.only(row);
                        }
                        self.focus = Focus::List;
                        self.menu = Some(self.pointer);
                        self.interaction = Interaction::None;
                    }
                }
                self.redraw();
            }
            Input::Scroll(amount) if self.help => {
                let limit = self.help_limit();
                self.help_offset = (self.help_offset.min(limit) as i64 - amount as i64)
                    .clamp(0, limit as i64) as usize;
                self.redraw();
            }
            Input::Scroll(amount) if self.library.is_some() => {
                self.library_action(catalog::Action::Page(-(amount as isize)))
            }
            Input::Scroll(amount)
                if self.dialog.is_none()
                    && self.menu.is_none()
                    && self.column_picker.is_none()
                    && !self.help =>
            {
                self.scroll = (self.scroll as i64 - amount as i64).max(0) as usize;
                self.scroll = self
                    .scroll
                    .min(self.row_count().saturating_sub(self.visible_rows()));
                self.redraw();
            }
            Input::DroppedFile(path) => {
                self.root = Editor::new(crate::os::paths::display(&path).to_string());
                self.apply_root();
            }
            Input::Focused(false) => {
                self.pointer_inside = false;
                self.pointer_down = false;
                self.column_drag = None;
                self.interaction = Interaction::None;
                self.modifiers = ModifiersState::default();
                self.redraw();
            }
            _ => {}
        }
        false
    }
    fn tick(&mut self) -> Option<Instant> {
        let now = Instant::now();
        if self.search_due.is_some_and(|t| t <= now) {
            self.search_due = None;
            let _ = self.tx.send(Job {
                generation: self.generation.load(Ordering::Relaxed),
                index: self.index.clone(),
                text: self.query.text.clone(),
                filter: self
                    .config
                    .filter
                    .as_ref()
                    .map(|f| (f.query.clone(), f.options)),
                options: self.options,
                content_limit: self.config.content_limit,
                sort: self.sort,
            });
        }
        if self.dirty_at.is_some_and(|t| t <= now) && !self.scanning && !self.loading {
            self.dirty_at = None;
            self.watch_dirty.store(false, Ordering::Relaxed);
            self.start_scan();
        }
        if self.remember_due.is_some_and(|t| t <= now) {
            if self.search_pending {
                self.remember_due = Some(now + Duration::from_millis(200));
            } else {
                self.remember_due = None;
                self.remember_current();
            }
        }
        if !self.config.memory_only && self.save_check <= now {
            self.save_check = now + Duration::from_secs(2);
            self.save_settings();
        }
        if self.config.watch
            && self.watcher.is_none()
            && self.poll_due <= now
            && !self.scanning
            && !self.loading
        {
            self.start_scan();
        }
        self.search_due
            .into_iter()
            .chain(self.remember_due)
            .chain(self.dirty_at.filter(|_| !self.scanning && !self.loading))
            .chain((!self.config.memory_only).then_some(self.save_check))
            .chain(
                (self.config.watch && self.watcher.is_none() && !self.scanning && !self.loading)
                    .then_some(self.poll_due),
            )
            .min()
    }
}
impl Drop for App {
    fn drop(&mut self) {
        self.scan_cancel.store(true, Ordering::Relaxed);
        self.generation.fetch_add(1, Ordering::Relaxed);
    }
}
