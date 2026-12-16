//! Pick up where you left off: the files open when the app last closed,
//! each with its view (filter, sort, hidden columns, widths) and active cell.
//! Only file paths and view settings are kept, never cell values. Files in
//! private file mode, encrypted files and tabs without a file are left out.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::docs::{CmdError, CmdResult};

/// Most tabs remembered.
pub const MAX_SESSION_TABS: usize = 50;
/// Largest view kept for one tab (bytes of JSON); a bigger one is dropped
/// and the file reopens with the plain view.
/// One tab's saved look: widths, freeze, hidden columns and up to 100,000 row
/// heights (about 1.2 MB of JSON) fit; past this, the heights alone are dropped.
pub const MAX_VIEW_BYTES: usize = 2 << 20;
/// What a tab's look may take without its row heights.
pub const MAX_VIEW_BYTES_NO_HEIGHTS: usize = 512 << 10;
/// Largest session file read back.
const MAX_SESSION_FILE: u64 = 32 << 20;

/// One remembered tab, as stored.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    path: String,
    /// The file's size and last change (seconds since 1970) when it was
    /// remembered: a file changed since reopens with the plain view.
    size: u64,
    modified: u64,
    #[serde(default)]
    view: Option<serde_json::Value>,
    #[serde(default)]
    row: u64,
    #[serde(default)]
    col: u32,
    #[serde(default)]
    active: bool,
}

/// One tab to remember, from the window.
#[derive(Debug, Clone, Deserialize)]
pub struct SessionTab {
    pub doc: u32,
    /// The tab's view as the window keeps it (opaque here).
    #[serde(default)]
    pub view: Option<serde_json::Value>,
    #[serde(default)]
    pub row: u64,
    #[serde(default)]
    pub col: u32,
    #[serde(default)]
    pub active: bool,
}

/// A remembered tab as the window sees it (no path).
#[derive(Debug, Clone, Serialize)]
pub struct SessionItem {
    pub index: usize,
    pub name: String,
    /// The folder's own name.
    pub folder: String,
    /// The file changed since (reopens with the plain view).
    pub changed: bool,
    /// The file is gone.
    pub missing: bool,
    /// The file is open already (or being opened, say from Windows at
    /// start): nothing to offer back.
    pub open: bool,
    pub active: bool,
}

/// What the window needs to put a reopened tab back as it was.
#[derive(Debug, Clone, Serialize)]
pub struct SessionPlace {
    /// `None` when the file changed since.
    pub view: Option<serde_json::Value>,
    pub row: u64,
    pub col: u32,
    pub changed: bool,
}

#[derive(Default)]
pub struct Session {
    file: Mutex<Option<PathBuf>>,
    entries: Mutex<Vec<Entry>>,
    /// Last time's tabs, kept on when this run was started to open a file and nothing was asked: each save
    /// adds the ones not open (after the open tabs, none active), so a later plain start still offers them.
    carried: Mutex<Vec<Entry>>,
}

