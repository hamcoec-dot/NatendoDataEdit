//! Duplicate: an unsaved copy of a document as it is now (edits, column map,
//! column types, sort, filter and hidden rows included), with no file and an
//! empty undo history.
//!
//! The copy owns its bytes. A file-backed document maps its file, and a map
//! shared with the copy would keep the file mapped after the original closes,
//! which on Windows stops a save of the original replacing its own file.

use super::*;
use crate::ops::Cols;
use crate::OpenOptions;
use std::ops::Range;

/// Bytes copied between two looks at Cancel.
const CHUNK: usize = 32 << 20;
/// Edited rows copied between two looks at Cancel.
const ROWS_CHUNK: usize = 65_536;
/// Rows of a selection copied between two looks at Cancel.
const COPY_STEP: u64 = 4_096;
/// Bytes of the copy indexed between two looks at Cancel.
const INDEX_STEP: usize = 4 << 20;
/// Rows read to judge how big a copy of a selection will be.
const SAMPLE_ROWS: u64 = 1_000;

impl Document {
    /// Memory a duplicate takes: the bytes, the row index and the edited rows.
    pub fn duplicate_bytes(&self) -> u64 {
        let edited: usize = self.overlay.rows.values().map(|e| 48 + e.cost()).sum();
        (self.source.bytes().len() + self.index.memory_bytes() + edited) as u64
    }

    /// An unsaved copy (see the module notes). Cancel through `progress`
    /// stops it with [`Error::Cancelled`] and nothing kept.
    pub fn duplicate(&self, progress: &Progress) -> Result<Document, Error> {
        if !self.is_indexed() {
            return Err(Error::StillLoading);
        }
        let rows = self.total_rows().max(1);
        progress.total.store(rows, Ordering::Relaxed);
        let stop = || progress.cancel.load(Ordering::Relaxed);
        let src = self.source.bytes();
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(src.len())
            .map_err(|_| Error::Io(std::io::Error::from(std::io::ErrorKind::OutOfMemory)))?;
        for part in src.chunks(CHUNK) {
            if stop() {
                return Err(Error::Cancelled);
            }
            bytes.extend_from_slice(part);
            let share = bytes.len() as f64 / src.len().max(1) as f64;
            progress
                .done
                .store((share * rows as f64 * 0.9) as u64, Ordering::Relaxed);
        }
        let mut rows_map = HashMap::with_capacity(self.overlay.rows.len());
        for (i, (k, v)) in self.overlay.rows.iter().enumerate() {
            if i % ROWS_CHUNK == 0 && stop() {
                return Err(Error::Cancelled);
            }
            rows_map.insert(*k, v.clone());
        }
        let overlay = Overlay {
            rows: rows_map,
            widths: self.overlay.widths.clone(),
        };
        let mut doc = Document {
            source: Source::from_vec(bytes),
            data_start: self.data_start,
            preamble_len: self.preamble_len,
            preamble_lines: self.preamble_lines,
            data_end: self.data_end,
            notes: self.notes.clone(),
            detection: self.detection.clone(),
            format: self.format,
            lossy: self.lossy,
            invalid_bytes: self.invalid_bytes,
            index: self.index.clone(),
            order: self.order.clone(),
            file_width: self.file_width,
            overlay,
            next_id: self.next_id,
            cols: self.cols.clone(),
            column_types: self.column_types.clone(),
            next_col: self.next_col,
            swapped: self.swapped.clone(),
            map_identity: AtomicU8::new(0),
            view: self.view.clone(),
            rule_cache: crate::chips::new_cache(),
            json_shape: self.json_shape.clone(),
            revision: 0,
            data_revision: 0,
            rows_revision: 0,
            touched: Vec::new(),
            touch_floor: 0,
            undo_bytes: 0,
            redo_bytes: 0,
            undo_budget: self.undo_budget,
            rebase_work_share: self.rebase_work_share,
            last_history: None,
            undo: Vec::new(),
            redo: Vec::new(),
            undo_ids: Default::default(),
            redo_ids: Vec::new(),
            uid: next_step_id(),
            base_mark: next_step_id(),
            clean_depth: None,
            history_pos: 0,
            protected: self.protected.clone(),
            protected_skipped: AtomicU64::new(0),
            formulas: self.formulas.clone(),
        };
        // Unsaved from the start: closing it asks to save.
        doc.mark_modified();
        if stop() {
            return Err(Error::Cancelled);
        }
        progress.done.store(rows, Ordering::Relaxed);
        Ok(doc)
    }

    /// Drop the undo and redo history, so the table as it is now is where it
    /// starts (a result put in a new tab). It stays unsaved.
    pub fn forget_history(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.undo_ids = Default::default();
        self.redo_ids.clear();
        self.undo_bytes = 0;
        self.redo_bytes = 0;
        self.last_history = None;
        self.history_pos = 0;
        self.base_mark = next_step_id();
        self.mark_modified();
    }

