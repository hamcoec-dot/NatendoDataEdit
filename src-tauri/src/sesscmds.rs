//! The window's commands for saved sessions (see sessfile.rs). The page
//! never names a file: session files come from native dialogs or from what
//! Windows handed the app, and tabs open by their row id.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;
use tauri::{State, WebviewWindow};

use crate::docs::{CmdError, CmdResult, DocInfo, Docs};
use crate::extras::Recent;
use crate::sessfile::{self, Look, Preview, PreviewRow, SaveSummary, SaveTab, Sessions, TabPlace};
use crate::sessrecent::{RecentSessions, SessionList, SessionQuery, TabName};
use crate::{blocking, open_any, windows, DocsState, ImportsState, Opened, RecentState};

pub type SessionsState<'a> = State<'a, Arc<Sessions>>;
pub type RecentSessionsState<'a> = State<'a, Arc<RecentSessions>>;

/// The disk as loading looks at it.
pub struct Disk<'a> {
    pub recent: &'a Recent,
}

impl Look for Disk<'_> {
    fn stamp(&self, p: &Path) -> Option<(u64, u64)> {
        sessfile::stamp_of(p)
    }
    fn is_private(&self, p: &Path) -> bool {
        self.recent.is_private(p)
    }
    fn is_remote_drive(&self, p: &Path) -> bool {
        sessfile::remote_drive(p)
    }
}

fn is_open_fn(docs: &Docs) -> impl Fn(&Path) -> bool + '_ {
    move |p| docs.find_open(p).is_some()
}

/// Tabs from the page, plus the ones the second window holds (as it last
/// told the app).
fn with_second(mut tabs: Vec<SaveTab>, w: &windows::Windows) -> Vec<SaveTab> {
    for h in w.owned_by_second() {
        if tabs.iter().any(|t| t.doc == h.doc) {
            continue;
        }
        let mut t: SaveTab = h
            .saved
            .clone()
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or(SaveTab {
                doc: h.doc,
                view: h.view.clone(),
                read: None,
                place: sessfile::Place {
                    row: h.row,
                    col: h.col,
                    ..Default::default()
                },
                title: None,
                window: 1,
                active: false,
            });
        t.doc = h.doc;
        t.window = 1;
        tabs.push(t);
    }
    tabs
}

#[allow(clippy::too_many_arguments)]
fn build_and_write(
    docs: &Docs,
    recent: &Recent,
    rs: &RecentSessions,
    sessions: &Sessions,
    file: &Path,
    tabs: Vec<SaveTab>,
    look: Option<Value>,
    layout_only: bool,
    update_on_quit: bool,
    only_if_changed: bool,
) -> CmdResult<SaveSummary> {
    let (f, notes) = Sessions::build(
        tabs,
        look,
        layout_only,
        file,
        &|doc| docs.session_facts(doc, sessfile::MAX_HIDDEN_RUNS).ok(),
        &|p| recent.is_private(p),
        &|doc| docs.info(doc).map(|i| i.name).unwrap_or_default(),
    );
    let kept = f.tabs.len();
    let wrote = sessions.write(file, &f, update_on_quit, only_if_changed)?;
    let mut summary = SaveSummary {
        name: file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        kept,
        notes,
        unchanged: !wrote,
        text: String::new(),
    };
    summary.text = sessfile::summary_text(&summary);
    if wrote && !recent.is_private(file) {
        rs.note_saved(file, &f);
    }
    Ok(summary)
}

