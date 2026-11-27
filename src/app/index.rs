mod name;
use name::{Arena, Name};

use std::{
    borrow::Cow,
    collections::HashSet,
    path::{Path, PathBuf},
    ptr::NonNull,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Instant,
};
use walkdir::WalkDir;

// Only the filename belongs to a file record. Directory identity and its
// Unicode-folded display spelling are shared by every child, including cache
// loads. Native OsStr storage keeps non-UTF8 Unix names and Windows WTF-16 intact.
#[derive(Debug)]
pub(super) struct Directory {
    path: Box<Path>,
    lower: Box<str>,
    overflow: Mutex<Vec<u64>>,
    names: Arc<Mutex<Arena>>,
}
impl Directory {
    pub(super) fn path(&self) -> &Path {
        &self.path
    }
    fn store(&self, value: u64) -> u32 {
        let mut values = self.overflow.lock().unwrap();
        let id = u32::try_from(values.len())
            .expect("More than four billion extended metadata values in one folder");
        values.push(value);
        id
    }
    fn load(&self, id: u32) -> u64 {
        self.overflow.lock().unwrap()[id as usize]
    }
}
// Typical files use four 32-bit property slots. Explicit validity/overflow bits
// retain every u64/i64 value; unusual sizes/timestamps live in the folder's
// sparse side table, never in magic sentinels or truncated integer casts.
const TIME_BASE: i64 = 1_577_836_800; // 2020-01-01; inline range ~1951..2088.
fn compact(value: Option<u64>, inline: Option<u32>, bit: u8, parent: &Directory) -> (u32, u8) {
    match value {
        None => (0, 0),
        Some(_) if inline.is_some() => (inline.unwrap(), bit),
        Some(value) => (parent.store(value), bit | (bit << 4)),
    }
}
fn compact_time(value: Option<i64>, bit: u8, parent: &Directory) -> (u32, u8) {
    let inline = value
        .and_then(|v| v.checked_sub(TIME_BASE))
        .and_then(|v| i32::try_from(v).ok())
        .map(|v| v as u32);
    compact(value.map(|v| v as u64), inline, bit, parent)
}

struct ParentKey(Arc<Directory>);
impl Eq for ParentKey {}
impl std::borrow::Borrow<Path> for ParentKey {
    fn borrow(&self) -> &Path {
        &self.0.path
    }
}
impl PartialEq for ParentKey {
    fn eq(&self, other: &Self) -> bool {
        self.0.path == other.0.path
    }
}

