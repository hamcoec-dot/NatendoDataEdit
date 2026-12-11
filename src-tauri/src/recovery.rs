//! Autosave and recovery, and the list of earlier saves.
//!
//! **Recovery copies.** While a document has unsaved changes, the UI asks
//! every few minutes for a recovery copy. The copy is the document as it
//! would be saved now, written to the app's private per-user folder
//! (`%LOCALAPPDATA%\<app>\recovery`), never next to the user's file and
//! never over it. Each copy is written to a new temporary file, flushed to
//! disk and only then renamed into place, and its small description file is
//! written the same way afterwards, so a crash mid-write leaves the last
//! good copy. Copies are bounded: [`MAX_COPY_BYTES`] each and
//! [`MAX_TOTAL_BYTES`] for the folder (bigger documents get no copy and the
//! UI says so; no copy is ever removed to make room), the drive keeps
//! [`FREE_RESERVE`] free, at most [`MAX_ENTRIES`] are kept, and copies older
//! than [`MAX_AGE_DAYS`] days are removed at start. Writing the text holds
//! only the document's read lock ([`begin_copy`]), and any change to the
//! document cancels a copy in progress; flushing it to disk and renaming it
//! into place happen after the lock is let go ([`finish_copy`]), so autosave
//! never makes the user wait. A recovered tab reads its copy from the disk
//! ([`open`]) and owns that file until it closes. A copy is removed when
//! its document is saved or closed, and every copy of the session is
//! removed when the app is closed normally; what is left after a crash is
//! offered back at the next start, opened as a new unsaved tab (the user
//! decides where to save it).
//!
//! **Earlier saves.** When the Options switch is on, before a save replaces
//! a file of at most [`MAX_VERSION_BYTES`], the file as it was is copied
//! into `...\versions\<key>\`, so earlier saves can be opened again (as
//! new tabs). At most [`MAX_VERSIONS`] per file and [`MAX_VERSIONS_TOTAL`]
//! bytes in all are kept, oldest first out, and copies older than
//! [`MAX_AGE_DAYS`] days are removed at start. Options can delete them all,
//! and uninstalling removes both folders.
//!
//! The webview names entries by their place in the last listing, never by
//! path. The Recovery files window ([`manage`]) names them by ids that are
//! never reused.

mod manage;
pub use manage::*;

use std::collections::HashMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use natendo_engine::Document;
use serde::{Deserialize, Serialize};

use crate::docs::{CmdError, CmdResult, Layout};

/// Largest recovery copy.
pub const MAX_COPY_BYTES: u64 = 4 << 30;
/// All recovery copies together.
pub const MAX_TOTAL_BYTES: u64 = 12 << 30;
/// Disk space a copy must leave free.
pub const FREE_RESERVE: u64 = 5 << 30;
/// Most bytes written between two looks for a waiting change.
const WRITE_PIECE: usize = 256 << 10;
/// Free disk space is looked at again after this many bytes.
const SPACE_CHECK: u64 = 64 << 20;
/// Recovery copies kept (and listed).
pub const MAX_ENTRIES: usize = 64;
/// Copies older than this are removed at start.
pub const MAX_AGE_DAYS: u64 = 30;
/// Largest file kept as an earlier save.
pub const MAX_VERSION_BYTES: u64 = 64 << 20;
/// Earlier saves kept per file.
pub const MAX_VERSIONS: usize = 20;
/// Earlier saves of all files together.
pub const MAX_VERSIONS_TOTAL: u64 = 512 << 20;
/// Largest description file read back.
const MAX_META_BYTES: u64 = 64 << 10;

const DATA_EXT: &str = "ndrec";
const META_EXT: &str = "json";
const VERSION_EXT: &str = "ndver";

struct Store {
    recovery: PathBuf,
    versions: PathBuf,
    session: String,
    /// The last listing of recovery copies (data file, description file).
    listed: Mutex<Vec<(PathBuf, PathBuf)>>,
    /// The last listing of earlier saves: (document, files).
    versions_listed: Mutex<(u32, Vec<PathBuf>)>,
    /// The last listing of the Recovery files window.
    managed: Mutex<manage::Listing>,
    state: Mutex<State>,
}

/// Held while a copy is put into place or removed, so a copy finished after
/// its document was saved or closed is never put back.
#[derive(Default)]
struct State {
    /// Counts removals of everything (or of a path's copies).
    all: u64,
    /// Counts removals per document.
    docs: HashMap<u32, u64>,
    /// The copy each recovered tab reads from, while it is still the tab's
    /// recovery copy.
    held: HashMap<u32, PathBuf>,
}

impl State {
    fn mark(&self, doc: u32) -> (u64, u64) {
        (self.all, self.docs.get(&doc).copied().unwrap_or(0))
    }

    /// The tab's recovered-from file stops being a recovery copy. The data
    /// file stays while the tab still reads it (it cannot be removed then).
    fn drop_held(&mut self, doc: u32) {
        if let Some(data) = self.held.remove(&doc) {
            remove_pair(&data);
        }
    }
}

fn state(s: &Store) -> MutexGuard<'_, State> {
    s.state.lock().unwrap_or_else(|p| p.into_inner())
}

/// Remove a copy: its description first, then the data.
fn remove_pair(data: &Path) {
    let _ = fs::remove_file(data.with_extension(META_EXT));
    let _ = fs::remove_file(data);
}

static STORE: OnceLock<Store> = OnceLock::new();

/// Whether earlier saves are kept (the Options switch; the UI sets it at
/// start). Off until told, so nothing is kept against the user's choice.
static KEEP_VERSIONS: AtomicBool = AtomicBool::new(false);

