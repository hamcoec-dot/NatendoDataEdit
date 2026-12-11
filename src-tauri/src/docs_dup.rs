//! Duplicate tab: an unsaved copy of a tab's file as it is now, in a new tab.
//!
//! The copy is made in memory (see `Document::duplicate`) and is private when
//! the original is: a private tab's copy never gets a recovery copy on disk,
//! and a copy of a tab from an encrypted file offers encryption when it is
//! saved.

use super::*;
use natendo_engine::document::duplicate::RowScope;

/// A tab and ranges of its shown rows.
type CopySource = (Arc<Entry>, Vec<std::ops::Range<u64>>);

/// A copy of shown or hidden cells: its tab name ("" for none),
/// whether it takes the hidden rows rather than the shown ones, and its
/// columns.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct CellsPart {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub hidden_rows: bool,
    pub cols: Vec<u32>,
}

impl CellsPart {
    pub(super) fn scope(&self) -> RowScope {
        if self.hidden_rows {
            RowScope::Hidden
        } else {
            RowScope::Shown
        }
    }
}

/// "Which cells" of Export, Split and the like, when it is not the default:
/// a temporary copy of `d` holding the chosen rows and still every column.
/// `None`: the default, so the tab's own table is written as it is.
pub(super) fn cells_rows(
    d: &Document,
    part: Option<&CellsPart>,
    header: bool,
    progress: &Progress,
) -> CmdResult<Option<Document>> {
    let Some(part) = part else { return Ok(None) };
    room_for(
        d.duplicate_bytes(),
        natendo_engine::sysmem::available_bytes(),
    )?;
    Ok(Some(d.scoped_rows(part.scope(), header, progress)?))
}

/// [`cells_rows`] with only the chosen columns.
pub(super) fn cells_of(
    d: &Document,
    part: Option<&CellsPart>,
    header: bool,
    progress: &Progress,
) -> CmdResult<Option<Document>> {
    let mut out = cells_rows(d, part, header, progress)?;
    if let (Some(doc), Some(part)) = (out.as_mut(), part) {
        doc.keep_cols(&part.cols)?;
    }
    Ok(out)
}

/// Memory left free after the copy, so the rest of the app keeps working.
const KEEP_FREE: u64 = 256 << 20;

/// Refuse a copy of `need` bytes that would not leave [`KEEP_FREE`] of
/// `free` (`None`: not known, so let the copy try).
fn room_for(need: u64, free: Option<u64>) -> CmdResult<()> {
    room("a copy", need, free)
}

fn room(what: &str, need: u64, free: Option<u64>) -> CmdResult<()> {
    match free {
        Some(free) if need.saturating_add(KEEP_FREE) > free => Err(CmdError::new(
            "too_large",
            format!(
                "{what} needs about {} MB of memory and {} MB are free: close other files or programs first",
                need.div_ceil(1 << 20),
                free >> 20
            ),
        )),
        _ => Ok(()),
    }
}

/// Memory a bulk edit takes per cell (the plan and its undo step).
pub(super) const CELL_COST: u64 = 120;

/// Refuse an edit of `cells` cells holding `text_bytes` of new text that free
/// memory cannot hold.
pub(super) fn bulk_guard(cells: u64, text_bytes: u64) -> CmdResult<()> {
    #[cfg(test)]
    if let Some(free) = TEST_FREE.get() {
        return bulk_room(cells, text_bytes, Some(free));
    }
    bulk_room(cells, text_bytes, natendo_engine::sysmem::available_bytes())
}

fn bulk_room(cells: u64, text_bytes: u64, free: Option<u64>) -> CmdResult<()> {
    let need = cells.saturating_mul(CELL_COST).saturating_add(text_bytes);
    room("this change", need, free)
}

/// Refuse a command into a new tab needing `need` bytes (the copy and what
/// the command adds) that free memory cannot hold.
pub(super) fn new_tab_guard(need: u64) -> CmdResult<()> {
    #[cfg(test)]
    if let Some(free) = TEST_FREE.get() {
        return room("a new tab", need, Some(free));
    }
    room("a new tab", need, natendo_engine::sysmem::available_bytes())
}

