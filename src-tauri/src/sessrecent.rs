//! Recent sessions: the session files saved or loaded lately, for the
//! Recent sessions screen (browse, search, pin, rename, remove, load).
//!
//! Local only (`recent_sessions.json` in the app's folder). Each entry keeps
//! the session file's path and its tabs' paths on this side; the page only
//! ever gets names, folder labels and an id. A session file in a private
//! folder is never listed; a tab whose file is private now is left out of
//! what is shown and searched. Browsing never reads a session file and never
//! touches a network path.

use std::hash::BuildHasher;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::docs::{CmdError, CmdResult};
use crate::extras::{self, Recent, DAY_MS};
use crate::sessfile::{self, SessionFile};

/// Most sessions remembered (pinned ones on top of this).
pub const MAX_SESSIONS: usize = 1_000;
pub const MAX_PINS: usize = 100;
/// Tabs remembered per session, and characters per tab path.
const MAX_TAB_NAMES: usize = 500;
const MAX_TAB_PATH: usize = 1_024;
/// Shown at first (newest); a search looks through all.
pub const FIRST_SHOWN: usize = 15;
pub const MAX_SHOWN: usize = 200;
const MAX_NAME_CHARS: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
struct Entry {
    path: PathBuf,
    #[serde(default)]
    saved: Option<u64>,
    #[serde(default)]
    opened: Option<u64>,
    #[serde(default)]
    tabs: Vec<PathBuf>,
    #[serde(default)]
    pinned: bool,
}

impl Entry {
    fn last(&self) -> u64 {
        self.saved.unwrap_or(0).max(self.opened.unwrap_or(0))
    }
}

#[derive(Default)]
pub struct RecentSessions {
    file: Mutex<Option<PathBuf>>,
    list: Mutex<Vec<Entry>>,
    ids: std::collections::hash_map::RandomState,
}

