//! Recent files, the folder panel's listing, and saved view files.
//!
//! Paths stay here in the shell: the webview gets names and list numbers,
//! and asks to open "item 3 of the last listing", never a path. Anything
//! read from disk (the recent list, view files) is untrusted and bounded.

use std::hash::BuildHasher;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use natendo_engine::filter::FilterSpec;
use natendo_engine::highlight::{self, Highlight};
use natendo_engine::sort::SortSpec;
use serde::{Deserialize, Serialize};

use crate::docs::{CmdError, CmdResult};

/// Most recent files kept.
pub const MAX_RECENT: usize = 1_000;
/// Largest recent-files (or private-files) list file, in bytes.
const MAX_RECENT_FILE: u64 = 1 << 20;
/// Files listed before anything is typed, and at most for a search.
pub const FIRST_RECENT: usize = 15;
pub const MAX_RECENT_SHOWN: usize = 200;
/// Most entries listed from a folder.
pub const MAX_LISTED: usize = 2_000;
/// Largest view file, in bytes.
pub const MAX_VIEW_FILE: u64 = 4 << 20;
pub const VIEW_EXT: &str = "ndview";
/// Most rows a view may give a height of their own, and the range of a height.
pub const MAX_ROW_HEIGHTS: usize = 100_000;
pub const MIN_ROW_PX: u32 = 14;
pub const MAX_ROW_PX: u32 = 400;

fn io(what: &str) -> impl Fn(std::io::Error) -> CmdError + '_ {
    move |e| CmdError::new("io", format!("{what}: {e}"))
}

// ---- recent files ----

/// Recently opened files (newest first), kept in the app's data folder;
/// and the files and folders in private file mode (never listed here).
#[derive(Default)]
pub struct Recent {
    file: Mutex<Option<PathBuf>>,
    list: Mutex<Vec<Entry>>,
    /// Held from a change of the list until it is on disk: one writer at a
    /// time (both windows use this one list), so the file is never older
    /// than the list.
    writing: Mutex<()>,
    private_file: Mutex<Option<PathBuf>>,
    private: Mutex<Vec<PathBuf>>,
    /// Random key for the recent files' ids (new each run, so an id says
    /// nothing about the path and cannot be guessed from it).
    ids: std::collections::hash_map::RandomState,
}

/// One remembered file.
#[derive(Debug, Clone)]
struct Entry {
    path: PathBuf,
    /// When it was last opened, in milliseconds since 1970 (none in lists
    /// saved before this was kept).
    opened: Option<u64>,
}

/// An entry as saved; a bare string is the older form.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Saved {
    Path(String),
    Dated { path: String, opened: Option<u64> },
}

/// What the page asks for. Never logged or saved.
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct RecentQuery {
    /// Words, in any order, each found in the file's name or folder path.
    pub text: String,
    /// A file type (extension), or "" for any.
    pub ext: String,
    /// "", "today", "week", "month" or "older".
    pub when: String,
    /// Local midnight today, in milliseconds (the page knows the time zone).
    pub today: u64,
    /// Minutes the local time is ahead of UTC (for dates in the text).
    pub tz: i32,
    /// The page's search number, sent back so it can drop old answers.
    pub seq: u64,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct RecentList {
    pub items: Vec<RecentItem>,
    /// Files on the list, and how many of them match.
    pub total: usize,
    pub matched: usize,
    /// The file types on the list.
    pub types: Vec<String>,
    /// The number of the search this answers.
    pub seq: u64,
    /// A one-line note when the typed text was searched as plain words.
    pub hint: Option<String>,
}

pub(crate) const DAY_MS: u64 = 86_400_000;

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or_default()
}

/// A stored (already resolved) path as text without the `\\?\` form.
pub(crate) fn shown_path(p: &Path) -> String {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\UNC\") {
        Some(r) => format!(r"\\{r}"),
        None => s.strip_prefix(r"\\?\").unwrap_or(&s).to_string(),
    }
}

/// The same file, however its letters are cased. Reads no files.
pub(crate) fn same_key(p: &Path) -> String {
    shown_path(p).to_lowercase()
}

/// Lower case without accents, for searching.
pub(crate) fn searchable(s: &str) -> String {
    natendo_engine::clean::fold_accents(&s.to_lowercase()).into_owned()
}

pub(crate) fn extension_of(p: &Path) -> String {
    p.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

/// Whether a listed file must not be shown: private (itself or a folder
/// above it) or encrypted. `private` holds [`same_key`]s. Reads no files.
pub(crate) fn hidden(p: &Path, private: &[String]) -> bool {
    let key = same_key(p);
    extension_of(p) == "ndenc"
        || private.iter().any(|d| {
            key.strip_prefix(d.as_str()).is_some_and(|rest| {
                rest.is_empty()
                    || rest.starts_with(std::path::is_separator)
                    || d.ends_with(std::path::is_separator)
            })
        })
}

/// Move a damaged list to `recent.json.bad-<unix seconds>`; the three newest
/// of these are kept.
pub(crate) fn set_aside(file: &Path) {
    let secs = now_ms() / 1000;
    let (Some(dir), Some(name)) = (file.parent(), file.file_name()) else {
        return;
    };
    let prefix = format!("{}.bad-", name.to_string_lossy());
    let mut old: Vec<(u64, PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let s = e.file_name().to_string_lossy().into_owned();
            let t = s.strip_prefix(&prefix)?.parse::<u64>().ok()?;
            Some((t, e.path()))
        })
        .collect();
    old.sort();
    // Never reuse a name, so a new file is always the newest.
    let n = old.last().map_or(secs, |(t, _)| secs.max(t + 1));
    let to = file.with_extension(format!("json.bad-{n}"));
    if std::fs::rename(file, &to).is_ok() {
        old.push((n, to));
    }
    let extra = old.len().saturating_sub(3);
    for (_, p) in old.into_iter().take(extra) {
        let _ = std::fs::remove_file(p);
    }
}

/// Read the saved list; one that is not a list or is too large is set aside
/// (see [`set_aside`]) and the list starts empty; a bad item inside a good
/// list is skipped. No listed file is touched.
fn read_recent(file: &Path) -> Vec<Entry> {
    let Ok(meta) = std::fs::metadata(file) else {
        return Vec::new();
    };
    let saved = if meta.len() <= MAX_RECENT_FILE {
        let Ok(bytes) = std::fs::read(file) else {
            return Vec::new();
        };
        serde_json::from_slice::<Vec<serde_json::Value>>(&bytes).ok()
    } else {
        None
    };
    let Some(saved) = saved else {
        set_aside(file);
        return Vec::new();
    };
    let mut seen = std::collections::HashSet::new();
    saved
        .into_iter()
        .filter_map(|v| serde_json::from_value::<Saved>(v).ok())
        .map(|s| match s {
            Saved::Path(p) => (p, None),
            Saved::Dated { path, opened } => (path, opened),
        })
        .map(|(p, opened)| Entry {
            path: PathBuf::from(p),
            opened,
        })
        .filter(|e| e.path.is_absolute() && seen.insert(same_key(&e.path)))
        .take(MAX_RECENT)
        .collect()
}

/// Write the list: a new temporary file, then moved into place. The oldest
/// are left out if it would pass the size limit (errors are ignored: a
/// later change writes again).
fn save_recent(file: &Path, list: &[Entry]) {
    let mut keep = list.len();
    loop {
        let saved: Vec<Saved> = list[..keep]
            .iter()
            .map(|e| Saved::Dated {
                path: e.path.to_string_lossy().into_owned(),
                opened: e.opened,
            })
            .collect();
        let Ok(bytes) = serde_json::to_vec(&saved) else {
            return;
        };
        if bytes.len() as u64 > MAX_RECENT_FILE {
            keep = keep * 9 / 10;
            continue;
        }
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = write_atomic(file, &bytes);
        return;
    }
}

/// Most files and folders in private file mode.
pub const MAX_PRIVATE: usize = 500;