/// Save the open tabs as a session. `as_new` (or no session in use) asks
/// where with the native dialog; `None` when the dialog was cancelled.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn named_session_save(
    window: WebviewWindow,
    docs: DocsState<'_>,
    recent: RecentState<'_>,
    sessions: SessionsState<'_>,
    rs: RecentSessionsState<'_>,
    wins: State<'_, windows::Windows>,
    tabs: Vec<SaveTab>,
    look: Option<Value>,
    layout_only: bool,
    as_new: bool,
    update_on_quit: bool,
) -> CmdResult<Option<SaveSummary>> {
    let tabs = with_second(tabs, &wins);
    let (docs, recent, sessions, rs) = (
        docs.inner().clone(),
        recent.inner().clone(),
        sessions.inner().clone(),
        rs.inner().clone(),
    );
    blocking(move || {
        let file = match sessions.current_file().filter(|_| !as_new) {
            Some(f) => f,
            None => {
                let start = dirs_documents().map(|d| d.join("Natendo Sessions"));
                if let Some(s) = &start {
                    let _ = std::fs::create_dir_all(s);
                }
                let mut dlg = rfd::FileDialog::new()
                    .set_title("Save session")
                    .set_file_name(format!("Session.{}", sessfile::SESSION_EXT))
                    .add_filter("Natendo session", &[sessfile::SESSION_EXT])
                    .set_parent(&window);
                if let Some(s) = start {
                    dlg = dlg.set_directory(s);
                }
                let Some(mut f) = dlg.save_file() else {
                    return Ok(None);
                };
                if crate::extras::extension_of(&f) != sessfile::SESSION_EXT {
                    let mut name = f.file_name().unwrap_or_default().to_os_string();
                    name.push(format!(".{}", sessfile::SESSION_EXT));
                    f.set_file_name(name);
                }
                f
            }
        };
        docs.check_writable(&file)?;
        build_and_write(
            &docs,
            &recent,
            &rs,
            &sessions,
            &file,
            tabs,
            look,
            layout_only,
            update_on_quit,
            false,
        )
        .map(Some)
    })
    .await
}

/// At quit: write the session in use again when "update on quit" is on and
/// something changed. `None` when there is nothing to do.
#[tauri::command]
pub async fn named_session_quit(
    docs: DocsState<'_>,
    recent: RecentState<'_>,
    sessions: SessionsState<'_>,
    rs: RecentSessionsState<'_>,
    wins: State<'_, windows::Windows>,
    tabs: Vec<SaveTab>,
    look: Option<Value>,
) -> CmdResult<Option<SaveSummary>> {
    let tabs = with_second(tabs, &wins);
    let (docs, recent, sessions, rs) = (
        docs.inner().clone(),
        recent.inner().clone(),
        sessions.inner().clone(),
        rs.inner().clone(),
    );
    blocking(move || {
        let Some((file, layout_only)) = sessions.update_on_quit() else {
            return Ok(None);
        };
        build_and_write(
            &docs,
            &recent,
            &rs,
            &sessions,
            &file,
            tabs,
            look,
            layout_only,
            true,
            true,
        )
        .map(Some)
    })
    .await
}

/// Pick a session file and show what it holds (nothing opens yet).
#[tauri::command]
pub async fn named_session_pick(
    window: WebviewWindow,
    docs: DocsState<'_>,
    recent: RecentState<'_>,
    sessions: SessionsState<'_>,
) -> CmdResult<Option<Preview>> {
    let (docs, recent, sessions) = (
        docs.inner().clone(),
        recent.inner().clone(),
        sessions.inner().clone(),
    );
    blocking(move || {
        let mut dlg = rfd::FileDialog::new()
            .set_title("Open session")
            .add_filter("Natendo session", &[sessfile::SESSION_EXT])
            .add_filter("All files", &["*"])
            .set_parent(&window);
        if let Some(d) = dirs_documents().map(|d| d.join("Natendo Sessions")).filter(|d| d.is_dir()) {
            dlg = dlg.set_directory(d);
        }
        let Some(file) = dlg.pick_file() else {
            return Ok(None);
        };
        let look = Disk { recent: &recent };
        sessions.read(&file, &look, &is_open_fn(&docs)).map(Some)
    })
    .await
}

/// What Windows handed the app (a double-clicked, dropped or launched
/// session file), as name and whether it is on the network: the page asks
/// before a network one is read.
#[derive(Serialize)]
pub struct Offered {
    pub name: String,
    pub network: bool,
}

