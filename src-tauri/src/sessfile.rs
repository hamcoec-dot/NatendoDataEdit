//! Saved sessions (`.ndsession`): the open tabs, each with its file, view,
//! read settings, rows hidden by hand and place, written to a file the user
//! names and loaded back at any time.
//!
//! Rules (plan: saved-sessions-plan.md, reviewed):
//! - The page never names a file: Rust reads and writes session files through
//!   native dialogs, the page gets display rows and ids, and opens go by id.
//! - A session never holds cell data. Filters, rules and checks hold what was
//!   typed into them; encrypted or marked tabs, and every tab when "leave out
//!   filters and rules" is ticked, keep layout only (no value text at all:
//!   column titles and pinned fields are blanked too).
//! - Private tabs and tabs in private folders are left out (checked at save).
//! - A network path in a loaded session is never touched (not even to see if
//!   it exists) before the user ticks it and presses Open. Device and
//!   verbatim forms (`\\.\`, `\\?\GLOBALROOT`, `CON`, `NUL`, ...) are refused.
//! - Loading writes nothing until the user presses Open.

use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::docs::{CmdError, CmdResult, Layout, SessionFacts};

pub const SESSION_EXT: &str = "ndsession";
const FORMAT: &str = "natendo-session";
/// Largest session file read (checked before parsing).
pub const MAX_FILE: u64 = 32 << 20;
pub const MAX_TABS: usize = 500;
/// Rows hidden by hand, as runs, across all tabs of one session.
pub const MAX_HIDDEN_RUNS: usize = 2_000_000;
/// Longest Windows path, in characters.
const MAX_PATH_CHARS: usize = 32_767;
const MAX_TITLE_CHARS: usize = 200;
const MAX_ENCODING_CHARS: usize = 40;
/// Selection blocks kept per tab.
const MAX_BLOCKS: usize = 64;
/// The window's look (zoom, theme, ...), as the page keeps it.
const MAX_LOOK_BYTES: usize = 64 << 10;

/// How a tab was read: separator and quoting, and the encoding when the user
/// picked one (`None`: found by looking at the file).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReadSettings {
    #[serde(default)]
    pub layout: Option<Layout>,
    #[serde(default)]
    pub encoding: Option<String>,
    #[serde(default)]
    pub line_by_line: bool,
}

/// Where the tab was: active cell, selected blocks (row, col, rows, cols),
/// and the top-left cell scrolled to.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Place {
    #[serde(default)]
    pub row: u64,
    #[serde(default)]
    pub col: u32,
    #[serde(default)]
    pub blocks: Vec<[u64; 4]>,
    #[serde(default)]
    pub top: u64,
    #[serde(default)]
    pub left: u32,
}

/// One tab as a session file holds it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileTab {
    pub path: String,
    /// The path from the session file's folder (same drive only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rel: Option<String>,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub modified: u64,
    /// A tab name the user gave.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Kept as layout only (encrypted or marked data, or the tick).
    #[serde(default)]
    pub layout_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read: Option<ReadSettings>,
    /// Rows hidden by hand: runs `[start, end)` of row numbers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden: Vec<(u64, u64)>,
    #[serde(default)]
    pub place: Place,
    /// 0: the main window; 1: the second window.
    #[serde(default)]
    pub window: u8,
    #[serde(default)]
    pub active: bool,
}

/// A session file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionFile {
    pub format: String,
    pub version: u32,
    /// When it was saved (ms since 1970).
    #[serde(default)]
    pub saved: u64,
    /// Saved with "leave out filters and rules".
    #[serde(default)]
    pub layout_only: bool,
    /// The window's look (only look options; the page keeps a list of
    /// which ones and checks each value).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<Value>,
    #[serde(default)]
    pub tabs: Vec<FileTab>,
}

/// One tab to save, from the page (by document id: never a path).
#[derive(Debug, Clone, Deserialize)]
pub struct SaveTab {
    pub doc: u32,
    #[serde(default)]
    pub view: Option<Value>,
    #[serde(default)]
    pub read: Option<ReadSettings>,
    #[serde(default)]
    pub place: Place,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub window: u8,
    #[serde(default)]
    pub active: bool,
}

/// Why a tab was not saved, or saved as layout only.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SaveNote {
    pub name: String,
    /// "no_file" | "private" | "layout_only" | "unsaved" | "too_many" | "hidden_dropped"
    pub why: &'static str,
}

/// What saving did.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SaveSummary {
    /// The session file's name.
    pub name: String,
    pub kept: usize,
    pub notes: Vec<SaveNote>,
    /// Nothing changed since the last write (only for "update on quit").
    pub unchanged: bool,
    /// The summary in words (see [`summary_text`]).
    pub text: String,
}

/// What a session file path is, judged from its text alone.
#[derive(Debug, Clone, PartialEq)]
pub enum PathKind {
    Local(PathBuf),
    /// A network share (or a drive mapped to one, see [`Look::is_remote_drive`]).
    Network(PathBuf),
    Refused(&'static str),
}

/// Names Windows keeps for devices (`CON`, `COM1.txt`, ...).
pub(crate) fn reserved(part: &str) -> bool {
    let stem = part
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end_matches([' ', ':'])
        .to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || ((stem.starts_with("COM") || stem.starts_with("LPT"))
        && stem.len() == 4
        && matches!(stem.as_bytes()[3], b'0'..=b'9' | 0xB9 | 0xB2 | 0xB3))
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && matches!(&stem[3..], "¹" | "²" | "³"))
}