/// Private file mode of one file: set for the file itself, or for its folder.
#[derive(Debug, Clone, Copy, Default, Serialize)]
pub struct PrivateState {
    pub file: bool,
    pub folder: bool,
}

fn read_list(file: &Path, max: usize) -> Vec<PathBuf> {
    let small = std::fs::metadata(file).is_ok_and(|m| m.len() <= MAX_RECENT_FILE);
    if !small {
        return Vec::new();
    }
    std::fs::read(file)
        .ok()
        .and_then(|b| serde_json::from_slice::<Vec<String>>(&b).ok())
        .map(|paths| {
            paths
                .into_iter()
                .take(max)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .collect()
        })
        .unwrap_or_default()
}

/// Write a list of paths (errors are ignored: a later change writes again).
fn write_list(file: &Path, list: &[PathBuf]) {
    let strings: Vec<String> = list
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    if let Ok(bytes) = serde_json::to_vec(&strings) {
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = file.with_extension("json.saving");
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, file);
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct RecentItem {
    /// Stable for the file while the app runs (the list's order changes as
    /// files open, so the list is never used by position). Opaque: a keyed
    /// hash of the full path, which stays in the backend.
    pub id: String,
    pub name: String,
    /// The folder's own name (not its full path); when two listed files
    /// would look the same, as many folders above as tell them apart
    /// (`2024\Data`, `2025\Data`).
    pub folder: String,
    /// The open tab showing this file, if any (matched by full path here).
    pub open_doc: Option<u32>,
    /// When last opened (milliseconds since 1970), if known.
    pub opened: Option<u64>,
}

pub(crate) fn name_of(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The folders above a file, top first: the drive (`C:`) or network share
/// (`\\server\share`), then each folder's name.
fn folder_parts(p: &Path) -> Vec<String> {
    use std::path::{Component, Prefix};
    let Some(dir) = p.parent() else {
        return Vec::new();
    };
    dir.components()
        .filter_map(|c| match c {
            Component::Prefix(pre) => Some(match pre.kind() {
                Prefix::Disk(d) | Prefix::VerbatimDisk(d) => format!("{}:", d as char),
                Prefix::UNC(server, share) | Prefix::VerbatimUNC(server, share) => format!(
                    "\\\\{}\\{}",
                    server.to_string_lossy(),
                    share.to_string_lossy()
                ),
                Prefix::Verbatim(s) | Prefix::DeviceNS(s) => s.to_string_lossy().into_owned(),
            }),
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect()
}

/// Each file's folder as shown: its own folder's name; where files of the
/// same name in folders of the same name need telling apart, also the
/// nearest folder (or drive) that differs, with "…" for any folders in
/// between: `2024\Data` and `2025\Data`, or `C:\…\Data` and `D:\…\Data`.
/// Only the differing folders are shown, never the rest of the path (it
/// usually holds the Windows user name).
pub(crate) fn folder_labels(list: &[PathBuf]) -> Vec<String> {
    let parts: Vec<Vec<String>> = list.iter().map(|p| folder_parts(p)).collect();
    let low = |s: &str| s.to_lowercase();
    // The part `d` places up from the file (1: its own folder).
    let at = |i: usize, d: usize| -> Option<&String> {
        parts[i].len().checked_sub(d).map(|k| &parts[i][k])
    };
    let same_look = |i: usize, j: usize| {
        low(&name_of(&list[i])) == low(&name_of(&list[j]))
            && at(i, 1).map(|s| low(s)) == at(j, 1).map(|s| low(s))
    };
    (0..list.len())
        .map(|i| {
            let mut need = std::collections::BTreeSet::from([1usize]);
            for j in (0..list.len()).filter(|&j| j != i && same_look(i, j)) {
                let far = parts[i].len().max(parts[j].len());
                if let Some(d) =
                    (2..=far).find(|&d| at(i, d).map(|s| low(s)) != at(j, d).map(|s| low(s)))
                {
                    if at(i, d).is_some() {
                        need.insert(d);
                    }
                }
            }
            // Top first, "…" where folders are left out.
            let mut out: Vec<&str> = Vec::new();
            let mut last: Option<usize> = None;
            for d in need.iter().rev() {
                let Some(s) = at(i, *d) else { continue };
                if last.is_some_and(|l| l - d > 1) {
                    out.push("…");
                }
                out.push(s);
                last = Some(*d);
            }
            out.join("\\")
        })
        .collect()
}

impl Recent {
    /// Load the list from `dir` (missing or unreadable: empty).
    pub fn load(&self, dir: &Path) {
        let file = dir.join("recent.json");
        *self.list.lock().unwrap_or_else(|p| p.into_inner()) = read_recent(&file);
        *self.file.lock().unwrap_or_else(|p| p.into_inner()) = Some(file);
        let pfile = dir.join("private.json");
        *self.private.lock().unwrap_or_else(|p| p.into_inner()) = read_list(&pfile, MAX_PRIVATE);
        *self.private_file.lock().unwrap_or_else(|p| p.into_inner()) = Some(pfile);
        // A file put in private mode leaves the recent list.
        self.drop_private();
    }

    /// Whether `path` is in private file mode (itself, or a folder above it).
    pub fn private_state(&self, path: &Path) -> PrivateState {
        let Some(path) = place(path) else {
            return PrivateState::default();
        };
        let list = self.private.lock().unwrap_or_else(|p| p.into_inner());
        let list: Vec<PathBuf> = list.iter().map(|p| local_share(p)).collect();
        PrivateState {
            file: list.contains(&path),
            folder: list.iter().any(|p| *p != path && path.starts_with(p)),
        }
    }

    pub fn is_private(&self, path: &Path) -> bool {
        let s = self.private_state(path);
        s.file || s.folder
    }

    /// Whether any of these files, already resolved by [`place`], is in private file mode now. Reads no files.
    pub(crate) fn private_any(&self, places: &std::collections::BTreeSet<PathBuf>) -> bool {
        let list = self.private.lock().unwrap_or_else(|p| p.into_inner());
        // Paths order by their parts, so what is in a folder comes right after it.
        list.iter().map(|p| local_share(p)).any(|p| {
            places
                .range(p.clone()..)
                .next()
                .is_some_and(|k| k.starts_with(&p))
        })
    }

    /// Put a file or folder in private file mode, or take it out. Paths are
    /// kept resolved (links, junctions, mapped network drives) and a
    /// computer's own administrative share (`\\localhost\C$\...`) as its
    /// drive, so the same place matches however it was opened.
    pub fn set_private(&self, path: &Path, on: bool) -> CmdResult<()> {
        let path = place(path).ok_or_else(|| {
            CmdError::new(
                "invalid",
                "private file mode: that file or folder cannot be found",
            )
        })?;
        let snapshot = {
            let mut list = self.private.lock().unwrap_or_else(|p| p.into_inner());
            list.retain(|p| *p != path);
            if on {
                if list.len() >= MAX_PRIVATE {
                    return Err(CmdError::new(
                        "invalid",
                        format!("at most {MAX_PRIVATE} files and folders can be private"),
                    ));
                }
                list.push(path);
            }
            list.clone()
        };
        let file = self
            .private_file
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        if let Some(file) = file {
            write_list(&file, &snapshot);
        }
        if on {
            self.drop_private();
        }
        Ok(())
    }

    /// Change the list and save it if `f` says it changed.
    fn change(&self, f: impl FnOnce(&mut Vec<Entry>) -> bool) {
        let _writer = self.writing.lock().unwrap_or_else(|p| p.into_inner());
        let snapshot = {
            let mut list = self.list.lock().unwrap_or_else(|p| p.into_inner());
            if !f(&mut list) {
                return;
            }
            list.clone()
        };
        let file = self.file.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if let Some(file) = file {
            save_recent(&file, &snapshot);
        }
    }

    pub(crate) fn private_keys(&self) -> Vec<String> {
        let list = self.private.lock().unwrap_or_else(|p| p.into_inner());
        list.iter().map(|p| same_key(&local_share(p))).collect()
    }

    /// Take private files off the recent list (and save it if it changed).
    fn drop_private(&self) {
        let private = self.private_keys();
        self.change(|list| {
            let before = list.len();
            list.retain(|e| !hidden(&e.path, &private));
            list.len() != before
        });
    }

    /// Put `path` first and save the list. Private and encrypted files are
    /// never listed.
    pub fn add(&self, path: &Path) {
        let Some(path) = place(path) else {
            return;
        };
        let mut head = [0u8; 8];
        let encrypted = std::fs::File::open(&path)
            .and_then(|mut f| std::io::Read::read(&mut f, &mut head))
            .is_ok_and(|n| natendo_engine::crypt::is_encrypted(&head[..n]));
        if encrypted || self.is_private(&path) {
            return;
        }
        let key = same_key(&path);
        self.change(|list| {
            list.retain(|e| same_key(&e.path) != key);
            let opened = Some(now_ms());
            list.insert(0, Entry { path, opened });
            list.truncate(MAX_RECENT);
            true
        });
    }

    /// Take these files (by id) off the list. No file is touched.
    pub fn remove(&self, ids: &[String]) {
        let ids: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect();
        self.change(|list| {
            let before = list.len();
            list.retain(|e| !ids.contains(self.id_of(&e.path).as_str()));
            list.len() != before
        });
    }

    /// Empty the list. No file is touched.
    pub fn clear(&self) {
        self.change(|list| {
            list.clear();
            true
        });
    }

    /// Take the file at `path` off the list (it was saved encrypted).
    pub fn forget(&self, path: &Path) {
        let key = same_key(&place(path).unwrap_or_else(|| path.to_path_buf()));
        self.change(|list| {
            let before = list.len();
            list.retain(|e| same_key(&e.path) != key);
            list.len() != before
        });
    }

    /// Folders where saves may have left temporary files: those of the
    /// recent files and of the files and folders in private file mode.
    pub fn temp_sweep_dirs(&self) -> Vec<PathBuf> {
        // The newest recent files only, and none of them looked at: the list
        // is long and may name slow network drives.
        let recent: Vec<PathBuf> = self
            .list
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .take(20)
            .filter_map(|e| e.path.parent().map(Path::to_path_buf))
            .collect();
        let private = self
            .private
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let private = private.iter().filter_map(|p| {
            if p.is_dir() {
                Some(p.clone())
            } else {
                p.parent().map(Path::to_path_buf)
            }
        });
        let mut out: Vec<PathBuf> = Vec::new();
        for d in recent.into_iter().chain(private) {
            if !out.contains(&d) {
                out.push(d);
            }
        }
        out
    }

    fn id_of(&self, p: &Path) -> String {
        format!("{:016x}", self.ids.hash_one(p))
    }

    #[cfg(test)]
    pub fn items(&self) -> Vec<RecentItem> {
        self.items_with(|l| vec![None; l.len()])
    }

    #[cfg(test)]
    pub fn items_with(&self, open: impl FnOnce(&[PathBuf]) -> Vec<Option<u32>>) -> Vec<RecentItem> {
        let q = RecentQuery {
            limit: Some(MAX_RECENT_SHOWN),
            ..Default::default()
        };
        self.search(&q, &[], now_ms(), |l, _| open(l)).items
    }

    /// The files matching `q`, newest first. Private files and the files of
    /// open encrypted tabs (`encrypted`) are left out. No listed file is
    /// looked at here. `open` is asked once, with the shown files' paths and
    /// whether to match them by text alone; it is not called under the
    /// list's lock.
    pub fn search(
        &self,
        q: &RecentQuery,
        encrypted: &[PathBuf],
        now: u64,
        open: impl FnOnce(&[PathBuf], bool) -> Vec<Option<u32>>,
    ) -> RecentList {
        let private = self.private_keys();
        let encrypted: Vec<String> = encrypted.iter().map(|p| same_key(p)).collect();
        let mut list = self.list.lock().unwrap_or_else(|p| p.into_inner()).clone();
        list.retain(|e| {
            !hidden(&e.path, &private)
                && (encrypted.is_empty() || !encrypted.contains(&same_key(&e.path)))
        });
        let types: std::collections::BTreeSet<String> = list
            .iter()
            .map(|e| extension_of(&e.path))
            .filter(|x| !x.is_empty())
            .collect();
        let total = list.len();
        let text: String = q.text.chars().take(500).collect();
        let parsed = natendo_engine::qsearch::Query::parse(
            &text,
            &natendo_engine::qsearch::Options {
                now_ms: now.min(i64::MAX as u64) as i64,
                tz_min: q.tz,
                size_ok: false,
            },
        );
        let plain = parsed.is_empty() && q.ext.is_empty() && q.when.is_empty();
        list.retain(|e| {
            let since = |ms: u64| e.opened.is_some_and(|t| t >= ms);
            let when = match q.when.as_str() {
                "today" => since(q.today),
                "week" => since(now.saturating_sub(7 * DAY_MS)),
                "month" => since(now.saturating_sub(30 * DAY_MS)),
                // Files with no date were opened before dates were kept.
                "older" => !since(now.saturating_sub(30 * DAY_MS)),
                _ => true,
            };
            when && (q.ext.is_empty() || extension_of(&e.path) == q.ext) && {
                parsed.is_empty() || {
                    // Private files are gone from the list already, so no
                    // private name can be matched here.
                    let path = searchable(&shown_path(&e.path));
                    let name = searchable(&name_of(&e.path));
                    let folder = e.path.parent().map(|d| searchable(&shown_path(d)));
                    parsed.matches(&natendo_engine::qsearch::Row {
                        path: &path,
                        name: &name,
                        folder: folder.as_deref().unwrap_or(""),
                        ext: &extension_of(&e.path),
                        when: e.opened.map(|t| t.min(i64::MAX as u64) as i64),
                        size: None,
                    })
                }
            }
        });
        let matched = list.len();
        let most = if plain {
            FIRST_RECENT
        } else {
            MAX_RECENT_SHOWN
        };
        list.truncate(q.limit.unwrap_or(most).min(MAX_RECENT_SHOWN));
        let paths: Vec<PathBuf> = list.iter().map(|e| e.path.clone()).collect();
        let folders = folder_labels(&paths);
        let docs = open(&paths, !plain || paths.len() > FIRST_RECENT);
        let items = list
            .iter()
            .zip(folders)
            .enumerate()
            .map(|(i, (e, folder))| RecentItem {
                id: self.id_of(&e.path),
                name: name_of(&e.path),
                folder,
                open_doc: docs.get(i).copied().flatten(),
                opened: e.opened,
            })
            .collect();
        RecentList {
            items,
            total,
            matched,
            types: types.into_iter().collect(),
            seq: q.seq,
            hint: parsed.hint().map(str::to_string),
        }
    }

    /// The file with this id (from `search`).
    pub fn path(&self, id: &str) -> CmdResult<PathBuf> {
        let list = self.list.lock().unwrap_or_else(|p| p.into_inner());
        list.iter()
            .find(|e| self.id_of(&e.path) == id)
            .map(|e| e.path.clone())
            .ok_or_else(|| CmdError::new("bad_request", "that recent file is no longer listed"))
    }
}

// ---- folder listing ----

/// The last listing of each document's folder, so the webview can open an
/// item by its number.
#[derive(Default)]
pub struct Folders {
    lists: Mutex<std::collections::HashMap<u32, Vec<PathBuf>>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FolderItem {
    pub index: u32,
    pub name: String,
    pub size: u64,
    /// Opened here as a table (a known extension).
    pub table: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Listing {
    /// The folder's own name.
    pub folder: String,
    pub items: Vec<FolderItem>,
    /// More files than were listed.
    pub more: bool,
}

impl Folders {
    /// List the files next to `file` (folders and hidden files left out).
    pub fn list(
        &self,
        doc: u32,
        file: &Path,
        is_table: impl Fn(&Path) -> bool,
    ) -> CmdResult<Listing> {
        let dir = file
            .parent()
            .ok_or_else(|| CmdError::new("bad_request", "this file has no folder"))?;
        let mut paths: Vec<(String, PathBuf, u64)> = Vec::new();
        let mut more = false;
        for e in std::fs::read_dir(dir).map_err(io("could not list the folder"))? {
            let Ok(e) = e else { continue };
            let Ok(meta) = e.metadata() else { continue };
            let name = e.file_name().to_string_lossy().into_owned();
            if !meta.is_file() || name.starts_with('.') {
                continue;
            }
            if paths.len() >= MAX_LISTED {
                more = true;
                break;
            }
            paths.push((name, e.path(), meta.len()));
        }
        paths.sort_by_key(|a| a.0.to_lowercase());
        let items = paths
            .iter()
            .enumerate()
            .map(|(i, (name, p, size))| FolderItem {
                index: i as u32,
                name: name.clone(),
                size: *size,
                table: is_table(p),
            })
            .collect();
        self.lists
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(doc, paths.into_iter().map(|x| x.1).collect());
        Ok(Listing {
            folder: name_of(dir),
            items,
            more,
        })
    }

    /// Drop a closed document's listing.
    pub fn forget(&self, doc: u32) {
        self.lists
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&doc);
    }

    pub fn path(&self, doc: u32, index: u32) -> CmdResult<PathBuf> {
        self.lists
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(&doc)
            .and_then(|l| l.get(index as usize))
            .cloned()
            .ok_or_else(|| CmdError::new("bad_request", "list the folder again"))
    }
}

// ---- saved views ----

/// One column of a view, matched to a file's columns by title.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewColumn {
    pub title: String,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub hidden: bool,
    /// Text wraps onto more lines (view only).
    #[serde(default)]
    pub wrap: bool,
    /// How values show (view only; the file never changes).
    #[serde(default)]
    pub format: Option<DisplayFormat>,
    /// Where text lines up (automatic when missing).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<ColAlign>,
    /// Long text is cut at the edge instead of spilling over.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub clip: bool,
    /// Protected from changes.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub protect: bool,
    /// What the column holds (Text, Number, Date, Id); a view without it leaves the type alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub col_type: Option<natendo_engine::coltype::ColumnType>,
    /// What the totals row shows under the column, when the person chose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<TotalChoice>,
}

/// One choice for a column's cell in the totals row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TotalChoice {
    Sum,
    Average,
    Count,
    Blank,
    Min,
    Max,
    None,
}

/// A column's alignment in a view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColAlign {
    Left,
    Center,
    Right,
}

/// What a display format does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormatKind {
    Number,
    Percent,
    Currency,
    Date,
    Checkbox,
    Time,
    Datetime,
    Custom,
}

/// How times show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeStyle {
    #[default]
    Hm12,
    Hm24,
    Hms12,
    Hms24,
}