/// Turn keeping earlier saves on or off.
pub fn set_keep_versions(on: bool) {
    KEEP_VERSIONS.store(on, Ordering::SeqCst);
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Start: folders under `base` (the app's per-user local data folder).
/// Old copies are removed. Without a folder, autosave is off.
pub fn init(base: PathBuf) {
    let recovery = base.join("recovery");
    let versions = base.join("versions");
    if fs::create_dir_all(&recovery).is_err() || fs::create_dir_all(&versions).is_err() {
        return;
    }
    let session = format!("{:x}-{:x}", std::process::id(), now_millis());
    prune_old(&recovery);
    prune_old_versions(&versions);
    let _ = STORE.set(Store {
        recovery,
        versions,
        session,
        listed: Mutex::new(Vec::new()),
        versions_listed: Mutex::new((0, Vec::new())),
        managed: Mutex::default(),
        state: Mutex::default(),
    });
}

#[cfg(test)]
fn init_at(base: &Path) -> &'static Store {
    init(base.to_path_buf());
    STORE.get().expect("test store")
}

fn store() -> CmdResult<&'static Store> {
    STORE
        .get()
        .ok_or_else(|| CmdError::new("no_recovery", "there is no folder for recovery copies"))
}

/// What is kept about a recovery copy.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Meta {
    version: u32,
    session: String,
    doc: u32,
    title: String,
    path: Option<String>,
    ext: Option<String>,
    layout: Layout,
    saved: u64,
    rows: u64,
    bytes: u64,
    /// Bytes at the end of the copy that are lines below the table (report
    /// notes; absent in older copies).
    #[serde(default, skip_serializing_if = "is_zero")]
    tail: usize,
    /// The report notes were switched off for saving (the copy holds them
    /// all the same).
    #[serde(default, skip_serializing_if = "is_false")]
    notes_off: bool,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// A recovery copy, for the UI.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RecoveryItem {
    pub index: u32,
    pub title: String,
    /// The folder it came from, shortened (shown only; never a full path).
    pub folder: Option<String>,
    /// When it was written (seconds since 1970).
    pub saved: u64,
    pub rows: u64,
    pub bytes: u64,
}

/// What an autosave did.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Autosaved {
    Written {
        at: u64,
        bytes: u64,
    },
    /// Nothing changed since the last copy (or nothing is unsaved).
    Unchanged,
    /// Too big for a recovery copy.
    TooLarge,
    /// Not enough free disk space for a copy: this much must be free.
    NoRoom {
        need_mb: u64,
    },
    /// The recovery folder is full of copies left by earlier runs: the
    /// user opens or discards them (File > Recover unsaved work).
    Full,
    /// Busy (being changed or saved); asked again later.
    Skipped,
    /// No folder for copies.
    Off,
}

fn names(s: &Store, session: &str, doc: u32) -> (PathBuf, PathBuf) {
    let stem = format!("{session}-{doc}");
    (
        s.recovery.join(format!("{stem}.{DATA_EXT}")),
        s.recovery.join(format!("{stem}.{META_EXT}")),
    )
}

/// A new temporary file in `dir`, never reusing a name.
fn temp_in(dir: &Path) -> io::Result<(PathBuf, fs::File)> {
    for n in 0..100u32 {
        let p = dir.join(format!(
            ".{:x}-{:x}-{n}.tmp",
            std::process::id(),
            now_millis()
        ));
        match fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(f) => return Ok((p, f)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("could not create a temporary file"))
}

/// Write `bytes` to `target` atomically (temporary file, flushed, renamed).
fn write_small(target: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = target.parent().unwrap_or(Path::new("."));
    let (tmp, mut f) = temp_in(dir)?;
    let r = f.write_all(bytes).and_then(|_| f.sync_all());
    drop(f);
    match r.and_then(|_| fs::rename(&tmp, target)) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

/// A writer that stops at a size cap, when cancelled or when the disk runs
/// short.
struct Capped<'a, W: Write> {
    inner: W,
    left: u64,
    cancel: &'a dyn Fn() -> bool,
    too_large: bool,
    /// Free bytes on the drive, if known, and what must stay free.
    free: &'a dyn Fn() -> Option<u64>,
    reserve: u64,
    unchecked: u64,
    no_room: bool,
}

impl<W: Write> Write for Capped<'_, W> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        if (self.cancel)() {
            // Not `Interrupted`: `write_all` would retry that forever.
            return Err(io::Error::other("cancelled"));
        }
        if b.len() as u64 > self.left {
            self.too_large = true;
            return Err(io::Error::other("too large"));
        }
        if self.unchecked >= SPACE_CHECK {
            self.unchecked = 0;
            if (self.free)().is_some_and(|f| f < self.reserve) {
                self.no_room = true;
                return Err(io::Error::other("no room"));
            }
        }
        // A piece at a time (`write_all` asks again), so a long run of
        // unchanged rows never keeps a change waiting.
        let n = self.inner.write(&b[..b.len().min(WRITE_PIECE)])?;
        self.left -= n as u64;
        self.unchecked += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Bytes held by recovery copies other than `except`.
fn no_room_for(need: u64) -> Autosaved {
    Autosaved::NoRoom {
        need_mb: need >> 20,
    }
}

fn used_bytes(s: &Store, except: &Path) -> u64 {
    let Ok(rd) = fs::read_dir(&s.recovery) else {
        return 0;
    };
    rd.flatten()
        .filter(|e| e.path() != except)
        .filter_map(|e| e.metadata().ok())
        .filter(|m| m.is_file())
        .map(|m| m.len())
        .sum()
}

/// A temporary file, closed and removed when dropped (after it was renamed
/// into place there is nothing left to remove).
pub struct Temp {
    path: PathBuf,
    file: Option<fs::File>,
}

impl Drop for Temp {
    fn drop(&mut self) {
        self.file = None;
        let _ = fs::remove_file(&self.path);
    }
}