/// Judge a path from its text alone (nothing on disk or the network is
/// touched): a plain drive path, a network path, or refused.
pub fn classify(text: &str) -> PathKind {
    if text.is_empty() || text.chars().count() > MAX_PATH_CHARS || text.contains('\0') {
        return PathKind::Refused("not a file path");
    }
    // Off Windows (tests only: the app ships for Windows) a full path is
    // `/...`, with no shares or devices to judge.
    #[cfg(not(windows))]
    if text.starts_with('/') {
        return if text.split('/').any(|seg| seg == "." || seg == "..") {
            PathKind::Refused("not a plain path")
        } else {
            PathKind::Local(PathBuf::from(text))
        };
    }
    let unified = text.replace('/', "\\");
    // Network: \\server\share\... and \\?\UNC\server\share\...
    let lower = unified.to_ascii_lowercase();
    if lower.starts_with(r"\\.\") || lower.starts_with(r"\??\") {
        return PathKind::Refused("a device path");
    }
    if lower.starts_with(r"\\?\") && !lower.starts_with(r"\\?\unc\") {
        // Verbatim drive paths are fine; anything else (GLOBALROOT, volume
        // names) is a device path.
        let rest = &unified[4..];
        let b = rest.as_bytes();
        if !(b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && b[2] == b'\\') {
            return PathKind::Refused("a device path");
        }
    }
    if unified.split('\\').any(|seg| seg == "." || seg == "..") {
        return PathKind::Refused("not a plain path");
    }
    let path = PathBuf::from(&unified);
    let mut network = false;
    let mut parts = 0;
    for c in path.components() {
        match c {
            Component::Prefix(p) => match p.kind() {
                Prefix::Disk(_) | Prefix::VerbatimDisk(_) => {}
                Prefix::UNC(..) | Prefix::VerbatimUNC(..) => network = true,
                _ => return PathKind::Refused("a device path"),
            },
            Component::RootDir => {}
            Component::Normal(s) => {
                let s = s.to_string_lossy();
                if reserved(&s) {
                    return PathKind::Refused("a device name");
                }
                parts += 1;
            }
            Component::CurDir | Component::ParentDir => {
                return PathKind::Refused("not a plain path");
            }
        }
    }
    if parts == 0
        || !path.has_root()
        || !matches!(path.components().next(), Some(Component::Prefix(_)))
    {
        return PathKind::Refused("not a full path");
    }
    if network {
        PathKind::Network(path)
    } else {
        PathKind::Local(path)
    }
}

/// `rel` from the session file's folder, worked out on the text alone
/// (`..` steps taken off), or `None` when it leaves the drive or share.
pub fn resolve_rel(dir: &Path, rel: &str) -> Option<String> {
    if rel.is_empty() || rel.chars().count() > MAX_PATH_CHARS {
        return None;
    }
    let rel_path = PathBuf::from(rel.replace('/', "\\"));
    if rel_path.has_root()
        || rel_path
            .components()
            .any(|c| matches!(c, Component::Prefix(_)))
    {
        return None;
    }
    let mut out: Vec<Component> = dir.components().collect();
    let base = out
        .iter()
        .take_while(|c| matches!(c, Component::Prefix(_) | Component::RootDir))
        .count();
    for c in rel_path.components() {
        match c {
            Component::Normal(_) => out.push(c),
            Component::ParentDir => {
                if out.len() <= base {
                    return None;
                }
                out.pop();
            }
            Component::CurDir => {}
            _ => return None,
        }
    }
    let p: PathBuf = out.iter().collect();
    Some(p.to_string_lossy().into_owned())
}

/// `path` from `dir`, when both are on the same drive (else `None`).
pub fn relative_to(dir: &Path, path: &Path) -> Option<String> {
    let a: Vec<Component> = dir.components().collect();
    let b: Vec<Component> = path.components().collect();
    let same_root = |x: &Component, y: &Component| match (x, y) {
        (Component::Prefix(p), Component::Prefix(q)) => p
            .as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(&q.as_os_str().to_string_lossy()),
        _ => x == y,
    };
    if a.is_empty() || b.is_empty() || !same_root(&a[0], &b[0]) {
        return None;
    }
    let eq = |x: &Component, y: &Component| {
        x.as_os_str()
            .to_string_lossy()
            .eq_ignore_ascii_case(&y.as_os_str().to_string_lossy())
    };
    let common = a.iter().zip(&b).take_while(|(x, y)| eq(x, y)).count();
    let mut out = PathBuf::new();
    for _ in common..a.len() {
        out.push("..");
    }
    for c in &b[common..] {
        out.push(c.as_os_str());
    }
    let s = out.to_string_lossy().into_owned();
    (!s.is_empty()).then_some(s)
}