/// How dates show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DateStyle {
    Iso,
    Mdy,
    Dmy,
    Long,
    Medium,
}

/// A column's display format (view only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DisplayFormat {
    pub kind: FormatKind,
    pub decimals: u8,
    pub thousands: bool,
    pub symbol: String,
    pub date: DateStyle,
    /// Time and date-and-time formats (older views have none).
    #[serde(default)]
    pub time: TimeStyle,
    /// A custom format code (`000-000-0000`, `#,##0.00;[Red]-#,##0.00`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub code: String,
}

impl DisplayFormat {
    /// Why the format cannot be shown (the Ctrl+1 dialog's message), if so.
    pub fn problem(&self) -> Option<String> {
        if self.decimals > 10 || self.symbol.chars().count() > 4 {
            return Some("a column's display format is not valid".into());
        }
        match self.kind {
            FormatKind::Custom => natendo_engine::numfmt::Code::compile(&self.code)
                .err()
                .map(|e| e.to_string()),
            _ if !self.code.is_empty() => Some("a column's display format is not valid".into()),
            _ => None,
        }
    }
}

/// A saved view: layout, sort, filter and highlight rules.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct View {
    #[serde(default = "one")]
    pub version: u32,
    #[serde(default)]
    pub name: String,
    /// The first row holds titles.
    #[serde(default)]
    pub header: bool,
    /// Columns in the order shown.
    #[serde(default)]
    pub columns: Vec<ViewColumn>,
    #[serde(default)]
    pub freeze_rows: u32,
    #[serde(default)]
    pub freeze_cols: u32,
    #[serde(default)]
    pub sort: Option<SortSpec>,
    #[serde(default)]
    pub filter: Option<FilterSpec>,
    #[serde(default)]
    pub highlights: Vec<Highlight>,
    /// Data checks (older view files have none).
    #[serde(default)]
    pub checks: Vec<natendo_engine::validate::Check>,
    /// Alternating row colours.
    #[serde(default)]
    pub banded: bool,
    /// Lines of text per row (1 to 10; 0 in older views means 1).
    #[serde(default)]
    pub row_lines: u8,
    /// Rows with a height of their own: (row, pixels), rows increasing.
    #[serde(default)]
    pub row_heights: Vec<(u64, u32)>,
    /// The filter panel's cards: (column in the order shown, "values" | "numbers" | "dates").
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub facets: Vec<ViewFacet>,
    /// Titles of the fields pinned to the top of the Record panel (matched by title like the columns).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub record_pins: Vec<String>,
    /// The totals row under the table is on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub totals_row: bool,
}