/// What [`begin_copy`] left for [`finish_copy`]. Both variants are to be
/// dropped (or finished) only after the document's lock is let go.
pub enum Begun {
    /// No copy; a half-written file is removed when this is dropped.
    Stopped(Autosaved, #[allow(dead_code)] Option<Temp>),
    /// Written, not yet flushed or in place.
    Ready(Box<Pending>),
}

pub struct Pending {
    temp: Temp,
    meta: Meta,
    mark: (u64, u64),
}

struct Limits {
    copy: u64,
    total: u64,
    reserve: u64,
}

const LIMITS: Limits = Limits {
    copy: MAX_COPY_BYTES,
    total: MAX_TOTAL_BYTES,
    reserve: FREE_RESERVE,
};

/// The part of a recovery copy that reads `d` (open as document `doc` and
/// called `title`); stops as soon as `cancel` returns true.
pub fn begin_copy(
    d: &Document,
    doc: u32,
    title: &str,
    cancel: &dyn Fn() -> bool,
) -> CmdResult<Begun> {
    let free = || natendo_engine::sysmem::disk_free(&store().ok()?.recovery);
    begin_with(d, doc, title, cancel, &LIMITS, &free)
}

fn begin_with(
    d: &Document,
    doc: u32,
    title: &str,
    cancel: &dyn Fn() -> bool,
    limits: &Limits,
    free: &dyn Fn() -> Option<u64>,
) -> CmdResult<Begun> {
    let stopped = |r| Ok(Begun::Stopped(r, None));
    let Ok(s) = store() else {
        return stopped(Autosaved::Off);
    };
    // A file far past the cap would only be read to be thrown away.
    if d.source_bytes() > limits.copy + limits.copy / 4 {
        return stopped(Autosaved::TooLarge);
    }
    let mark = state(s).mark(doc);
    let (data, _) = names(s, &s.session, doc);
    let room = limits.total.saturating_sub(used_bytes(s, &data));
    let budget = limits.copy.min(room);
    if (count_entries(s) >= MAX_ENTRIES && !data.exists()) || room == 0 {
        return stopped(Autosaved::Full);
    }
    // The source as read (a spreadsheet's is its CSV text), or a byte a
    // cell when rows were added to it.
    let estimate = d
        .source_bytes()
        .max(d.total_rows().saturating_mul(u64::from(d.col_count())))
        .min(limits.copy);
    if free().is_some_and(|f| f < estimate.saturating_add(limits.reserve)) {
        return stopped(no_room_for(estimate.saturating_add(limits.reserve)));
    }
    let (path, file) = temp_in(&s.recovery).map_err(io_err)?;
    let temp = Temp {
        path,
        file: Some(file),
    };
    let mut w = Capped {
        inner: io::BufWriter::with_capacity(1 << 20, temp.file.as_ref().expect("just made")),
        left: budget,
        cancel,
        too_large: false,
        free,
        reserve: limits.reserve,
        unchecked: 0,
        no_room: false,
    };
    let written = d.write_copy(&mut w).and_then(|n| {
        w.flush()?;
        Ok(n)
    });
    let (too_large, no_room) = (w.too_large, w.no_room);
    drop(w);
    let Ok(bytes) = written else {
        let why = if no_room {
            no_room_for(estimate.saturating_add(limits.reserve))
        } else if too_large && budget < limits.copy {
            // It would have fitted the per-copy limit: the folder is what
            // is full.
            Autosaved::Full
        } else if too_large {
            Autosaved::TooLarge
        } else {
            Autosaved::Skipped
        };
        return Ok(Begun::Stopped(why, Some(temp)));
    };
    let meta = Meta {
        version: 1,
        session: s.session.clone(),
        doc,
        title: title.chars().take(260).collect(),
        path: d.path().map(|p| p.display().to_string()),
        ext: d
            .path()
            .and_then(|p| p.extension())
            .map(|e| e.to_string_lossy().chars().take(16).collect()),
        layout: Layout::of(&d.format().dialect, d.copy_layout().0),
        saved: now_secs(),
        rows: d.total_rows(),
        bytes,
        tail: d.copy_layout().1,
        notes_off: !d.keeps_report_notes(),
    };
    Ok(Begun::Ready(Box::new(Pending { temp, meta, mark })))
}

/// Flush what [`begin_copy`] wrote and put it in place, unless the copy was
/// removed meanwhile (saved, closed, made private) or `wanted` says no.
pub fn finish_copy(begun: Begun, wanted: &dyn Fn() -> bool) -> CmdResult<Autosaved> {
    let mut p = match begun {
        Begun::Stopped(r, _) => return Ok(r),
        Begun::Ready(p) => p,
    };
    let s = store()?;
    if p.temp.file.take().is_none_or(|f| f.sync_all().is_err()) {
        return Ok(Autosaved::Skipped);
    }
    let doc = p.meta.doc;
    let (data, meta) = names(s, &s.session, doc);
    let json = serde_json::to_vec(&p.meta).map_err(|e| CmdError::new("error", e.to_string()))?;
    let mut st = state(s);
    if st.mark(doc) != p.mark || !wanted() {
        return Ok(Autosaved::Skipped);
    }
    fs::rename(&p.temp.path, &data).map_err(io_err)?;
    write_small(&meta, &json).map_err(io_err)?;
    // The newer copy replaces the one the tab was recovered from.
    st.drop_held(doc);
    Ok(Autosaved::Written {
        at: p.meta.saved,
        bytes: p.meta.bytes,
    })
}

/// [`begin_copy`] and [`finish_copy`] in one.
#[cfg(test)]
fn write_copy(
    d: &Document,
    doc: u32,
    title: &str,
    cancel: &dyn Fn() -> bool,
) -> CmdResult<Autosaved> {
    finish_copy(begin_copy(d, doc, title, cancel)?, &|| true)
}

fn io_err(e: io::Error) -> CmdError {
    CmdError::new("error", e.to_string())
}

fn count_entries(s: &Store) -> usize {
    fs::read_dir(&s.recovery)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == DATA_EXT))
                .count()
        })
        .unwrap_or(0)
}

/// Remove this session's copy of document `doc` (saved or closed).
pub fn forget(doc: u32) {
    if let Ok(s) = store() {
        let mut st = state(s);
        *st.docs.entry(doc).or_default() += 1;
        remove_pair(&names(s, &s.session, doc).0);
        st.drop_held(doc);
    }
}

/// Whether `p` is `target` or inside it (both compared as full paths, in
/// the same form `path_key` uses: links, junctions and mapped drives are
/// resolved where the path still exists). A drive root holds everything
/// on the drive.
fn under(p: &Path, target: &Path) -> bool {
    let (p, t) = (full_text(p), full_text(target));
    if p == t {
        return true;
    }
    match p.strip_prefix(&t) {
        Some(rest) => t.ends_with(['\\', '/']) || rest.starts_with(['\\', '/']),
        None => false,
    }
}