    /// Memory a copy of these shown rows and columns takes (see
    /// [`Document::copy_shown`]): judged from rows sampled across them.
    pub fn copy_shown_bytes(&self, rows: &[Range<u64>], cols: &[u32]) -> Result<u64, Error> {
        self.ready_for_bulk()?;
        crate::ops::check_cols(self, cols)?;
        let end = self.row_count();
        let total: u64 = rows
            .iter()
            .map(|r| r.end.min(end).saturating_sub(r.start))
            .sum();
        let reader = Cols::new(self, cols);
        let mut buf = Vec::new();
        let (mut seen, mut bytes) = (0u64, 0u64);
        for r in rows {
            let (a, b) = (r.start, r.end.min(end));
            let step = (total / SAMPLE_ROWS).max(1) as usize;
            for row in (a..b).step_by(step) {
                let id = self.id_at(row).ok_or(Error::OutOfRange)?;
                reader.read(self, id, &mut buf);
                seen += 1;
                bytes += (0..cols.len())
                    .map(|k| reader.get(&buf, k).len() as u64 + 1)
                    .sum::<u64>()
                    + 1;
            }
        }
        let each = bytes.checked_div(seen).unwrap_or(0) + 1;
        // The text, and the row index over it.
        Ok(total.saturating_mul(each + 16))
    }

    /// A new, unsaved comma-separated document holding the shown rows in
    /// `rows` (ranges of shown row numbers) and the columns `cols`, in that
    /// order, with the columns' types. With `header` the title row comes
    /// first whether or not the ranges take it in. Rows a filter leaves out
    /// or the user hid are not copied. Cancel stops it with
    /// [`Error::Cancelled`] and nothing kept.
    pub fn copy_shown(
        &self,
        rows: &[Range<u64>],
        cols: &[u32],
        header: bool,
        progress: &Progress,
    ) -> Result<Document, Error> {
        self.ready_for_bulk()?;
        crate::ops::check_cols(self, cols)?;
        if cols.is_empty() {
            return Err(Error::Invalid("choose at least one column".into()));
        }
        let end = self.row_count();
        let total: u64 = rows
            .iter()
            .map(|r| r.end.min(end).saturating_sub(r.start))
            .sum();
        progress.start(total);
        let title = if header { self.id_of_pos(0) } else { None };
        let reader = Cols::new(self, cols);
        let dialect = Dialect::new(b',', Some(b'"'))?;
        let expect = usize::try_from(self.copy_shown_bytes(rows, cols)?).unwrap_or(0);
        let mut out = String::new();
        // Only a head start: the text still grows if the sample ran short.
        out.try_reserve(expect)
            .map_err(|_| Error::Io(std::io::Error::from(std::io::ErrorKind::OutOfMemory)))?;
        let mut buf = Vec::new();
        let mut put = |id: u32, out: &mut String| {
            reader.read(self, id, &mut buf);
            for k in 0..cols.len() {
                if k > 0 {
                    out.push(',');
                }
                scan::write_field(reader.get(&buf, k), dialect, out);
            }
            out.push_str("\r\n");
        };
        if let Some(id) = title {
            put(id, &mut out);
        }
        let mut since = 0u64;
        for r in rows {
            for row in r.start..r.end.min(end) {
                let id = self.id_at(row).ok_or(Error::OutOfRange)?;
                if Some(id) != title {
                    if out.capacity() - out.len() < 1 << 20 {
                        out.try_reserve(CHUNK).map_err(|_| {
                            Error::Io(std::io::Error::from(std::io::ErrorKind::OutOfMemory))
                        })?;
                    }
                    put(id, &mut out);
                }
                since += 1;
                if since == COPY_STEP {
                    progress.step(since)?;
                    since = 0;
                }
            }
        }
        progress.step(since)?;
        let opts = OpenOptions {
            dialect: Some(dialect),
            encoding: Some(Encoding::Utf8),
            ..Default::default()
        };
        let mut doc = Document::from_source(Source::from_vec(out.into_bytes()), opts, Some("csv"))?;
        // Indexed in parts, so Cancel is still heard.
        while !doc.index_step(INDEX_STEP)? {
            progress.step(0)?;
        }
        let types = cols
            .iter()
            .map(|&c| {
                self.phys(c)
                    .map(|p| self.column_types.get(p))
                    .unwrap_or_default()
            })
            .collect();
        doc.set_column_types(crate::coltype::ColumnTypes::from_list(types));
        doc.mark_modified();
        progress.step(0)?;
        Ok(doc)
    }
}