/// One filter-panel card of a view.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewFacet {
    pub col: u32,
    pub kind: String,
}

/// Most pinned fields (and filter cards) a view keeps.
pub const MAX_RECORD_PINS: usize = 200;

fn one() -> u32 {
    1
}

impl View {
    /// Take off display formats that cannot be shown (a damaged or hand-made
    /// view file): the column opens without one, as in the grid. How many.
    pub fn drop_bad_formats(&mut self) -> usize {
        let mut n = 0;
        for c in &mut self.columns {
            if c.format.as_ref().is_some_and(|f| f.problem().is_some()) {
                c.format = None;
                n += 1;
            }
        }
        n
    }

    /// Every bound, for views from the webview or from a file.
    pub fn check(&self) -> CmdResult<()> {
        let bad = |m: &str| Err(CmdError::new("bad_request", m.to_string()));
        if self.version > 1 {
            return bad("this view was saved by a newer version of Natendo Data Edit");
        }
        if self.name.chars().count() > 200 {
            return bad("a view's name can be at most 200 characters");
        }
        if self.columns.len() > 16_384
            || self
                .columns
                .iter()
                .any(|c| c.title.chars().count() > 1_000 || c.width.is_some_and(|w| w > 5_000))
        {
            return bad("the view lists too many or too long columns");
        }
        if let Some(p) = self
            .columns
            .iter()
            .find_map(|c| c.format.as_ref().and_then(DisplayFormat::problem))
        {
            return bad(&p);
        }
        if self.record_pins.len() > MAX_RECORD_PINS
            || self.record_pins.iter().any(|t| t.chars().count() > 1_000)
        {
            return bad("the view pins too many or too long fields");
        }
        if self.facets.len() > 32
            || self
                .facets
                .iter()
                .any(|f| !matches!(f.kind.as_str(), "values" | "numbers" | "dates"))
        {
            return bad("the view lists too many filter cards or one that is not valid");
        }
        if self.row_lines > 10 {
            return bad("rows can be at most 10 lines tall");
        }
        if self.row_heights.len() > MAX_ROW_HEIGHTS {
            return bad("the view gives too many rows a height of their own");
        }
        if self
            .row_heights
            .iter()
            .any(|&(_, px)| !(MIN_ROW_PX..=MAX_ROW_PX).contains(&px))
        {
            return bad("a row height must be from 14 to 400 pixels");
        }
        if self.row_heights.windows(2).any(|w| w[0].0 >= w[1].0) {
            return bad(
                "the rows with a height of their own must be in increasing order, each once",
            );
        }
        if self.freeze_rows > 1_000 || self.freeze_cols > 1_000 {
            return bad("the view freezes too many rows or columns");
        }
        if self.sort.as_ref().is_some_and(|s| s.keys.len() > 64) {
            return bad("the view sorts by too many columns");
        }
        if let Some(f) = &self.filter {
            if f.columns.len() > 16_384 {
                return bad("the view filters too many columns");
            }
            crate::docs::check_filter(f)?;
        }
        highlight::check(
            &self.highlights,
            &natendo_engine::coltype::ReadCtx::plain(Default::default()),
        )?;
        natendo_engine::validate::check_spec(&natendo_engine::validate::CheckSpec {
            checks: self.checks.clone(),
            ..Default::default()
        })?;
        Ok(())
    }