/// `p` with its nearest existing folder resolved (links, short 8.3 names
/// such as `RUNNER~1`) and the parts that do not exist yet added back, so a
/// file and its folder resolve the same way whether or not they exist.
fn resolved(p: &Path) -> std::path::PathBuf {
    let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let mut missing = Vec::new();
    let mut cur = abs.as_path();
    loop {
        if let Ok(mut full) = std::fs::canonicalize(cur) {
            for name in missing.iter().rev() {
                full.push(name);
            }
            return full;
        }
        match (cur.parent(), cur.file_name()) {
            (Some(dir), Some(name)) => {
                missing.push(name.to_os_string());
                cur = dir;
            }
            _ => return abs,
        }
    }
}

/// A path as comparable text: resolved where it (or its folder) still
/// exists, without the `\\?\` long-path prefix, a network path as
/// `\\server\share`, small letters on Windows.
fn full_text(p: &Path) -> String {
    let full = resolved(p);
    let mut text = full.display().to_string();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        text = format!(r"\\{rest}");
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        text = rest.to_string();
    }
    if cfg!(windows) {
        text = text.to_lowercase();
    }
    text
}

/// Earlier saves and recovery copies kept for files under `target`:
/// (folders of earlier saves, files in them, recovery copies), each with
/// what deleting them would remove.
struct Leftovers {
    versions: Vec<(PathBuf, u64)>,
    recovery: Vec<PathBuf>,
}

fn leftovers(target: &Path) -> Leftovers {
    let mut out = Leftovers {
        versions: Vec::new(),
        recovery: Vec::new(),
    };
    let Ok(s) = store() else { return out };
    if let Ok(rd) = fs::read_dir(&s.versions) {
        for e in rd.flatten() {
            let info = e.path().join("info.json");
            let Ok(f) = fs::File::open(&info) else {
                continue;
            };
            let mut b = Vec::new();
            if f.take(MAX_META_BYTES).read_to_end(&mut b).is_err() {
                continue;
            }
            if let Ok(v) = serde_json::from_slice::<VersionInfo>(&b) {
                if under(Path::new(&v.path), target) {
                    let n = fs::read_dir(e.path()).map_or(0, |rd| {
                        rd.flatten()
                            .filter(|f| f.path().extension().is_some_and(|x| x == VERSION_EXT))
                            .count() as u64
                    });
                    out.versions.push((e.path(), n));
                }
            }
        }
    }
    if let Ok(rd) = fs::read_dir(&s.recovery) {
        for e in rd.flatten() {
            let meta = e.path();
            if meta.extension().is_none_or(|x| x != META_EXT) {
                continue;
            }
            let Some(m) = read_meta(&meta) else { continue };
            if m.path
                .as_deref()
                .is_some_and(|p| under(Path::new(p), target))
            {
                out.recovery.push(meta);
            }
        }
    }
    out
}

/// How many earlier saves and recovery copies are kept for files under
/// `target` (asked before [`forget_path`] deletes them).
pub fn count_path(target: &Path) -> (u64, u64) {
    let l = leftovers(target);
    (
        l.versions.iter().map(|(_, n)| n).sum(),
        l.recovery.len() as u64,
    )
}

/// Delete every earlier save and recovery copy (from any run) of files
/// under `target`; only after the user said yes. Returns how many went.
pub fn forget_path(target: &Path) -> u64 {
    // A copy being finished now is not put in place.
    if let Ok(s) = store() {
        state(s).all += 1;
    }
    let l = leftovers(target);
    let mut n = 0;
    for (dir, files) in l.versions {
        if fs::remove_dir_all(dir).is_ok() {
            n += files;
        }
    }
    for meta in l.recovery {
        let _ = fs::remove_file(meta.with_extension(DATA_EXT));
        if fs::remove_file(&meta).is_ok() {
            n += 1;
        }
    }
    n
}

/// Remove every copy of this session (the app closed normally).
pub fn forget_session() {
    let Ok(s) = store() else { return };
    let mut st = state(s);
    st.all += 1;
    st.held.clear();
    let Ok(rd) = fs::read_dir(&s.recovery) else {
        return;
    };
    let prefix = format!("{}-", s.session);
    for e in rd.flatten() {
        if e.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = fs::remove_file(e.path());
        }
    }
}

/// Remove copies older than [`MAX_AGE_DAYS`], left-over temporary files,
/// description files without data and the other way round, and the oldest
/// copies past [`MAX_ENTRIES`].
fn prune_old(dir: &Path) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    let cutoff = SystemTime::now() - std::time::Duration::from_secs(MAX_AGE_DAYS * 86_400);
    let mut datas: Vec<(SystemTime, PathBuf)> = Vec::new();
    for e in rd.flatten().take(10_000) {
        let p = e.path();
        let Ok(m) = e.metadata() else { continue };
        if !m.is_file() {
            continue;
        }
        let modified = m.modified().unwrap_or(UNIX_EPOCH);
        let ext = p.extension().map(|x| x.to_string_lossy().into_owned());
        let old = modified < cutoff;
        match ext.as_deref() {
            Some(DATA_EXT) if !old && p.with_extension(META_EXT).exists() => {
                datas.push((modified, p))
            }
            Some(META_EXT) if !old && p.with_extension(DATA_EXT).exists() => {}
            // Temporary files from a crash mid-write, orphans and old copies.
            _ => {
                let _ = fs::remove_file(&p);
            }
        }
    }
    if datas.len() > MAX_ENTRIES {
        datas.sort();
        for (_, p) in &datas[..datas.len() - MAX_ENTRIES] {
            let _ = fs::remove_file(p.with_extension(META_EXT));
            let _ = fs::remove_file(p);
        }
    }
}

fn read_meta(p: &Path) -> Option<Meta> {
    let f = fs::File::open(p).ok()?;
    let mut buf = Vec::new();
    f.take(MAX_META_BYTES).read_to_end(&mut buf).ok()?;
    let m: Meta = serde_json::from_slice(&buf).ok()?;
    (m.version == 1).then_some(m)
}