/// Refuse a clipboard copy of `held` bytes of text (already built) that free
/// memory cannot put on the clipboard: it takes twice that again.
pub(super) fn copy_guard(held: usize) -> CmdResult<()> {
    // A small copy is never refused, however little is free.
    if held < 1 << 20 {
        return Ok(());
    }
    let need = (held as u64).saturating_mul(2);
    #[cfg(test)]
    if let Some(free) = TEST_FREE.get() {
        return room("this copy", need, Some(free));
    }
    room("this copy", need, natendo_engine::sysmem::available_bytes())
}

#[cfg(test)]
thread_local! {
    /// The free memory a test pretends there is.
    pub(super) static TEST_FREE: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

impl Docs {
    /// Copy tab `id` into a new tab called `title`. Runs as a job on `id`
    /// (its Cancel stops it, and nothing is kept).
    pub fn duplicate(&self, id: u32, title: &str) -> CmdResult<DocInfo> {
        let title: String = title.trim().chars().take(200).collect();
        if title.is_empty() {
            return Err(CmdError::new("invalid", "the copy needs a name"));
        }
        let entry = self.get(id)?;
        if entry.peeking.load(Ordering::Relaxed) {
            return Err(CmdError::new(
                "peeking",
                "this tab is showing an earlier step: go back to now first, then duplicate it",
            ));
        }
        let copy = {
            let job = entry.start("Duplicating")?;
            let d = entry.read();
            if !d.is_indexed() {
                return Err(Error::StillLoading.into());
            }
            room_for(
                d.duplicate_bytes(),
                natendo_engine::sysmem::available_bytes(),
            )?;
            d.duplicate(&job.progress)?
        };
        let nid = self.add_copy(entry, id, copy)?.id;
        self.set_title_of(nid, title);
        self.info(nid)
    }

    /// A new, unsaved tab holding the shown rows `rows` (each a first row and
    /// a count) and the columns `cols` of tab `id`, with the title row first
    /// when `header`. No cell limit: only memory. Runs as a job on `id`.
    /// Private, and offering encryption, as for a duplicate.
    pub fn copy_selection(
        &self,
        id: u32,
        rows: &[(u64, u64)],
        cols: &[u32],
        header: bool,
    ) -> CmdResult<DocInfo> {
        let part = CellsPart {
            title: String::new(),
            hidden_rows: false,
            cols: cols.to_vec(),
        };
        self.copy_part(id, rows, &part, header)
    }

    /// [`Docs::copy_selection`] of shown or hidden rows, named as `part`
    /// says. A Cancel, an error or closing `id` leaves no new tab.
    pub fn copy_part(
        &self,
        id: u32,
        rows: &[(u64, u64)],
        part: &CellsPart,
        header: bool,
    ) -> CmdResult<DocInfo> {
        let (entry, ranges) = self.copy_source(id, rows)?;
        let job = entry.start("Copying to a new file")?;
        let copy = {
            let d = entry.read();
            if !d.is_indexed() {
                return Err(Error::StillLoading.into());
            }
            room_for(
                d.copy_scoped_bytes(part.scope(), &ranges, &part.cols)?,
                natendo_engine::sysmem::available_bytes(),
            )?;
            d.copy_scoped(part.scope(), &ranges, &part.cols, header, &job.progress)?
        };
        if job.progress.cancel.load(Ordering::Relaxed) || entry.closed.load(Ordering::SeqCst) {
            return Err(Error::Cancelled.into());
        }
        let nid = self.add_derived(copy, &[id])?;
        let title: String = part.title.trim().chars().take(200).collect();
        if !title.is_empty() {
            self.set_title_of(nid, title);
        }
        self.info(nid)
    }

    /// That table as tab-separated text, built as a job and handed
    /// to `put` (the clipboard). Nothing is put unless all of it was built.
    pub fn copy_part_text(
        &self,
        id: u32,
        rows: &[(u64, u64)],
        part: &CellsPart,
        header: bool,
        put: impl FnOnce(&str) -> CmdResult<()>,
    ) -> CmdResult<()> {
        let (entry, ranges) = self.copy_source(id, rows)?;
        let job = entry.start("Copying")?;
        let out = entry.read().scoped_text(
            part.scope(),
            &ranges,
            &part.cols,
            header,
            &job.progress,
            '\t',
            push_tsv,
            MAX_COPY_BYTES,
        )?;
        copy_guard(out.len())?;
        job.progress.step(0)?;
        put(&out)
    }

    /// How many hidden rows `rows` of tab `id` span, the title row aside.
    pub fn hidden_rows_in(&self, id: u32, rows: &[(u64, u64)], header: bool) -> CmdResult<u64> {
        let (entry, ranges) = self.copy_source(id, rows)?;
        let n = entry.read().hidden_in(&ranges, header);
        Ok(n)
    }

    /// The tab and shown-row ranges of a copy from it.
    fn copy_source(&self, id: u32, rows: &[(u64, u64)]) -> CmdResult<CopySource> {
        let entry = self.get(id)?;
        if entry.peeking.load(Ordering::Relaxed) {
            return Err(CmdError::new(
                "peeking",
                "this tab is showing an earlier step: go back to now first, then copy from it",
            ));
        }
        if rows.len() > MAX_AREAS {
            return Err(CmdError::new("too_large", "too many blocks at once"));
        }
        let ranges = rows
            .iter()
            .map(|&(at, n)| at..at.saturating_add(n))
            .collect();
        Ok((entry, ranges))
    }

    /// List an unsaved copy made from tab `id`, private when `id` is.
    fn add_copy(&self, entry: Arc<Entry>, id: u32, copy: Document) -> CmdResult<DocInfo> {
        drop(entry);
        // Private from the moment it is listed (nothing, not a recovery copy or another window, sees it otherwise).
        let nid = self.add_derived(copy, &[id])?;
        self.info(nid)
    }

    /// Whether tab `id` is a Duplicate of a tab from an encrypted file.
    pub fn encrypted_copy(&self, id: u32) -> CmdResult<bool> {
        Ok(self.get(id)?.encrypted_copy.load(Ordering::SeqCst))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;

    static N: AtomicU32 = AtomicU32::new(0);

    fn dir() -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "nde-dupapp-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn open(docs: &Docs, p: &Path) -> u32 {
        let id = docs.open_path(p, false).unwrap().id;
        for _ in 0..500 {
            if docs.info(id).unwrap().indexed {
                return id;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("not indexed");
    }

    #[test]
    fn the_copy_is_unsaved_named_and_has_the_edits() {
        let docs = Docs::default();
        let p = dir().join("v.csv");
        std::fs::write(&p, "id,city\r\n1,Ames\r\n2,Bly\r\n").unwrap();
        let id = open(&docs, &p);
        docs.get(id)
            .unwrap()
            .write()
            .set_cell(1, 1, "Boise".into())
            .unwrap();
        let c = docs.duplicate(id, "v.csv (copy)").unwrap();
        assert_ne!(c.id, id);
        assert_eq!(c.name, "v.csv (copy)");
        assert!(c.modified, "closing it asks to save");
        assert!(c.path.is_none());
        assert_eq!(
            docs.get(c.id).unwrap().read().cell(1, 1).as_deref(),
            Some("Boise")
        );
        assert!(!docs.is_private(c.id).unwrap());
        assert!(!docs.encrypted_copy(c.id).unwrap());
    }

    #[test]
    fn a_private_files_copy_is_never_listed_as_not_private() {
        // Review note 1: watch the list of open files while copies are made; each copy must be private the first
        // time it is seen there.
        let docs = Docs::default();
        let p = dir().join("p.csv");
        std::fs::write(&p, "ssn\r\n000-00-0000\r\n").unwrap();
        let id = open(&docs, &p);
        docs.get(id).unwrap().private.store(true, Ordering::SeqCst);
        let done = AtomicBool::new(false);
        let seen_open = std::thread::scope(|s| {
            let w = s.spawn(|| {
                let mut bad = 0u32;
                let mut looks = 0u32;
                while !done.load(Ordering::SeqCst) {
                    for (k, e) in docs.map().iter() {
                        if *k != id {
                            looks += 1;
                            if !e.private.load(Ordering::SeqCst) {
                                bad += 1;
                            }
                        }
                    }
                }
                (bad, looks)
            });
            for _ in 0..200 {
                let c = docs.duplicate(id, "copy").unwrap();
                assert!(docs.is_private(c.id).unwrap());
                docs.close(c.id);
            }
            done.store(true, Ordering::SeqCst);
            w.join().unwrap()
        });
        assert_eq!(
            seen_open.0, 0,
            "a copy was listed as not private ({} looks)",
            seen_open.1
        );
    }

    #[test]
    fn a_private_copy_stays_private_and_never_gets_a_recovery_copy() {
        let docs = Docs::default();
        let p = dir().join("p.csv");
        std::fs::write(&p, "a\r\n1\r\n").unwrap();
        let id = open(&docs, &p);
        docs.get(id).unwrap().private.store(true, Ordering::SeqCst);
        let c = docs.duplicate(id, "p.csv (copy)").unwrap();
        assert!(docs.is_private(c.id).unwrap());
        docs.get(c.id)
            .unwrap()
            .write()
            .set_cell(1, 0, "x".into())
            .unwrap();
        assert_eq!(docs.autosave(c.id).unwrap(), Autosaved::Skipped);
    }

    #[test]
    fn a_copy_of_an_encrypted_tab_is_private_and_offers_encryption() {
        let docs = Docs::default();
        let p = dir().join("e.csv");
        std::fs::write(&p, "a\r\n1\r\n").unwrap();
        let id = open(&docs, &p);
        *docs.get(id).unwrap().encrypted_from.lock().unwrap() = Some(dir().join("e.ndenc"));
        let c = docs.duplicate(id, "e (copy)").unwrap();
        assert!(docs.is_private(c.id).unwrap());
        assert!(docs.encrypted_copy(c.id).unwrap());
        // Save writes a new file, never over the encrypted original.
        assert_eq!(docs.encrypted_from(c.id).unwrap(), None);
        assert_eq!(docs.autosave(c.id).unwrap(), Autosaved::Skipped);
        // A copy of the copy offers it too.
        let cc = docs.duplicate(c.id, "e (copy 2)").unwrap();
        assert!(docs.encrypted_copy(cc.id).unwrap());
    }

    #[test]
    fn refused_while_peeking_or_busy_or_unnamed() {
        let docs = Docs::default();
        let p = dir().join("b.csv");
        std::fs::write(&p, "a\r\n1\r\n").unwrap();
        let id = open(&docs, &p);
        assert_eq!(docs.duplicate(id, "  ").unwrap_err().kind, "invalid");
        let e = docs.get(id).unwrap();
        e.peeking.store(true, Ordering::Relaxed);
        assert_eq!(docs.duplicate(id, "x").unwrap_err().kind, "peeking");
        e.peeking.store(false, Ordering::Relaxed);
        let _job = e.start("Something else").unwrap();
        assert_eq!(docs.duplicate(id, "x").unwrap_err().kind, "busy");
    }

    #[test]
    fn a_selection_copy_is_a_new_unsaved_tab_and_keeps_private() {
        let docs = Docs::default();
        let p = dir().join("v.csv");
        std::fs::write(
            &p,
            "id,city
1,Ames
2,Bly
",
        )
        .unwrap();
        let id = open(&docs, &p);
        let c = docs.copy_selection(id, &[(1, 2)], &[1], true).unwrap();
        assert_ne!(c.id, id);
        assert!(c.modified && c.path.is_none());
        assert_eq!((c.rows, c.cols), (3, 1));
        assert!(!docs.is_private(c.id).unwrap());
        docs.get(id).unwrap().private.store(true, Ordering::SeqCst);
        let c = docs.copy_selection(id, &[(1, 1)], &[0, 1], true).unwrap();
        assert!(docs.is_private(c.id).unwrap());
        assert!(!docs.encrypted_copy(c.id).unwrap());
        docs.get(id)
            .unwrap()
            .encrypted_copy
            .store(true, Ordering::SeqCst);
        let c = docs.copy_selection(id, &[(1, 1)], &[0], false).unwrap();
        assert!(docs.is_private(c.id).unwrap());
        assert!(docs.encrypted_copy(c.id).unwrap());
    }

    #[test]
    fn a_bulk_edit_with_no_room_is_refused() {
        let free = Some(KEEP_FREE + 1_210);
        assert!(bulk_room(10, 10, free).is_ok());
        assert!(bulk_room(10, 10, None).is_ok());
        assert!(bulk_room(u64::MAX, u64::MAX, None).is_ok());
        let e = bulk_room(10, 11, free).unwrap_err();
        assert_eq!(e.kind, "too_large");
        assert!(e.message.starts_with("this change needs about 1 MB"));
    }

    #[test]
    fn every_bulk_route_asks_for_room() {
        let p = dir().join("room.csv");
        std::fs::write(&p, "a,b\r\n1,2\r\n3,4\r\n").unwrap();
        let docs = Docs::default();
        let id = open(&docs, &p);
        TEST_FREE.set(Some(KEEP_FREE));
        let fill_rect = DataOp::FillRect {
            spec: natendo_engine::shift::RectFill {
                row: 1,
                rows: 1,
                col: 0,
                cols: 1,
                value: "x".into(),
                ..Default::default()
            },
        };
        let paste = DataOp::Paste {
            spec: PasteSpec::default(),
            text: "x".into(),
        };
        let fill = DataOp::Fill {
            spec: FillSpec {
                row: 1,
                rows: 1,
                cols: 1,
                count: 1,
                ..Default::default()
            },
        };
        for op in [fill_rect, paste, fill] {
            assert_eq!(docs.data_op(id, op).unwrap_err().kind, "too_large");
        }
        assert_eq!(docs.insert_rows(id, 0, 1).unwrap_err().kind, "too_large");
        let formula = CellFormula {
            formula: "=1".into(),
            row: 1,
            col: 0,
            ..Default::default()
        };
        let e = docs.cell_formula(id, &formula).unwrap_err();
        assert_eq!(e.kind, "too_large");
        TEST_FREE.set(None);
        assert_eq!(docs.info(id).unwrap().rows, 3);
    }

    #[test]
    fn a_copy_with_no_room_is_refused() {
        assert!(room_for(10, Some(KEEP_FREE + 10)).is_ok());
        assert!(room_for(10, None).is_ok());
        let e = room_for(11, Some(KEEP_FREE + 10)).unwrap_err();
        assert_eq!(e.kind, "too_large");
    }

    #[test]
    fn a_hidden_cells_copy_is_named_marked_and_leaves_the_source() {
        let docs = Docs::default();
        let p = dir().join("h.csv");
        std::fs::write(&p, "id,city\r\n1,Ames\r\n2,Bly\r\n3,Cody\r\n").unwrap();
        let id = open(&docs, &p);
        docs.get(id).unwrap().write().hide_rows(2, 1).unwrap();
        docs.get(id)
            .unwrap()
            .encrypted_copy
            .store(true, Ordering::SeqCst);
        let before = docs.info(id).unwrap();
        let part = |cols: &[u32]| CellsPart {
            title: "h (hidden)".into(),
            hidden_rows: true,
            cols: cols.to_vec(),
        };
        let all = [(0, u64::MAX)];
        assert_eq!(docs.hidden_rows_in(id, &all, true).unwrap(), 1);
        let d = docs.copy_part(id, &all, &part(&[0, 1]), true).unwrap();
        assert_eq!((d.name.as_str(), d.rows, d.cols), ("h (hidden)", 2, 2));
        assert!(docs.is_private(d.id).unwrap() && docs.encrypted_copy(d.id).unwrap());
        assert!(d.modified && d.path.is_none() && !d.can_undo);
        let after = docs.info(id).unwrap();
        assert_eq!(
            (before.rows, before.history_pos, before.modified),
            (after.rows, after.history_pos, after.modified)
        );
        // The clipboard text.
        let mut got = String::new();
        docs.copy_part_text(id, &all, &part(&[0, 1]), true, |t| {
            got = t.into();
            Ok(())
        })
        .unwrap();
        assert_eq!(got, "id\tcity\r\n2\tBly\r\n");
        // A bad column or no room: no tab and nothing on the clipboard.
        let n = docs.map().len();
        assert!(docs.copy_part(id, &all, &part(&[9]), true).is_err());
        docs.get(id)
            .unwrap()
            .write()
            .set_cell(0, 1, "x".repeat(1 << 20))
            .unwrap();
        TEST_FREE.set(Some(0));
        let e = docs.copy_part_text(id, &all, &part(&[1]), true, |_| panic!("put"));
        TEST_FREE.set(None);
        assert_eq!(e.unwrap_err().kind, "too_large");
        assert_eq!(docs.map().len(), n);
    }
}