    /// A view from a file's bytes (untrusted).
    pub fn from_json(bytes: &[u8]) -> CmdResult<View> {
        if bytes.len() as u64 > MAX_VIEW_FILE {
            return Err(CmdError::new(
                "too_large",
                "a view file can be at most 4 MB",
            ));
        }
        let mut v: View = serde_json::from_slice(bytes).map_err(|e| {
            CmdError::new(
                "bad_request",
                format!("this is not a view file Natendo can read: {e}"),
            )
        })?;
        v.drop_bad_formats();
        v.check()?;
        Ok(v)
    }
}

/// Write `bytes` next to `path`, then move it over (a half-written file
/// never replaces a good one).
/// Read at most `max` bytes of a file; longer files are refused (the file
/// may grow after its size was checked, so the size alone is not trusted).
pub fn read_capped(path: &Path, max: u64, what: &str) -> CmdResult<Vec<u8>> {
    use std::io::Read;
    let f = std::fs::File::open(path).map_err(io("could not open the file"))?;
    let mut bytes = Vec::new();
    f.take(max + 1)
        .read_to_end(&mut bytes)
        .map_err(io("could not read the file"))?;
    if bytes.len() as u64 > max {
        return Err(CmdError::new(
            "too_large",
            format!("{what} can be at most {} KB", max / 1024),
        ));
    }
    Ok(bytes)
}

/// The temporary file is new (never one of the user's: a name already taken
/// is skipped).
pub fn write_atomic(path: &Path, bytes: &[u8]) -> CmdResult<()> {
    use std::io::Write;
    write_atomic_with(path, |f| {
        f.write_all(bytes).map_err(|e| io("could not save")(e))
    })
}