fn stamp(path: &Path) -> Option<(u64, u64)> {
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

impl Session {
    /// Read the remembered tabs from `dir` (missing or damaged: none).
    pub fn load(&self, dir: &Path) {
        let file = dir.join("session.json");
        let small = std::fs::metadata(&file).is_ok_and(|m| m.len() <= MAX_SESSION_FILE);
        let entries: Vec<Entry> = if small {
            std::fs::read(&file)
                .ok()
                .and_then(|b| serde_json::from_slice::<Vec<Entry>>(&b).ok())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let entries = entries
            .into_iter()
            .filter(|e| Path::new(&e.path).is_absolute())
            .take(MAX_SESSION_TABS)
            .collect();
        *self.entries.lock().unwrap_or_else(|p| p.into_inner()) = entries;
        *self.file.lock().unwrap_or_else(|p| p.into_inner()) = Some(file);
    }

    /// Remember these tabs (`path_of` gives a tab's file, or `None` to
    /// leave it out). Returns how many were kept.
    pub fn save(
        &self,
        tabs: Vec<SessionTab>,
        path_of: impl Fn(u32) -> Option<PathBuf>,
    ) -> CmdResult<usize> {
        if tabs.len() > 1_000 {
            return Err(CmdError::new("bad_request", "too many tabs"));
        }
        let mut entries = Vec::new();
        for t in tabs {
            if entries.len() >= MAX_SESSION_TABS {
                break;
            }
            let Some(path) = path_of(t.doc) else { continue };
            let Some((size, modified)) = stamp(&path) else {
                continue;
            };
            let view = t.view.map(layout_only).and_then(fit_view);
            entries.push(Entry {
                path: path.to_string_lossy().into_owned(),
                size,
                modified,
                view,
                row: t.row,
                col: t.col,
                active: t.active,
            });
        }
        let n = entries.len();
        // Last time's tabs not open now, when kept on (`keep_last`).
        for e in self
            .carried
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .iter()
        {
            if entries.len() >= MAX_SESSION_TABS {
                break;
            }
            if !entries.iter().any(|x| x.path == e.path) {
                entries.push(Entry {
                    active: false,
                    ..e.clone()
                });
            }
        }
        let file = self.file.lock().unwrap_or_else(|p| p.into_inner()).clone();
        if let Some(file) = file {
            if let Ok(bytes) = serde_json::to_vec(&entries) {
                if let Some(dir) = file.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let tmp = file.with_extension("json.saving");
                if std::fs::write(&tmp, bytes).is_ok() {
                    let _ = std::fs::rename(&tmp, &file);
                }
            }
        }
        *self.entries.lock().unwrap_or_else(|p| p.into_inner()) = entries;
        Ok(n)
    }

    /// The remembered tabs, by name (files now private are left out).
    pub fn items(
        &self,
        is_private: impl Fn(&Path) -> bool,
        is_open: impl FnOnce(&[PathBuf]) -> Vec<bool>,
    ) -> Vec<SessionItem> {
        let entries = self
            .entries
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let paths: Vec<PathBuf> = entries.iter().map(|e| PathBuf::from(&e.path)).collect();
        let folders = crate::extras::folder_labels(&paths);
        let kept: Vec<_> = entries
            .iter()
            .zip(paths.iter())
            .zip(folders)
            .enumerate()
            .filter(|(_, ((_, p), _))| !is_private(p))
            .collect();
        // Open already (or being opened): one pass over the open tabs.
        let shown: Vec<PathBuf> = kept.iter().map(|(_, ((_, p), _))| (*p).clone()).collect();
        let open = is_open(&shown);
        kept.into_iter()
            .zip(open)
            .map(|((index, ((e, p), folder)), open)| {
                let now = stamp(p);
                SessionItem {
                    index,
                    name: p
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    folder,
                    changed: now.is_some_and(|s| s != (e.size, e.modified)),
                    missing: now.is_none(),
                    open,
                    active: e.active,
                }
            })
            .collect()
    }

    /// The file and place of remembered tab `index`.
    pub fn place(&self, index: usize) -> CmdResult<(PathBuf, SessionPlace)> {
        let entries = self.entries.lock().unwrap_or_else(|p| p.into_inner());
        let e = entries
            .get(index)
            .ok_or_else(|| CmdError::new("invalid", "that file is no longer in the list"))?;
        let path = PathBuf::from(&e.path);
        let changed = stamp(&path).is_some_and(|s| s != (e.size, e.modified));
        Ok((
            path,
            SessionPlace {
                view: if changed { None } else { e.view.clone() },
                row: e.row,
                col: e.col,
                changed,
            },
        ))
    }

    /// Keep last time's tabs on the list (this run was started to open a file, so they were not offered): later
    /// saves add the ones not open.
    pub fn keep_last(&self) {
        let last = self
            .entries
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        *self.carried.lock().unwrap_or_else(|p| p.into_inner()) = last;
    }

    /// Forget every remembered tab.
    pub fn clear(&self) {
        self.carried
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
        let _ = self.save(Vec::new(), |_| None);
    }
}

/// A view with only its layout: filters, highlight rules and data checks
/// can hold values from the file (a picked name, "contains Smith"), and
/// nothing from the cells is ever written here; sorting is not replayed.
/// A tab's look as it is kept: whole if it fits, otherwise without its row
/// heights (the widths, freeze and the rest still come back), otherwise nothing.
pub(crate) fn fit_view(mut v: serde_json::Value) -> Option<serde_json::Value> {
    let size = |v: &serde_json::Value| serde_json::to_vec(v).map(|b| b.len()).unwrap_or(usize::MAX);
    if size(&v) <= MAX_VIEW_BYTES {
        return Some(v);
    }
    if let Some(o) = v.as_object_mut() {
        o.remove("row_heights");
    }
    (size(&v) <= MAX_VIEW_BYTES_NO_HEIGHTS).then_some(v)
}

pub(crate) fn layout_only(mut v: serde_json::Value) -> serde_json::Value {
    if let Some(o) = v.as_object_mut() {
        o.insert("filter".into(), serde_json::Value::Null);
        o.insert("sort".into(), serde_json::Value::Null);
        o.insert("highlights".into(), serde_json::json!([]));
        o.insert("checks".into(), serde_json::json!([]));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_with_100k_row_heights_keeps_its_whole_look() {
        let heights: Vec<(u64, u32)> = (0..100_000u64)
            .map(|i| (i * 3, 30 + (i % 50) as u32))
            .collect();
        let view =
            serde_json::json!({"widths": [120, 80], "freeze_rows": 1, "row_heights": heights});
        let kept = fit_view(layout_only(view)).expect("kept");
        assert_eq!(kept["row_heights"].as_array().map(Vec::len), Some(100_000));
        assert_eq!(kept["widths"], serde_json::json!([120, 80]));
        // Far more than the heights can hold: they alone go; the look stays.
        let huge: Vec<(u64, u32)> = (0..300_000u64).map(|i| (i * 7, 30)).collect();
        let big = serde_json::json!({"widths": [120, 80], "row_heights": huge});
        let kept = fit_view(layout_only(big)).expect("look kept without heights");
        assert!(kept.get("row_heights").is_none());
        assert_eq!(kept["widths"], serde_json::json!([120, 80]));
    }

    #[test]
    fn never_keeps_values_from_the_file() {
        let dir = crate::testdir::path("nde-session-v");
        let _ = std::fs::create_dir_all(&dir);
        let a = dir.join("a.csv");
        std::fs::write(
            &a, "x,y
1,2
",
        )
        .unwrap();
        let s = Session::default();
        s.load(&dir);
        let view = serde_json::json!({
            "name": "v",
            "filter": {"columns": [{"col": 0, "rule": {"Values": {"values": ["Red Bank"]}}}]},
            "highlights": [{"text": "Smith"}],
            "checks": [{"col": 1, "kind": {"type": "list", "values": ["Lee"]}}],
            "columns": [{"width": 90}],
        });
        let tabs = vec![SessionTab {
            doc: 1,
            view: Some(view),
            row: 0,
            col: 0,
            active: true,
        }];
        s.save(tabs, |_| Some(a.clone())).unwrap();
        let disk = std::fs::read_to_string(dir.join("session.json")).unwrap();
        for v in ["Red Bank", "Smith", "Lee"] {
            assert!(!disk.contains(v), "{v} was written to the session file");
        }
        assert!(disk.contains("\"width\":90"));
    }

    #[test]
    fn remembers_paths_and_views_only() {
        let dir = crate::testdir::path("nde-session");
        let _ = std::fs::create_dir_all(&dir);
        let a = dir.join("a.csv");
        std::fs::write(&a, "x,y\n1,2\n").unwrap();
        let s = Session::default();
        s.load(&dir);
        let tabs = vec![
            SessionTab {
                doc: 1,
                view: Some(serde_json::json!({"name": "v"})),
                row: 5,
                col: 2,
                active: true,
            },
            // No file: left out.
            SessionTab {
                doc: 2,
                view: None,
                row: 0,
                col: 0,
                active: false,
            },
        ];
        let kept = s.save(tabs, |d| (d == 1).then(|| a.clone())).unwrap();
        assert_eq!(kept, 1);
        // Read back by a new run.
        let s2 = Session::default();
        s2.load(&dir);
        let items = s2.items(|_| false, |ps| vec![false; ps.len()]);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "a.csv");
        assert!(!items[0].changed && !items[0].missing && !items[0].open && items[0].active);
        // A file open already is marked, so the window doesn't offer it.
        assert!(s2.items(|_| false, |ps| ps.iter().map(|p| *p == a).collect())[0].open);
        let (p, place) = s2.place(0).unwrap();
        assert_eq!(p, a);
        assert_eq!((place.row, place.col), (5, 2));
        assert!(place.view.is_some());
        // Private files are not listed.
        assert!(s2.items(|_| true, |ps| vec![false; ps.len()]).is_empty());
        // A changed file reopens with the plain view.
        std::fs::write(&a, "x,y\n1,2\n3,4\n").unwrap();
        let (_, place) = s2.place(0).unwrap();
        assert!(place.changed && place.view.is_none());
        // Nothing of the cells is stored.
        let text = std::fs::read_to_string(dir.join("session.json")).unwrap();
        assert!(!text.contains("1,2"));
        s2.clear();
        assert!(s2.items(|_| false, |ps| vec![false; ps.len()]).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_start_to_open_a_file_keeps_last_times_files_for_the_next_plain_start() {
        // Review F1: last time a.csv and b.csv; this run started for c.csv and asked nothing.
        let dir = crate::testdir::path("nde-session-keep");
        let _ = std::fs::create_dir_all(&dir);
        let f = |n: &str| {
            let p = dir.join(n);
            std::fs::write(&p, "x\n1\n").unwrap();
            p
        };
        let (a, b, c) = (f("a.csv"), f("b.csv"), f("c.csv"));
        let tab = |doc, active| SessionTab {
            doc,
            view: None,
            row: 0,
            col: 0,
            active,
        };
        let s = Session::default();
        s.load(&dir);
        let path = |d: u32| match d {
            1 => Some(a.clone()),
            2 => Some(b.clone()),
            3 => Some(c.clone()),
            _ => None,
        };
        s.save(vec![tab(1, true), tab(2, false)], path).unwrap();
        let s2 = Session::default();
        s2.load(&dir);
        s2.keep_last();
        // The run's own saves: c.csv open (and a.csv opened too, later).
        s2.save(vec![tab(3, true)], path).unwrap();
        s2.save(vec![tab(3, false), tab(1, true)], path).unwrap();
        let s3 = Session::default();
        s3.load(&dir);
        let names: Vec<(String, bool)> = s3
            .items(|_| false, |ps| vec![false; ps.len()])
            .into_iter()
            .map(|i| (i.name, i.active))
            .collect();
        assert_eq!(
            names,
            [
                ("c.csv".to_string(), false),
                ("a.csv".to_string(), true),
                ("b.csv".to_string(), false)
            ],
            "the open tabs first, then last time's others, not active, none twice"
        );
        // Without keep_last a save is the open tabs only, as before.
        s3.save(vec![tab(3, true)], path).unwrap();
        assert_eq!(s3.items(|_| false, |ps| vec![false; ps.len()]).len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