impl std::hash::Hash for ParentKey {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.0.path.hash(state);
    }
}
#[derive(Default)]
pub struct ParentPool {
    paths: HashSet<ParentKey>,
    names: Arc<Mutex<Arena>>,
}
impl ParentPool {
    pub(super) fn get(&mut self, path: &Path) -> Arc<Directory> {
        if let Some(parent) = self.paths.get(path) {
            return parent.0.clone();
        }
        let parent = Arc::new(Directory {
            path: path.into(),
            lower: path.to_string_lossy().to_lowercase().into_boxed_str(),
            overflow: Mutex::new(Vec::new()),
            names: self.names.clone(),
        });
        self.paths.insert(ParentKey(parent.clone()));
        parent
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Properties {
    pub size: Option<u64>,
    pub modified: Option<i64>,
    pub created: Option<i64>,
    pub accessed: Option<i64>,
    pub attributes: u32,
    pub is_dir: bool,
    pub is_link: bool,
}
#[derive(Debug, Clone)]
pub struct Entry {
    name: NonNull<u8>,
    parent: Arc<Directory>,
    size: u32,
    modified: u32,
    created: u32,
    accessed: u32,
    present: u8,
    pub attributes: u32,
    pub is_dir: bool,
    pub is_link: bool,
}
// SAFETY: name points into an immutable published arena region. parent retains
// that arena for the entire Entry lifetime, including clones and moves. Appends
// are serialized, never reallocate existing blocks and never overwrite a name.
unsafe impl Send for Entry {}
unsafe impl Sync for Entry {}

impl Entry {
    pub fn from_parts(path: PathBuf, p: Properties, parents: &mut ParentPool) -> Self {
        let name = path.file_name().unwrap_or(path.as_os_str());
        let parent = parents.get(path.parent().unwrap_or(Path::new("")));
        let (size, s) = compact(
            p.size,
            p.size.and_then(|n| u32::try_from(n).ok()),
            1,
            &parent,
        );
        let (modified, m) = compact_time(p.modified, 2, &parent);
        let (created, c) = compact_time(p.created, 4, &parent);
        let (accessed, a) = compact_time(p.accessed, 8, &parent);
        let name = parent.names.lock().unwrap().insert(name);
        Self {
            name,
            parent,
            size,
            modified,
            created,
            accessed,
            present: s | m | c | a,
            attributes: p.attributes,
            is_dir: p.is_dir,
            is_link: p.is_link,
        }
    }
    fn name_view(&self) -> Name<'_> {
        // SAFETY: construction pairs every name pointer with the owning parent.
        // The returned view borrows self, so the arena cannot be dropped first.
        unsafe { Name::from_ptr(self.name) }
    }
    pub fn name(&self) -> Cow<'_, str> {
        self.name_view().display()
    }
    pub fn name_lower(&self) -> &str {
        self.name_view().lower()
    }
    pub fn native_name(&self) -> Cow<'_, Path> {
        match self.name_view().native() {
            Cow::Borrowed(name) => Cow::Borrowed(Path::new(name)),
            Cow::Owned(name) => Cow::Owned(PathBuf::from(name)),
        }
    }
    pub(super) fn parent_path(&self) -> &Path {
        &self.parent.path
    }
    pub fn parent(&self) -> Cow<'_, str> {
        self.parent.path.to_string_lossy()
    }
    pub fn parent_lower(&self) -> &str {
        &self.parent.lower
    }
    // The separator also terminates Unicode lowercase context (e.g. Greek
    // final sigma) and numeric runs, so these pieces equal full-path lowercase.
    pub fn lower_path_parts(&self) -> [&str; 3] {
        let parent = &self.parent.lower;
        let separator = if parent.is_empty()
            || parent
                .chars()
                .next_back()
                .is_some_and(std::path::is_separator)
        {
            ""
        } else {
            std::path::MAIN_SEPARATOR_STR
        };
        [parent, separator, self.name_lower()]
    }
    pub fn cmp_path(&self, other: &Self) -> std::cmp::Ordering {
        let a = self.native_name();
        let b = other.native_name();
        self.parent
            .path
            .components()
            .chain(a.components())
            .cmp(other.parent.path.components().chain(b.components()))
    }
    pub fn path(&self) -> PathBuf {
        self.parent.path.join(self.name_view().native())
    }
    pub fn size(&self) -> Option<u64> {
        if self.present & 1 == 0 {
            None
        } else if self.present & 16 != 0 {
            Some(self.parent.load(self.size))
        } else {
            Some(self.size as u64)
        }
    }
    fn time(&self, value: u32, bit: u8) -> Option<i64> {
        if self.present & bit == 0 {
            None
        } else if self.present & (bit << 4) != 0 {
            Some(self.parent.load(value) as i64)
        } else {
            Some(TIME_BASE + value as i32 as i64)
        }
    }
    pub fn modified(&self) -> Option<i64> {
        self.time(self.modified, 2)
    }
    pub fn created(&self) -> Option<i64> {
        self.time(self.created, 4)
    }
    pub fn accessed(&self) -> Option<i64> {
        self.time(self.accessed, 8)
    }
    pub fn read(path: PathBuf) -> std::io::Result<Self> {
        let meta = std::fs::symlink_metadata(&path)?;
        Ok(Self::from_metadata(path, &meta))
    }
    // Standalone probes need no persistent pool. Scans use one shared pool.
    pub fn from_metadata(path: PathBuf, meta: &std::fs::Metadata) -> Self {
        Self::from_metadata_in(path, meta, &mut ParentPool::default())
    }
    fn from_metadata_in(path: PathBuf, meta: &std::fs::Metadata, parents: &mut ParentPool) -> Self {
        let p = Properties {
            is_dir: meta.is_dir(),
            is_link: meta.file_type().is_symlink(),
            size: meta.is_file().then_some(meta.len()),
            modified: meta
                .modified()
                .ok()
                .map(|t| chrono::DateTime::<chrono::Utc>::from(t).timestamp()),
            created: meta
                .created()
                .ok()
                .map(|t| chrono::DateTime::<chrono::Utc>::from(t).timestamp()),
            accessed: meta
                .accessed()
                .ok()
                .map(|t| chrono::DateTime::<chrono::Utc>::from(t).timestamp()),
            attributes: crate::os::metadata::attributes(meta, &path),
        };
        Self::from_parts(path, p, parents)
    }
    // Windows enumeration already supplies metadata. Never reopen every child.
    fn from_listing(entry: walkdir::DirEntry, parents: &mut ParentPool) -> (Self, Option<String>) {
        match entry.metadata() {
            Ok(meta) => (
                Self::from_metadata_in(entry.into_path(), &meta, parents),
                None,
            ),
            Err(error) => {
                // Keep listed identity/type when metadata is unavailable.
                let kind = entry.file_type();
                let path = entry.into_path();
                let warning = format!(
                    "{}: metadata unavailable; listed name/type retained: {error}",
                    crate::os::paths::display(&path)
                );
                let p = Properties {
                    is_dir: kind.is_dir(),
                    is_link: kind.is_symlink(),
                    attributes: if kind.is_dir() {
                        0x10
                    } else if kind.is_symlink() {
                        0x400
                    } else {
                        0
                    },
                    ..Properties::default()
                };
                (Self::from_parts(path, p, parents), Some(warning))
            }
        }
    }
}
#[derive(Debug, Default)]
pub struct Snapshot {
    pub coverage: Vec<RootCoverage>,
    pub entries: Vec<Entry>,
    pub errors: usize,
    pub samples: Vec<String>,
    pub elapsed_ms: u128,
    pub truncated: bool,
}
impl Snapshot {
    pub fn payload_bytes(&self) -> usize {
        let mut directories = std::collections::HashSet::new();
        let mut arenas = std::collections::HashSet::new();
        let mut bytes = self.entries.capacity() * std::mem::size_of::<Entry>();
        for entry in &self.entries {
            if arenas.insert(Arc::as_ptr(&entry.parent.names)) {
                bytes += std::mem::size_of::<Mutex<Arena>>()
                    + entry.parent.names.lock().unwrap().storage_bytes();
            }
            if directories.insert(Arc::as_ptr(&entry.parent)) {
                bytes += std::mem::size_of::<Directory>()
                    + entry.parent.path.as_os_str().as_encoded_bytes().len()
                    + entry.parent.lower.len()
                    + entry.parent.overflow.lock().unwrap().capacity() * 8;
            }
        }
        bytes
    }
}
pub fn normalize_roots(roots: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    for root in roots {
        let path = root
            .canonicalize()
            .map_err(|e| format!("{}: {e}", crate::os::paths::display(root)))?;
        if !out.contains(&path) {
            out.push(path);
        }
    }
    out.sort();
    let copy = out.clone();
    out.retain(|p| {
        !copy
            .iter()
            .any(|q| p != q && q.is_dir() && p.starts_with(q))
    });
    if out.is_empty() || out.len() > 64 {
        return Err("Choose between 1 and 64 roots".into());
    }
    Ok(out)
}

