//! Undo history kept after closing (see journal.rs): what a tab gives the
//! store and takes back from it.

use super::*;
use crate::journal;

/// What came back onto a tab: the page maps its own records (checkpoints)
/// from the old step ids through `steps`.
#[derive(Debug, Clone, Serialize)]
pub struct Restored {
    pub steps: Vec<(u64, u64)>,
    pub undo_steps: usize,
    pub redo_steps: usize,
    pub page: serde_json::Value,
    pub info: DocInfo,
}

impl Docs {
    /// The file whose undo history tab `id` may keep: a plain local file,
    /// not private, not encrypted or marked, with no unsaved changes.
    fn journal_path(&self, id: u32) -> CmdResult<Option<PathBuf>> {
        let entry = self.get(id)?;
        let (private, encrypted) = self.secret_of(&[id]);
        if private || encrypted {
            return Ok(None);
        }
        let Some(p) = entry.current_path() else {
            return Ok(None);
        };
        let local = matches!(
            crate::sessfile::classify(&p.to_string_lossy()),
            crate::sessfile::PathKind::Local(_)
        ) && !crate::sessfile::remote_drive(&p);
        let plain = !p
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("ndenc"));
        Ok((local && plain).then_some(p))
    }

    /// Keep tab `id`'s undo history (with the page's part). `Ok(false)`:
    /// there was nothing to keep or it may not be kept; a stale journal of
    /// the file is then removed, so an older history never comes back.
    /// [`Docs::keep_history`] with the sealing and writing done on a
    /// background thread (closing a tab never waits on the disk): only the
    /// history image is made here, under the tab's read lock (about 30 ms
    /// for a step over 1M rows).
    pub fn keep_history_soon(&self, id: u32, page: serde_json::Value) -> CmdResult<bool> {
        let Some((path, image, seen)) = self.history_image(id)? else {
            return Ok(false);
        };
        let _ = std::thread::Builder::new()
            .name("journal-write".into())
            .spawn(move || {
                let _ = journal::global().write_seen(&path, &seen, &image, &page);
            });
        Ok(true)
    }

    /// The file and history image tab `id` may keep; with none, any older
    /// journal of the file is removed.
    fn history_image(&self, id: u32) -> CmdResult<Option<(PathBuf, Vec<u8>, journal::Seen)>> {
        let Some(path) = self.journal_path(id)? else {
            return Ok(None);
        };
        let free = natendo_engine::sysmem::available_bytes().unwrap_or(u64::MAX);
        let cap = journal::MAX_JOURNAL.min(free / 4) as usize;
        // The image, the stamp and the fingerprint are all taken under the
        // same read lock, and only for a tab whose file is as it was read:
        // a file changed by another program keeps no history.
        let image = {
            let entry = self.get(id)?;
            let d = entry.read();
            if d.is_modified() || d.changed_on_disk() {
                None
            } else {
                match (d.export_history(cap), journal::Seen::now(&path)) {
                    (Some(i), Ok(seen)) => Some((i, seen)),
                    _ => None,
                }
            }
        };
        match image {
            Some((i, seen)) => Ok(Some((path, i, seen))),
            None => {
                journal::global().remove(&path);
                Ok(None)
            }
        }
    }

    pub fn keep_history(&self, id: u32, page: &serde_json::Value) -> CmdResult<bool> {
        let Some((path, image, seen)) = self.history_image(id)? else {
            return Ok(false);
        };
        journal::global().write_seen(&path, &seen, &image, page)?;
        Ok(true)
    }

    /// Put tab `id`'s kept undo history back, if its file still matches.
    /// `Err` with kind "journal" says in one line why it could not.
    pub fn restore_history(&self, id: u32) -> CmdResult<Option<Restored>> {
        let Some(path) = self.journal_path(id)? else {
            return Ok(None);
        };
        {
            let entry = self.get(id)?;
            let d = entry.read();
            if d.is_modified() || d.can_undo() || d.can_redo() {
                // Already worked on in this run: the old history no longer fits.
                return Ok(None);
            }
        }
        let Some(back) = journal::global().read(&path)? else {
            return Ok(None);
        };
        let mut got = None;
        let info = self.edit_as(id, false, |d| {
            got = Some(d.import_history(&back.engine)?);
            Ok(())
        });
        // Used once: a later start does not apply it again on top.
        journal::global().remove(&path);
        let info = info.map_err(|_| {
            CmdError::new(
                "journal",
                "its undo history could not be put back, so it was deleted",
            )
        })?;
        let h = got.ok_or_else(|| CmdError::new("error", "no history"))?;
        Ok(Some(Restored {
            steps: h.steps,
            undo_steps: h.undo_steps,
            redo_steps: h.redo_steps,
            page: back.page,
            info,
        }))
    }

    /// Clear undo history: drop tab `id`'s undo and redo steps (a saved tab
    /// stays saved) and delete what was kept of them after closing.
    pub fn clear_history(&self, id: u32) -> CmdResult<DocInfo> {
        if let Some(p) = self.get(id)?.current_path() {
            journal::global().remove(&p);
        }
        self.edit_as(id, false, |d| {
            d.clear_history();
            Ok(())
        })
    }
}

#[cfg(test)]
#[path = "docs_journal_tests.rs"]
mod tests;
