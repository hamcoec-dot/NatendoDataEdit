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
/// Every shown row (and, for the hidden scope, every row it leaves out).
const WHOLE: Range<u64> = 0..u64::MAX;

/// Which rows a copy takes: the shown ones, or those a filter or hiding
/// leaves out. The two together are every row, each once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RowScope {
    #[default]
    Shown,
    Hidden,
}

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
            fixed_shape: None,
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

    /// A temporary copy, in this file's own format, holding only the rows
    /// `scope` takes of the whole table ("Which cells" of Export and the
    /// like): nothing in it is hidden. With `header` the title row comes
    /// first whether or not the scope takes it. Every column is kept (see
    /// [`Document::keep_cols`]).
    pub fn scoped_rows(
        &self,
        scope: RowScope,
        header: bool,
        progress: &Progress,
    ) -> Result<Document, Error> {
        self.ready_for_bulk()?;
        let title = if header { self.id_of_pos(0) } else { None };
        let mut ids: Vec<u32> = Vec::new();
        ids.extend(title);
        for id in self.scope_ids(scope, std::slice::from_ref(&WHOLE)) {
            let id = id.ok_or(Error::OutOfRange)?;
            if Some(id) != title {
                ids.push(id);
            }
        }
        let mut doc = self.duplicate(progress)?;
        doc.order = Some(ids);
        doc.view = None;
        Ok(doc)
    }

    /// How many rows [`Document::scoped_rows`] holds.
    pub fn scoped_row_count(&self, scope: RowScope, header: bool) -> u64 {
        let rows = std::slice::from_ref(&WHOLE);
        match header.then(|| self.id_of_pos(0)).flatten() {
            Some(t) => {
                1 + self
                    .scope_ids(scope, rows)
                    .filter(|&id| id != Some(t))
                    .count() as u64
            }
            None => self.scope_len(scope, rows),
        }
    }

    /// Leave a temporary copy only the columns `cols`, in that order.
    pub fn keep_cols(&mut self, cols: &[u32]) -> Result<(), Error> {
        crate::ops::check_cols(self, cols)?;
        if cols.is_empty() {
            return Err(Error::Invalid("choose at least one column".into()));
        }
        if !cols.iter().copied().eq(0..self.col_count()) {
            self.cols = cols.iter().map(|&c| self.phys(c)).collect();
        }
        Ok(())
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

    /// The document positions that ranges of shown rows span, merged: from
    /// each range's first row to its last, hidden rows between them taken in.
    /// A range from the first shown row also takes the hidden rows above it,
    /// and one to the last shown row those below it.
    fn spans(&self, rows: &[Range<u64>]) -> Vec<Range<u64>> {
        let (shown, all) = (self.row_count(), self.total_rows());
        let mut spans: Vec<Range<u64>> = rows
            .iter()
            .map(|r| {
                let from = match r.start {
                    0 => 0,
                    a => self.row_number(a).unwrap_or(all),
                };
                let to = if r.end >= shown {
                    all
                } else {
                    r.end
                        .checked_sub(1)
                        .and_then(|b| self.row_number(b))
                        .map_or(0, |p| p + 1)
                };
                from..to
            })
            .filter(|r| r.start < r.end)
            .collect();
        spans.sort_by_key(|r| r.start);
        spans.dedup_by(|next, kept| {
            let joined = next.start <= kept.end;
            if joined {
                kept.end = kept.end.max(next.end);
            }
            joined
        });
        spans
    }

    /// The ids of the rows `scope` takes of `rows` (ranges of shown row
    /// numbers), in document order within each range.
    fn scope_ids<'a>(
        &'a self,
        scope: RowScope,
        rows: &'a [Range<u64>],
    ) -> Box<dyn Iterator<Item = Option<u32>> + 'a> {
        match scope {
            RowScope::Shown => {
                let end = self.row_count();
                Box::new(
                    rows.iter()
                        .flat_map(move |r| r.start..r.end.min(end))
                        .map(|row| self.id_at(row)),
                )
            }
            RowScope::Hidden => Box::new(
                self.spans(rows)
                    .into_iter()
                    .flatten()
                    .filter_map(|p| self.id_of_pos(p))
                    .filter(|&id| !self.is_shown(id))
                    .map(Some),
            ),
        }
    }

    fn scope_len(&self, scope: RowScope, rows: &[Range<u64>]) -> u64 {
        match scope {
            RowScope::Shown => {
                let end = self.row_count();
                rows.iter()
                    .map(|r| r.end.min(end).saturating_sub(r.start))
                    .sum()
            }
            RowScope::Hidden => self.scope_ids(scope, rows).count() as u64,
        }
    }

    /// How many hidden rows `rows` (ranges of shown row numbers) span, not
    /// counting the title row when `header`.
    pub fn hidden_in(&self, rows: &[Range<u64>], header: bool) -> u64 {
        let title = if header { self.id_of_pos(0) } else { None };
        self.scope_ids(RowScope::Hidden, rows)
            .filter(|&id| id != title)
            .count() as u64
    }

    /// Memory a copy of these rows and columns takes (see
    /// [`Document::copy_scoped`]): judged from rows sampled across them.
    pub fn copy_scoped_bytes(
        &self,
        scope: RowScope,
        rows: &[Range<u64>],
        cols: &[u32],
    ) -> Result<u64, Error> {
        self.ready_for_bulk()?;
        crate::ops::check_cols(self, cols)?;
        let total = self.scope_len(scope, rows);
        let reader = Cols::new(self, cols);
        let mut buf = Vec::new();
        let (mut seen, mut bytes) = (0u64, 0u64);
        let step = (total / SAMPLE_ROWS).max(1) as usize;
        for id in self.scope_ids(scope, rows).step_by(step) {
            reader.read(self, id.ok_or(Error::OutOfRange)?, &mut buf);
            seen += 1;
            bytes += (0..cols.len())
                .map(|k| reader.get(&buf, k).len() as u64 + 1)
                .sum::<u64>()
                + 1;
        }
        let each = bytes.checked_div(seen).unwrap_or(0) + 1;
        // The text, and the row index over it.
        Ok(total.saturating_mul(each + 16))
    }

    /// The rows `scope` takes of `rows` and the columns `cols`, in that
    /// order, as lines of `sep`-separated fields written by `field`. With
    /// `header` the title row comes first whether or not the rows take it in.
    /// Text past `cap` bytes is an error, never cut short.
    #[allow(clippy::too_many_arguments)]
    pub fn scoped_text(
        &self,
        scope: RowScope,
        rows: &[Range<u64>],
        cols: &[u32],
        header: bool,
        progress: &Progress,
        sep: char,
        field: impl Fn(&str, &mut String),
        cap: usize,
    ) -> Result<String, Error> {
        let all = usize::MAX;
        self.scoped_lines(scope, rows, cols, header, progress, sep, field, cap, all)
    }

    /// [`Document::scoped_text`] of at most `take` rows after the title row.
    #[allow(clippy::too_many_arguments)]
    fn scoped_lines(
        &self,
        scope: RowScope,
        rows: &[Range<u64>],
        cols: &[u32],
        header: bool,
        progress: &Progress,
        sep: char,
        field: impl Fn(&str, &mut String),
        cap: usize,
        take: usize,
    ) -> Result<String, Error> {
        self.ready_for_bulk()?;
        crate::ops::check_cols(self, cols)?;
        if cols.is_empty() {
            return Err(Error::Invalid("choose at least one column".into()));
        }
        progress.start(self.scope_len(scope, rows));
        let title = if header { self.id_of_pos(0) } else { None };
        let reader = Cols::new(self, cols);
        let expect = match take {
            usize::MAX => usize::try_from(self.copy_scoped_bytes(scope, rows, cols)?).unwrap_or(0),
            _ => 0,
        };
        let no_room = |_| Error::Io(std::io::Error::from(std::io::ErrorKind::OutOfMemory));
        let mut out = String::new();
        // Only a head start: the text still grows if the sample ran short.
        out.try_reserve(expect.min(cap)).map_err(no_room)?;
        let mut buf = Vec::new();
        let mut put = |id: u32, out: &mut String| {
            reader.read(self, id, &mut buf);
            for k in 0..cols.len() {
                if k > 0 {
                    out.push(sep);
                }
                field(reader.get(&buf, k), out);
            }
            out.push_str("\r\n");
            if out.len() > cap {
                return Err(Error::Invalid(format!(
                    "this is more than {} MB of text, too large to copy: copy it to a new tab, or export it to a file",
                    cap >> 20
                )));
            }
            Ok(())
        };
        if let Some(id) = title {
            put(id, &mut out)?;
        }
        let mut since = 0u64;
        let data = self
            .scope_ids(scope, rows)
            .filter(|&id| id != title || id.is_none());
        for id in data.take(take) {
            let id = id.ok_or(Error::OutOfRange)?;
            if Some(id) != title {
                if out.capacity() - out.len() < 1 << 20 {
                    out.try_reserve(CHUNK).map_err(no_room)?;
                }
                put(id, &mut out)?;
            }
            since += 1;
            if since == COPY_STEP {
                progress.step(since)?;
                since = 0;
            }
        }
        progress.step(since)?;
        Ok(out)
    }

    /// A new, unsaved comma-separated document holding the rows `scope`
    /// takes of `rows` (ranges of shown row numbers) and the columns `cols`,
    /// in that order, with the columns' types and protection. With `header`
    /// the title row comes first. Cancel stops it with [`Error::Cancelled`]
    /// and nothing kept.
    pub fn copy_scoped(
        &self,
        scope: RowScope,
        rows: &[Range<u64>],
        cols: &[u32],
        header: bool,
        progress: &Progress,
    ) -> Result<Document, Error> {
        self.scoped_table(scope, rows, cols, header, progress, usize::MAX)
    }

    /// The title row and first `take` rows of the cells `scope` and `cols`
    /// pick from the whole table: enough for a preview, whatever its size.
    pub fn scoped_head(
        &self,
        scope: RowScope,
        cols: &[u32],
        header: bool,
        take: usize,
    ) -> Result<Document, Error> {
        let rows = std::slice::from_ref(&WHOLE);
        self.scoped_table(scope, rows, cols, header, &Progress::new(), take)
    }

    fn scoped_table(
        &self,
        scope: RowScope,
        rows: &[Range<u64>],
        cols: &[u32],
        header: bool,
        progress: &Progress,
        take: usize,
    ) -> Result<Document, Error> {
        let dialect = Dialect::new(b',', Some(b'"'))?;
        let field = |v: &str, out: &mut String| scan::write_field(v, dialect, out);
        let all = usize::MAX;
        let out = self.scoped_lines(scope, rows, cols, header, progress, ',', field, all, take)?;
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
        let protected: Vec<u32> = (0u32..)
            .zip(cols)
            .filter(|&(_, &c)| self.is_protected(c))
            .map(|(k, _)| k)
            .collect();
        doc.set_protected(&protected);
        doc.mark_modified();
        progress.step(0)?;
        Ok(doc)
    }
}