/// [`write_atomic`] with the contents written by `fill` straight into the
/// temporary file (nothing held in memory), which is synced and then moved
/// into place; on any failure the temporary file is removed.
pub fn write_atomic_with(
    path: &Path,
    fill: impl FnOnce(&mut std::fs::File) -> CmdResult<()>,
) -> CmdResult<()> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut found = None;
    for n in 0..100u32 {
        let tmp = dir.join(format!(
            "{}{}-{n}",
            natendo_engine::save::TEMP_PREFIX,
            std::process::id()
        ));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
        {
            Ok(f) => {
                found = Some((tmp, f));
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(io("could not save")(e)),
        }
    }
    let Some((tmp, mut f)) = found else {
        return Err(CmdError::new(
            "io",
            "could not save: no free temporary name",
        ));
    };
    let written = fill(&mut f).and_then(|()| f.sync_all().map_err(|e| io("could not save")(e)));
    drop(f);
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(io("could not save")(e));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_totals_row_and_its_choices_round_trip_in_a_view() {
        let v = View::from_json(
            br#"{"name":"T","totals_row":true,"columns":[{"title":"Votes","total":"max"},{"title":"b"}]}"#,
        )
        .unwrap();
        assert!(v.totals_row);
        assert_eq!(v.columns[0].total, Some(TotalChoice::Max));
        assert_eq!(v.columns[1].total, None);
        let old = View::from_json(br#"{"name":"T","columns":[{"title":"b"}]}"#).unwrap();
        let text = serde_json::to_string(&old).unwrap();
        assert!(!text.contains("total"), "{text}");
        assert!(
            View::from_json(br#"{"name":"T","columns":[{"title":"b","total":"median"}]}"#).is_err()
        );
    }

    #[test]
    fn record_pins_and_filter_cards_round_trip_in_a_view() {
        let v = View::from_json(
            br#"{"name":"Mine","record_pins":["Name","City"],"facets":[{"col":1,"kind":"numbers"}]}"#,
        )
        .unwrap();
        assert_eq!(v.record_pins, vec!["Name", "City"]);
        assert_eq!(v.facets.len(), 1);
        let again = View::from_json(&serde_json::to_vec(&v).unwrap()).unwrap();
        assert_eq!(again, v);
        // Older views have none, and write none.
        let old = View::from_json(br#"{"name":"Old"}"#).unwrap();
        assert!(old.record_pins.is_empty() && old.facets.is_empty());
        let text = String::from_utf8(serde_json::to_vec(&old).unwrap()).unwrap();
        assert!(!text.contains("record_pins") && !text.contains("facets"));
        // Too many pins, a card of an unknown kind, and junk are refused.
        let many = format!(
            r#"{{"name":"M","record_pins":[{}]}}"#,
            vec!["\"a\""; 201].join(",")
        );
        assert!(View::from_json(many.as_bytes()).is_err());
        assert!(View::from_json(br#"{"name":"M","facets":[{"col":0,"kind":"x"}]}"#).is_err());
        assert!(View::from_json(br#"{"name":"M","record_pins":[1]}"#).is_err());
    }

    #[test]
    fn row_heights_in_a_view_are_checked() {
        let with = |h: &str| format!(r#"{{"name":"Mine","row_heights":{h}}}"#);
        // Good: increasing rows, heights from 14 to 400, none at all (older views).
        let v = View::from_json(with("[[0,30],[5,14],[9,400]]").as_bytes()).unwrap();
        assert_eq!(v.row_heights, vec![(0, 30), (5, 14), (9, 400)]);
        assert!(View::from_json(br#"{"name":"Mine"}"#)
            .unwrap()
            .row_heights
            .is_empty());
        // Bad: out of range heights, unsorted or repeated rows, a negative row, junk.
        for bad in [
            "[[1,13]]",
            "[[1,401]]",
            "[[1,0]]",
            "[[5,30],[2,30]]",
            "[[5,30],[5,40]]",
            "[[-1,30]]",
            "[[1,30,7]]",
            r#"[["a",30]]"#,
            "5",
        ] {
            assert!(
                View::from_json(with(bad).as_bytes()).is_err(),
                "{bad} should be refused"
            );
        }
        // The cap: 100,000 are accepted, one more is not.
        let list = |n: usize| {
            let parts: Vec<String> = (0..n).map(|i| format!("[{i},40]")).collect();
            format!("[{}]", parts.join(","))
        };
        assert!(View::from_json(with(&list(MAX_ROW_HEIGHTS)).as_bytes()).is_ok());
        assert!(View::from_json(with(&list(MAX_ROW_HEIGHTS + 1)).as_bytes()).is_err());
    }

    #[test]
    fn view_files_are_checked() {
        let v = View::from_json(br#"{"name":"Mine","header":true,"columns":[{"title":"a","width":80}],"highlights":[]}"#)
            .unwrap();
        assert_eq!(v.columns[0].width, Some(80));
        for bad in [
            &br#"{"version":9}"#[..],
            br#"{"columns":[{"title":"a","width":99999}]}"#,
            br#"{"unknown":1}"#,
            br#"{"freeze_rows":5000}"#,
            br#"{"highlights":[{"col":0,"rule":{"type":"values","values":["x"]},"color":99}]}"#,
            b"not json",
        ] {
            assert!(
                View::from_json(bad).is_err(),
                "{}",
                String::from_utf8_lossy(bad)
            );
        }
        let big = vec![b' '; MAX_VIEW_FILE as usize + 1];
        assert!(View::from_json(&big).is_err());
    }

    /// Time, date-and-time and custom formats round trip; a view file with a
    /// code that cannot be shown opens without that column's format.
    #[test]
    fn display_formats_in_a_view_are_checked() {
        let fmt = |kind: &str, extra: &str| {
            format!(
                r#"{{"kind":"{kind}","decimals":2,"thousands":true,"symbol":"$","date":"iso"{extra}}}"#
            )
        };
        let view = |formats: &[String]| {
            let cols: Vec<String> = formats
                .iter()
                .enumerate()
                .map(|(i, f)| format!(r#"{{"title":"c{i}","format":{f}}}"#))
                .collect();
            format!(r#"{{"columns":[{}]}}"#, cols.join(","))
        };
        let good = [
            fmt("time", r#","time":"hm24""#),
            fmt("datetime", r#","time":"hms12""#),
            fmt("custom", r#","code":"000-000-0000""#),
            fmt("custom", r##","code":"#,##0.00;[Red]-#,##0.00""##),
            // An older view: no time, no code.
            fmt("number", ""),
        ];
        let v = View::from_json(view(&good).as_bytes()).unwrap();
        let back = View::from_json(&serde_json::to_vec(&v).unwrap()).unwrap();
        assert_eq!(v, back);
        let f = |i: usize| v.columns[i].format.clone().unwrap();
        assert_eq!((f(0).kind, f(0).time), (FormatKind::Time, TimeStyle::Hm24));
        assert_eq!(f(2).code, "000-000-0000");
        assert_eq!(f(4).time, TimeStyle::Hm12);
        assert!(!serde_json::to_string(&f(4)).unwrap().contains("code"));
        let ten_k = "0".repeat(10_000);
        let bad_codes = [
            ten_k.as_str(),
            &"0".repeat(201),
            "0;0;0;@;0",
            "[$-409]0",
            "\"abc",
            "\"ok\"0;\"x",
            "",
        ];
        for code in bad_codes {
            let bad = fmt(
                "custom",
                &format!(r#","code":{}"#, serde_json::to_string(code).unwrap()),
            );
            let v = View::from_json(view(&[bad, fmt("time", "")]).as_bytes()).unwrap();
            assert!(v.columns[0].format.is_none(), "{code:?}");
            assert_eq!(v.columns[1].format.as_ref().unwrap().kind, FormatKind::Time);
        }
        // A code on a kind that has none is not valid either.
        let v = View::from_json(view(&[fmt("number", r#","code":"0""#)]).as_bytes()).unwrap();
        assert!(v.columns[0].format.is_none());
        // From the webview (no dropping), the dialog's message comes back.
        let mut v = View::from_json(view(&[fmt("time", "")]).as_bytes()).unwrap();
        v.columns[0].format.as_mut().unwrap().kind = FormatKind::Custom;
        v.columns[0].format.as_mut().unwrap().code = "0.0E+0".into();
        let e = v.check().err().unwrap();
        assert!(
            e.message
                .contains("Not supported at character 4: scientific notation (E+)."),
            "{}",
            e.message
        );
        // An unknown time style is not a view this build can read.
        assert!(View::from_json(view(&[fmt("time", r#","time":"hm99""#)]).as_bytes()).is_err());
    }

    #[test]
    fn recent_list_is_bounded_and_untrusted() {
        let dir = crate::testdir::path("natendo-recent");
        std::fs::create_dir_all(&dir).unwrap();
        // A hostile list: relative paths dropped, length capped.
        let many: Vec<String> = (0..100).map(|i| format!("rel{i}.csv")).collect();
        std::fs::write(dir.join("recent.json"), serde_json::to_vec(&many).unwrap()).unwrap();
        let r = Recent::default();
        r.load(&dir);
        assert!(r.items().is_empty());
        let f = dir.join("one.csv");
        std::fs::write(&f, b"a\r\n").unwrap();
        for _ in 0..3 {
            r.add(&f);
        }
        assert_eq!(r.items().len(), 1);
        assert_eq!(r.items()[0].name, "one.csv");
        let r2 = Recent::default();
        r2.load(&dir);
        assert_eq!(r2.items().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two files with the same name in folders of the same name (2024\Data
    /// and 2025\Data) look alike in the list, but each id opens its own
    /// file, before and after the list reorders.
    #[test]
    fn recent_ids_tell_same_named_files_apart() {
        let dir = crate::testdir::path("natendo-recent-ids");
        let (old, new) = (dir.join("2024").join("Data"), dir.join("2025").join("Data"));
        std::fs::create_dir_all(&old).unwrap();
        std::fs::create_dir_all(&new).unwrap();
        let (a, b) = (old.join("voters.csv"), new.join("voters.csv"));
        std::fs::write(&a, b"x\r\n").unwrap();
        std::fs::write(&b, b"y\r\n").unwrap();
        let r = Recent::default();
        r.load(&dir);
        r.add(&a);
        r.add(&b);
        let items = r.items();
        assert_eq!(items.len(), 2);
        // Shown with enough of the path to tell them apart.
        assert_eq!(
            (items[0].folder.as_str(), items[1].folder.as_str()),
            ("2025\\Data", "2024\\Data")
        );
        assert_ne!(items[0].id, items[1].id);
        let older = items[1].id.clone();
        assert!(same_file::is_same_file(r.path(&older).unwrap(), &a).unwrap());
        // Opening the newer one again reorders the list; the id still holds.
        r.add(&b);
        assert!(same_file::is_same_file(r.path(&older).unwrap(), &a).unwrap());
        // Which tab shows a file is matched by its full path.
        let ca = std::fs::canonicalize(&a).unwrap();
        let open = r.items_with(|l| l.iter().map(|p| (*p == ca).then_some(7)).collect());
        let mark: Vec<Option<u32>> = open.iter().map(|i| i.open_doc).collect();
        assert_eq!(mark, vec![None, Some(7)]);
        r.remove(std::slice::from_ref(&older));
        assert!(r.path(&older).is_err());
        // With only one left, its folder's own name is enough again.
        assert_eq!(r.items()[0].folder, "Data");
        assert!(r.path("not-an-id").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Labels show only the folder that tells look-alike files apart, never
    /// the rest of the path (the user name in it stays off the screen).
    #[cfg(windows)]
    #[test]
    fn recent_labels_show_only_the_differing_folder() {
        let p = |s: &str| PathBuf::from(s);
        let list = [
            p(r"C:\Users\Nate\Docs\2024\Data\voters.csv"),
            p(r"C:\Users\Nate\Docs\2025\Data\voters.csv"),
            p(r"C:\Users\Nate\Elections\Data\voters.csv"),
            p(r"D:\Users\Nate\Elections\Data\voters.csv"),
            p(r"\\?\E:\Users\Nate\Elections\Archive\voters.csv"),
            p(r"\\server\share\Users\Nate\Data\other.csv"),
            p(r"C:\top.csv"),
        ];
        let l = folder_labels(&list);
        assert_eq!(l[0], r"2024\Data");
        assert_eq!(l[1], r"2025\Data");
        assert_eq!(l[2], r"C:\…\Elections\Data");
        assert_eq!(l[3], r"D:\…\Elections\Data");
        assert_eq!(l[4], "Archive");
        assert_eq!(l[5], "Data");
        assert_eq!(l[6], "C:");
        assert!(l.iter().all(|s| !s.contains("Nate")));
        // Identical but for the share: the share tells them apart.
        let unc = [
            p(r"\\a\s\Users\Nate\Data\v.csv"),
            p(r"\\b\s\Users\Nate\Data\v.csv"),
        ];
        assert_eq!(folder_labels(&unc), vec![r"\\a\s\…\Data", r"\\b\s\…\Data"]);
    }

    /// Made-up files on the list without any of them existing.
    fn listed(dir: &Path, entries: &[(String, Option<u64>)]) -> Recent {
        let saved: Vec<Saved> = entries
            .iter()
            .map(|(p, opened)| Saved::Dated {
                path: p.clone(),
                opened: *opened,
            })
            .collect();
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join("recent.json"), serde_json::to_vec(&saved).unwrap()).unwrap();
        let r = Recent::default();
        r.load(dir);
        r
    }

    /// An absolute made-up path on any platform.
    fn abs(parts: &[&str]) -> String {
        let mut p = std::path::PathBuf::from(if cfg!(windows) { r"C:\" } else { "/" });
        p.extend(parts);
        p.to_string_lossy().into_owned()
    }

    fn find(r: &Recent, text: &str, ext: &str, when: &str, now: u64) -> RecentList {
        let q = RecentQuery {
            text: text.into(),
            ext: ext.into(),
            when: when.into(),
            today: now - 1_000,
            tz: 0,
            seq: 0,
            limit: None,
        };
        r.search(&q, &[], now, |p, _| vec![None; p.len()])
    }

    #[test]
    fn recent_power_search_operators_fields_and_hints() {
        let dir = crate::testdir::path("natendo-recent-power");
        let now = 100 * DAY_MS;
        let made: Vec<(String, Option<u64>)> = vec![
            (abs(&["Made", "Alpha", "Turnout 2026.csv"]), Some(now)),
            (abs(&["Made", "Beta", "roster.tsv"]), Some(now - 3 * DAY_MS)),
            (abs(&["Made", "Gamma", "Étude.csv"]), None),
            (abs(&["Made", "Gamma", "secret.ndenc"]), None),
        ];
        let r = listed(&dir, &made);
        let n = |t: &str| find(&r, t, "", "", now).matched;
        assert_eq!(n("turnout OR roster"), 2);
        assert_eq!(n("turnout | roster"), 2);
        assert_eq!(n("NOT turnout"), 2);
        assert_eq!(n("-turnout -roster"), 1);
        assert_eq!(n("tur*out 20?6"), 1);
        assert_eq!(n("etude"), 1);
        assert_eq!(n("folder:gamma"), 1);
        assert_eq!(n("ext:csv"), 2);
        assert_eq!(n("ext:csv,tsv name:ro*"), 1);
        assert_eq!(n("opened:1970-04-11"), 1);
        assert_eq!(n("saved:>=1970-04-01 opened:<=1970-04-11"), 2);
        assert_eq!(n("opened:7d"), 2);
        // Old entries with no time never match a date term.
        assert_eq!(n("opened:<1d"), 1);
        // The encrypted file is never matched, not even by name.
        assert_eq!(n("secret"), 0);
        assert_eq!(n("secret OR zzz"), 0);
        // The dropdowns still combine with the typed text.
        assert_eq!(find(&r, "turnout OR roster", "tsv", "", now).matched, 1);
        assert_eq!(find(&r, "turnout OR roster", "", "today", now).matched, 1);
        // A mistake gives a hint and plain words; the answer carries the number.
        let q = RecentQuery {
            text: "turnout OR".into(),
            seq: 7,
            ..Default::default()
        };
        let l = r.search(&q, &[], now, |p, _| vec![None; p.len()]);
        assert_eq!(l.seq, 7);
        assert_eq!(l.matched, 0);
        assert!(l.hint.as_deref().is_some_and(|h| h.contains("plain words")));
        assert_eq!(n("size:>1mb"), 0);
        let q = RecentQuery {
            text: "size:>1mb".into(),
            ..Default::default()
        };
        let l = r.search(&q, &[], now, |p, _| vec![None; p.len()]);
        assert_eq!(
            l.hint.as_deref(),
            Some("size: works in Recovery files, searching as plain words")
        );
        // Any typed text lists up to the larger number; none lists the newest 15.
        assert!(find(&r, "", "", "", now).hint.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn recent_old_format_loads_and_dates_are_added() {
        let dir = crate::testdir::path("natendo-recent-old");
        std::fs::create_dir_all(&dir).unwrap();
        let old = [r"C:\Made\a.csv", r"c:\made\A.CSV", r"C:\Made\b.tsv"];
        std::fs::write(dir.join("recent.json"), serde_json::to_vec(&old).unwrap()).unwrap();
        let r = Recent::default();
        r.load(&dir);
        // The same file in other letters is listed once.
        let items = r.items();
        assert_eq!(items.len(), 2);
        assert!(items.iter().all(|i| i.opened.is_none()));
        let f = dir.join("new.csv");
        std::fs::write(&f, b"x\r\n").unwrap();
        r.add(&f);
        let r2 = Recent::default();
        r2.load(&dir);
        let items = r2.items();
        assert_eq!(items.len(), 3);
        assert!(items[0].opened.is_some() && items[1].opened.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_or_oversized_recent_list_is_set_aside() {
        let big = vec![b' '; MAX_RECENT_FILE as usize + 1];
        for (n, bytes) in [b"[{broken".to_vec(), big].into_iter().enumerate() {
            let dir = crate::testdir::path(&format!("natendo-recent-bad{n}"));
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("recent.json"), &bytes).unwrap();
            let r = Recent::default();
            r.load(&dir);
            assert!(r.items().is_empty());
            assert_eq!(bad_files(&dir), vec![bytes]);
            assert!(!dir.join("recent.json").exists());
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// Contents of every `recent.json.bad-*` file, oldest name first.
    fn bad_files(dir: &Path) -> Vec<Vec<u8>> {
        let mut names: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .flatten()
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with("recent.json.bad-")
            })
            .map(|e| e.path())
            .collect();
        names.sort();
        names.iter().map(|p| std::fs::read(p).unwrap()).collect()
    }

    #[test]
    fn one_bad_recent_entry_keeps_the_good_ones() {
        let dir = crate::testdir::path("natendo-recent-onebad");
        std::fs::create_dir_all(&dir).unwrap();
        let abs = std::env::temp_dir().join("made-up-a.csv");
        let list = serde_json::json!([abs.to_string_lossy(), 42, {"nope": 1}, null]);
        std::fs::write(dir.join("recent.json"), serde_json::to_vec(&list).unwrap()).unwrap();
        let r = Recent::default();
        r.load(&dir);
        assert_eq!(r.items().len(), 1);
        assert!(dir.join("recent.json").exists());
        assert!(bad_files(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn damaged_recent_lists_are_all_kept_up_to_three() {
        let dir = crate::testdir::path("natendo-recent-manybad");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for n in 0..5u8 {
            std::fs::write(dir.join("recent.json"), [b'{', n]).unwrap();
            read_recent(&dir.join("recent.json"));
        }
        let kept = bad_files(&dir);
        assert_eq!(kept.len(), 3);
        assert!(kept.contains(&vec![b'{', 4]) && !kept.contains(&vec![b'{', 0]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn private_folders_match_with_either_slash() {
        let private = vec!["c:/made/voters".to_string(), "c:/made/all/".to_string()];
        assert!(hidden(Path::new("C:/Made/Voters/b.csv"), &private));
        assert!(hidden(Path::new("C:/Made/Voters"), &private));
        assert!(hidden(Path::new("C:/Made/All/x.csv"), &private));
        assert!(!hidden(Path::new("C:/Made/Voters2/b.csv"), &private));
    }

    /// Both windows opening files at once: every one is kept and the saved
    /// file is whole.
    #[test]
    fn concurrent_adds_are_all_saved() {
        let dir = crate::testdir::path("natendo-recent-two");
        std::fs::create_dir_all(&dir).unwrap();
        let r = std::sync::Arc::new(Recent::default());
        r.load(&dir);
        let threads: Vec<_> = (0..2)
            .map(|w| {
                let (r, dir) = (r.clone(), dir.clone());
                std::thread::spawn(move || {
                    for i in 0..25 {
                        let f = dir.join(format!("w{w}-{i}.csv"));
                        std::fs::write(&f, b"x\r\n").unwrap();
                        r.add(&f);
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        assert_eq!(read_recent(&dir.join("recent.json")).len(), 50);
        assert!(!dir.join("recent.json.bad").exists());
        let temp = natendo_engine::save::TEMP_PREFIX;
        let left = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(temp))
            .count();
        assert_eq!(left, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn recent_is_capped_searched_removed_and_cleared() {
        let dir = crate::testdir::path("natendo-recent-search");
        let now = 100 * DAY_MS;
        let at = |p: &str, days: u64| (p.to_string(), Some(now - days * DAY_MS));
        let mut made = vec![
            at(r"C:\Made\Élections 2026\Précinct list.csv", 0),
            at(r"C:\Made\week\turnout.tsv", 3),
            at(r"C:\Made\month\turnout.csv", 20),
            at(r"C:\Made\old\turnout.csv", 40),
            (r"C:\Made\old\secret.ndenc".to_string(), None),
        ];
        made.extend((0..1_100).map(|i| (format!(r"C:\Made\bulk\file{i}.txt"), None)));
        let r = listed(&dir, &made);
        let all = find(&r, "", "", "", now);
        // Capped at 1,000; the encrypted file is never shown.
        assert_eq!((all.total, all.items.len()), (999, FIRST_RECENT));
        assert_eq!(all.types, vec!["csv", "tsv", "txt"]);
        // Any order, any case, accents ignored, folder path included.
        let hit = find(&r, "LIST elections precinct", "", "", now);
        assert_eq!(hit.matched, 1);
        assert_eq!(hit.items[0].name, "Précinct list.csv");
        assert_eq!(find(&r, "precinct nothing", "", "", now).matched, 0);
        let bulk = find(&r, "bulk", "", "", now);
        assert_eq!((bulk.matched, bulk.items.len()), (995, MAX_RECENT_SHOWN));
        assert_eq!(find(&r, "turnout", "csv", "", now).matched, 2);
        assert_eq!(find(&r, "turnout", "", "today", now).matched, 0);
        assert_eq!(find(&r, "", "", "today", now).matched, 1);
        assert_eq!(find(&r, "turnout", "", "week", now).matched, 1);
        assert_eq!(find(&r, "turnout", "", "month", now).matched, 2);
        assert_eq!(find(&r, "turnout", "", "older", now).matched, 1);
        // The page gets names and short folders, never a path.
        let json = serde_json::to_string(&hit).unwrap();
        assert!(!json.contains("Made") && !json.contains("C:"), "{json}");
        // A file of an open encrypted tab is not shown.
        let enc = [PathBuf::from(r"c:\made\week\TURNOUT.tsv")];
        let q = RecentQuery::default();
        let got = r.search(&q, &enc, now, |p, _| vec![None; p.len()]);
        assert_eq!(got.total, 998);
        r.remove(std::slice::from_ref(&hit.items[0].id));
        assert_eq!(find(&r, "precinct", "", "", now).matched, 0);
        let r2 = Recent::default();
        r2.load(&dir);
        assert_eq!(find(&r2, "precinct", "", "", now).matched, 0);
        r2.clear();
        let r3 = Recent::default();
        r3.load(&dir);
        assert!(r3.items().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A private folder hides what a saved list still names in other
    /// letters, from the list and from searches; an encrypted file is never
    /// added.
    #[cfg(windows)]
    #[test]
    fn private_and_encrypted_files_are_checked_on_show_and_add() {
        let dir = crate::testdir::path("natendo-recent-hidden");
        let r = listed(&dir, &[(r"C:\Made\Hush\a.csv".to_string(), None)]);
        let folder = PathBuf::from(r"\\?\C:\made\hush");
        r.private.lock().unwrap().push(folder);
        assert_eq!(find(&r, "", "", "", DAY_MS * 50).total, 0);
        assert_eq!(find(&r, "hush", "", "", DAY_MS * 50).matched, 0);
        let enc = dir.join("locked.csv");
        let mut bytes = Vec::new();
        let src = dir.join("plain.csv");
        std::fs::write(&src, b"a\r\n1\r\n").unwrap();
        let docs = crate::docs::Docs::default();
        let id = docs.open_path(&src, false).unwrap().id;
        // The file loads in the background: wait for it, however busy the machine is.
        for _ in 0..600 {
            match docs.save_encrypted_cells(id, &enc, "made-up password 1", None, false) {
                Err(e) if e.kind == "still_loading" => {
                    std::thread::sleep(std::time::Duration::from_millis(50))
                }
                other => {
                    other.unwrap();
                    break;
                }
            }
        }
        bytes.extend(std::fs::read(&enc).unwrap());
        assert!(natendo_engine::crypt::is_encrypted(&bytes[..8]));
        r.add(&enc);
        assert_eq!(r.items().len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Private file mode: a file or its folder; private files leave and
    /// never join the recent list; the setting survives a restart.
    #[test]
    fn private_files_stay_off_the_recent_list() {
        let dir = crate::testdir::path("natendo-private");
        let sub = dir.join("voters");
        std::fs::create_dir_all(&sub).unwrap();
        let (a, b) = (dir.join("a.csv"), sub.join("b.csv"));
        std::fs::write(&a, b"x\r\n").unwrap();
        std::fs::write(&b, b"x\r\n").unwrap();
        let r = Recent::default();
        r.load(&dir);
        r.add(&a);
        r.add(&b);
        assert_eq!(r.items().len(), 2);
        r.set_private(&a, true).unwrap();
        assert_eq!(r.items().len(), 1);
        r.add(&a);
        assert_eq!(r.items()[0].name, "b.csv");
        r.set_private(&sub, true).unwrap();
        assert!(r.items().is_empty());
        let s = r.private_state(&b);
        assert!(!s.file && s.folder);
        assert!(r.private_state(&a).file);
        let r2 = Recent::default();
        r2.load(&dir);
        assert!(r2.is_private(&a) && r2.is_private(&b));
        r2.set_private(&sub, false).unwrap();
        assert!(!r2.is_private(&b));
        r2.add(&b);
        assert_eq!(r2.items().len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// A path as the one place it names: resolved by Windows (links, junctions,
/// mapped drives become `\\server\share`), and this computer's own
/// administrative shares (`\\localhost\C$`, `\\127.0.0.1\C$`,
/// `\\<this computer>\C$`) as the drive itself.
pub(crate) fn place(p: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(p).ok().map(|c| local_share(&c))
}

/// [`place`]'s rule for administrative shares of this computer.
pub(crate) fn local_share(p: &Path) -> PathBuf {
    let text = p.to_string_lossy();
    let Some(rest) = text
        .strip_prefix(r"\\?\UNC\")
        .or_else(|| text.strip_prefix(r"\\"))
        .filter(|_| !text.starts_with(r"\\?\") || text.starts_with(r"\\?\UNC\"))
    else {
        return p.to_path_buf();
    };
    let mut parts = rest.splitn(3, '\\');
    let (Some(server), Some(share)) = (parts.next(), parts.next()) else {
        return p.to_path_buf();
    };
    let here = std::env::var("COMPUTERNAME").unwrap_or_default();
    let local = ["localhost", "127.0.0.1", "::1", "[::1]"]
        .iter()
        .any(|h| server.eq_ignore_ascii_case(h))
        || (!here.is_empty() && server.eq_ignore_ascii_case(&here));
    let drive = share
        .strip_suffix('$')
        .filter(|d| d.len() == 1 && d.chars().all(|c| c.is_ascii_alphabetic()));
    match (local, drive) {
        (true, Some(d)) => {
            let tail = parts.next().unwrap_or("");
            PathBuf::from(format!(r"\\?\{}:\{tail}", d.to_ascii_uppercase()))
        }
        _ => p.to_path_buf(),
    }
}

#[cfg(test)]
mod place_tests {
    use super::local_share;
    use std::path::{Path, PathBuf};

    #[test]
    fn admin_shares_are_their_drive() {
        assert_eq!(
            local_share(Path::new(r"\\?\UNC\localhost\c$\Data\a.csv")),
            PathBuf::from(r"\\?\C:\Data\a.csv")
        );
        assert_eq!(
            local_share(Path::new(r"\\127.0.0.1\D$\x")),
            PathBuf::from(r"\\?\D:\x")
        );
        // Other servers and shares stay as they are.
        let other = Path::new(r"\\?\UNC\fileserver\c$\a.csv");
        assert_eq!(local_share(other), other.to_path_buf());
        let share = Path::new(r"\\?\UNC\localhost\shared\a.csv");
        assert_eq!(local_share(share), share.to_path_buf());
        let plain = Path::new(r"\\?\C:\a.csv");
        assert_eq!(local_share(plain), plain.to_path_buf());
    }
}
