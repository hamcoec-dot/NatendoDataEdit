//! The Recovery files window: every recovery copy and earlier save in one
//! list, with their sizes, and ways to open, compare and delete them.
//!
//! The webview only ever sees a name, a short folder and an id. Ids are
//! never reused, so an id from an old listing can never name another file:
//! it is simply unknown. Paths are kept here, and every file is checked at
//! the moment it is touched: it must sit directly in the recovery folder
//! (or in one folder of the earlier saves) and must not be a link or a
//! junction. A copy a tab of this run is using (decided by its name, under
//! the same lock that opening and finishing a copy use) is never removed.
//! Deleting is permanent: nothing goes to the Recycle Bin.

use super::*;
use serde::Deserialize;
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// Most rows listed (the totals still count everything).
pub const MAX_ROWS: usize = 10_000;
/// A temporary file this old is a leftover, not a write in progress.
const STALE_TMP_SECS: u64 = 86_400;
/// Longest the listing spends looking for the originals.
const ORIGINALS_BUDGET: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Unsaved,
    Earlier,
}

/// One row of the window.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ManagedItem {
    pub id: u64,
    pub kind: Kind,
    pub name: String,
    /// The end of the folder it came from (never a full path).
    pub folder: String,
    pub saved: u64,
    pub rows: Option<u64>,
    /// The copy and its description file.
    pub bytes: u64,
    /// A tab of this run uses it: it cannot be deleted.
    pub in_use: bool,
    /// Left by a file in private file mode: delete only.
    pub private: bool,
    /// Its description cannot be read: delete only.
    pub damaged: bool,
    pub can_compare: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Totals {
    /// Everything in the recovery folder (data, descriptions, leftovers).
    pub unsaved_bytes: u64,
    pub unsaved_count: u64,
    pub earlier_bytes: u64,
    pub earlier_count: u64,
    /// Temporary files over a day old (a crash left them).
    pub stale_count: u64,
    pub stale_bytes: u64,
    pub free: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ManagedList {
    pub items: Vec<ManagedItem>,
    pub totals: Totals,
    /// More than [`MAX_ROWS`] copies exist; the rest are not listed.
    pub truncated: bool,
}

#[derive(Debug, Clone)]
struct Rec {
    id: u64,
    kind: Kind,
    data: PathBuf,
    /// The description file of a recovery copy.
    meta: Option<PathBuf>,
    bytes: u64,
    saved: u64,
    private: bool,
    damaged: bool,
}

/// What a search looks at in one row (all folded, kept from the listing so a
/// search never reads the disk). A private row offers only its label.
#[derive(Debug, Clone)]
struct Hay {
    id: u64,
    path: String,
    name: String,
    /// The full folder; it never leaves the backend.
    folder: String,
    ext: String,
    saved_ms: i64,
    bytes: u64,
}

fn hay_of(id: u64, name: &str, folder: &Path, saved: u64, bytes: u64, private: bool) -> Hay {
    use natendo_engine::qsearch::fold;
    let (name, folder, ext) = if private {
        ("Private file".to_string(), String::new(), String::new())
    } else {
        let folder = if folder.as_os_str().is_empty() {
            String::new()
        } else {
            crate::extras::shown_path(folder)
        };
        let ext = Path::new(name)
            .extension()
            .map(|e| e.to_string_lossy().into_owned())
            .unwrap_or_default();
        (name.to_string(), folder, ext)
    };
    let path = if folder.is_empty() {
        name.clone()
    } else {
        format!("{folder}\\{name}")
    };
    Hay {
        id,
        path: fold(&path),
        name: fold(&name),
        folder: fold(&folder),
        ext: fold(&ext),
        saved_ms: i64::try_from(saved.saturating_mul(1000)).unwrap_or(i64::MAX),
        bytes,
    }
}

/// The rows a search keeps.
#[derive(Debug, Clone, Serialize)]
pub struct Found {
    /// The number of the search this answers.
    pub seq: u64,
    /// Ids of the matching rows (newest first); never names or paths.
    pub ids: Vec<u64>,
    /// A one-line note when the text was searched as plain words.
    pub hint: Option<String>,
}

#[derive(Default)]
pub struct Listing {
    recs: Vec<Rec>,
    hay: Vec<Hay>,
    totals: Totals,
    next_id: u64,
}

/// What a delete did.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Deleted {
    pub removed: Vec<u64>,
    /// Left alone: a tab is using them.
    pub in_use: u32,
    /// Already gone (or not from the last listing).
    pub gone: u32,
    pub failed: u32,
    pub freed: u64,
    pub totals: Totals,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Older {
    pub ids: Vec<u64>,
    pub bytes: u64,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// A link, junction or other reparse point: never followed or deleted through.
fn is_link(md: &fs::Metadata) -> bool {
    if md.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        md.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn plain_file(md: &fs::Metadata) -> bool {
    md.is_file() && !is_link(md)
}

fn plain_dir(md: &fs::Metadata) -> bool {
    md.is_dir() && !is_link(md)
}

/// The last two folders of the folder `file` is in, for showing.
pub fn short_folder(file: &Path) -> String {
    let names: Vec<String> = file
        .parent()
        .map(|d| {
            d.components()
                .filter_map(|c| match c {
                    std::path::Component::Normal(n) => Some(n.to_string_lossy().into_owned()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let keep = names.len().min(2);
    let tail = names[names.len() - keep..].join("\\");
    if names.len() > keep {
        format!("…\\{tail}")
    } else {
        tail
    }
}

fn secs_of(t: std::io::Result<SystemTime>) -> u64 {
    t.ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

fn stale_tmp(name: &str, md: &fs::Metadata) -> bool {
    name.starts_with('.')
        && name.ends_with(".tmp")
        && secs_of(md.modified()) + STALE_TMP_SECS < now_secs()
}

fn read_small(p: &Path) -> Option<Vec<u8>> {
    let f = fs::File::open(p).ok()?;
    let mut b = Vec::new();
    f.take(MAX_META_BYTES).read_to_end(&mut b).ok()?;
    Some(b)
}

fn version_source(dir: &Path) -> Option<PathBuf> {
    let v: VersionInfo = serde_json::from_slice(&read_small(&dir.join("info.json"))?).ok()?;
    Some(PathBuf::from(v.path))
}

/// Whether a tab of this run uses the copy `data` (called with the state
/// lock held, so nothing changes meanwhile).
fn in_use(s: &Store, st: &State, data: &Path) -> bool {
    let prefix = format!("{}-", s.session);
    data.file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with(&prefix))
        || st.held.values().any(|h| h == data)
}

/// Everything kept, newest first. `private` says whether a file is in
/// private file mode.
pub fn manage_list(private: &dyn Fn(&Path) -> bool) -> CmdResult<ManagedList> {
    Ok(list_in(store()?, private))
}

fn list_in(s: &Store, private: &dyn Fn(&Path) -> bool) -> ManagedList {
    list_with(s, private, MAX_ROWS)
}

fn list_with(s: &Store, private: &dyn Fn(&Path) -> bool, max_rows: usize) -> ManagedList {
    let started = Instant::now();
    let mut exists: std::collections::HashMap<PathBuf, bool> = Default::default();
    let mut originals = |p: &Path| -> bool {
        if let Some(&e) = exists.get(p) {
            return e;
        }
        let e = started.elapsed() > ORIGINALS_BUDGET || fs::metadata(p).is_ok_and(|m| m.is_file());
        exists.insert(p.to_path_buf(), e);
        e
    };
    let mut totals = Totals::default();
    let mut recs: Vec<Rec> = Vec::new();
    let mut items: Vec<ManagedItem> = Vec::new();
    let mut hay: Vec<Hay> = Vec::new();
    let mut next = lock(&s.managed).next_id;
    let mut truncated = false;
    let session = format!("{}-", s.session);

    if let Ok(rd) = fs::read_dir(&s.recovery) {
        for e in rd.flatten() {
            let Ok(md) = e.metadata() else { continue };
            if !plain_file(&md) {
                continue;
            }
            totals.unsaved_bytes += md.len();
            let file = e.file_name().to_string_lossy().into_owned();
            if stale_tmp(&file, &md) {
                totals.stale_count += 1;
                totals.stale_bytes += md.len();
                continue;
            }
            let data = e.path();
            if data.extension().is_none_or(|x| x != DATA_EXT) {
                continue;
            }
            totals.unsaved_count += 1;
            if recs.len() >= max_rows {
                truncated = true;
                continue;
            }
            let meta = data.with_extension(META_EXT);
            let meta_len = fs::symlink_metadata(&meta)
                .ok()
                .filter(plain_file)
                .map(|m| m.len());
            let m = meta_len.and_then(|_| read_meta(&meta));
            next += 1;
            let saved_default = secs_of(md.modified());
            let (name, folder, saved, rows, is_private, source) = match &m {
                Some(m) => {
                    let src = m.path.as_deref().map(PathBuf::from);
                    let secret = src.as_deref().is_some_and(private);
                    if secret {
                        (
                            "Private file".into(),
                            String::new(),
                            m.saved,
                            None,
                            true,
                            None,
                        )
                    } else {
                        (
                            m.title.clone(),
                            src.as_deref().map(short_folder).unwrap_or_default(),
                            m.saved,
                            Some(m.rows),
                            false,
                            src,
                        )
                    }
                }
                None => (
                    "Damaged recovery copy".into(),
                    String::new(),
                    saved_default,
                    None,
                    false,
                    None,
                ),
            };
            let bytes = md.len() + meta_len.unwrap_or(0);
            let can_compare = source.as_deref().is_some_and(&mut originals);
            hay.push(hay_of(
                next,
                &name,
                source
                    .as_deref()
                    .and_then(Path::parent)
                    .unwrap_or(Path::new("")),
                saved,
                bytes,
                is_private,
            ));
            items.push(ManagedItem {
                id: next,
                kind: Kind::Unsaved,
                name,
                folder,
                saved,
                rows,
                bytes,
                in_use: file.starts_with(&session),
                private: is_private,
                damaged: m.is_none(),
                can_compare,
            });
            recs.push(Rec {
                id: next,
                kind: Kind::Unsaved,
                data,
                meta: Some(meta),
                bytes,
                saved,
                private: is_private,
                damaged: m.is_none(),
            });
        }
    }

    if let Ok(rd) = fs::read_dir(&s.versions) {
        for d in rd.flatten().take(MAX_ROWS) {
            let Ok(dmd) = d.metadata() else { continue };
            if !plain_dir(&dmd) {
                continue;
            }
            let dir = d.path();
            let source = version_source(&dir);
            let secret = source.as_deref().is_some_and(private);
            let (name, folder) = match (&source, secret) {
                (Some(p), false) => (
                    p.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    short_folder(p),
                ),
                (_, true) => ("Private file".to_string(), String::new()),
                (None, _) => ("Earlier save".to_string(), String::new()),
            };
            let can_compare = !secret && source.as_deref().is_some_and(&mut originals);
            let Ok(rd) = fs::read_dir(&dir) else { continue };
            for e in rd.flatten().take(1_000) {
                let Ok(md) = e.metadata() else { continue };
                if !plain_file(&md) {
                    continue;
                }
                totals.earlier_bytes += md.len();
                let file = e.file_name().to_string_lossy().into_owned();
                if stale_tmp(&file, &md) {
                    totals.stale_count += 1;
                    totals.stale_bytes += md.len();
                    continue;
                }
                let data = e.path();
                if data.extension().is_none_or(|x| x != VERSION_EXT) {
                    continue;
                }
                totals.earlier_count += 1;
                if recs.len() >= max_rows {
                    truncated = true;
                    continue;
                }
                next += 1;
                let saved = data
                    .file_stem()
                    .and_then(|x| x.to_str())
                    .and_then(|x| x.parse::<u64>().ok())
                    .map_or_else(|| secs_of(md.modified()), |ms| ms / 1000);
                hay.push(hay_of(
                    next,
                    &name,
                    source
                        .as_deref()
                        .and_then(Path::parent)
                        .unwrap_or(Path::new("")),
                    saved,
                    md.len(),
                    secret,
                ));
                items.push(ManagedItem {
                    id: next,
                    kind: Kind::Earlier,
                    name: name.clone(),
                    folder: folder.clone(),
                    saved,
                    rows: None,
                    bytes: md.len(),
                    in_use: false,
                    private: secret,
                    damaged: source.is_none(),
                    can_compare,
                });
                recs.push(Rec {
                    id: next,
                    kind: Kind::Earlier,
                    data,
                    meta: None,
                    bytes: md.len(),
                    saved,
                    private: secret,
                    damaged: source.is_none(),
                });
            }
        }
    }

    totals.free = natendo_engine::sysmem::disk_free(&s.recovery);
    items.sort_by_key(|i| std::cmp::Reverse(i.saved));
    *lock(&s.managed) = Listing {
        recs,
        hay,
        totals: totals.clone(),
        next_id: next,
    };
    ManagedList {
        items,
        totals,
        truncated,
    }
}

/// Which rows of the last listing match `text` (see `natendo_engine::qsearch`).
/// Looks only at what the listing kept in memory.
pub fn manage_search(text: &str, seq: u64, tz: i32) -> CmdResult<Found> {
    Ok(search_in(store()?, text, seq, tz, now_secs() * 1000))
}

fn search_in(s: &Store, text: &str, seq: u64, tz: i32, now_ms: u64) -> Found {
    use natendo_engine::qsearch::{Options, Query, Row};
    let q = Query::parse(
        text,
        &Options {
            now_ms: i64::try_from(now_ms).unwrap_or(i64::MAX),
            tz_min: tz,
            size_ok: true,
        },
    );
    let l = lock(&s.managed);
    let ids = l
        .hay
        .iter()
        .filter(|h| {
            q.matches(&Row {
                path: &h.path,
                name: &h.name,
                folder: &h.folder,
                ext: &h.ext,
                when: Some(h.saved_ms),
                size: Some(h.bytes),
            })
        })
        .map(|h| h.id)
        .collect();
    Found {
        seq,
        ids,
        hint: q.hint().map(str::to_string),
    }
}

/// The listed copy `id` (a copy of its record).
fn rec_of(s: &Store, id: u64) -> CmdResult<Rec> {
    lock(&s.managed)
        .recs
        .iter()
        .find(|r| r.id == id)
        .cloned()
        .ok_or_else(|| CmdError::new("bad_request", "list the recovery files again"))
}

/// The folder `rec` must be in, if `rec` is where the listing found it
/// and is a plain file there (no link anywhere on the last step).
fn confined(s: &Store, rec: &Rec) -> Result<bool, ()> {
    let parent = rec.data.parent().ok_or(())?;
    let ok_parent = match rec.kind {
        Kind::Unsaved => parent == s.recovery,
        Kind::Earlier => {
            parent.parent() == Some(s.versions.as_path())
                && fs::symlink_metadata(parent).is_ok_and(|m| plain_dir(&m))
        }
    };
    if !ok_parent {
        return Err(());
    }
    match fs::symlink_metadata(&rec.data) {
        Ok(m) if plain_file(&m) => Ok(true),
        Ok(_) => Err(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err(()),
    }
}

enum Removed {
    Gone,
    Done(u64),
    Failed,
}

/// Remove one listed copy: its description first, then the data (for an
/// earlier save, the folder's description goes with the last one).
fn remove_rec(s: &Store, rec: &Rec) -> Removed {
    match confined(s, rec) {
        Ok(true) => {}
        Ok(false) => return Removed::Gone,
        Err(()) => return Removed::Failed,
    }
    let mut freed = 0;
    if let Some(meta) = &rec.meta {
        match fs::symlink_metadata(meta) {
            Ok(m) if plain_file(&m) => {
                if fs::remove_file(meta).is_err() {
                    return Removed::Failed;
                }
                freed += m.len();
            }
            Ok(_) => return Removed::Failed,
            Err(_) => {}
        }
    }
    let len = fs::symlink_metadata(&rec.data).map_or(0, |m| m.len());
    if fs::remove_file(&rec.data).is_err() {
        return Removed::Failed;
    }
    freed += len;
    if rec.kind == Kind::Earlier {
        if let Some(dir) = rec.data.parent() {
            if version_files(dir).is_empty() {
                let info = dir.join("info.json");
                if let Ok(m) = fs::symlink_metadata(&info) {
                    if plain_file(&m) && fs::remove_file(&info).is_ok() {
                        freed += m.len();
                    }
                }
                let _ = fs::remove_dir(dir);
            }
        }
    }
    Removed::Done(freed)
}

/// Delete the listed copies `ids`, permanently. A copy a tab uses is kept.
pub fn manage_delete(ids: &[u64]) -> CmdResult<Deleted> {
    Ok(delete_in(store()?, ids))
}

fn delete_in(s: &Store, ids: &[u64]) -> Deleted {
    let mut out = Deleted::default();
    let wanted: HashSet<u64> = ids.iter().copied().collect();
    let recs: Vec<Rec> = lock(&s.managed)
        .recs
        .iter()
        .filter(|r| wanted.contains(&r.id))
        .cloned()
        .collect();
    out.gone = (wanted.len() - recs.len()) as u32;
    let mut by_kind = (0u64, 0u64);
    for rec in &recs {
        // Decided and done under the lock, one copy at a time.
        let st = state(s);
        if in_use(s, &st, &rec.data) {
            out.in_use += 1;
            continue;
        }
        match remove_rec(s, rec) {
            Removed::Done(n) => {
                out.removed.push(rec.id);
                out.freed += n;
                match rec.kind {
                    Kind::Unsaved => by_kind.0 += n,
                    Kind::Earlier => by_kind.1 += n,
                }
            }
            Removed::Gone => {
                out.removed.push(rec.id);
                out.gone += 1;
            }
            Removed::Failed => out.failed += 1,
        }
    }
    let mut l = lock(&s.managed);
    let gone: HashSet<u64> = out.removed.iter().copied().collect();
    let kinds: Vec<Kind> = l
        .recs
        .iter()
        .filter(|r| gone.contains(&r.id))
        .map(|r| r.kind)
        .collect();
    for k in kinds {
        match k {
            Kind::Unsaved => l.totals.unsaved_count = l.totals.unsaved_count.saturating_sub(1),
            Kind::Earlier => l.totals.earlier_count = l.totals.earlier_count.saturating_sub(1),
        }
    }
    l.recs.retain(|r| !gone.contains(&r.id));
    l.totals.unsaved_bytes = l.totals.unsaved_bytes.saturating_sub(by_kind.0);
    l.totals.earlier_bytes = l.totals.earlier_bytes.saturating_sub(by_kind.1);
    l.totals.free = natendo_engine::sysmem::disk_free(&s.recovery);
    out.totals = l.totals.clone();
    out
}

/// The listed copies saved more than `days` days ago that can be deleted:
/// for "Delete older than...", which asks first.
pub fn manage_older(days: u64, kind: Option<Kind>) -> CmdResult<Older> {
    let before = now_secs().saturating_sub(days.saturating_mul(86_400));
    Ok(older_in(store()?, before, kind))
}

fn older_in(s: &Store, before: u64, kind: Option<Kind>) -> Older {
    let st = state(s);
    let l = lock(&s.managed);
    let mut out = Older::default();
    for r in l
        .recs
        .iter()
        .filter(|r| r.saved < before && kind.is_none_or(|k| k == r.kind))
        .filter(|r| !in_use(s, &st, &r.data))
    {
        out.ids.push(r.id);
        out.bytes += r.bytes;
    }
    out
}

/// Remove temporary files over a day old from the two folders.
pub fn manage_delete_stale() -> CmdResult<Totals> {
    Ok(stale_in(store()?))
}

fn stale_in(s: &Store) -> Totals {
    let (mut rb, mut vb) = (0u64, 0u64);
    let sweep = |dir: &Path, bytes: &mut u64| {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.flatten().take(10_000) {
            let Ok(md) = e.metadata() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            if plain_file(&md) && stale_tmp(&name, &md) && fs::remove_file(e.path()).is_ok() {
                *bytes += md.len();
            }
        }
    };
    sweep(&s.recovery, &mut rb);
    if let Ok(rd) = fs::read_dir(&s.versions) {
        for d in rd.flatten().take(10_000) {
            if d.metadata().is_ok_and(|m| plain_dir(&m)) {
                sweep(&d.path(), &mut vb);
            }
        }
    }
    let mut l = lock(&s.managed);
    l.totals.unsaved_bytes = l.totals.unsaved_bytes.saturating_sub(rb);
    l.totals.earlier_bytes = l.totals.earlier_bytes.saturating_sub(vb);
    l.totals.stale_count = 0;
    l.totals.stale_bytes = 0;
    l.totals.free = natendo_engine::sysmem::disk_free(&s.recovery);
    l.totals.clone()
}

/// The folder to show in Explorer (the window never sends a path).
pub fn manage_folder(kind: Kind) -> CmdResult<PathBuf> {
    let s = store()?;
    Ok(match kind {
        Kind::Unsaved => s.recovery.clone(),
        Kind::Earlier => s.versions.clone(),
    })
}

/// A listed recovery copy opened like the startup dialog does: the
/// document, its title and the claim on the file.
pub fn manage_open(
    id: u64,
    private: &dyn Fn(&Path) -> bool,
) -> CmdResult<(Document, String, Held)> {
    open_in(store()?, id, private)
}

fn open_in(
    s: &Store,
    id: u64,
    private: &dyn Fn(&Path) -> bool,
) -> CmdResult<(Document, String, Held)> {
    let rec = rec_of(s, id)?;
    if rec.kind != Kind::Unsaved || rec.private || rec.damaged {
        return Err(CmdError::new("invalid", "this copy cannot be opened"));
    }
    // Private mode is checked again now: it may have been turned on since the list.
    let original = rec.meta.as_deref().and_then(read_meta).and_then(|m| m.path);
    if original.is_some_and(|p| private(Path::new(&p))) {
        return Err(CmdError::new("invalid", "this copy cannot be opened"));
    }
    if !matches!(confined(s, &rec), Ok(true)) {
        return Err(CmdError::new("error", "the recovery copy is gone"));
    }
    if in_use(s, &state(s), &rec.data) {
        return Err(CmdError::new("invalid", "this copy is open in a tab now"));
    }
    open_at(s, rec.data, rec.meta.unwrap_or_default())
}

/// A listed earlier save read as a new document: (document, file name,
/// when it was saved).
pub fn manage_open_earlier(
    id: u64,
    private: &dyn Fn(&Path) -> bool,
) -> CmdResult<(Document, String, u64)> {
    open_earlier_in(store()?, id, private)
}

fn open_earlier_in(
    s: &Store,
    id: u64,
    private: &dyn Fn(&Path) -> bool,
) -> CmdResult<(Document, String, u64)> {
    let rec = rec_of(s, id)?;
    if rec.kind != Kind::Earlier || rec.private || rec.damaged {
        return Err(CmdError::new("invalid", "this save cannot be opened"));
    }
    if rec
        .data
        .parent()
        .and_then(version_source)
        .is_some_and(|p| private(&p))
    {
        return Err(CmdError::new("invalid", "this save cannot be opened"));
    }
    if !matches!(confined(s, &rec), Ok(true)) {
        return Err(CmdError::new("error", "the earlier save is gone"));
    }
    let name = rec
        .data
        .parent()
        .and_then(version_source)
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "earlier save".into());
    let ext = Path::new(&name)
        .extension()
        .map(|e| e.to_string_lossy().into_owned());
    let bytes = read_capped(&rec.data, MAX_VERSION_BYTES)?;
    let mut d = Document::from_bytes(
        bytes,
        natendo_engine::OpenOptions::default(),
        ext.as_deref(),
    )?;
    while !d.index_step(64 << 20)? {}
    Ok((d, name, rec.saved))
}

/// What a comparison needs: the kept copy and the original file as it is
/// on disk, both read into memory only (nothing is written anywhere).
pub struct ToCompare {
    pub copy: Document,
    pub original: Document,
    pub name: String,
}

/// Read the copy `id` and its original (the path comes from the copy's
/// description file, read here) for a comparison.
pub fn manage_compare(
    id: u64,
    max_bytes: u64,
    private: &dyn Fn(&Path) -> bool,
) -> CmdResult<ToCompare> {
    compare_in(store()?, id, max_bytes, private)
}

fn compare_in(
    s: &Store,
    id: u64,
    max_bytes: u64,
    private: &dyn Fn(&Path) -> bool,
) -> CmdResult<ToCompare> {
    let rec = rec_of(s, id)?;
    if rec.private || rec.damaged {
        return Err(CmdError::new("invalid", "this copy cannot be compared"));
    }
    if !matches!(confined(s, &rec), Ok(true)) {
        return Err(CmdError::new("error", "the copy is gone"));
    }
    let (path, meta) = match rec.kind {
        Kind::Unsaved => {
            let m = rec
                .meta
                .as_deref()
                .and_then(read_meta)
                .ok_or_else(|| CmdError::new("error", "the recovery copy cannot be read"))?;
            (m.path.clone().map(PathBuf::from), Some(m))
        }
        Kind::Earlier => (rec.data.parent().and_then(version_source), None),
    };
    let path = path.ok_or_else(|| CmdError::new("no_path", "this copy has no original file"))?;
    if private(&path) {
        return Err(CmdError::new("invalid", "this copy cannot be compared"));
    }
    let too_large = || CmdError::new("too_large", "this file is too large to compare here");
    match fs::metadata(&path) {
        Ok(m) if m.is_file() && m.len() > max_bytes => return Err(too_large()),
        Ok(m) if m.is_file() => {}
        _ => {
            return Err(CmdError::new(
                "not_found",
                "the original file is gone, so there is nothing to compare with",
            ))
        }
    }
    if fs::metadata(&rec.data).map_err(io_err)?.len() > max_bytes {
        return Err(too_large());
    }
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase());
    let bytes = read_capped(&rec.data, max_bytes)?;
    let (copy, original) = match meta {
        Some(m) => {
            let copy =
                Document::from_bytes(bytes, open_options(&m.layout, m.tail)?, ext.as_deref())?;
            let original = Document::open_indexed(&path, open_options(&m.layout, 0)?, None)?;
            (copy, original)
        }
        None => {
            let original =
                Document::open_indexed(&path, natendo_engine::OpenOptions::default(), None)?;
            let layout = Layout::of(&original.format().dialect, original.preamble_lines());
            (document_from(bytes, &layout, ext.as_deref())?, original)
        }
    };
    let mut copy = copy;
    while !copy.index_step(64 << 20)? {}
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(ToCompare {
        copy,
        original,
        name,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: &str = "me-1";

    fn store_at(name: &str) -> Store {
        let base = crate::testdir::path(name);
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("recovery")).unwrap();
        fs::create_dir_all(base.join("versions")).unwrap();
        Store {
            recovery: base.join("recovery"),
            versions: base.join("versions"),
            session: ME.into(),
            listed: Mutex::new(Vec::new()),
            versions_listed: Mutex::new((0, Vec::new())),
            managed: Mutex::default(),
            state: Mutex::default(),
        }
    }

    fn layout() -> Layout {
        Layout {
            delimiter: ",".into(),
            quote: Some("\"".into()),
            escape: None,
            merge: false,
            skip_lines: 0,
        }
    }

    /// A made-up copy of session `session`, document `doc`.
    fn put_copy(
        s: &Store,
        session: &str,
        doc: u32,
        title: &str,
        path: Option<&str>,
        saved: u64,
    ) -> PathBuf {
        let (data, meta) = names(s, session, doc);
        let text = "a,b\n1,2\n";
        fs::write(&data, text).unwrap();
        let m = Meta {
            version: 1,
            session: session.into(),
            doc,
            title: title.into(),
            path: path.map(Into::into),
            ext: Some("csv".into()),
            layout: layout(),
            saved,
            rows: 2,
            bytes: text.len() as u64,
            tail: 0,
            notes_off: false,
        };
        fs::write(&meta, serde_json::to_vec(&m).unwrap()).unwrap();
        data
    }

    fn put_version(s: &Store, key: &str, path: &str, ms: u64) -> PathBuf {
        let dir = s.versions.join(key);
        fs::create_dir_all(&dir).unwrap();
        let info = serde_json::to_vec(&VersionInfo { path: path.into() }).unwrap();
        fs::write(dir.join("info.json"), info).unwrap();
        let f = dir.join(format!("{ms:013}.{VERSION_EXT}"));
        fs::write(&f, "a,b\n1,2\n").unwrap();
        f
    }

    fn none(_: &Path) -> bool {
        false
    }

    fn dir_bytes(dir: &Path) -> u64 {
        fs::read_dir(dir)
            .unwrap()
            .flatten()
            .map(|e| {
                let m = e.metadata().unwrap();
                if m.is_dir() {
                    dir_bytes(&e.path())
                } else {
                    m.len()
                }
            })
            .sum()
    }

    fn id_of(l: &ManagedList, name: &str) -> u64 {
        l.items.iter().find(|i| i.name == name).unwrap().id
    }

    /// An absolute made-up path on any platform.
    fn abs(parts: &[&str]) -> String {
        let mut p = PathBuf::from(if cfg!(windows) { r"C:\" } else { "/" });
        p.extend(parts);
        p.to_string_lossy().into_owned()
    }

    #[test]
    fn listing_gives_names_short_folders_and_ids_only() {
        let s = store_at("nde-manage-list");
        let voters = abs(&["Users", "someone", "Docs", "Voters", "2026", "voters.csv"]);
        put_copy(&s, "dead-1", 1, "voters.csv", Some(&voters), 100);
        put_version(&s, "k1", &voters, 5_000_000);
        let l = list_in(&s, &none);
        assert_eq!(l.items.len(), 2);
        let c = l.items.iter().find(|i| i.kind == Kind::Unsaved).unwrap();
        assert_eq!(c.name, "voters.csv");
        assert_eq!(c.folder, "…\\Voters\\2026");
        assert_eq!(c.rows, Some(2));
        let json = serde_json::to_string(&l).unwrap();
        assert!(
            !json.contains("someone") && !json.contains("C:\\\\"),
            "{json}"
        );
        // The totals are what the folders hold, descriptions included.
        assert_eq!(l.totals.unsaved_bytes, dir_bytes(&s.recovery));
        assert_eq!(l.totals.earlier_bytes, dir_bytes(&s.versions));
        assert_eq!((l.totals.unsaved_count, l.totals.earlier_count), (1, 1));
        // Ids are never reused by a later listing.
        let again = list_in(&s, &none);
        assert!(again
            .items
            .iter()
            .all(|i| l.items.iter().all(|o| o.id != i.id)));
        // Short form of a path.
        assert_eq!(short_folder(Path::new(&abs(&["a.csv"]))), "");
        assert_eq!(short_folder(Path::new(&abs(&["x", "a.csv"]))), "x");
    }

    #[test]
    fn the_list_stops_at_the_cap_but_totals_count_all() {
        let s = store_at("nde-manage-cap");
        for i in 0..5 {
            put_copy(
                &s,
                "dead-1",
                i,
                &format!("f{i}.csv"),
                None,
                100 + u64::from(i),
            );
        }
        let l = list_with(&s, &none, 3);
        assert_eq!(l.items.len(), 3);
        assert!(l.truncated);
        assert_eq!(l.totals.unsaved_count, 5);
    }

    #[test]
    fn a_copy_in_use_is_never_deleted_and_totals_follow_without_a_rescan() {
        let s = store_at("nde-manage-use");
        let mine = put_copy(&s, ME, 7, "open-now.csv", None, 300);
        let old = put_copy(&s, "dead-1", 2, "old.csv", None, 100);
        let l = list_in(&s, &none);
        let (mine_id, old_id) = (id_of(&l, "open-now.csv"), id_of(&l, "old.csv"));
        assert!(l.items.iter().find(|i| i.id == mine_id).unwrap().in_use);
        let before = l.totals.unsaved_bytes;
        let d = delete_in(&s, &[mine_id, old_id]);
        assert_eq!((d.in_use, d.removed.clone()), (1, vec![old_id]));
        assert!(mine.exists() && mine.with_extension("json").exists());
        assert!(!old.exists() && !old.with_extension("json").exists());
        assert_eq!(d.totals.unsaved_bytes, before - d.freed);
        assert_eq!(d.totals.unsaved_count, 1);
        // The same id again: gone, nothing else touched.
        let d = delete_in(&s, &[old_id]);
        assert_eq!((d.gone, d.removed.len(), d.freed), (1, 0, 0));
        // An id nobody listed names nothing.
        let d = delete_in(&s, &[123_456]);
        assert_eq!((d.gone, d.removed.len()), (1, 0));
        assert!(mine.exists());
    }

    #[test]
    fn a_copy_taken_by_a_tab_while_deleting_is_never_lost() {
        let s = store_at("nde-manage-race");
        for round in 0..40u32 {
            let old = put_copy(&s, "dead-1", round, "race.csv", None, 100);
            let meta = old.with_extension(META_EXT);
            let l = list_in(&s, &none);
            let id = id_of(&l, "race.csv");
            let (opened, deleted) = std::thread::scope(|sc| {
                let o = sc.spawn(|| open_at(&s, old.clone(), meta.clone()));
                let d = sc.spawn(|| delete_in(&s, &[id]));
                (o.join().unwrap(), d.join().unwrap())
            });
            match opened {
                Ok((_doc, _title, held)) => {
                    // Taken: its file is still there, now named for this
                    // run, and a second delete leaves it alone.
                    assert!(held.data.exists(), "round {round}: {deleted:?}");
                    let again = delete_in(&s, &[id]);
                    assert!(held.data.exists(), "round {round}: {again:?}");
                    let _ = fs::remove_file(&held.data);
                    let _ = fs::remove_file(held.data.with_extension(META_EXT));
                    std::mem::forget(held);
                }
                Err(_) => {
                    // Deleted first: nothing is left of it.
                    assert!(!old.exists() && !meta.exists(), "round {round}");
                    assert_eq!(deleted.removed, vec![id]);
                }
            }
            for e in fs::read_dir(&s.recovery).unwrap().flatten() {
                let _ = fs::remove_file(e.path());
            }
        }
    }

    #[test]
    fn delete_older_than_counts_first_then_deletes_the_same_ones() {
        let s = store_at("nde-manage-older");
        let now = now_secs();
        let day = 86_400;
        put_copy(&s, "dead-1", 1, "ancient.csv", None, now - 40 * day);
        put_copy(&s, "dead-1", 2, "week.csv", None, now - 8 * day);
        put_copy(&s, "dead-1", 3, "today.csv", None, now);
        put_copy(&s, ME, 4, "mine-old.csv", None, now - 50 * day);
        put_version(&s, "k1", "x.csv", (now - 20 * day) * 1000);
        let l = list_in(&s, &none);
        let older = older_in(&s, now - 7 * day, None);
        // The copy in use is not offered; the earlier save is.
        assert_eq!(older.ids.len(), 3);
        assert!(!older.ids.contains(&id_of(&l, "mine-old.csv")));
        let size: u64 = l
            .items
            .iter()
            .filter(|i| older.ids.contains(&i.id))
            .map(|i| i.bytes)
            .sum();
        assert_eq!(older.bytes, size);
        let only_saves = older_in(&s, now - 7 * day, Some(Kind::Earlier));
        assert_eq!(only_saves.ids.len(), 1);
        let d = delete_in(&s, &older.ids);
        assert_eq!(d.removed.len(), 3);
        // The folder's description file went with its last save.
        assert_eq!(d.freed, older.bytes + r#"{"path":"x.csv"}"#.len() as u64);
        let after = list_in(&s, &none);
        assert_eq!(after.items.len(), 2);
        // The last earlier save takes its description and folder with it.
        assert!(!s.versions.join("k1").exists());
    }

    #[test]
    fn nothing_outside_the_two_folders_is_touched() {
        let s = store_at("nde-manage-outside");
        let outside = s.recovery.parent().unwrap().join("outside");
        fs::create_dir_all(&outside).unwrap();
        let victim = outside.join("victim.ndrec");
        fs::write(&victim, "keep me").unwrap();
        let nested = s.recovery.join("sub");
        fs::create_dir_all(&nested).unwrap();
        let deep = nested.join("deep.ndrec");
        fs::write(&deep, "keep me too").unwrap();
        // A record that points elsewhere is refused, whatever the id.
        for (i, p) in [victim.clone(), deep.clone()].into_iter().enumerate() {
            lock(&s.managed).recs.push(Rec {
                id: 900 + i as u64,
                kind: Kind::Unsaved,
                data: p,
                meta: None,
                bytes: 1,
                saved: 0,
                private: false,
                damaged: false,
            });
        }
        let d = delete_in(&s, &[900, 901]);
        assert_eq!((d.failed, d.removed.len()), (2, 0));
        assert!(victim.exists() && deep.exists());
        // Files that are not copies are not listed at all.
        let l = list_in(&s, &none);
        assert!(l.items.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn links_and_junctions_are_refused() {
        let s = store_at("nde-manage-links");
        let outside = s.recovery.parent().unwrap().join("outside");
        fs::create_dir_all(&outside).unwrap();
        let victim = outside.join("0000000000001.ndver");
        fs::write(&victim, "keep me").unwrap();
        fs::write(outside.join("info.json"), r#"{"path":"x.csv"}"#).unwrap();
        let junction = s.versions.join("linked");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(&outside)
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        // The listing does not look inside a junction...
        let l = list_in(&s, &none);
        assert!(l.items.is_empty(), "{:?}", l.items);
        // ...and a record that went through one is refused.
        lock(&s.managed).recs.push(Rec {
            id: 950,
            kind: Kind::Earlier,
            data: junction.join("0000000000001.ndver"),
            meta: None,
            bytes: 1,
            saved: 0,
            private: false,
            damaged: false,
        });
        let d = delete_in(&s, &[950]);
        assert_eq!((d.failed, d.removed.len()), (1, 0));
        assert!(victim.exists() && outside.join("info.json").exists());
        // A junction in place of a copy's file is refused too.
        let fake = s.recovery.join("fake.ndrec");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&fake)
            .arg(&outside)
            .output()
            .unwrap();
        assert!(made.status.success(), "{made:?}");
        lock(&s.managed).recs.push(Rec {
            id: 951,
            kind: Kind::Unsaved,
            data: fake.clone(),
            meta: None,
            bytes: 1,
            saved: 0,
            private: false,
            damaged: false,
        });
        let d = delete_in(&s, &[951]);
        assert_eq!((d.failed, d.removed.len()), (1, 0));
        assert!(victim.exists());
        let _ = fs::remove_dir(&junction);
        let _ = fs::remove_dir(&fake);
    }

    #[test]
    fn a_damaged_description_lists_as_delete_only() {
        let s = store_at("nde-manage-damaged");
        let a = s.recovery.join("dead-1-1.ndrec");
        fs::write(&a, "a,b\n").unwrap();
        fs::write(a.with_extension(META_EXT), "{ not json").unwrap();
        let b = s.recovery.join("dead-1-2.ndrec");
        fs::write(&b, "a,b\n").unwrap();
        // (no description at all)
        let c = s.recovery.join("dead-1-3.ndrec");
        fs::write(&c, "a,b\n").unwrap();
        fs::write(
            c.with_extension(META_EXT),
            r#"{"version":1,"surprise":true}"#,
        )
        .unwrap();
        let l = list_in(&s, &none);
        assert_eq!(l.items.len(), 3);
        assert!(l
            .items
            .iter()
            .all(|i| i.damaged && !i.can_compare && i.rows.is_none()));
        assert!(manage_open_check(&s, l.items[0].id).is_err());
        let ids: Vec<u64> = l.items.iter().map(|i| i.id).collect();
        let d = delete_in(&s, &ids);
        assert_eq!(d.removed.len(), 3);
        assert_eq!(fs::read_dir(&s.recovery).unwrap().count(), 0);
    }

    /// What `manage_open` refuses before it reads anything.
    fn manage_open_check(s: &Store, id: u64) -> CmdResult<()> {
        open_in(s, id, &none).map(|_| ())
    }

    fn code<T>(r: CmdResult<T>) -> String {
        match r {
            Ok(_) => "ok".into(),
            Err(e) => e.kind.to_string(),
        }
    }

    fn stamp(p: &Path) -> (Vec<u8>, SystemTime) {
        (
            fs::read(p).unwrap(),
            fs::metadata(p).unwrap().modified().unwrap(),
        )
    }

    /// A copy with an original file next to the store; returns (id, original).
    fn compare_setup(name: &str, orig_text: &str) -> (Store, u64, PathBuf) {
        let s = store_at(name);
        let orig = s.recovery.parent().unwrap().join("original.csv");
        fs::write(&orig, orig_text).unwrap();
        put_copy(&s, "dead-1", 1, "original.csv", orig.to_str(), 100);
        let l = list_in(&s, &none);
        (s, l.items[0].id, orig)
    }

    #[test]
    fn compare_reads_both_and_never_touches_the_original() {
        let (s, id, orig) = compare_setup("nde-manage-cmp", "a,b\n1,3\n");
        let f = fs::OpenOptions::new().write(true).open(&orig).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(5 * 86_400))
            .unwrap();
        drop(f);
        let before = stamp(&orig);
        let t = compare_in(&s, id, 1 << 20, &none).unwrap();
        assert_eq!(t.name, "original.csv");
        let spec = natendo_engine::tools::CompareSpec {
            keep_first: true,
            ..Default::default()
        };
        let (table, _) = t
            .original
            .compare(&t.copy, &spec, &natendo_engine::Progress::new())
            .unwrap();
        let changes = table.into_document().unwrap();
        assert!(changes.row_count() > 0, "the changed row must show");
        assert_eq!(stamp(&orig), before);
    }

    #[test]
    fn compare_refuses_missing_big_private_and_damaged() {
        let (s, id, orig) = compare_setup("nde-manage-cmp2", "a,b\n1,2\n");
        assert_eq!(code(compare_in(&s, id, 3, &none)), "too_large");
        assert_eq!(
            code(compare_in(&s, id, 1 << 20, &|_: &Path| true)),
            "invalid"
        );
        fs::remove_file(&orig).unwrap();
        assert_eq!(code(compare_in(&s, id, 1 << 20, &none)), "not_found");
        // A damaged copy.
        let s = store_at("nde-manage-cmp3");
        let a = s.recovery.join("dead-1-1.ndrec");
        fs::write(&a, "a,b\n").unwrap();
        fs::write(a.with_extension(META_EXT), "{ not json").unwrap();
        let id = list_in(&s, &none).items[0].id;
        assert_eq!(code(compare_in(&s, id, 1 << 20, &none)), "invalid");
    }

    #[test]
    fn opening_rechecks_private_mode() {
        let (s, id, orig) = compare_setup("nde-manage-openpriv", "a,b\n1,2\n");
        let hit = |p: &Path| p == orig;
        assert_eq!(code(open_in(&s, id, &hit)), "invalid");
        assert!(s.recovery.join("dead-1-1.ndrec").exists(), "left in place");
        let s = store_at("nde-manage-openpriv2");
        let v = abs(&["Docs", "v.csv"]);
        put_version(&s, "k1", &v, 1_000);
        let id = list_in(&s, &none).items[0].id;
        assert_eq!(code(open_earlier_in(&s, id, &|_: &Path| true)), "invalid");
        assert_eq!(code(open_earlier_in(&s, id, &none)), "ok");
    }

    #[test]
    fn leftovers_of_private_files_are_delete_only_and_nameless() {
        let s = store_at("nde-manage-private");
        let secret = abs(&["Secret", "Folder", "list.csv"]);
        let secret_dir = PathBuf::from(abs(&["Secret"]));
        put_copy(&s, "dead-1", 1, "list.csv", Some(&secret), 100);
        put_version(&s, "k9", &secret, 7_000_000);
        let plain = abs(&["Open", "plain.csv"]);
        put_copy(&s, "dead-1", 2, "plain.csv", Some(&plain), 90);
        let l = list_in(&s, &|p: &Path| p.starts_with(&secret_dir));
        let hidden: Vec<&ManagedItem> = l.items.iter().filter(|i| i.private).collect();
        assert_eq!(hidden.len(), 2);
        for i in &hidden {
            assert_eq!((i.name.as_str(), i.folder.as_str()), ("Private file", ""));
            assert!(!i.can_compare && i.rows.is_none());
        }
        let json = serde_json::to_string(&l).unwrap();
        assert!(
            !json.contains("Secret") && !json.contains("list.csv"),
            "{json}"
        );
        assert!(manage_open_check(&s, hidden[0].id).is_err());
        let ids: Vec<u64> = hidden.iter().map(|i| i.id).collect();
        let d = delete_in(&s, &ids);
        assert_eq!(d.removed.len(), 2);
        assert!(!s.versions.join("k9").exists());
    }

    #[test]
    fn search_uses_the_listing_in_memory_and_never_names_a_private_file() {
        let s = store_at("nde-manage-search");
        let secret = abs(&["Secret", "Folder", "roster.csv"]);
        let secret_dir = PathBuf::from(abs(&["Secret"]));
        put_copy(&s, "dead-1", 1, "roster.csv", Some(&secret), 100);
        put_version(&s, "k9", &secret, 7_000_000);
        let t = abs(&["Made", "Alpha", "Turnout 2026.csv"]);
        put_copy(&s, "dead-1", 2, "Turnout 2026.csv", Some(&t), 90);
        let e = abs(&["Made", "Beta", "\u{c9}tude.tsv"]);
        put_version(&s, "k1", &e, 5_000_000);
        let l = list_in(&s, &|p: &Path| p.starts_with(&secret_dir));
        let id_of_name = |n: &str| l.items.iter().find(|i| i.name == n).unwrap().id;
        let (tid, eid) = (id_of_name("Turnout 2026.csv"), id_of_name("\u{c9}tude.tsv"));
        let now = 1_000_000_000_000;
        let find = |text: &str| search_in(&s, text, 3, 0, now);
        assert_eq!(find("").ids.len(), 4);
        let f = find("turnout OR etude");
        assert_eq!((f.seq, f.hint.is_none()), (3, true));
        assert_eq!(f.ids.len(), 2);
        assert!(f.ids.contains(&tid) && f.ids.contains(&eid));
        assert_eq!(find("tur*out 20?6").ids, vec![tid]);
        assert_eq!(find("-turnout -private").ids, vec![eid]);
        assert_eq!(find("ext:tsv").ids, vec![eid]);
        assert_eq!(find("folder:beta").ids, vec![eid]);
        assert_eq!(find("size:<1mb").ids.len(), 4);
        assert_eq!(find("size:>1gb").ids.len(), 0);
        assert_eq!(find("saved:1970-01-01").ids.len(), 4);
        assert_eq!(find("saved:>1970-01-01").ids.len(), 0);
        // A private row has no name, folder or type to find; only its label.
        assert!(find("roster").ids.is_empty());
        assert!(find("secret").ids.is_empty());
        assert!(find("folder:secret").ids.is_empty());
        assert!(find("ext:csv").ids.len() == 1);
        assert_eq!(find("private").ids.len(), 2);
        // A mistake gives a hint and plain words; the reply holds ids only.
        let bad = find("turnout OR");
        assert!(bad
            .hint
            .as_deref()
            .is_some_and(|h| h.contains("plain words")));
        assert!(bad.ids.is_empty());
        let json = serde_json::to_string(&find("folder:made")).unwrap();
        assert!(!json.contains("Made") && !json.contains("Alpha"), "{json}");
    }

    #[test]
    fn old_temporary_files_can_be_removed_and_new_ones_are_left() {
        let s = store_at("nde-manage-tmp");
        let old = s.recovery.join(".1-2-0.tmp");
        let fresh = s.recovery.join(".1-3-0.tmp");
        fs::write(&old, "junk").unwrap();
        fs::write(&fresh, "being written").unwrap();
        let f = fs::OpenOptions::new().write(true).open(&old).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(2 * 86_400))
            .unwrap();
        drop(f);
        put_version(&s, "k1", "x.csv", 1_000);
        let vold = s.versions.join("k1").join(".1-4-0.tmp");
        fs::write(&vold, "junk").unwrap();
        let f = fs::OpenOptions::new().write(true).open(&vold).unwrap();
        f.set_modified(SystemTime::now() - Duration::from_secs(3 * 86_400))
            .unwrap();
        drop(f);
        let l = list_in(&s, &none);
        assert_eq!((l.totals.stale_count, l.totals.stale_bytes), (2, 8));
        let t = stale_in(&s);
        assert_eq!(t.stale_count, 0);
        assert!(!old.exists() && !vold.exists() && fresh.exists());
        assert_eq!(t.unsaved_bytes, dir_bytes(&s.recovery));
        assert_eq!(t.earlier_bytes, dir_bytes(&s.versions));
    }
}