/// Copies left by earlier runs (newest first), remembered for open/discard.
pub fn list() -> CmdResult<Vec<RecoveryItem>> {
    let s = store()?;
    let mut found: Vec<(Meta, PathBuf, PathBuf)> = Vec::new();
    if let Ok(rd) = fs::read_dir(&s.recovery) {
        for e in rd.flatten().take(10_000) {
            let p = e.path();
            if p.extension().is_none_or(|x| x != META_EXT) {
                continue;
            }
            let data = p.with_extension(DATA_EXT);
            let Some(m) = read_meta(&p) else { continue };
            if m.session == s.session || !data.is_file() {
                continue;
            }
            found.push((m, data, p));
        }
    }
    found.sort_by_key(|x| std::cmp::Reverse(x.0.saved));
    found.truncate(MAX_ENTRIES);
    let items = found
        .iter()
        .enumerate()
        .map(|(i, (m, _, _))| RecoveryItem {
            index: i as u32,
            title: m.title.clone(),
            folder: m.path.as_deref().map(|p| short_folder(Path::new(p))),
            saved: m.saved,
            rows: m.rows,
            bytes: m.bytes,
        })
        .collect();
    *s.listed.lock().unwrap_or_else(|p| p.into_inner()) =
        found.into_iter().map(|(_, d, m)| (d, m)).collect();
    Ok(items)
}

fn listed(index: u32) -> CmdResult<(PathBuf, PathBuf)> {
    store()?
        .listed
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .get(index as usize)
        .cloned()
        .ok_or_else(|| CmdError::new("bad_request", "list the recovery copies again"))
}

/// A listed copy moved to a file of this run, being opened. Dropped without
/// [`adopt`] it goes back where it was.
pub struct Held {
    data: PathBuf,
    from: PathBuf,
    from_meta: PathBuf,
    adopted: bool,
}

impl Drop for Held {
    fn drop(&mut self) {
        if !self.adopted && fs::rename(&self.data, &self.from).is_ok() {
            let _ = fs::remove_file(self.data.with_extension(META_EXT));
        }
    }
}

/// The file a recovered tab reads from; removed when the tab is gone (drop it
/// after the document).
pub struct Owned(PathBuf);

impl Drop for Owned {
    fn drop(&mut self) {
        remove_pair(&self.0);
    }
}

/// Open a listed copy: the document (unsaved, no file, read from the disk as
/// a file of its size would be) and its title. The copy is moved to a file of
/// this run first, still described, so it is offered again if the app stops.
pub fn open(index: u32) -> CmdResult<(Document, String, Held)> {
    let (from, from_meta) = listed(index)?;
    open_at(store()?, from, from_meta)
}

/// [`open`] for the copy in `from` (described by `from_meta`).
fn open_at(s: &Store, from: PathBuf, from_meta: PathBuf) -> CmdResult<(Document, String, Held)> {
    static OPENED: AtomicU64 = AtomicU64::new(0);
    let mut m = read_meta(&from_meta)
        .ok_or_else(|| CmdError::new("error", "the recovery copy cannot be read"))?;
    if fs::metadata(&from).map_err(io_err)?.len() > MAX_COPY_BYTES {
        return Err(CmdError::new("too_large", "the copy is too large to open"));
    }
    let n = OPENED.fetch_add(1, Ordering::Relaxed);
    let (data, meta) = names(s, &format!("{}-r{n}", s.session), 0);
    m.session = s.session.clone();
    let json = serde_json::to_vec(&m).map_err(|e| CmdError::new("error", e.to_string()))?;
    {
        // Under the lock the Recovery files window deletes under: a copy is
        // either taken (and then in use) or removed, never both.
        let _st = state(s);
        write_small(&meta, &json).map_err(io_err)?;
        if let Err(e) = fs::rename(&from, &data) {
            let _ = fs::remove_file(&meta);
            return Err(io_err(e));
        }
    }
    // Declared before the document: on an error the file is closed first.
    let held = Held {
        data,
        from,
        from_meta,
        adopted: false,
    };
    let opts = open_options(&m.layout, m.tail)?;
    let mut doc = Document::open(&held.data, opts)?;
    while !doc.index_step(64 << 20)? {}
    doc.forget_path();
    if m.notes_off {
        doc.set_keep_notes(false);
    }
    Ok((doc, format!("{} (recovered)", m.title), held))
}

/// The opened copy is document `doc` now, and stays its recovery copy until a
/// newer one is written or the tab is saved or closed.
pub fn adopt(mut held: Held, doc: u32) -> Owned {
    held.adopted = true;
    let _ = fs::remove_file(&held.from_meta);
    if let Ok(s) = store() {
        state(s).held.insert(doc, held.data.clone());
    }
    Owned(held.data.clone())
}

/// Throw a listed copy away.
pub fn discard(index: u32) -> CmdResult<()> {
    let (data, meta) = listed(index)?;
    // Under the lock opening a copy takes, so a copy being taken is not removed.
    let _st = state(store()?);
    let _ = fs::remove_file(meta);
    let _ = fs::remove_file(data);
    Ok(())
}

fn read_capped(p: &Path, cap: u64) -> CmdResult<Vec<u8>> {
    let f = fs::File::open(p).map_err(io_err)?;
    let mut buf = Vec::new();
    f.take(cap + 1).read_to_end(&mut buf).map_err(io_err)?;
    if buf.len() as u64 > cap {
        return Err(CmdError::new("too_large", "the copy is too large to open"));
    }
    Ok(buf)
}

fn open_options(layout: &Layout, tail: usize) -> CmdResult<natendo_engine::OpenOptions> {
    Ok(natendo_engine::OpenOptions {
        dialect: Some(layout.dialect()?),
        skip_lines: Some(layout.skip_lines),
        tail_bytes: (tail > 0).then_some(tail),
        ..Default::default()
    })
}

fn document_from(bytes: Vec<u8>, layout: &Layout, ext: Option<&str>) -> CmdResult<Document> {
    let mut d = Document::from_bytes(bytes, open_options(layout, 0)?, ext)?;
    while !d.index_step(64 << 20)? {}
    Ok(d)
}