/// The disk, as loading looks at it (a seam: tests count the calls).
pub trait Look {
    /// Size and last change (seconds), or `None` when there is no such file.
    fn stamp(&self, p: &Path) -> Option<(u64, u64)>;
    fn is_private(&self, p: &Path) -> bool;
    /// A drive letter mapped to a network share (asks Windows about the
    /// drive letter only; the share is not contacted).
    fn is_remote_drive(&self, p: &Path) -> bool;
}

pub fn stamp_of(path: &Path) -> Option<(u64, u64)> {
    let m = std::fs::metadata(path).ok()?;
    if !m.is_file() {
        return None;
    }
    let t = m
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    Some((m.len(), t))
}

#[cfg(windows)]
pub fn remote_drive(p: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    const DRIVE_REMOTE: u32 = 4;
    let Some(Component::Prefix(pre)) = p.components().next() else {
        return false;
    };
    let letter = match pre.kind() {
        Prefix::Disk(l) | Prefix::VerbatimDisk(l) => l,
        _ => return false,
    };
    let root: Vec<u16> = std::ffi::OsStr::new(&format!("{}:\\", letter as char))
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: `root` is a NUL-terminated wide string that outlives the call.
    unsafe { GetDriveTypeW(root.as_ptr()) == DRIVE_REMOTE }
}

#[cfg(not(windows))]
pub fn remote_drive(_: &Path) -> bool {
    false
}

/// What the preview shows for one tab.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct PreviewRow {
    pub id: usize,
    pub name: String,
    /// The folder's own name (a short label, never the whole path).
    pub folder: String,
    /// "ok" | "changed" | "missing" | "open" | "private" | "network" |
    /// "refused" | "encrypted"
    pub status: &'static str,
    /// Why refused, or other words for the row.
    pub note: Option<String>,
    /// Ticked to begin with.
    pub ticked: bool,
    /// Found through the path from the session's folder.
    pub rel_used: bool,
    pub layout_only: bool,
    pub window: u8,
    pub active: bool,
    pub title: Option<String>,
}

/// What the load preview shows.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Preview {
    pub name: String,
    pub saved: u64,
    pub layout_only: bool,
    pub rows: Vec<PreviewRow>,
    pub look: Option<Value>,
    /// Things said about the file as a whole (views dropped, ...).
    pub notes: Vec<String>,
}

/// A loaded tab, ready to open.
#[derive(Debug, Clone)]
struct Ready {
    tab: FileTab,
    /// The path to open (`path`, or `rel` resolved; replaced by Find it).
    open: Option<PathBuf>,
    kind: &'static str,
    rel_used: bool,
    changed: bool,
}

/// A session read and shown in the preview, not yet opened.
#[derive(Debug, Clone)]
struct Pending {
    file: PathBuf,
    tabs: Vec<Ready>,
}

/// What the page needs to put an opened tab back as it was.
#[derive(Debug, Clone, Serialize)]
pub struct TabPlace {
    pub view: Option<Value>,
    pub read: Option<ReadSettings>,
    pub hidden: Vec<(u64, u64)>,
    pub place: Place,
    pub title: Option<String>,
    pub window: u8,
    pub active: bool,
    /// The file changed since the session was saved: rows by number
    /// (hidden rows, heights, selection) are not put back.
    pub changed: bool,
    pub rel_used: bool,
    pub layout_only: bool,
}

/// The session file in use (Save session writes it again).
#[derive(Debug, Clone, Default)]
struct Current {
    file: Option<PathBuf>,
    update_on_quit: bool,
    layout_only: bool,
    /// The bytes last written (to write only on a change).
    last: Vec<u8>,
}

#[derive(Default)]
pub struct Sessions {
    pending: Mutex<Option<Pending>>,
    current: Mutex<Current>,
    /// A session file Windows handed the app (or Recent sessions picked),
    /// waiting for the page to say it may be read.
    offered: Mutex<Option<PathBuf>>,
}

/// The session in use, for the title bar and Save session.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct CurrentInfo {
    pub name: Option<String>,
    pub update_on_quit: bool,
    pub layout_only: bool,
}