/// One tab of a session, as shown.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TabName {
    pub name: String,
    pub folder: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SessionItem {
    pub id: String,
    pub name: String,
    pub folder: String,
    pub saved: Option<u64>,
    pub opened: Option<u64>,
    /// Tabs shown (private ones left out).
    pub tabs: usize,
    /// The first few tabs.
    pub files: Vec<TabName>,
    pub pinned: bool,
    /// On a network path: not looked at (no "missing" check).
    pub network: bool,
    pub missing: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SessionQuery {
    #[serde(default)]
    pub text: String,
    /// "", "today", "week", "month" or "older".
    #[serde(default)]
    pub when: String,
    #[serde(default)]
    pub today: u64,
    #[serde(default)]
    pub tz: i32,
    #[serde(default)]
    pub seq: u64,
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionList {
    pub items: Vec<SessionItem>,
    pub total: usize,
    pub matched: usize,
    pub seq: u64,
    pub hint: Option<String>,
}

/// `has:` and `tabs:` taken out of a search (the rest goes to the shared
/// search): `has:` words each name part of a tab's file name; `tabs:`
/// compares the number of tabs.
#[derive(Debug, Default, PartialEq)]
struct Extra {
    has: Vec<String>,
    tabs: Option<(std::cmp::Ordering, bool, usize)>,
    bad: Option<String>,
}

fn split_extra(text: &str) -> (String, Extra) {
    let mut rest = Vec::new();
    let mut ex = Extra::default();
    for w in text.split_whitespace() {
        let lower = w.to_lowercase();
        if let Some(v) = lower.strip_prefix("has:") {
            let v = v.trim_matches('"');
            if v.is_empty() {
                ex.bad = Some("has: needs part of a file name, as in has:voters".into());
            } else {
                ex.has.push(extras::searchable(v));
            }
        } else if let Some(v) = lower.strip_prefix("tabs:") {
            use std::cmp::Ordering::*;
            let (ord, eq, num) = if let Some(n) = v.strip_prefix(">=") {
                (Greater, true, n)
            } else if let Some(n) = v.strip_prefix("<=") {
                (Less, true, n)
            } else if let Some(n) = v.strip_prefix('>') {
                (Greater, false, n)
            } else if let Some(n) = v.strip_prefix('<') {
                (Less, false, n)
            } else {
                (Equal, true, v)
            };
            match num.parse::<usize>() {
                Ok(n) => ex.tabs = Some((ord, eq, n)),
                Err(_) => ex.bad = Some("tabs: needs a number, as in tabs:>5".into()),
            }
        } else {
            rest.push(w);
        }
    }
    (rest.join(" "), ex)
}

impl Extra {
    fn matches(&self, names: &[String], count: usize) -> bool {
        let tabs_ok = self.tabs.is_none_or(|(ord, eq, n)| {
            let c = count.cmp(&n);
            c == ord || (eq && c == std::cmp::Ordering::Equal)
        });
        tabs_ok
            && self
                .has
                .iter()
                .all(|h| names.iter().any(|n| n.contains(h.as_str())))
    }
}

/// A plain new name for a session file: no folders, no device names, no
/// trailing dot or space; `.ndsession` added when missing.
pub fn clean_name(new: &str) -> CmdResult<String> {
    let bad = |m: &str| Err(CmdError::new("invalid", m.to_string()));
    let n = new.trim();
    if n.is_empty() {
        return bad("Give the session a name.");
    }
    if n.chars().count() > MAX_NAME_CHARS {
        return bad("Use 200 characters or fewer.");
    }
    if n.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) || n.chars().any(char::is_control)
    {
        return bad("A name cannot hold \\ / : * ? \" < > |.");
    }
    if n == "." || n == ".." || n.contains("..") {
        return bad("A name cannot hold “..”.");
    }
    if n.ends_with('.') || new.ends_with(' ') {
        return bad("A name cannot end with a dot or a space.");
    }
    let with = if extras::extension_of(Path::new(n)) == sessfile::SESSION_EXT {
        n.to_string()
    } else {
        format!("{n}.{}", sessfile::SESSION_EXT)
    };
    if sessfile::reserved(&with) {
        return bad("That name is kept by Windows for a device.");
    }
    Ok(with)
}

fn network(p: &Path) -> bool {
    !matches!(
        sessfile::classify(&p.to_string_lossy()),
        sessfile::PathKind::Local(_)
    )
}

impl RecentSessions {
    pub fn load(&self, dir: &Path) {
        let file = dir.join("recent_sessions.json");
        let small = std::fs::metadata(&file).is_ok_and(|m| m.len() <= 64 << 20);
        let list: Vec<Entry> = if small {
            match std::fs::read(&file).map(|b| serde_json::from_slice::<Vec<Entry>>(&b)) {
                Ok(Ok(l)) => l,
                Ok(Err(_)) => {
                    extras::set_aside(&file);
                    Vec::new()
                }
                Err(_) => Vec::new(),
            }
        } else {
            if file.exists() {
                extras::set_aside(&file);
            }
            Vec::new()
        };
        let mut list: Vec<Entry> = list.into_iter().filter(|e| e.path.is_absolute()).collect();
        trim(&mut list);
        *self.list.lock().unwrap_or_else(|p| p.into_inner()) = list;
        *self.file.lock().unwrap_or_else(|p| p.into_inner()) = Some(file);
    }

    fn store(&self, list: &[Entry]) {
        let file = self.file.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if let (Some(file), Ok(bytes)) = (file, serde_json::to_vec(list)) {
            if let Some(d) = file.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = extras::write_atomic(&file, &bytes);
        }
    }

    fn change(&self, f: impl FnOnce(&mut Vec<Entry>)) {
        let mut list = self.list.lock().unwrap_or_else(|p| p.into_inner());
        f(&mut list);
        trim(&mut list);
        let copy = list.clone();
        drop(list);
        self.store(&copy);
    }

    fn id_of(&self, p: &Path) -> String {
        format!("{:016x}", self.ids.hash_one(extras::same_key(p)))
    }

    /// A session was saved: put it first, with its tabs. Never for a
    /// session file in private file mode (the caller checks).
    pub fn note_saved(&self, file: &Path, f: &SessionFile) {
        let tabs: Vec<PathBuf> = f
            .tabs
            .iter()
            .filter(|t| t.path.chars().count() <= MAX_TAB_PATH)
            .take(MAX_TAB_NAMES)
            .map(|t| PathBuf::from(&t.path))
            .collect();
        let now = extras::now_ms();
        self.change(|l| {
            let key = extras::same_key(file);
            let old = l
                .iter()
                .position(|e| extras::same_key(&e.path) == key)
                .map(|i| l.remove(i));
            l.insert(
                0,
                Entry {
                    path: file.to_path_buf(),
                    saved: Some(now),
                    opened: old.as_ref().and_then(|e| e.opened),
                    tabs,
                    pinned: old.is_some_and(|e| e.pinned),
                },
            );
        });
    }

    /// A session was loaded (its tabs as the file listed them).
    pub fn note_opened(&self, file: &Path, tabs: Vec<PathBuf>) {
        let now = extras::now_ms();
        let tabs: Vec<PathBuf> = tabs
            .into_iter()
            .filter(|t| t.as_os_str().len() <= MAX_TAB_PATH)
            .take(MAX_TAB_NAMES)
            .collect();
        self.change(|l| {
            let key = extras::same_key(file);
            let old = l
                .iter()
                .position(|e| extras::same_key(&e.path) == key)
                .map(|i| l.remove(i));
            l.insert(
                0,
                Entry {
                    path: file.to_path_buf(),
                    saved: old.as_ref().and_then(|e| e.saved),
                    opened: Some(now),
                    tabs,
                    pinned: old.is_some_and(|e| e.pinned),
                },
            );
        });
    }

    fn find(&self, id: &str) -> CmdResult<Entry> {
        let list = self.list.lock().unwrap_or_else(|p| p.into_inner());
        list.iter()
            .find(|e| self.id_of(&e.path) == id)
            .cloned()
            .ok_or_else(|| CmdError::new("bad_request", "that session is no longer listed"))
    }

    /// The session file with this id (to load it, or show it).
    pub fn path(&self, id: &str) -> CmdResult<PathBuf> {
        self.find(id).map(|e| e.path)
    }

    /// Sessions matching `q`: pinned first, then newest first.
    pub fn search(&self, q: &SessionQuery, recent: &Recent, now: u64) -> SessionList {
        let private = recent.private_keys();
        let mut list = self.list.lock().unwrap_or_else(|p| p.into_inner()).clone();
        list.retain(|e| !extras::hidden(&e.path, &private));
        list.sort_by(|a, b| b.pinned.cmp(&a.pinned).then(b.last().cmp(&a.last())));
        let total = list.len();
        let text: String = q.text.chars().take(500).collect();
        let (rest, extra) = split_extra(&text);
        let parsed = natendo_engine::qsearch::Query::parse(
            &rest,
            &natendo_engine::qsearch::Options {
                now_ms: now.min(i64::MAX as u64) as i64,
                tz_min: q.tz,
                size_ok: false,
            },
        );
        // Tabs shown: never a private one (checked now, by path).
        let shown_tabs = |e: &Entry| -> Vec<PathBuf> {
            // (Encrypted files are not named either, as on Open recent.)
            e.tabs
                .iter()
                .filter(|t| !extras::hidden(t, &private))
                .cloned()
                .collect()
        };
        let plain = parsed.is_empty() && extra == Extra::default() && q.when.is_empty();
        let mut kept: Vec<(Entry, Vec<PathBuf>)> = Vec::new();
        for e in list {
            let tabs = shown_tabs(&e);
            let since = |ms: u64| e.last() >= ms && e.last() > 0;
            let when = match q.when.as_str() {
                "today" => since(q.today),
                "week" => since(now.saturating_sub(7 * DAY_MS)),
                "month" => since(now.saturating_sub(30 * DAY_MS)),
                "older" => !since(now.saturating_sub(30 * DAY_MS)),
                _ => true,
            };
            if !when {
                continue;
            }
            let names: Vec<String> = tabs
                .iter()
                .map(|t| extras::searchable(&extras::name_of(t)))
                .collect();
            if !extra.matches(&names, tabs.len()) {
                continue;
            }
            let ok = parsed.is_empty() || {
                let path = extras::searchable(&extras::shown_path(&e.path));
                let name = extras::searchable(&extras::name_of(&e.path));
                let folder = e
                    .path
                    .parent()
                    .map(|d| extras::searchable(&extras::shown_path(d)));
                parsed.matches(&natendo_engine::qsearch::Row {
                    path: &path,
                    name: &name,
                    folder: folder.as_deref().unwrap_or(""),
                    ext: sessfile::SESSION_EXT,
                    when: Some(e.last().min(i64::MAX as u64) as i64).filter(|t| *t > 0),
                    size: None,
                }) || names.iter().any(|n| {
                    // Plain words also find a session by a file inside it.
                    parsed.matches(&natendo_engine::qsearch::Row {
                        path: n,
                        name: n,
                        folder: "",
                        ext: sessfile::SESSION_EXT,
                        when: Some(e.last().min(i64::MAX as u64) as i64).filter(|t| *t > 0),
                        size: None,
                    })
                })
            };
            if ok {
                kept.push((e, tabs));
            }
        }
        let matched = kept.len();
        let most = if plain { FIRST_SHOWN } else { MAX_SHOWN };
        kept.truncate(q.limit.unwrap_or(most).min(MAX_SHOWN));
        let paths: Vec<PathBuf> = kept.iter().map(|(e, _)| e.path.clone()).collect();
        let folders = extras::folder_labels(&paths);
        let items = kept
            .into_iter()
            .zip(folders)
            .map(|((e, tabs), folder)| {
                let net = network(&e.path) || sessfile::remote_drive(&e.path);
                let labels = extras::folder_labels(&tabs[..tabs.len().min(5)]);
                SessionItem {
                    id: self.id_of(&e.path),
                    name: extras::name_of(&e.path),
                    folder,
                    saved: e.saved,
                    opened: e.opened,
                    tabs: tabs.len(),
                    files: tabs
                        .iter()
                        .take(5)
                        .zip(labels)
                        .map(|(t, f)| TabName {
                            name: extras::name_of(t),
                            folder: f,
                        })
                        .collect(),
                    pinned: e.pinned,
                    network: net,
                    missing: !net && !e.path.is_file(),
                }
            })
            .collect();
        SessionList {
            items,
            total,
            matched,
            seq: q.seq,
            hint: extra.bad.or_else(|| parsed.hint().map(str::to_string)),
        }
    }

    /// Every tab of one session, as shown (private ones left out).
    pub fn files(&self, id: &str, recent: &Recent) -> CmdResult<Vec<TabName>> {
        let e = self.find(id)?;
        let private = recent.private_keys();
        let tabs: Vec<PathBuf> = e
            .tabs
            .iter()
            .filter(|t| !extras::hidden(t, &private))
            .cloned()
            .collect();
        let labels = extras::folder_labels(&tabs);
        Ok(tabs
            .iter()
            .zip(labels)
            .map(|(t, folder)| TabName {
                name: extras::name_of(t),
                folder,
            })
            .collect())
    }

    /// Whether the session file at `session` lists exactly the files
    /// `open`, in that order (paths compared as Windows does: case and
    /// slashes aside). Unknown session: false.
    pub fn holds_same(&self, session: &Path, open: &[PathBuf]) -> bool {
        let key = extras::same_key(session);
        let list = self.list.lock().unwrap_or_else(|p| p.into_inner());
        list.iter()
            .find(|e| extras::same_key(&e.path) == key)
            .is_some_and(|e| {
                e.tabs.len() == open.len()
                    && e.tabs
                        .iter()
                        .zip(open)
                        .all(|(a, b)| extras::same_key(a) == extras::same_key(b))
            })
    }

    pub fn remove(&self, ids: &[String]) {
        let ids: std::collections::HashSet<&str> = ids.iter().map(String::as_str).collect();
        self.change(|l| l.retain(|e| !ids.contains(self.id_of(&e.path).as_str())));
    }

    /// Forget every session, pinned ones too.
    pub fn clear(&self) {
        self.change(Vec::clear);
    }

    pub fn pin(&self, id: &str, on: bool) -> CmdResult<()> {
        let e = self.find(id)?;
        let pins = self
            .list
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .filter(|e| e.pinned)
            .count();
        if on && !e.pinned && pins >= MAX_PINS {
            return Err(CmdError::new(
                "invalid",
                format!("You can pin up to {MAX_PINS} sessions; unpin one first."),
            ));
        }
        self.change(|l| {
            for x in l.iter_mut().filter(|x| x.path == e.path) {
                x.pinned = on;
            }
        });
        Ok(())
    }

    /// Rename a session file in its folder (never over another file).
    pub fn rename(&self, id: &str, new: &str) -> CmdResult<String> {
        let e = self.find(id)?;
        if network(&e.path) || sessfile::remote_drive(&e.path) {
            return Err(CmdError::new(
                "invalid",
                "a session on a network drive cannot be renamed here",
            ));
        }
        let name = clean_name(new)?;
        let dir = e
            .path
            .parent()
            .ok_or_else(|| CmdError::new("invalid", "that session has no folder"))?;
        let to = dir.join(&name);
        if extras::same_key(&to) == extras::same_key(&e.path) && to != e.path {
            // Only the case changed: rename through a temporary name.
        } else if to.exists() {
            return Err(CmdError::new(
                "exists",
                "a file with that name is already there",
            ));
        }
        rename_no_replace(&e.path, &to)?;
        self.change(|l| {
            for x in l.iter_mut().filter(|x| x.path == e.path) {
                x.path = to.clone();
            }
        });
        Ok(self.id_of(&to))
    }

    #[cfg(test)]
    fn paths(&self) -> Vec<PathBuf> {
        self.list
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
            .map(|e| e.path.clone())
            .collect()
    }
}

/// Keep at most [`MAX_SESSIONS`] unpinned (newest) and [`MAX_PINS`] pinned.
fn trim(list: &mut Vec<Entry>) {
    let mut pins = 0;
    let mut rest = 0;
    let mut seen = std::collections::HashSet::new();
    list.retain(|e| {
        if !seen.insert(extras::same_key(&e.path)) {
            return false;
        }
        if e.pinned {
            pins += 1;
            pins <= MAX_PINS
        } else {
            rest += 1;
            rest <= MAX_SESSIONS
        }
    });
    for e in list.iter_mut() {
        e.tabs.truncate(MAX_TAB_NAMES);
    }
}

/// Move `from` to `to` without ever replacing a file at `to`.
fn rename_no_replace(from: &Path, to: &Path) -> CmdResult<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
        let w = |p: &Path| -> Vec<u16> {
            p.as_os_str()
                .encode_wide()
                .chain(std::iter::once(0))
                .collect()
        };
        let (a, b) = (w(from), w(to));
        // No MOVEFILE_REPLACE_EXISTING: an existing file makes it fail.
        // SAFETY: both are NUL-terminated wide strings that outlive the call.
        let ok = unsafe { MoveFileExW(a.as_ptr(), b.as_ptr(), 0) } != 0;
        if ok {
            Ok(())
        } else {
            Err(CmdError::new("error", "could not rename the session file"))
        }
    }
    #[cfg(not(windows))]
    {
        if to.exists() {
            return Err(CmdError::new(
                "exists",
                "a file with that name is already there",
            ));
        }
        std::fs::rename(from, to)
            .map_err(|_| CmdError::new("error", "could not rename the session file"))
    }
}

/// Show the session file selected in File Explorer (local paths only, or a
/// network one the user said yes to).
pub fn reveal(path: &Path) -> CmdResult<()> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let explorer = std::env::var_os("SystemRoot")
            .map(|r| PathBuf::from(r).join("explorer.exe"))
            .unwrap_or_else(|| PathBuf::from(r"C:\Windows\explorer.exe"));
        let p = path.to_string_lossy();
        if p.contains('"') {
            return Err(CmdError::new("error", "this file name cannot be shown"));
        }
        std::process::Command::new(explorer)
            .raw_arg(format!("/select,\"{p}\""))
            .spawn()
            .map(|_| ())
            .map_err(|e| CmdError::new("error", e.to_string()))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Err(CmdError::new(
            "error",
            "open the folder from the file manager",
        ))
    }
}

/// Whether showing or loading this session needs the user's yes first.
pub fn needs_yes(path: &Path) -> bool {
    network(path) || sessfile::remote_drive(path)
}

#[cfg(test)]
#[path = "sessrecent_tests.rs"]
mod tests;