#[derive(Debug, Default)]
pub struct RootCoverage {
    pub root: PathBuf,
    pub entries: usize,
    pub errors: usize,
    pub started: bool,
    pub complete: bool,
}
// Discovered drives may be offline or inaccessible. Keep them in the plan so
// their failures are reported individually instead of hiding/aborting the scan.
pub fn normalize_discovered_roots(roots: Vec<PathBuf>) -> Result<Vec<PathBuf>, String> {
    let mut roots: Vec<_> = roots
        .into_iter()
        .map(|p| p.canonicalize().unwrap_or(p))
        .collect();
    roots.sort();
    roots.dedup();
    if roots.is_empty() || roots.len() > 64 {
        return Err("Choose between 1 and 64 roots".into());
    }
    Ok(roots)
}

pub fn scan_with_exclusions(
    roots: &[PathBuf],
    excluded: &[PathBuf],
    cancel: &AtomicBool,
    max_entries: usize,
    mut progress: impl FnMut(usize, usize),
) -> Option<Snapshot> {
    use std::collections::HashSet;
    let start = Instant::now();
    let mut index = Snapshot {
        coverage: roots
            .iter()
            .map(|p| RootCoverage {
                root: p.clone(),
                ..RootCoverage::default()
            })
            .collect(),
        ..Snapshot::default()
    };
    let mut last_progress = Instant::now();
    let mut parents = ParentPool::default();
    let excluded: HashSet<_> = excluded.iter().map(|p| p.as_path()).collect();
    let root_set: HashSet<_> = roots.iter().map(|p| p.as_path()).collect();
    let mut walkers: Vec<_> = roots
        .iter()
        .map(|root| {
            WalkDir::new(root)
                .follow_links(false)
                .max_open(16)
                .into_iter()
                .filter_entry(|entry| {
                    entry.depth() == 0
                        || (!excluded.contains(entry.path()) && !root_set.contains(entry.path()))
                })
        })
        .collect();
    // Round robin prevents a large first drive from consuming the entire cap
    // before another drive (for example D:\Apps) is ever visited.
    'scan: loop {
        let mut active = false;
        for (slot, walker) in walkers.iter_mut().enumerate() {
            if index.coverage[slot].complete {
                continue;
            }
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            index.coverage[slot].started = true;
            let Some(item) = walker.next() else {
                index.coverage[slot].complete = true;
                continue;
            };
            active = true;
            let (entry, error) = match item {
                Ok(entry) => {
                    let (entry, warning) = Entry::from_listing(entry, &mut parents);
                    (Some(entry), warning)
                }
                Err(error) => (None, Some(error.to_string())),
            };
            if let Some(entry) = entry {
                if index.entries.len() >= max_entries {
                    index.truncated = true;
                    break 'scan;
                }
                index.entries.push(entry);
                index.coverage[slot].entries += 1;
            }
            if let Some(error) = error {
                index.errors += 1;
                index.coverage[slot].errors += 1;
                if index.samples.len() < 8 {
                    index.samples.push(error);
                }
            }
            if last_progress.elapsed().as_millis() >= 150 {
                progress(index.entries.len(), index.errors);
                last_progress = Instant::now();
            }
        }
        if !active {
            break;
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    index.entries.shrink_to_fit();
    index.elapsed_ms = start.elapsed().as_millis();
    Some(index)
}

pub fn spawn_scan(
    roots: Vec<PathBuf>,
    excluded: Vec<PathBuf>,
    cancel: Arc<AtomicBool>,
    max: usize,
    done: impl FnOnce(Snapshot) + Send + 'static,
    progress: impl FnMut(usize, usize) + Send + 'static,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        if let Some(snapshot) = scan_with_exclusions(&roots, &excluded, &cancel, max, progress) {
            done(snapshot);
        }
    })
}