// ---- earlier saves ----

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct VersionInfo {
    path: String,
}

/// An earlier save, for the UI.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct VersionItem {
    pub index: u32,
    /// When that version was saved (the file's time then; seconds since 1970).
    pub saved: u64,
    pub bytes: u64,
}

fn path_key(p: &Path) -> (String, String) {
    let full = std::fs::canonicalize(p)
        .or_else(|_| std::path::absolute(p))
        .unwrap_or_else(|_| p.to_path_buf());
    let mut text = full.display().to_string();
    if cfg!(windows) {
        text = text.to_lowercase();
    }
    // FNV-1a: the same key in every version of the app (the standard
    // hasher may change between Rust releases). The full path is stored
    // and compared too, so a clash only means no earlier saves are shown.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    (format!("{h:016x}"), text)
}

/// The folder of `path`'s earlier saves, if it is really that file's.
fn version_dir(s: &Store, path: &Path, create: bool) -> Option<PathBuf> {
    let (key, text) = path_key(path);
    let dir = s.versions.join(key);
    let info = dir.join("info.json");
    let read = fs::File::open(&info).ok().and_then(|f| {
        let mut b = Vec::new();
        f.take(MAX_META_BYTES).read_to_end(&mut b).ok()?;
        Some(b)
    });
    match read.and_then(|b| serde_json::from_slice::<VersionInfo>(&b).ok()) {
        Some(v) if v.path == text => Some(dir),
        Some(_) => None,
        None if create => {
            fs::create_dir_all(&dir).ok()?;
            let json = serde_json::to_vec(&VersionInfo { path: text }).ok()?;
            write_small(&info, &json).ok()?;
            Some(dir)
        }
        None => None,
    }
}

/// Keep `path` as it is now (before a save replaces it) as an earlier save.
/// Never fails the save: problems only mean no copy.
pub fn keep_version(path: &Path) {
    if !KEEP_VERSIONS.load(Ordering::SeqCst) {
        return;
    }
    let Ok(s) = store() else { return };
    let Ok(m) = fs::metadata(path) else { return };
    if !m.is_file() || m.len() > MAX_VERSION_BYTES || m.len() == 0 {
        return;
    }
    let Some(dir) = version_dir(s, path, true) else {
        return;
    };
    let when = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as u64);
    let target = dir.join(format!("{when:013}.{VERSION_EXT}"));
    if target.exists() {
        return;
    }
    let Ok((tmp, mut f)) = temp_in(&dir) else {
        return;
    };
    let ok = fs::File::open(path)
        .and_then(|mut src| io::copy(&mut (&mut src).take(MAX_VERSION_BYTES), &mut f))
        .and_then(|_| f.sync_all())
        .is_ok();
    drop(f);
    if !ok || fs::rename(&tmp, &target).is_err() {
        let _ = fs::remove_file(&tmp);
        return;
    }
    prune_versions(s, &dir);
}

fn version_files(dir: &Path) -> Vec<(PathBuf, u64)> {
    let mut out: Vec<(PathBuf, u64)> = fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .take(1_000)
                .filter(|e| e.path().extension().is_some_and(|x| x == VERSION_EXT))
                .filter_map(|e| Some((e.path(), e.metadata().ok()?.len())))
                .collect()
        })
        .unwrap_or_default();
    // Names are zero-padded times: newest first.
    out.sort_by(|a, b| b.0.cmp(&a.0));
    out
}

fn prune_versions(s: &Store, dir: &Path) {
    for (p, _) in version_files(dir).iter().skip(MAX_VERSIONS) {
        let _ = fs::remove_file(p);
    }
    // All files together: drop the oldest anywhere until under the cap.
    let mut all: Vec<(PathBuf, u64)> = fs::read_dir(&s.versions)
        .map(|rd| {
            rd.flatten()
                .take(10_000)
                .filter(|e| e.path().is_dir())
                .flat_map(|e| version_files(&e.path()))
                .collect()
        })
        .unwrap_or_default();
    let mut total: u64 = all.iter().map(|x| x.1).sum();
    all.sort_by(|a, b| a.0.file_name().cmp(&b.0.file_name()));
    for (p, n) in all {
        if total <= MAX_VERSIONS_TOTAL {
            break;
        }
        if fs::remove_file(&p).is_ok() {
            total -= n;
        }
    }
}

/// Remove earlier saves kept more than [`MAX_AGE_DAYS`] days ago, and
/// folders left with none.
fn prune_old_versions(root: &Path) {
    let Ok(rd) = fs::read_dir(root) else { return };
    let cutoff = SystemTime::now() - std::time::Duration::from_secs(MAX_AGE_DAYS * 86_400);
    for e in rd.flatten().take(10_000) {
        let dir = e.path();
        if !dir.is_dir() {
            continue;
        }
        let mut left = 0usize;
        for (p, _) in version_files(&dir) {
            let old = fs::metadata(&p)
                .and_then(|m| m.modified())
                .is_ok_and(|t| t < cutoff);
            if !(old && fs::remove_file(&p).is_ok()) {
                left += 1;
            }
        }
        if left == 0 {
            let _ = fs::remove_dir_all(&dir);
        }
    }
}

/// Delete every earlier save of every file. Returns how many were removed.
pub fn clear_versions() -> CmdResult<u64> {
    let s = store()?;
    let mut n = 0u64;
    if let Ok(rd) = fs::read_dir(&s.versions) {
        for e in rd.flatten().take(10_000) {
            let dir = e.path();
            if dir.is_dir() {
                n += version_files(&dir).len() as u64;
                fs::remove_dir_all(&dir).map_err(io_err)?;
            }
        }
    }
    s.versions_listed
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .1
        .clear();
    Ok(n)
}

