//! Executable-adjacent compressed index storage.
use super::{
    index::{Entry, ParentPool, Properties, RootCoverage, Snapshot},
    Config,
};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc, Mutex,
    },
    thread::JoinHandle,
};
const MAGIC: &[u8; 8] = b"NDLIDX02";
const MAX_BYTES: u64 = 512 * 1024 * 1024;
const MAX_STRING: usize = 128 * 1024;
static SERIAL: AtomicU64 = AtomicU64::new(0);
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    roots: Vec<PathBuf>,
    excluded: Vec<PathBuf>,
    max_entries: usize,
    identity: String,
}
impl Key {
    pub fn new(config: &Config) -> Result<Self, String> {
        Ok(Self {
            roots: config.roots.clone(),
            excluded: config.excluded_mounts.clone(),
            max_entries: config.max_entries,
            identity: crate::os::security::cache_identity()?,
        })
    }
}
#[derive(Debug)]
pub enum Event {
    Loaded(u64, Result<Option<Arc<Snapshot>>, String>),
    Saved(Result<(), String>),
}
enum Command {
    Load(u64, Key),
    Save(Key, Arc<Snapshot>),
}
pub struct Worker {
    tx: Option<mpsc::SyncSender<()>>,
    pending: Arc<Mutex<Option<Command>>>,
    thread: Option<JoinHandle<()>>,
}
impl Worker {
    pub fn start(send: impl Fn(Event) + Send + 'static) -> Result<Self, String> {
        let path = std::env::current_exe()
            .map_err(|e| e.to_string())?
            .parent()
            .ok_or("Executable has no parent")?
            .join("needle.index");
        // A slow portable drive must not retain an unbounded queue of complete
        // historical indexes. Keep at most one active job and the latest pending
        // command. Replaced snapshots are released on the submitting thread.
        let pending = Arc::new(Mutex::new(None));
        let slot = pending.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("index-cache".into())
            .spawn(move || {
                while rx.recv().is_ok() {
                    let command = slot.lock().unwrap().take();
                    let Some(command) = command else {
                        continue;
                    };
                    match command {
                        Command::Load(id, key) => send(Event::Loaded(
                            id,
                            read_cache(&path, &key)
                                .map(|s| s.map(Arc::new))
                                .map_err(|e| e.to_string()),
                        )),
                        Command::Save(key, index) => send(Event::Saved(
                            write_cache(&path, &key, &index).map_err(|e| e.to_string()),
                        )),
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            tx: Some(tx),
            pending,
            thread: Some(thread),
        })
    }
    pub fn load(&self, id: u64, key: Key) {
        if let Some(tx) = &self.tx {
            *self.pending.lock().unwrap() = Some(Command::Load(id, key));
            let _ = tx.try_send(());
        }
    }
    pub fn save(&self, key: Key, index: Arc<Snapshot>) {
        if let Some(tx) = &self.tx {
            *self.pending.lock().unwrap() = Some(Command::Save(key, index));
            let _ = tx.try_send(());
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
fn check_file(path: &Path) -> io::Result<Option<u64>> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
        Ok(meta) => {
            if !meta.is_file() || meta.file_type().is_symlink() {
                return Err(invalid("Index cache must be a regular file, not a link"));
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    return Err(invalid("Index cache cannot be a reparse point"));
                }
            }
            Ok(Some(meta.len()))
        }
    }
}
// FNV-1a detects truncation/corruption; this is not an authentication signature.
fn hash(mut value: u64, bytes: &[u8]) -> u64 {
    for b in bytes {
        value ^= *b as u64;
        value = value.wrapping_mul(0x100000001b3);
    }
    value
}
struct Encoder<W> {
    io: W,
    hash: u64,
    bytes: u64,
}
impl<W: Write> Encoder<W> {
    fn new(io: W) -> Self {
        Self {
            io,
            hash: 0xcbf29ce484222325,
            bytes: 0,
        }
    }
    fn raw(&mut self, data: &[u8]) -> io::Result<()> {
        self.bytes = self
            .bytes
            .checked_add(data.len() as u64)
            .ok_or_else(|| invalid("Cache size overflow"))?;
        if self.bytes > MAX_BYTES - 8 {
            return Err(invalid("Index cache exceeds 512 MiB"));
        }
        self.io.write_all(data)?;
        self.hash = hash(self.hash, data);
        Ok(())
    }
    fn n(&mut self, mut n: u64) -> io::Result<()> {
        let mut buffer = [0; 10];
        let mut used = 0;
        loop {
            buffer[used] = (n as u8 & 127) | if n >= 128 { 128 } else { 0 };
            used += 1;
            n >>= 7;
            if n == 0 {
                break;
            }
        }
        self.raw(&buffer[..used])
    }
    fn boolean(&mut self, b: bool) -> io::Result<()> {
        self.raw(&[u8::from(b)])
    }
    fn bytes(&mut self, data: &[u8]) -> io::Result<()> {
        if data.len() > MAX_STRING {
            return Err(invalid("Cache string too long"));
        }
        self.n(data.len() as u64)?;
        self.raw(data)
    }
    fn string(&mut self, s: &str) -> io::Result<()> {
        self.bytes(s.as_bytes())
    }
    fn path(&mut self, p: &Path) -> io::Result<()> {
        self.bytes(&path_bytes(p))
    }
    fn paths(&mut self, paths: &[PathBuf]) -> io::Result<()> {
        self.n(paths.len() as u64)?;
        for p in paths {
            self.path(p)?;
        }
        Ok(())
    }
}
struct Decoder<R> {
    io: R,
    hash: u64,
    bytes: u64,
}
impl<R: Read> Decoder<R> {
    fn new(io: R) -> Self {
        Self {
            io,
            hash: hash(0xcbf29ce484222325, MAGIC),
            bytes: 8,
        }
    }
    fn raw(&mut self, data: &mut [u8]) -> io::Result<()> {
        self.bytes = self
            .bytes
            .checked_add(data.len() as u64)
            .ok_or_else(|| invalid("Cache size overflow"))?;
        if self.bytes > MAX_BYTES {
            return Err(invalid("Cache exceeds size limit"));
        }
        self.io.read_exact(data)?;
        self.hash = hash(self.hash, data);
        Ok(())
    }
    fn n(&mut self) -> io::Result<u64> {
        let mut value = 0;
        for shift in (0..70).step_by(7) {
            let mut byte = [0];
            self.raw(&mut byte)?;
            if shift == 63 && byte[0] > 1 {
                return Err(invalid("Cache integer overflow"));
            }
            value |= ((byte[0] & 127) as u64) << shift;
            if byte[0] < 128 {
                if shift > 0 && byte[0] == 0 {
                    return Err(invalid("Noncanonical cache integer"));
                }
                return Ok(value);
            }
        }
        Err(invalid("Invalid cache integer"))
    }
    fn count(&mut self, max: usize) -> io::Result<usize> {
        let n = self.n()?;
        if n > max as u64 {
            return Err(invalid("Cache count exceeds limit"));
        }
        Ok(n as usize)
    }
    fn boolean(&mut self) -> io::Result<bool> {
        let mut b = [0];
        self.raw(&mut b)?;
        match b[0] {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(invalid("Invalid cache flag")),
        }
    }
    fn bytes(&mut self) -> io::Result<Vec<u8>> {
        let n = self.count(MAX_STRING)?;
        let mut data = vec![0; n];
        self.raw(&mut data)?;
        Ok(data)
    }
    fn string(&mut self) -> io::Result<String> {
        String::from_utf8(self.bytes()?).map_err(|_| invalid("Invalid UTF-8 in cache"))
    }
    fn path(&mut self) -> io::Result<PathBuf> {
        decode_path(self.bytes()?)
    }
    fn paths(&mut self) -> io::Result<Vec<PathBuf>> {
        let n = self.count(65536)?;
        let mut out = Vec::new();
        for _ in 0..n {
            out.push(self.path()?);
        }
        Ok(out)
    }
}
#[cfg(unix)]
fn path_bytes(path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    path.as_os_str().as_bytes().to_vec()
}
#[cfg(windows)]
fn path_bytes(path: &Path) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str()
        .encode_wide()
        .flat_map(u16::to_le_bytes)
        .collect()
}
#[cfg(unix)]
fn decode_path(bytes: Vec<u8>) -> io::Result<PathBuf> {
    use std::os::unix::ffi::OsStringExt;
    Ok(std::ffi::OsString::from_vec(bytes).into())
}
#[cfg(windows)]
fn decode_path(bytes: Vec<u8>) -> io::Result<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let (pairs, tail) = bytes.as_chunks::<2>();
    if !tail.is_empty() {
        return Err(invalid("Invalid UTF-16 path"));
    }
    let chars: Vec<u16> = pairs.iter().map(|b| u16::from_le_bytes(*b)).collect();
    Ok(std::ffi::OsString::from_wide(&chars).into())
}
fn read_cache(path: &Path, key: &Key) -> io::Result<Option<Snapshot>> {
    let Some(length) = check_file(path)? else {
        return Ok(None);
    };
    if length > MAX_BYTES {
        return Err(invalid("Index cache exceeds 512 MiB; rebuilding"));
    }
    let mut file = BufReader::new(File::open(path)?);
    let mut magic = [0; 8];
    file.read_exact(&mut magic)?;
    if &magic != MAGIC {
        return Err(invalid("Invalid database signature; rebuilding"));
    }
    let mut reader = zstd::stream::read::Decoder::new(file)?;
    reader.window_log_max(23)?;
    let mut d = Decoder::new(reader);
    let platform = d.n()?;
    if platform != if cfg!(windows) { 1 } else { 2 } {
        return Ok(None);
    }
    let found = Key {
        identity: d.string()?,
        max_entries: d.count(usize::MAX)?,
        roots: d.paths()?,
        excluded: d.paths()?,
    };
    if &found != key {
        return Ok(None);
    }
    let errors = d.count(usize::MAX)?;
    let truncated = d.boolean()?;
    let elapsed_ms = d.n()? as u128;
    let mut coverage = Vec::new();
    for _ in 0..d.count(64)? {
        coverage.push(RootCoverage {
            root: d.path()?,
            entries: d.count(key.max_entries)?,
            errors: d.count(usize::MAX)?,
            started: d.boolean()?,
            complete: d.boolean()?,
        });
    }
    if !coverage.iter().map(|r| &r.root).eq(key.roots.iter()) {
        return Err(invalid("Cache coverage/scope mismatch"));
    }
    let mut samples = Vec::new();
    for _ in 0..d.count(8)? {
        samples.push(d.string()?);
    }
    let mut directories = Vec::new();
    let mut parents = ParentPool::default();
    for _ in 0..d.count(
        key.max_entries
            .saturating_add(64)
            .min(MAX_BYTES as usize / 2),
    )? {
        directories.push(parents.get(&d.path()?));
    }
    // Bound by decoded records, never by the tiny compressed file length.
    let count = d.count(key.max_entries.min(MAX_BYTES as usize / 10))?;
    let mut entries = Vec::with_capacity(count.min(8192));
    for _ in 0..count {
        let (path, properties) = {
            let parent = d.count(directories.len())?;
            let directory = directories
                .get(parent)
                .ok_or_else(|| invalid("Invalid parent reference"))?;
            let leaf = d.path()?;
            let path = directory.path().join(&leaf);
            if path.file_name().unwrap_or(path.as_os_str()) != leaf.as_os_str() {
                return Err(invalid("Invalid cached leaf name"));
            }
            let mut flags = [0];
            d.raw(&mut flags)?;
            let flags = flags[0];
            if flags & 0xc0 != 0 {
                return Err(invalid("Unknown cached property flags"));
            }
            let size = if flags & 4 != 0 { Some(d.n()?) } else { None };
            let modified = if flags & 8 != 0 {
                Some(unzigzag(d.n()?))
            } else {
                None
            };
            let created = if flags & 16 != 0 {
                Some(unzigzag(d.n()?))
            } else {
                None
            };
            let accessed = if flags & 32 != 0 {
                Some(unzigzag(d.n()?))
            } else {
                None
            };
            let attributes = u32::try_from(d.n()?).map_err(|_| invalid("Invalid attributes"))?;
            (
                path,
                Properties {
                    is_dir: flags & 1 != 0,
                    is_link: flags & 2 != 0,
                    size,
                    modified,
                    created,
                    accessed,
                    attributes,
                },
            )
        };
        if !key.roots.iter().any(|root| path.starts_with(root)) {
            return Err(invalid("Cached entry is outside scope"));
        }
        entries.push(Entry::from_parts(path, properties, &mut parents));
    }
    entries.shrink_to_fit();
    let mut checksum = [0; 8];
    d.io.read_exact(&mut checksum)?;
    if u64::from_le_bytes(checksum) != d.hash {
        return Err(invalid("Index cache checksum mismatch; rebuilding"));
    }
    let mut end = [0];
    if d.io.read(&mut end)? != 0 {
        return Err(invalid("Trailing index cache data"));
    }
    Ok(Some(Snapshot {
        coverage,
        entries,
        errors,
        samples,
        elapsed_ms,
        truncated,
    }))
}
fn write_cache(path: &Path, key: &Key, index: &Snapshot) -> io::Result<()> {
    check_file(path)?;
    let temp = path.with_file_name(format!(
        ".needle-index-{}-{}.tmp",
        std::process::id(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    ));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(&temp)?;
    let result = (|| {
        let mut output = BufWriter::new(file);
        output.write_all(MAGIC)?;
        let compressed = zstd::stream::write::Encoder::new(output, 3)?;
        let mut e = Encoder::new(compressed);
        e.hash = hash(e.hash, MAGIC);
        e.bytes = 8;
        e.n(if cfg!(windows) { 1 } else { 2 })?;
        e.string(&key.identity)?;
        e.n(key.max_entries as u64)?;
        e.paths(&key.roots)?;
        e.paths(&key.excluded)?;
        e.n(index.errors as u64)?;
        e.boolean(index.truncated)?;
        e.n(index.elapsed_ms.min(u64::MAX as u128) as u64)?;
        e.n(index.coverage.len() as u64)?;
        for root in &index.coverage {
            e.path(&root.root)?;
            e.n(root.entries as u64)?;
            e.n(root.errors as u64)?;
            e.boolean(root.started)?;
            e.boolean(root.complete)?;
        }
        e.n(index.samples.len() as u64)?;
        for s in &index.samples {
            e.string(s)?;
        }
        let mut parents = std::collections::HashMap::new();
        let mut directories = Vec::new();
        for entry in &index.entries {
            let directory = entry.parent_path();
            if !parents.contains_key(directory) {
                parents.insert(directory, directories.len());
                directories.push(directory);
            }
        }
        e.n(directories.len() as u64)?;
        for directory in directories {
            e.path(directory)?;
        }
        e.n(index.entries.len() as u64)?;
        for entry in &index.entries {
            e.n(parents[entry.parent_path()] as u64)?;
            e.path(&entry.native_name())?;
            let flags = u8::from(entry.is_dir)
                | (u8::from(entry.is_link) << 1)
                | (u8::from(entry.size().is_some()) << 2)
                | (u8::from(entry.modified().is_some()) << 3)
                | (u8::from(entry.created().is_some()) << 4)
                | (u8::from(entry.accessed().is_some()) << 5);
            e.raw(&[flags])?;
            if let Some(value) = entry.size() {
                e.n(value)?;
            }
            for value in [entry.modified(), entry.created(), entry.accessed()]
                .into_iter()
                .flatten()
            {
                e.n(zigzag(value))?;
            }
            e.n(entry.attributes as u64)?;
        }
        e.io.write_all(&e.hash.to_le_bytes())?;
        let mut output = e.io.finish()?;
        output.flush()?;
        output.get_ref().sync_all()?;
        drop(output);
        check_file(path)?;
        crate::os::files::replace_file(&temp, path).map_err(io::Error::other)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

fn zigzag(value: i64) -> u64 {
    ((value as u64) << 1) ^ ((value >> 63) as u64)
}
fn unzigzag(value: u64) -> i64 {
    ((value >> 1) as i64) ^ -((value & 1) as i64)
}
pub fn load(config: &Config) -> Result<Option<Snapshot>, String> {
    let path = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("needle.index");
    read_cache(&path, &Key::new(config)?).map_err(|e| e.to_string())
}
pub fn save(config: &Config, index: &Snapshot) -> Result<(), String> {
    let path = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("needle.index");
    write_cache(&path, &Key::new(config)?, index).map_err(|e| e.to_string())
}