#[tauri::command]
pub fn named_session_offered(sessions: SessionsState<'_>) -> Option<Offered> {
    sessions.offered().map(|p| Offered {
        name: p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        network: is_network(&p),
    })
}

fn is_network(p: &Path) -> bool {
    !matches!(
        sessfile::classify(&p.to_string_lossy()),
        sessfile::PathKind::Local(_)
    ) || sessfile::remote_drive(p)
}

/// Read the session file Windows handed the app (or one from Recent
/// sessions, see sessrecent.rs), once the user said yes: the preview only.
#[tauri::command]
pub async fn named_session_read_offered(
    docs: DocsState<'_>,
    recent: RecentState<'_>,
    sessions: SessionsState<'_>,
) -> CmdResult<Preview> {
    let (docs, recent, sessions) = (
        docs.inner().clone(),
        recent.inner().clone(),
        sessions.inner().clone(),
    );
    blocking(move || {
        let file = sessions
            .take_offered()
            .ok_or_else(|| CmdError::new("invalid", "that session file is no longer waiting"))?;
        let look = Disk { recent: &recent };
        sessions.read(&file, &look, &is_open_fn(&docs))
    })
    .await
}

/// Find it…: pick where a missing file is now.
#[tauri::command]
pub async fn named_session_find(
    window: WebviewWindow,
    docs: DocsState<'_>,
    recent: RecentState<'_>,
    sessions: SessionsState<'_>,
    id: usize,
) -> CmdResult<Option<PreviewRow>> {
    let (docs, recent, sessions) = (
        docs.inner().clone(),
        recent.inner().clone(),
        sessions.inner().clone(),
    );
    blocking(move || {
        let Some(file) = rfd::FileDialog::new()
            .set_title("Find the file")
            .set_parent(&window)
            .pick_file()
        else {
            return Ok(None);
        };
        let look = Disk { recent: &recent };
        sessions
            .relocate(id, &file, &look, &is_open_fn(&docs))
            .map(Some)
    })
    .await
}

#[derive(Serialize)]
pub struct NamedOpened {
    pub opened: Opened,
    pub place: TabPlace,
}

/// Open row `id` of the session being loaded (the user ticked it and
/// pressed Open).
#[tauri::command]
pub async fn named_session_open_tab(
    docs: DocsState<'_>,
    imports: ImportsState<'_>,
    recent: RecentState<'_>,
    sessions: SessionsState<'_>,
    id: usize,
) -> CmdResult<NamedOpened> {
    let (docs, imports, recent, sessions) = (
        docs.inner().clone(),
        imports.inner().clone(),
        recent.inner().clone(),
        sessions.inner().clone(),
    );
    blocking(move || {
        let look = Disk { recent: &recent };
        let (path, place) = sessions.take_tab(id, &look)?;
        let opened = match docs.find_open(&path) {
            Some(doc) => Opened {
                doc: Some(docs.info(doc)?),
                import: None,
                zip: None,
                sqlite: None,
            },
            None => open_any(&docs, &imports, &recent, &path)?,
        };
        Ok(NamedOpened { opened, place })
    })
    .await
}

/// The load is over: with `opened_any`, the session becomes the one in use
/// (and goes on Recent sessions); otherwise nothing is kept.
#[tauri::command]
pub async fn named_session_finish(
    recent: RecentState<'_>,
    sessions: SessionsState<'_>,
    rs: RecentSessionsState<'_>,
    opened_any: bool,
) -> CmdResult<sessfile::CurrentInfo> {
    let (recent, sessions, rs) = (
        recent.inner().clone(),
        sessions.inner().clone(),
        rs.inner().clone(),
    );
    blocking(move || {
        if let Some((file, tabs)) = sessions.finish(opened_any) {
            if !recent.is_private(&file) {
                rs.note_opened(&file, tabs);
            }
        }
        Ok(sessions.current())
    })
    .await
}