/// Earlier saves of `path` (newest first), remembered for opening.
pub fn versions(doc: u32, path: &Path) -> CmdResult<Vec<VersionItem>> {
    let s = store()?;
    let files = version_dir(s, path, false)
        .map(|d| version_files(&d))
        .unwrap_or_default();
    let items = files
        .iter()
        .enumerate()
        .map(|(i, (p, n))| VersionItem {
            index: i as u32,
            saved: p
                .file_stem()
                .and_then(|x| x.to_str())
                .and_then(|x| x.parse::<u64>().ok())
                .map_or(0, |ms| ms / 1000),
            bytes: *n,
        })
        .collect();
    *s.versions_listed.lock().unwrap_or_else(|p| p.into_inner()) =
        (doc, files.into_iter().map(|x| x.0).collect());
    Ok(items)
}

/// Read a listed earlier save of document `doc`'s file with `layout`.
pub fn open_version(
    doc: u32,
    index: u32,
    layout: &Layout,
    ext: Option<&str>,
) -> CmdResult<Document> {
    let s = store()?;
    let path = {
        let l = s.versions_listed.lock().unwrap_or_else(|p| p.into_inner());
        if l.0 != doc {
            return Err(CmdError::new("bad_request", "list the earlier saves again"));
        }
        l.1.get(index as usize)
            .cloned()
            .ok_or_else(|| CmdError::new("bad_request", "list the earlier saves again"))?
    };
    let bytes = read_capped(&path, MAX_VERSION_BYTES)?;
    document_from(bytes, layout, ext)
}

#[cfg(test)]
mod tests {
    use super::*;
    use natendo_engine::OpenOptions;

    fn doc(text: &str) -> Document {
        let mut d = Document::from_bytes(
            text.as_bytes().to_vec(),
            OpenOptions::default(),
            Some("csv"),
        )
        .unwrap();
        while !d.index_step(1 << 20).unwrap() {}
        d
    }

    // One test: the store is set once per process.
    #[test]
    fn copies_versions_and_cleanup() {
        let base = crate::testdir::path("nde-recovery");
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("recovery")).unwrap();
        // Left-overs from an earlier run: a temporary file and an orphan.
        fs::write(base.join("recovery").join(".x.tmp"), b"junk").unwrap();
        fs::write(base.join("recovery").join("orphan.json"), b"{}").unwrap();
        let s = init_at(&base);
        assert!(!base.join("recovery").join(".x.tmp").exists());
        assert!(!base.join("recovery").join("orphan.json").exists());