fn file_name(p: &Path) -> String {
    p.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

/// A view kept as layout only: no filter, sort, rules or checks, and no
/// column titles or pinned fields (they are the file's own text).
pub fn layout_only_view(v: Value) -> Value {
    let mut v = crate::session::layout_only(v);
    if let Some(o) = v.as_object_mut() {
        o.insert("name".into(), Value::String(String::new()));
        o.remove("record_pins");
        if let Some(Value::Array(cols)) = o.get_mut("columns") {
            for c in cols {
                if let Some(c) = c.as_object_mut() {
                    c.insert("title".into(), Value::String(String::new()));
                }
            }
        }
    }
    v
}

/// A view from an untrusted session file: bounded, and the parts the engine
/// reads (filter, sort, rules, checks) must be what the engine accepts;
/// what is not is dropped. `None` when it is not a view at all.
fn checked_view(v: Value, note: &mut Vec<&'static str>) -> Option<Value> {
    let mut v = crate::session::fit_view(v)?;
    let o = v.as_object_mut()?;
    let n = |o: &serde_json::Map<String, Value>, k: &str| {
        o.get(k).and_then(Value::as_array).map_or(0, Vec::len)
    };
    if n(o, "columns") > 16_384
        || o.get("columns")
            .and_then(Value::as_array)
            .is_some_and(|cols| {
                cols.iter().any(|c| {
                    c.get("title")
                        .and_then(Value::as_str)
                        .is_some_and(|t| t.chars().count() > 1_000)
                })
            })
        || n(o, "highlights") > 1_000
        || n(o, "checks") > 1_000
        || n(o, "facets") > 200
        || n(o, "record_pins") > crate::extras::MAX_RECORD_PINS
    {
        note.push("view_dropped");
        return None;
    }
    let ok = |o: &serde_json::Map<String, Value>, k: &str, f: &dyn Fn(&Value) -> bool| {
        o.get(k).is_none_or(|x| x.is_null() || f(x))
    };
    let filter_ok = ok(o, "filter", &|x| {
        serde_json::from_value::<natendo_engine::filter::FilterSpec>(x.clone()).is_ok()
    });
    let sort_ok = ok(o, "sort", &|x| {
        serde_json::from_value::<natendo_engine::sort::SortSpec>(x.clone()).is_ok()
    });
    let hl_ok = ok(o, "highlights", &|x| {
        serde_json::from_value::<Vec<natendo_engine::highlight::Highlight>>(x.clone()).is_ok()
    });
    let checks_ok = ok(o, "checks", &|x| {
        serde_json::from_value::<Vec<natendo_engine::validate::Check>>(x.clone()).is_ok()
    });
    if !(filter_ok && sort_ok && hl_ok && checks_ok) {
        note.push("rules_dropped");
        if !filter_ok {
            o.insert("filter".into(), Value::Null);
        }
        if !sort_ok {
            o.insert("sort".into(), Value::Null);
        }
        if !hl_ok {
            o.insert("highlights".into(), Value::Array(vec![]));
        }
        if !checks_ok {
            o.insert("checks".into(), Value::Array(vec![]));
        }
    }
    Some(v)
}

/// A known encoding label (as the picker offers), or `None`.
fn known_encoding(label: &str) -> Option<String> {
    natendo_engine::encscan::picker_encodings()
        .into_iter()
        .find(|(l, _)| l.eq_ignore_ascii_case(label))
        .map(|(l, _)| l.to_string())
}

/// Parse and bound a session file's bytes (the size is checked by the
/// reader first). Returns the file and notes for the preview.
pub fn parse(bytes: &[u8]) -> CmdResult<(SessionFile, Vec<String>)> {
    if bytes.len() as u64 > MAX_FILE {
        return Err(CmdError::new(
            "too_large",
            "a session file can be at most 32 MB",
        ));
    }
    let mut f: SessionFile = serde_json::from_slice(bytes).map_err(|_| {
        CmdError::new(
            "bad_request",
            "this is not a session file Natendo Data Edit can read",
        )
    })?;
    if f.format != FORMAT {
        return Err(CmdError::new(
            "bad_request",
            "this is not a session file Natendo Data Edit can read",
        ));
    }
    if f.version > 1 {
        return Err(CmdError::new(
            "bad_request",
            "this session was saved by a newer version of Natendo Data Edit; update the app to open it",
        ));
    }
    let notes = bound(&mut f);
    Ok((f, notes))
}

/// Bound a parsed session file: caps, duplicates, and parts that cannot be
/// read are dropped (with words for the preview).
pub fn bound(f: &mut SessionFile) -> Vec<String> {
    let mut notes = Vec::new();
    let listed = f.tabs.len();
    if f.look.as_ref().is_some_and(|l| {
        !l.is_object() || serde_json::to_vec(l).map_or(true, |b| b.len() > MAX_LOOK_BYTES)
    }) {
        f.look = None;
    }
    let mut runs_left = MAX_HIDDEN_RUNS;
    let mut seen: Vec<String> = Vec::new();
    let mut views_dropped = 0;
    let mut rules_dropped = 0;
    let mut hidden_dropped = 0;
    let mut enc_dropped = 0;
    let mut tabs = Vec::with_capacity(f.tabs.len());
    for mut t in std::mem::take(&mut f.tabs) {
        // Duplicates: the first is kept.
        let key = t.path.to_lowercase();
        if seen.contains(&key) {
            continue;
        }
        if tabs.len() >= MAX_TABS {
            notes.push(format!(
                "The session lists {listed} tabs; only the first {MAX_TABS} are offered."
            ));
            break;
        }
        seen.push(key);
        if t.rel
            .as_ref()
            .is_some_and(|r| r.chars().count() > MAX_PATH_CHARS)
        {
            t.rel = None;
        }
        t.title = t
            .title
            .map(|s| cut(&s.replace(['\r', '\n', '\t'], " "), MAX_TITLE_CHARS))
            .filter(|s| !s.trim().is_empty());
        if t.window > 1 {
            t.window = 0;
        }
        t.place.blocks.truncate(MAX_BLOCKS);
        if let Some(r) = &mut t.read {
            if r.layout.as_ref().is_some_and(|l| l.dialect().is_err()) {
                r.layout = None;
            }
            if let Some(e) = r.encoding.take() {
                if e.chars().count() <= MAX_ENCODING_CHARS {
                    r.encoding = known_encoding(&e);
                }
                if r.encoding.is_none() {
                    enc_dropped += 1;
                }
            }
        }
        if t.layout_only || f.layout_only {
            t.layout_only = true;
            t.view = t.view.take().map(layout_only_view);
            t.hidden.clear();
        }
        if let Some(v) = t.view.take() {
            let mut why = Vec::new();
            t.view = checked_view(v, &mut why);
            if why.contains(&"view_dropped") || t.view.is_none() {
                views_dropped += 1;
            } else if why.contains(&"rules_dropped") {
                rules_dropped += 1;
            }
        }
        // Runs: well formed, in order, within the total.
        let good =
            t.hidden.windows(2).all(|w| w[0].1 <= w[1].0) && t.hidden.iter().all(|&(a, b)| a < b);
        if !good || t.hidden.len() > runs_left {
            if !t.hidden.is_empty() {
                hidden_dropped += 1;
            }
            t.hidden.clear();
        }
        runs_left -= t.hidden.len();
        tabs.push(t);
    }
    f.tabs = tabs;
    let say = |n: usize, one: &str, many: &str| {
        if n == 1 {
            one.to_string()
        } else {
            many.replace("{n}", &n.to_string())
        }
    };
    if views_dropped > 0 {
        notes.push(say(
            views_dropped,
            "One tab's view could not be read; that file opens with the plain view.",
            "{n} tabs' views could not be read; those files open with the plain view.",
        ));
    }
    if rules_dropped > 0 {
        notes.push(say(
            rules_dropped,
            "One tab's filter, sort or rules could not be read and are left out.",
            "{n} tabs' filters, sorts or rules could not be read and are left out.",
        ));
    }
    if hidden_dropped > 0 {
        notes.push(say(
            hidden_dropped,
            "One tab's rows hidden by hand could not be read; they open shown.",
            "{n} tabs' rows hidden by hand could not be read; they open shown.",
        ));
    }
    if enc_dropped > 0 {
        notes.push(say(
            enc_dropped,
            "One tab names an encoding this app does not know; it is read as found.",
            "{n} tabs name an encoding this app does not know; they are read as found.",
        ));
    }
    notes
}

/// Work out each tab's status for the preview. Network paths are never
/// looked at; everything else only through `look`.
fn prepare(
    file: &Path,
    f: &SessionFile,
    look: &dyn Look,
    is_open: &dyn Fn(&Path) -> bool,
) -> Vec<Ready> {
    let dir = file.parent().map(Path::to_path_buf);
    let file_network = matches!(classify(&file.to_string_lossy()), PathKind::Network(_))
        || look.is_remote_drive(file);
    f.tabs
        .iter()
        .map(|t| {
            let mut r = Ready {
                tab: t.clone(),
                open: None,
                kind: "refused",
                rel_used: false,
                changed: false,
            };
            let main = classify(&t.path);
            let main = match main {
                PathKind::Local(p) if look.is_remote_drive(&p) => PathKind::Network(p),
                k => k,
            };
            match main {
                PathKind::Refused(_) => return r,
                PathKind::Network(p) => {
                    r.open = Some(p);
                    r.kind = "network";
                    return r;
                }
                PathKind::Local(p) => {
                    if look.is_private(&p) {
                        r.kind = "private";
                        return r;
                    }
                    if let Some(s) = look.stamp(&p) {
                        r.changed = s != (t.size, t.modified);
                        r.kind = if is_open(&p) { "open" } else { "ok" };
                        r.open = Some(p);
                    } else {
                        // Missing where it was: try the path from the session's folder.
                        r.kind = "missing";
                        let alt = dir
                            .as_ref()
                            .zip(t.rel.as_deref())
                            .and_then(|(d, rel)| resolve_rel(d, rel))
                            .map(|s| classify(&s));
                        match alt {
                            Some(PathKind::Local(q))
                                if !file_network && !look.is_remote_drive(&q) =>
                            {
                                if look.is_private(&q) {
                                    r.kind = "private";
                                    return r;
                                }
                                if let Some(s) = look.stamp(&q) {
                                    // A copy elsewhere is no proof of the same content.
                                    let same_drive = q.components().next() == p.components().next();
                                    r.changed = !same_drive || s != (t.size, t.modified);
                                    r.rel_used = true;
                                    r.kind = if is_open(&q) { "open" } else { "ok" };
                                    r.open = Some(q);
                                } else {
                                    r.open = Some(p);
                                }
                            }
                            Some(PathKind::Local(q)) | Some(PathKind::Network(q)) => {
                                // Beside a session on the network: not looked at.
                                let _ = q;
                                r.open = Some(p);
                            }
                            _ => r.open = Some(p),
                        }
                    }
                }
            }
            if r.kind != "missing"
                && r.open
                    .as_ref()
                    .is_some_and(|p| crate::extras::extension_of(p) == "ndenc")
                && r.kind == "ok"
            {
                r.kind = "encrypted";
            }
            if r.changed && r.kind == "ok" {
                r.kind = "changed";
            }
            r
        })
        .collect()
}

fn preview_of(file: &Path, f: &SessionFile, notes: Vec<String>, tabs: &[Ready]) -> Preview {
    let paths: Vec<PathBuf> = tabs
        .iter()
        .map(|r| r.open.clone().unwrap_or_else(|| PathBuf::from(&r.tab.path)))
        .collect();
    let folders = crate::extras::folder_labels(&paths);
    let rows = tabs
        .iter()
        .zip(paths.iter().zip(folders))
        .enumerate()
        .map(|(id, (r, (p, folder)))| {
            let private = r.kind == "private";
            PreviewRow {
                id,
                // A private file is never named.
                name: if private {
                    "A private file".into()
                } else {
                    file_name(p)
                },
                folder: if private { String::new() } else { folder },
                status: r.kind,
                note: match r.kind {
                    "refused" => Some(match classify(&r.tab.path) {
                        PathKind::Refused(why) => format!("Not opened: {why}."),
                        _ => "Not opened.".into(),
                    }),
                    "network" => Some("Network file, not checked. Tick it to open it.".into()),
                    "private" => Some("In private file mode: left out.".into()),
                    "missing" => Some("Not found. Use Find it… to pick where it is now.".into()),
                    "changed" if r.rel_used => Some(
                        "Found beside the session file (moved or copied): opened as changed since."
                            .into(),
                    ),
                    "changed" => Some("Changed since the session was saved.".into()),
                    "open" => Some("Open already.".into()),
                    "encrypted" => Some("Encrypted: asks for its password.".into()),
                    _ => None,
                },
                ticked: matches!(r.kind, "ok" | "changed" | "open" | "encrypted"),
                rel_used: r.rel_used,
                layout_only: r.tab.layout_only,
                window: r.tab.window,
                active: r.tab.active,
                title: r.tab.title.clone(),
            }
        })
        .collect();
    Preview {
        name: file_name(file),
        saved: f.saved,
        layout_only: f.layout_only,
        rows,
        look: f.look.clone(),
        notes,
    }
}

impl Sessions {
    /// A session file to show the preview of, once the page says so.
    pub fn offer(&self, file: PathBuf) {
        *self.offered.lock().unwrap_or_else(|p| p.into_inner()) = Some(file);
    }

    pub fn offered(&self) -> Option<PathBuf> {
        self.offered
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    pub fn take_offered(&self) -> Option<PathBuf> {
        self.offered
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
    }

    /// Read a session file and keep it for the preview (nothing opens yet,
    /// nothing is written). The caller has the user's go-ahead to read it.
    pub fn read(
        &self,
        file: &Path,
        look: &dyn Look,
        is_open: &dyn Fn(&Path) -> bool,
    ) -> CmdResult<Preview> {
        let bytes = crate::extras::read_capped(file, MAX_FILE, "a session file")?;
        self.read_bytes(file, &bytes, look, is_open)
    }

    pub fn read_bytes(
        &self,
        file: &Path,
        bytes: &[u8],
        look: &dyn Look,
        is_open: &dyn Fn(&Path) -> bool,
    ) -> CmdResult<Preview> {
        let (f, notes) = parse(bytes)?;
        let tabs = prepare(file, &f, look, is_open);
        let preview = preview_of(file, &f, notes, &tabs);
        *self.pending.lock().unwrap_or_else(|p| p.into_inner()) = Some(Pending {
            file: file.to_path_buf(),
            tabs,
        });
        Ok(preview)
    }

    /// The preview was closed without opening: no trace is left.
    pub fn cancel(&self) {
        *self.pending.lock().unwrap_or_else(|p| p.into_inner()) = None;
    }

    /// The path to open for row `id` (the user ticked it and pressed Open),
    /// and what puts the tab back. Refused and private rows never open.
    pub fn take_tab(&self, id: usize, look: &dyn Look) -> CmdResult<(PathBuf, TabPlace)> {
        let pending = self.pending.lock().unwrap_or_else(|p| p.into_inner());
        let r = pending
            .as_ref()
            .and_then(|p| p.tabs.get(id))
            .ok_or_else(|| CmdError::new("invalid", "that session is no longer loading"))?;
        let path = match (&r.open, r.kind) {
            (_, "refused") => {
                return Err(CmdError::new("invalid", "that path is not opened"));
            }
            (_, "private") => {
                return Err(CmdError::new(
                    "invalid",
                    "that file is in private file mode, so it is not opened",
                ));
            }
            (Some(p), _) => p.clone(),
            (None, _) => return Err(CmdError::new("invalid", "that file was not found")),
        };
        // Private now (made private since the preview, or a network file the
        // user just allowed: looked at only now).
        if look.is_private(&path) {
            return Err(CmdError::new(
                "invalid",
                "that file is in private file mode, so it is not opened",
            ));
        }
        let changed = r.changed
            || r.kind == "network"
                && look
                    .stamp(&path)
                    .is_none_or(|s| s != (r.tab.size, r.tab.modified));
        let t = &r.tab;
        Ok((
            path,
            TabPlace {
                view: t.view.clone(),
                read: t.read.clone(),
                hidden: if changed {
                    Vec::new()
                } else {
                    t.hidden.clone()
                },
                place: t.place.clone(),
                title: t.title.clone(),
                window: t.window,
                active: t.active,
                changed,
                rel_used: r.rel_used,
                layout_only: t.layout_only,
            },
        ))
    }

    /// Point a missing row at the file the user picked (native dialog).
    pub fn relocate(
        &self,
        id: usize,
        picked: &Path,
        look: &dyn Look,
        is_open: &dyn Fn(&Path) -> bool,
    ) -> CmdResult<PreviewRow> {
        let mut pending = self.pending.lock().unwrap_or_else(|p| p.into_inner());
        let p = pending
            .as_mut()
            .ok_or_else(|| CmdError::new("invalid", "that session is no longer loading"))?;
        let r = p
            .tabs
            .get_mut(id)
            .ok_or_else(|| CmdError::new("invalid", "that session is no longer loading"))?;
        if look.is_private(picked) {
            return Err(CmdError::new(
                "invalid",
                "that file is in private file mode",
            ));
        }
        let s = look
            .stamp(picked)
            .ok_or_else(|| CmdError::new("invalid", "that is not a file"))?;
        r.open = Some(picked.to_path_buf());
        r.rel_used = false;
        // Another file than the one saved: rows by number are not trusted.
        r.changed = s != (r.tab.size, r.tab.modified) || true;
        r.kind = if is_open(picked) { "open" } else { "changed" };
        let file = p.file.clone();
        let f = SessionFile {
            format: FORMAT.into(),
            version: 1,
            saved: 0,
            layout_only: false,
            look: None,
            tabs: vec![],
        };
        let one = preview_of(&file, &f, vec![], std::slice::from_ref(r));
        let mut row = one
            .rows
            .into_iter()
            .next()
            .ok_or_else(|| CmdError::new("error", "no row"))?;
        row.id = id;
        row.note = Some("Picked by you: opened as changed since.".into());
        Ok(row)
    }

    /// The session file being loaded (for Open: it becomes the one in use).
    /// Returns the session file and its tabs' paths (for Recent sessions).
    pub fn finish(&self, opened_any: bool) -> Option<(PathBuf, Vec<PathBuf>)> {
        let p = self
            .pending
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()?;
        if opened_any {
            let tabs = p.tabs.iter().filter_map(|r| r.open.clone()).collect();
            let mut c = self.current.lock().unwrap_or_else(|p| p.into_inner());
            if c.file.as_ref() != Some(&p.file) {
                *c = Current {
                    file: Some(p.file.clone()),
                    ..Default::default()
                };
            }
            Some((p.file, tabs))
        } else {
            None
        }
    }

    pub fn current(&self) -> CurrentInfo {
        let c = self.current.lock().unwrap_or_else(|p| p.into_inner());
        CurrentInfo {
            name: c.file.as_deref().map(file_name),
            update_on_quit: c.update_on_quit,
            layout_only: c.layout_only,
        }
    }

    pub fn current_file(&self) -> Option<PathBuf> {
        self.current
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .file
            .clone()
    }

    /// Build the session file's bytes from the tabs (no disk writes).
    /// `facts` gives what the app knows of each document; `private` checks
    /// a path against private file mode now.
    pub fn build(
        tabs: Vec<SaveTab>,
        look_opts: Option<Value>,
        layout_only_all: bool,
        session_file: &Path,
        facts: &dyn Fn(u32) -> Option<SessionFacts>,
        private: &dyn Fn(&Path) -> bool,
        name_of: &dyn Fn(u32) -> String,
    ) -> (SessionFile, Vec<SaveNote>) {
        let dir = session_file.parent().map(Path::to_path_buf);
        let mut notes = Vec::new();
        let mut out = Vec::new();
        let mut runs_left = MAX_HIDDEN_RUNS;
        let mut seen = Vec::new();
        for t in tabs.into_iter().take(1_000) {
            if seen.contains(&t.doc) {
                continue;
            }
            seen.push(t.doc);
            let name = name_of(t.doc);
            let Some(f) = facts(t.doc) else { continue };
            let Some(path) = f.path.clone() else {
                notes.push(SaveNote {
                    name,
                    why: "no_file",
                });
                continue;
            };
            if f.private || private(&path) {
                // Never named: the summary says how many.
                notes.push(SaveNote {
                    name: String::new(),
                    why: "private",
                });
                continue;
            }
            if out.len() >= MAX_TABS {
                notes.push(SaveNote {
                    name,
                    why: "too_many",
                });
                continue;
            }
            let Some((size, modified)) = stamp_of(&path) else {
                notes.push(SaveNote {
                    name,
                    why: "no_file",
                });
                continue;
            };
            let layout_only = f.encrypted || layout_only_all;
            if f.encrypted && !layout_only_all {
                notes.push(SaveNote {
                    name: name.clone(),
                    why: "layout_only",
                });
            }
            if f.modified {
                notes.push(SaveNote {
                    name: name.clone(),
                    why: "unsaved",
                });
            }
            let mut view = t.view.and_then(crate::session::fit_view);
            let mut hidden = Vec::new();
            if layout_only {
                view = view.map(layout_only_view);
            } else if let Some(h) = f.hidden.clone() {
                if h.len() <= runs_left {
                    runs_left -= h.len();
                    hidden = h;
                } else {
                    notes.push(SaveNote {
                        name: name.clone(),
                        why: "hidden_dropped",
                    });
                }
            } else if !f.modified {
                notes.push(SaveNote {
                    name: name.clone(),
                    why: "hidden_dropped",
                });
            }
            let mut place = t.place;
            place.blocks.truncate(MAX_BLOCKS);
            let read = t.read.map(|mut r| {
                if r.layout.as_ref().is_some_and(|l| l.dialect().is_err()) {
                    r.layout = None;
                }
                r.encoding = r.encoding.and_then(|e| known_encoding(&e));
                r
            });
            out.push(FileTab {
                rel: dir.as_ref().and_then(|d| relative_to(d, &path)),
                path: path.to_string_lossy().into_owned(),
                size,
                modified,
                title: t
                    .title
                    .map(|s| cut(&s, MAX_TITLE_CHARS))
                    .filter(|s| !layout_only && !s.trim().is_empty()),
                layout_only,
                view,
                read,
                hidden,
                place,
                window: t.window.min(1),
                active: t.active,
            });
        }
        let look = look_opts.filter(|l| {
            l.is_object() && serde_json::to_vec(l).is_ok_and(|b| b.len() <= MAX_LOOK_BYTES)
        });
        let saved = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        (
            SessionFile {
                format: FORMAT.into(),
                version: 1,
                saved,
                layout_only: layout_only_all,
                look,
                tabs: out,
            },
            notes,
        )
    }

    /// Write `f` to `file` (atomic). With `only_if_changed`, nothing is
    /// written when the tabs and look are as last written.
    pub fn write(
        &self,
        file: &Path,
        f: &SessionFile,
        update_on_quit: bool,
        only_if_changed: bool,
    ) -> CmdResult<bool> {
        // The time saved is left out of the comparison.
        let key = {
            let mut g = f.clone();
            g.saved = 0;
            serde_json::to_vec(&g).map_err(|e| CmdError::new("error", e.to_string()))?
        };
        let mut c = self.current.lock().unwrap_or_else(|p| p.into_inner());
        if only_if_changed && c.file.as_deref() == Some(file) && c.last == key {
            return Ok(false);
        }
        let bytes =
            serde_json::to_vec_pretty(f).map_err(|e| CmdError::new("error", e.to_string()))?;
        crate::extras::write_atomic(file, &bytes)?;
        *c = Current {
            file: Some(file.to_path_buf()),
            update_on_quit,
            layout_only: f.layout_only,
            last: key,
        };
        Ok(true)
    }

    /// Stop writing the session at quit (a closed session, or the tick off).
    pub fn set_update_on_quit(&self, on: bool) {
        self.current
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .update_on_quit = on;
    }

    pub fn update_on_quit(&self) -> Option<(PathBuf, bool)> {
        let c = self.current.lock().unwrap_or_else(|p| p.into_inner());
        c.file
            .clone()
            .filter(|_| c.update_on_quit)
            .map(|f| (f, c.layout_only))
    }

    /// Forget the session in use (File › Sessions › Close session).
    pub fn forget_current(&self) {
        *self.current.lock().unwrap_or_else(|p| p.into_inner()) = Current::default();
    }
}

/// Words for the save summary.
pub fn summary_text(s: &SaveSummary) -> String {
    let mut parts = vec![format!(
        "Saved the session “{}” ({} {}).",
        s.name,
        s.kept,
        if s.kept == 1 { "tab" } else { "tabs" }
    )];
    let list = |why: &str| -> Vec<String> {
        s.notes
            .iter()
            .filter(|n| n.why == why)
            .map(|n| n.name.clone())
            .collect()
    };
    let private = list("private").len();
    if private > 0 {
        parts.push(format!(
            "Left out: {private} private {}.",
            if private == 1 { "tab" } else { "tabs" }
        ));
    }
    let no_file = list("no_file");
    if !no_file.is_empty() {
        parts.push(format!("Left out (no file yet): {}.", no_file.join(", ")));
    }
    let enc = list("layout_only");
    if !enc.is_empty() {
        parts.push(format!("Encrypted: layout only: {}.", enc.join(", ")));
    }
    let unsaved = list("unsaved");
    if !unsaved.is_empty() {
        parts.push(format!(
            "Not saved, so {} as last saved: {}.",
            if unsaved.len() == 1 {
                "it reopens"
            } else {
                "they reopen"
            },
            unsaved.join(", ")
        ));
    }
    let many = list("too_many");
    if !many.is_empty() {
        parts.push(format!("Over {MAX_TABS} tabs, left out: {}.", many.len()));
    }
    let hd = list("hidden_dropped");
    if !hd.is_empty() {
        parts.push(format!(
            "Too many rows hidden by hand to keep: {}.",
            hd.join(", ")
        ));
    }
    parts.join(" ")
}

#[cfg(test)]
#[path = "sessfile_tests.rs"]
mod tests;