#[tauri::command]
pub fn named_session_cancel(sessions: SessionsState<'_>) {
    sessions.cancel();
}

#[tauri::command]
pub fn named_session_current(sessions: SessionsState<'_>) -> sessfile::CurrentInfo {
    sessions.current()
}

/// Close session: forget the one in use (tabs stay open).
#[tauri::command]
pub fn named_session_close(sessions: SessionsState<'_>) {
    sessions.forget_current();
}

#[tauri::command]
pub fn named_session_update_on_quit(sessions: SessionsState<'_>, on: bool) -> sessfile::CurrentInfo {
    sessions.set_update_on_quit(on);
    sessions.current()
}

/// Hide rows by row number, as the session had them (one undo step).
#[tauri::command]
pub async fn hide_runs(docs: DocsState<'_>, doc: u32, runs: Vec<(u64, u64)>) -> CmdResult<DocInfo> {
    if runs.len() > sessfile::MAX_HIDDEN_RUNS {
        return Err(CmdError::new("bad_request", "too many rows"));
    }
    let docs = docs.inner().clone();
    blocking(move || docs.hide_runs(doc, &runs)).await
}

/// The user's Documents folder.
fn dirs_documents() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("Documents"))
}

// ---- Recent sessions ----

#[tauri::command]
pub async fn recent_sessions(
    recent: RecentState<'_>,
    rs: RecentSessionsState<'_>,
    query: SessionQuery,
) -> CmdResult<SessionList> {
    let (recent, rs) = (recent.inner().clone(), rs.inner().clone());
    blocking(move || Ok(rs.search(&query, &recent, crate::extras::now_ms()))).await
}

#[tauri::command]
pub async fn recent_session_files(
    recent: RecentState<'_>,
    rs: RecentSessionsState<'_>,
    id: String,
) -> CmdResult<Vec<TabName>> {
    let (recent, rs) = (recent.inner().clone(), rs.inner().clone());
    blocking(move || rs.files(&id, &recent)).await
}

/// Load a session from the list: it waits for the page (which asks first
/// when it is on the network), then shows the same preview as Open session.
#[tauri::command]
pub fn recent_session_load(
    sessions: SessionsState<'_>,
    rs: RecentSessionsState<'_>,
    id: String,
) -> CmdResult<Offered> {
    let path = rs.path(&id)?;
    let offered = Offered {
        name: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        network: crate::sessrecent::needs_yes(&path),
    };
    sessions.offer(path);
    Ok(offered)
}

#[tauri::command]
pub fn recent_session_remove(rs: RecentSessionsState<'_>, ids: Vec<String>) {
    rs.remove(&ids);
}

/// Forget every listed session, pinned ones too.
#[tauri::command]
pub fn recent_session_clear(rs: RecentSessionsState<'_>) {
    rs.clear();
}

#[tauri::command]
pub fn recent_session_pin(rs: RecentSessionsState<'_>, id: String, on: bool) -> CmdResult<()> {
    rs.pin(&id, on)
}

/// Rename a listed session file (the name is checked here); its new id.
#[tauri::command]
pub async fn recent_session_rename(
    rs: RecentSessionsState<'_>,
    id: String,
    name: String,
) -> CmdResult<String> {
    let rs = rs.inner().clone();
    blocking(move || rs.rename(&id, &name)).await
}

/// Show a listed session file in File Explorer; a network one only with
/// `allow_network` (the page asked first).
#[tauri::command]
pub async fn recent_session_show(
    rs: RecentSessionsState<'_>,
    id: String,
    allow_network: bool,
) -> CmdResult<()> {
    let rs = rs.inner().clone();
    blocking(move || {
        let p = rs.path(&id)?;
        if crate::sessrecent::needs_yes(&p) && !allow_network {
            return Err(CmdError::new("network", "that session is on a network drive"));
        }
        crate::sessrecent::reveal(&p)
    })
    .await
}