        // A copy holds the unsaved edit, in the document's format.
        let mut d = doc("a,b\n1,2\n");
        d.set_cell(1, 1, "two".into()).unwrap();
        let cancel = AtomicBool::new(false);
        let stop = || cancel.load(Ordering::Relaxed);
        let r = write_copy(&d, 7, "t.csv", &stop).unwrap();
        assert!(matches!(r, Autosaved::Written { bytes: 10, .. }), "{r:?}");
        let (data, meta) = names(s, &s.session, 7);
        assert_eq!(fs::read_to_string(&data).unwrap(), "a,b\n1,two\n");
        assert!(meta.exists());
        // Cancelled: nothing changes and no temporary file stays.
        cancel.store(true, Ordering::Relaxed);
        assert_eq!(
            write_copy(&d, 7, "t.csv", &stop).unwrap(),
            Autosaved::Skipped
        );
        assert_eq!(fs::read_to_string(&data).unwrap(), "a,b\n1,two\n");
        assert!(fs::read_dir(&s.recovery)
            .unwrap()
            .flatten()
            .all(|e| !e.file_name().to_string_lossy().ends_with(".tmp")));
        // This session's copies are not offered back...
        assert!(list().unwrap().is_empty());
        // ...a copy from an earlier session is, and opens as unsaved work.
        let (od, om) = names(s, "dead-1", 3);
        fs::copy(&data, &od).unwrap();
        let mut m = read_meta(&meta).unwrap();
        m.session = "dead-1".into();
        m.doc = 3;
        fs::write(&om, serde_json::to_vec(&m).unwrap()).unwrap();
        let items = list().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "t.csv");
        let (rd, title, held) = open(0).unwrap();
        assert_eq!(title, "t.csv (recovered)");
        assert_eq!(rd.cell(1, 1).as_deref(), Some("two"));
        assert!(rd.path().is_none());
        let own = adopt(held, 9);
        assert!(!od.exists() && !om.exists());
        // Still a described copy: offered again if the app stops now.
        assert!(own.0.exists() && own.0.with_extension(META_EXT).exists());
        // Closing and quitting remove the session's copies.
        forget(7);
        assert!(!data.exists() && !meta.exists());
        forget_session();
        assert!(!own.0.exists() && !own.0.with_extension(META_EXT).exists());

        // Report notes (C4): set-aside rows are only in the notes, so the copy
        // holds them (even with the save switch off) and the recovered tab has
        // them as notes; saving it gives the original bytes back.
        let report = "Sales\r\nname,n\r\nann,1\r\nTotal,1\r\n";
        let mut d = Document::from_bytes(
            report.as_bytes().to_vec(),
            OpenOptions {
                skip_lines: Some(1),
                ..Default::default()
            },
            Some("csv"),
        )
        .unwrap();
        d.set_aside_rows(2, 1, natendo_engine::document::report::Place::Foot)
            .unwrap();
        d.set_keep_notes(false);
        cancel.store(false, Ordering::Relaxed);
        let r = write_copy(&d, 11, "r.csv", &stop).unwrap();
        assert!(matches!(r, Autosaved::Written { .. }), "{r:?}");
        let (data, meta) = names(s, &s.session, 11);
        assert_eq!(fs::read_to_string(&data).unwrap(), report);
        let (od, om) = names(s, "dead-2", 4);
        fs::rename(&data, &od).unwrap();
        let mut m = read_meta(&meta).unwrap();
        m.session = "dead-2".into();
        m.doc = 4;
        fs::write(&om, serde_json::to_vec(&m).unwrap()).unwrap();
        fs::remove_file(&meta).unwrap();
        assert_eq!(list().unwrap().len(), 1);
        // An open that is not adopted puts the copy back.
        drop(open(0).unwrap());
        assert!(od.exists() && om.exists());
        let (mut rd, _, held) = open(0).unwrap();
        assert_eq!(rd.total_rows(), 2);
        let n = rd.note_counts();
        assert_eq!((n.above_file, n.below_file, n.keep), (1, 1, false));
        rd.set_keep_notes(true);
        let out = base.join("recovered.csv");
        rd.save(natendo_engine::save::SaveOptions {
            path: Some(out.clone()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(fs::read_to_string(&out).unwrap(), report);
        // Closing the tab removes the file it was recovered from.
        let own = adopt(held, 12);
        let file = own.0.clone();
        drop(own);
        assert!(!file.exists() && !file.with_extension(META_EXT).exists());
        assert!(list().unwrap().is_empty());

        // Size rules, with made-up limits and free space.
        let d = doc("a,b\n1,2\n");
        let never = || false;
        let limits = |copy, total| Limits {
            copy,
            total,
            reserve: 100,
        };
        let run = |l: &Limits, free: u64| {
            let b = begin_with(&d, 901, "s.csv", &never, l, &move || Some(free)).unwrap();
            finish_copy(b, &|| true).unwrap()
        };
        assert_eq!(run(&limits(7, 1 << 20), 1 << 20), Autosaved::TooLarge);
        assert!(matches!(
            run(&limits(1 << 20, 1 << 20), 107),
            Autosaved::NoRoom { .. }
        ));
        assert!(matches!(
            run(&limits(1 << 20, 1 << 20), 108),
            Autosaved::Written { .. }
        ));
        // A full folder refuses a new copy and removes nobody's.
        let (other, _) = names(s, &s.session, 901);
        let full = limits(1 << 20, 1);
        let b = begin_with(&d, 902, "f.csv", &never, &full, &|| None).unwrap();
        assert_eq!(finish_copy(b, &|| true).unwrap(), Autosaved::Full);
        assert!(other.exists() && other.with_extension(META_EXT).exists());

        // Saved or closed between writing and renaming: no copy is left.
        let b = begin_copy(&d, 901, "s.csv", &never).unwrap();
        forget(901);
        assert_eq!(finish_copy(b, &|| true).unwrap(), Autosaved::Skipped);
        assert!(!other.exists() && !other.with_extension(META_EXT).exists());
        let b = begin_copy(&d, 901, "s.csv", &never).unwrap();
        assert_eq!(finish_copy(b, &|| false).unwrap(), Autosaved::Skipped);
        assert!(!other.exists());

        // A crash mid-write leaves a temporary file; the last good copy stays
        // and the next start removes the left-over.
        assert!(matches!(
            write_copy(&d, 903, "c.csv", &never).unwrap(),
            Autosaved::Written { .. }
        ));
        let (data, meta) = names(s, &s.session, 903);
        let Begun::Ready(mut p) = begin_copy(&d, 903, "c.csv", &never).unwrap() else {
            panic!("not written");
        };
        p.temp.file = None;
        let left = p.temp.path.clone();
        std::mem::forget(p);
        assert!(left.exists());
        prune_old(&s.recovery);
        assert!(!left.exists() && data.exists() && meta.exists());
        forget(903);

        // Earlier saves: none while the switch is off...
        let file = base.join("data.csv");
        fs::write(&file, "x\n1\n").unwrap();
        keep_version(&file);
        assert!(versions(1, &file).unwrap().is_empty());
        // ...and the file as it was before each save once it is on.
        set_keep_versions(true);
        keep_version(&file);
        let v = versions(1, &file).unwrap();
        assert_eq!(v.len(), 1);
        let layout = Layout::of(&natendo_engine::Dialect::CSV, 0);
        let vd = open_version(1, 0, &layout, Some("csv")).unwrap();
        assert_eq!(vd.cell(1, 0).as_deref(), Some("1"));
        assert!(open_version(2, 0, &layout, Some("csv")).is_err());
        // An earlier save opened from an encrypted file's tab stays secret.
        let docs = crate::docs::Docs::default();
        for secret in [false, true] {
            let id = docs.open_path(&file, false).unwrap().id;
            if secret {
                docs.mark_encrypted(id);
            }
            assert_eq!(docs.versions(id).unwrap().len(), 1);
            let new = docs.version_open(id, 0, "earlier").unwrap().id;
            assert_eq!(docs.encrypted_copy(new).unwrap(), secret);
            assert_eq!(docs.is_private(new).unwrap(), secret);
        }
        // Another file never sees them.
        assert!(versions(1, &base.join("other.csv")).unwrap().is_empty());
        // Deleting them all empties the folder.
        assert_eq!(clear_versions().unwrap(), 1);
        assert!(versions(1, &file).unwrap().is_empty());
        assert_eq!(fs::read_dir(&s.versions).unwrap().count(), 0);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn capped_writer_stops() {
        let never = || false;
        let mut w = Capped {
            inner: Vec::new(),
            left: 4,
            cancel: &never,
            too_large: false,
            free: &|| None,
            reserve: 0,
            unchecked: 0,
            no_room: false,
        };
        assert!(w.write_all(b"abc").is_ok());
        assert!(w.write_all(b"de").is_err());
        assert!(w.too_large);
    }

    #[test]
    fn capped_writer_goes_in_pieces_and_watches_the_disk() {
        let never = || false;
        let mut w = Capped {
            inner: io::sink(),
            left: u64::MAX,
            cancel: &never,
            too_large: false,
            free: &|| Some(9),
            reserve: 10,
            unchecked: 0,
            no_room: false,
        };
        let big = vec![0u8; WRITE_PIECE * 3];
        assert_eq!(w.write(&big).unwrap(), WRITE_PIECE);
        w.unchecked = SPACE_CHECK;
        assert!(w.write_all(&big).is_err());
        assert!(w.no_room);
    }
}

#[cfg(test)]
mod under_tests {
    use super::under;
    use std::path::Path;

    #[test]
    fn drive_roots_and_separators() {
        let dir = crate::testdir::path("natendo-under");
        let root: std::path::PathBuf = dir.ancestors().last().unwrap().to_path_buf();
        assert!(under(&dir.join("a.csv"), &root), "{root:?}");
        assert!(under(&dir.join("a.csv"), &dir));
        assert!(!under(Path::new(&format!("{}x", dir.display())), &dir));
    }
}
