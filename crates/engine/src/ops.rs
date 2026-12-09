//! Cell and column operations of Milestone 4b: block writes (paste and
//! Paste Special), fill (copy and series), data edges (Ctrl+arrow), split and
//! merge columns, and sorting columns by their header. Each is planned under
//! a read lock and applied as one undo step.

use std::borrow::Cow;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::areas::Area;
use crate::document::{Document, Edit, Progress, Step, MAX_EDIT_COL};
use crate::fill::{format_number, FillMode, FillOrder, OrderBook, OrderMatch, Series};
use crate::value::{self, ReadOptions};
use crate::Error;

/// Most cells one block write or fill may change: only an overflow ceiling
/// (the app refuses a change that free memory cannot hold).
pub const MAX_BLOCK_CELLS: u64 = 200_000_000;
/// Most text one operation may create.
pub const MAX_BLOCK_BYTES: usize = 2 << 30;
/// Longest cell an operation may create (bytes).
pub const MAX_CELL_BYTES: usize = 32 << 20;
/// Most columns a split may add.
pub const MAX_NEW_COLS: u32 = 1_000;
/// Longest separator.
pub const MAX_SEPARATOR_CHARS: usize = 1_000;
/// Rows per parallel chunk.
pub(crate) const CHUNK: usize = 1 << 15;

/// Reads a set of logical columns of a row (in the order asked).
pub(crate) struct Cols {
    wanted: Vec<u32>,
    slot: Vec<Option<usize>>,
}

impl Cols {
    pub(crate) fn new(d: &Document, cols: &[u32]) -> Cols {
        let mut wanted: Vec<u32> = cols.iter().filter_map(|&c| d.phys(c)).collect();
        wanted.sort_unstable();
        wanted.dedup();
        let slot = cols
            .iter()
            .map(|&c| d.phys(c).map(|p| wanted.binary_search(&p).expect("listed")))
            .collect();
        Cols { wanted, slot }
    }

    /// Read row `id` into `buf`.
    pub(crate) fn read<'a>(&self, d: &'a Document, id: u32, buf: &mut Vec<Cow<'a, str>>) {
        d.read_cells(id, &self.wanted, buf);
    }

    /// Where each asked column sits in the buffer [`Cols::read`] fills.
    pub(crate) fn slots(&self) -> &[Option<usize>] {
        &self.slot
    }

    /// The `k`th asked column's text after [`Cols::read`].
    pub(crate) fn get<'b>(&self, buf: &'b [Cow<'_, str>], k: usize) -> &'b str {
        self.slot[k].map_or("", |s| &buf[s])
    }
}

pub(crate) fn check_cols(d: &Document, cols: &[u32]) -> Result<(), Error> {
    if cols.iter().any(|&c| c >= d.col_count()) {
        return Err(Error::OutOfRange);
    }
    Ok(())
}

pub(crate) fn check_separator(sep: &str) -> Result<(), Error> {
    if sep.chars().count() > MAX_SEPARATOR_CHARS {
        return Err(Error::Invalid(format!(
            "the separator can be at most {MAX_SEPARATOR_CHARS} characters"
        )));
    }
    Ok(())
}

/// Planned cell changes by logical column, applied as one undo step.
#[derive(Debug)]
pub struct CellPlan {
    pub(crate) revision: u64,
    /// Changed cells by row id: (logical column, new text).
    pub(crate) changes: Vec<(u32, Vec<(u32, String)>)>,
    /// Rows added at the end, by logical column.
    pub(crate) append: Vec<Vec<String>>,
    /// Cells that change.
    pub cells: u64,
    /// The table has at least this many columns afterwards (join).
    pub(crate) grow_to: Option<u32>,
    /// Cells left alone (Paste Special: not a number, division by zero).
    pub skipped: u64,
    /// Rows a filter or hiding kept out between the first and last row
    /// written (left as they were).
    pub hidden_rows: u64,
    /// Fill: the custom order it followed, by name.
    pub order: Option<String>,
}

impl Document {
    /// Rows hidden (by a filter or by hand) between shown rows `rows`.
    pub fn hidden_between(&self, rows: std::ops::Range<u64>) -> u64 {
        if !self.is_filtered() || rows.end <= rows.start + 1 {
            return 0;
        }
        match (self.row_number(rows.start), self.row_number(rows.end - 1)) {
            (Some(a), Some(b)) => (b - a + 1).saturating_sub(rows.end - rows.start),
            _ => 0,
        }
    }
}

impl CellPlan {
    /// The plan without its cells in columns `skip` (hidden columns).
    pub(crate) fn without_cols(mut self, skip: &[u32]) -> CellPlan {
        if skip.is_empty() {
            return self;
        }
        // Sorted once: a wide file can have hundreds of hidden columns.
        let mut skip = skip.to_vec();
        skip.sort_unstable();
        skip.dedup();
        let mut removed = 0u64;
        for (_, cells) in &mut self.changes {
            let before = cells.len();
            cells.retain(|(c, _)| skip.binary_search(c).is_err());
            removed += (before - cells.len()) as u64;
        }
        self.changes.retain(|(_, c)| !c.is_empty());
        self.cells = self.cells.saturating_sub(removed);
        self
    }

    /// The number of columns the table needs for this plan.
    pub fn widest(&self) -> u32 {
        self.changes
            .iter()
            .flat_map(|(_, c)| c.iter().map(|x| x.0 + 1))
            .chain(self.append.iter().map(|r| r.len() as u32))
            .chain(self.grow_to)
            .max()
            .unwrap_or(0)
    }

    pub(crate) fn new(d: &Document) -> CellPlan {
        CellPlan {
            revision: d.revision(),
            changes: Vec::new(),
            append: Vec::new(),
            cells: 0,
            skipped: 0,
            hidden_rows: 0,
            order: None,
            grow_to: None,
        }
    }
}

/// Paste Special arithmetic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PasteOp {
    #[default]
    None,
    Add,
    Subtract,
    Multiply,
    Divide,
}

/// Where and how to paste a block of text.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PasteSpec {
    /// Top-left shown row and column.
    pub row: u64,
    pub col: u32,
    pub op: PasteOp,
    /// Blank pasted cells leave the cell under them alone.
    pub skip_blanks: bool,
    /// Rows become columns.
    pub transpose: bool,
    pub read: ReadOptions,
    /// Columns the paste passes over (hidden ones): pasted columns go to
    /// the next columns not listed, as pasted rows go to the next shown rows.
    pub skip_cols: Vec<u32>,
    /// A paste taller than the shown rows left stops at the last shown row
    /// (the rest is left out) instead of adding the rest as new rows.
    pub stop_at_end: bool,
    /// The size of the selection pasted into (0: none): a block that fits it
    /// a whole number of times, down or across, repeats to fill it.
    pub fill_rows: u64,
    pub fill_cols: u32,
}

impl PasteSpec {
    /// How many times a `height` x `width` block goes down and across.
    pub fn repeats(&self, height: u64, width: u64) -> (u64, u64) {
        let times = |into: u64, size: u64| {
            if size > 0 && into >= size && into % size == 0 {
                into / size
            } else {
                1
            }
        };
        (
            times(self.fill_rows, height),
            times(u64::from(self.fill_cols), width),
        )
    }
}

/// `grid` (`width` cells a row, short rows padded) `across` times side by
/// side and `down` times one under the other.
fn repeat_grid(grid: Vec<Vec<String>>, width: usize, down: u64, across: u64) -> Vec<Vec<String>> {
    let block: Vec<Vec<String>> = grid
        .into_iter()
        .map(|mut line| {
            line.resize(width, String::new());
            let mut wide = Vec::with_capacity(width * across as usize);
            for _ in 1..across {
                wide.extend_from_slice(&line);
            }
            wide.append(&mut line);
            wide
        })
        .collect();
    let height = block.len() * down as usize;
    let mut out = Vec::with_capacity(height);
    for _ in 1..down {
        out.extend_from_slice(&block);
    }
    out.extend(block);
    out
}

enum Outcome {
    Write(String),
    Keep,
    Skip,
}

fn combine(dest: &str, src: &str, op: PasteOp, read: ReadOptions) -> Outcome {
    if op == PasteOp::None {
        return Outcome::Write(src.to_string());
    }
    if src.trim().is_empty() {
        return Outcome::Keep;
    }
    // Arithmetic leaves the cell alone when the pasted cell is not a number
    // (review note M4b-4: text must not replace the number underneath).
    let Some(s) = crate::coltype::Reader::plain(read).number(src) else {
        return Outcome::Skip;
    };
    let d = if dest.trim().is_empty() {
        0.0
    } else {
        match crate::coltype::Reader::plain(read).number(dest) {
            Some(d) => d,
            None => return Outcome::Skip,
        }
    };
    let v = match op {
        PasteOp::Add => d + s,
        PasteOp::Subtract => d - s,
        PasteOp::Multiply => d * s,
        PasteOp::Divide if s == 0.0 => return Outcome::Skip,
        PasteOp::Divide => d / s,
        PasteOp::None => s,
    };
    if !v.is_finite() {
        return Outcome::Skip;
    }
    Outcome::Write(format_number(v, read.decimal_comma))
}

/// How many rows [`parse_tsv`] would give for this clipboard text (UTF-16),
/// and how many cells its widest row has, without building them.
pub fn tsv_shape(units: &[u16]) -> (u64, u64) {
    let (mut rows, mut widest, mut width) = (0u64, 0u64, 0u64);
    // `filled`: the cell being read holds something.
    let (mut at_start, mut quoted, mut filled) = (true, false, false);
    let mut i = 0;
    while i < units.len() {
        let (u, next) = (units[i], units.get(i + 1).copied());
        i += 1;
        if quoted {
            if u != u16::from(b'"') {
                filled = true;
            } else if next == Some(u) {
                i += 1;
                filled = true;
            } else {
                quoted = false;
            }
            continue;
        }
        match u {
            0x22 if at_start => (quoted, at_start) = (true, false),
            0x09 => {
                width += 1;
                (at_start, filled) = (true, false);
            }
            0x0D | 0x0A => {
                if u == 0x0D && next == Some(0x0A) {
                    i += 1;
                }
                rows += 1;
                widest = widest.max(width + 1);
                width = 0;
                (at_start, filled) = (true, false);
            }
            _ => (at_start, filled) = (false, true),
        }
    }
    // A last line with no line break.
    if filled || width > 0 || quoted {
        rows += 1;
        widest = widest.max(width + 1);
    }
    (rows, widest)
}

/// Tab-separated text as the clipboard holds it: tabs between cells, line
/// breaks between rows, `"` quoting for cells with tabs, quotes or line
/// breaks (doubled `""` inside). A last empty line is dropped.
pub fn parse_tsv(text: &str, max_cells: u64) -> Result<Vec<Vec<String>>, Error> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut cells = 0u64;
    let mut chars = text.chars().peekable();
    let mut at_start = true;
    let mut quoted = false;
    let too_many = || Error::Invalid(format!("at most {max_cells} cells can be pasted at once"));
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cell.push('"');
                } else {
                    quoted = false;
                }
            } else {
                cell.push(c);
            }
            continue;
        }
        match c {
            '"' if at_start => {
                quoted = true;
                at_start = false;
            }
            '\t' => {
                row.push(std::mem::take(&mut cell));
                cells += 1;
                at_start = true;
            }
            '\r' | '\n' => {
                if c == '\r' && chars.peek() == Some(&'\n') {
                    chars.next();
                }
                row.push(std::mem::take(&mut cell));
                cells += 1;
                rows.push(std::mem::take(&mut row));
                at_start = true;
            }
            _ => {
                cell.push(c);
                at_start = false;
            }
        }
        if cells > max_cells {
            return Err(too_many());
        }
    }
    if !cell.is_empty() || !row.is_empty() || quoted {
        row.push(cell);
        rows.push(row);
        cells += 1;
    }
    if cells > max_cells {
        return Err(too_many());
    }
    Ok(rows)
}

/// Which way Ctrl+arrow (and fill) goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dir {
    Up,
    #[default]
    Down,
    Left,
    Right,
}

/// A fill: the starting block and how far to extend it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FillSpec {
    /// Starting block (shown rows).
    pub row: u64,
    pub col: u32,
    pub rows: u64,
    pub cols: u32,
    pub dir: Dir,
    /// Rows (or columns) to fill beyond the block.
    pub count: u64,
    pub mode: FillMode,
    pub read: ReadOptions,
    /// Columns left as they are (hidden ones).
    pub skip_cols: Vec<u32>,
    /// Custom orders an automatic fill may follow (only the ones it uses
    /// travel with it, so a recipe holds their items).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub orders: Vec<FillOrder>,
    /// The app puts the user's saved orders this fill follows into `orders`
    /// before it runs ([`Document::fill_orders_used`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub saved_orders: bool,
}

/// How to split a column.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SplitColumn {
    pub col: u32,
    pub separator: String,
    /// At most this many parts (0: no limit); the last part keeps the rest.
    pub max_parts: u32,
    /// Keep the column and put every part in new columns.
    pub keep_original: bool,
    pub trim: bool,
    /// The first row holds titles: new columns get "title 2", ...
    pub keep_first: bool,
    pub mode: SplitMode,
    /// Character positions to split at (from 1), for [`SplitMode::Positions`].
    pub positions: Vec<u32>,
}

/// Where a column is split.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitMode {
    /// At each `separator`.
    #[default]
    Text,
    /// At the last `separator` only (two parts).
    Last,
    /// At any of the characters in `separator`.
    Any,
    /// At fixed character positions.
    Positions,
    /// Where letters meet digits ("AB12" → "AB", "12").
    LettersDigits,
}

/// The parts of `v` for a split (`None`: nothing to split).
pub(crate) fn split_parts<'a>(v: &'a str, spec: &SplitColumn, cap: usize) -> Option<Vec<&'a str>> {
    let sep = spec.separator.as_str();
    let parts: Vec<&str> = match spec.mode {
        SplitMode::Text => {
            if !v.contains(sep) {
                return None;
            }
            v.splitn(cap, sep).collect()
        }
        SplitMode::Last => {
            let (a, b) = v.rsplit_once(sep)?;
            vec![a, b]
        }
        SplitMode::Any => {
            let set: Vec<char> = sep.chars().collect();
            if !v.contains(set.as_slice()) {
                return None;
            }
            v.splitn(cap, set.as_slice()).collect()
        }
        SplitMode::Positions => {
            let mut cuts: Vec<usize> = Vec::new();
            for &p in &spec.positions {
                if p == 0 {
                    continue;
                }
                if let Some((i, _)) = v.char_indices().nth(p as usize) {
                    cuts.push(i);
                }
            }
            cuts.sort_unstable();
            cuts.dedup();
            if cuts.is_empty() {
                return None;
            }
            cuts.truncate(cap.saturating_sub(1));
            let mut out = Vec::with_capacity(cuts.len() + 1);
            let mut last = 0;
            for c in cuts {
                out.push(&v[last..c]);
                last = c;
            }
            out.push(&v[last..]);
            out
        }
        SplitMode::LettersDigits => {
            let mut out = Vec::new();
            let mut start = 0;
            let mut prev: Option<bool> = None;
            for (i, c) in v.char_indices() {
                let kind = if c.is_ascii_digit() {
                    Some(true)
                } else if c.is_alphabetic() {
                    Some(false)
                } else {
                    None
                };
                if let (Some(k), Some(p)) = (kind, prev) {
                    if k != p && out.len() + 1 < cap {
                        out.push(&v[start..i]);
                        start = i;
                    }
                }
                if kind.is_some() {
                    prev = kind;
                }
            }
            if out.is_empty() {
                return None;
            }
            out.push(&v[start..]);
            out
        }
    };
    Some(parts)
}

/// How to merge neighbouring columns.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MergeColumns {
    pub col: u32,
    /// Columns merged, at least 2.
    pub count: u32,
    pub separator: String,
    pub skip_blanks: bool,
}

/// Column layout change plus cell changes, as one undo step.
#[derive(Debug)]
pub struct ColPlan {
    pub(crate) revision: u64,
    /// New columns: (logical position, how many).
    pub(crate) insert: Option<(u32, u32)>,
    /// Cell changes by row id: (logical column after the insert, text).
    pub(crate) changes: Vec<(u32, Vec<(u32, String)>)>,
    /// Logical columns removed after the changes, `(at, count)`, last first.
    pub(crate) remove: Vec<(u32, u32)>,
    /// A new order of every column (sort columns), as old logical numbers.
    pub(crate) order: Option<Vec<u32>>,
    pub cells: u64,
    /// Columns added (split) or removed (merge, blanks).
    pub cols: u32,
    /// The new columns replace the removed ones, emptied (a quick clear).
    pub(crate) swap: bool,
}

impl ColPlan {
    pub(crate) fn new(d: &Document) -> ColPlan {
        ColPlan {
            revision: d.revision(),
            insert: None,
            changes: Vec::new(),
            remove: Vec::new(),
            order: None,
            cells: 0,
            cols: 0,
            swap: false,
        }
    }

    /// Removing these logical columns (any order), last first, in runs.
    pub(crate) fn remove_cols(&mut self, mut cols: Vec<u32>) {
        cols.sort_unstable();
        cols.dedup();
        self.cols = cols.len() as u32;
        let mut runs: Vec<(u32, u32)> = Vec::new();
        for c in cols {
            match runs.last_mut() {
                Some((s, n)) if *s + *n == c => *n += 1,
                _ => runs.push((c, 1)),
            }
        }
        runs.reverse();
        self.remove = runs;
    }

    /// The plan adds columns (`cols` of them).
    pub fn is_grow(&self) -> bool {
        self.insert.is_some()
    }

    /// Nothing would change.
    pub fn is_empty(&self) -> bool {
        self.insert.is_none()
            && self.changes.is_empty()
            && self.remove.is_empty()
            && self.order.is_none()
    }
}

impl Document {
    /// Shown rows `first..` as a range (`keep_first` leaves out the title row).
    pub(crate) fn data_rows(&self, keep_first: bool) -> std::ops::Range<u64> {
        let n = self.row_count();
        u64::from(keep_first && n > 0).min(n)..n
    }

    /// Run `f` over shown rows `rows` in parallel chunks, in order.
    pub(crate) fn par_rows<'a, T: Send>(
        &'a self,
        rows: std::ops::Range<u64>,
        progress: &Progress,
        f: impl Fn(u64, u32, &mut Vec<Cow<'a, str>>) -> Result<Option<T>, Error> + Sync,
    ) -> Result<Vec<T>, Error> {
        let (r0, r1) = (rows.start, rows.end);
        progress.start(r1.saturating_sub(r0));
        let chunks = (r1.saturating_sub(r0) as usize).div_ceil(CHUNK);
        let parts: Vec<Vec<T>> = (0..chunks)
            .into_par_iter()
            .map(|c| -> Result<Vec<T>, Error> {
                let s = r0 + (c * CHUNK) as u64;
                let e = (s + CHUNK as u64).min(r1);
                let mut out = Vec::new();
                let mut buf = Vec::new();
                for r in s..e {
                    let id = self.id_at(r).ok_or(Error::OutOfRange)?;
                    if let Some(t) = f(r, id, &mut buf)? {
                        out.push(t);
                    }
                }
                progress.step(e - s)?;
                Ok(out)
            })
            .collect::<Result<_, _>>()?;
        Ok(parts.into_iter().flatten().collect())
    }

    /// [`Document::par_all_rows`] reading each row's `reader` columns, and
    /// with `near` the rows above and below too (from `from`; none past the
    /// ends). Each row is read once: a chunk slides over its rows.
    #[allow(clippy::type_complexity)]
    pub(crate) fn par_all_rows_near<'a, T: Send>(
        &'a self,
        from: u64,
        reader: &Cols,
        near: bool,
        progress: &Progress,
        f: impl Fn(
                u64,
                u32,
                &[Cow<'a, str>],
                Option<&[Cow<'a, str>]>,
                Option<&[Cow<'a, str>]>,
            ) -> Result<Option<T>, Error>
            + Sync,
    ) -> Result<Vec<T>, Error> {
        let total = self.total_rows();
        self.par_near(from..total, false, reader, near, progress, f)
    }

    /// Like [`Document::par_all_rows_near`] over shown rows `rows`: PREV and NEXT are
    /// the shown rows above and below (none past `rows`' ends). `f` gets
    /// the shown row.
    #[allow(clippy::type_complexity)]
    pub(crate) fn par_rows_near<'a, T: Send>(
        &'a self,
        rows: std::ops::Range<u64>,
        reader: &Cols,
        near: bool,
        progress: &Progress,
        f: impl Fn(
                u64,
                u32,
                &[Cow<'a, str>],
                Option<&[Cow<'a, str>]>,
                Option<&[Cow<'a, str>]>,
            ) -> Result<Option<T>, Error>
            + Sync,
    ) -> Result<Vec<T>, Error> {
        self.par_near(rows, true, reader, near, progress, f)
    }

    #[allow(clippy::type_complexity)]
    fn par_near<'a, T: Send>(
        &'a self,
        rows: std::ops::Range<u64>,
        shown: bool,
        reader: &Cols,
        near: bool,
        progress: &Progress,
        f: impl Fn(
                u64,
                u32,
                &[Cow<'a, str>],
                Option<&[Cow<'a, str>]>,
                Option<&[Cow<'a, str>]>,
            ) -> Result<Option<T>, Error>
            + Sync,
    ) -> Result<Vec<T>, Error> {
        let (from, total) = (rows.start, rows.end);
        progress.start(total.saturating_sub(from));
        let chunks = (total.saturating_sub(from) as usize).div_ceil(CHUNK);
        let parts: Vec<Vec<T>> = (0..chunks)
            .into_par_iter()
            .map(|c| -> Result<Vec<T>, Error> {
                let s = from + (c * CHUNK) as u64;
                let e = (s + CHUNK as u64).min(total);
                let mut out = Vec::new();
                let (mut prev, mut cur, mut next) = (Vec::new(), Vec::new(), Vec::new());
                let id_of = |p: u64| {
                    if shown {
                        self.id_at(p)
                    } else {
                        self.doc_id_at(p)
                    }
                    .ok_or(Error::OutOfRange)
                };
                let mut has_prev = false;
                if near && s > from {
                    reader.read(self, id_of(s - 1)?, &mut prev);
                    has_prev = true;
                }
                if near && s < e {
                    reader.read(self, id_of(s)?, &mut cur);
                }
                for p in s..e {
                    let id = id_of(p)?;
                    let has_next = near && p + 1 < total;
                    if near {
                        if has_next {
                            reader.read(self, id_of(p + 1)?, &mut next);
                        }
                    } else {
                        reader.read(self, id, &mut cur);
                    }
                    if let Some(t) = f(
                        p,
                        id,
                        &cur,
                        has_prev.then_some(prev.as_slice()),
                        has_next.then_some(next.as_slice()),
                    )? {
                        out.push(t);
                    }
                    if near {
                        std::mem::swap(&mut prev, &mut cur);
                        std::mem::swap(&mut cur, &mut next);
                        has_prev = true;
                    }
                }
                progress.step(e - s)?;
                Ok(out)
            })
            .collect::<Result<_, _>>()?;
        Ok(parts.into_iter().flatten().collect())
    }

    /// Like [`Document::par_rows`] over every row in document order (shown
    /// or hidden): for column-layout changes, which affect every row.
    pub(crate) fn par_all_rows<'a, T: Send>(
        &'a self,
        from: u64,
        progress: &Progress,
        f: impl Fn(u64, u32, &mut Vec<Cow<'a, str>>) -> Result<Option<T>, Error> + Sync,
    ) -> Result<Vec<T>, Error> {
        let total = self.total_rows();
        progress.start(total.saturating_sub(from));
        let chunks = (total.saturating_sub(from) as usize).div_ceil(CHUNK);
        let parts: Vec<Vec<T>> = (0..chunks)
            .into_par_iter()
            .map(|c| -> Result<Vec<T>, Error> {
                let s = from + (c * CHUNK) as u64;
                let e = (s + CHUNK as u64).min(total);
                let mut out = Vec::new();
                let mut buf = Vec::new();
                for p in s..e {
                    let id = self.doc_id_at(p).ok_or(Error::OutOfRange)?;
                    if let Some(t) = f(p, id, &mut buf)? {
                        out.push(t);
                    }
                }
                progress.step(e - s)?;
                Ok(out)
            })
            .collect::<Result<_, _>>()?;
        Ok(parts.into_iter().flatten().collect())
    }

    // ---- paste ----

    /// Plan pasting `grid` (rows of cells) at `spec.row`/`spec.col`. Rows
    /// past the end are added. With a filter on, pasted rows go to the next
    /// shown rows.
    pub fn plan_paste(
        &self,
        spec: &PasteSpec,
        grid: Vec<Vec<String>>,
        progress: &Progress,
    ) -> Result<CellPlan, Error> {
        self.ready_for_bulk()?;
        let grid = if spec.transpose {
            transpose(grid)
        } else {
            grid
        };
        let wide = grid.iter().map(Vec::len).max().unwrap_or(0);
        let (down, across) = spec.repeats(grid.len() as u64, wide as u64);
        let height = (grid.len() as u64).saturating_mul(down);
        let width = (wide as u64).saturating_mul(across);
        if height.saturating_mul(width) > MAX_BLOCK_CELLS {
            return Err(Error::Invalid(format!(
                "at most {MAX_BLOCK_CELLS} cells can be pasted at once"
            )));
        }
        if width > u64::from(MAX_EDIT_COL) + 1 {
            return Err(Error::OutOfRange);
        }
        let width = width as u32;
        let grid = if down > 1 || across > 1 {
            repeat_grid(grid, wide, down, across)
        } else {
            grid
        };
        // Pasted column k goes to the k-th column from the paste point that
        // is not skipped (a hidden column is passed over).
        let mut cols: Vec<u32> = Vec::with_capacity(width as usize);
        let mut c = spec.col as u64;
        while cols.len() < width as usize {
            if c > MAX_EDIT_COL as u64 {
                return Err(Error::OutOfRange);
            }
            if !spec.skip_cols.contains(&(c as u32)) {
                cols.push(c as u32);
            }
            c += 1;
        }
        let n = self.row_count();
        if spec.row > n {
            return Err(Error::OutOfRange);
        }
        let reader = Cols::new(self, &cols);
        let mut plan = CellPlan::new(self);
        let inside = (n - spec.row).min(height);
        let needs_dest = spec.op != PasteOp::None;
        type Row = (u32, Vec<(u32, String)>, u64, u64);
        let rows: Vec<Row> =
            self.par_rows(spec.row..spec.row + inside, progress, |r, id, buf| {
                let line = &grid[(r - spec.row) as usize];
                if needs_dest {
                    reader.read(self, id, buf);
                }
                let (mut cells, mut skipped) = (Vec::new(), 0u64);
                for (k, src) in line.iter().enumerate() {
                    if spec.skip_blanks && src.is_empty() {
                        continue;
                    }
                    let dest = if needs_dest { reader.get(buf, k) } else { "" };
                    match combine(dest, src, spec.op, spec.read) {
                        Outcome::Write(v) => {
                            if !needs_dest || v != dest {
                                cells.push((cols[k], v));
                            }
                        }
                        Outcome::Keep => {}
                        Outcome::Skip => skipped += 1,
                    }
                }
                let c = cells.len() as u64;
                Ok((!cells.is_empty() || skipped > 0).then_some((id, cells, c, skipped)))
            })?;
        plan.hidden_rows = self.hidden_between(spec.row..spec.row + inside);
        for (id, cells, c, s) in rows {
            plan.cells += c;
            plan.skipped += s;
            if !cells.is_empty() {
                plan.changes.push((id, cells));
            }
        }
        if spec.stop_at_end {
            return Ok(plan);
        }
        for line in grid.into_iter().skip(inside as usize) {
            let wide = line.len().min(cols.len());
            let mut row = vec![
                String::new();
                cols.get(wide.wrapping_sub(1))
                    .map_or(0, |&c| c as usize + 1)
            ];
            for (k, src) in line.into_iter().enumerate() {
                if let Outcome::Write(v) = combine("", &src, spec.op, spec.read) {
                    plan.cells += u64::from(!v.is_empty());
                    row[cols[k] as usize] = v;
                }
            }
            plan.append.push(row);
        }
        Ok(plan)
    }

    /// Apply a [`CellPlan`] as one undo step. Fails with
    /// [`Error::Changed`] if the document changed since it was planned.
    pub fn apply_cells(&mut self, plan: CellPlan) -> Result<(), Error> {
        if plan.revision != self.revision() {
            return Err(Error::Changed);
        }
        self.ready_for_bulk()?;
        let widest = plan
            .changes
            .iter()
            .flat_map(|(_, c)| c.iter().map(|x| x.0 + 1))
            .chain(plan.append.iter().map(|r| r.len() as u32))
            .chain(plan.grow_to)
            .max()
            .unwrap_or(0);
        let grow = if widest > 0 && self.phys(widest - 1).is_none() {
            let have = self.col_count();
            Some((have, self.new_col_ids(widest - have)?))
        } else {
            None
        };
        let phys = |d: &Document, c: u32| match d.phys(c) {
            Some(p) => p,
            None => {
                let (base, ids) = grow.as_ref().expect("grown to the widest column");
                ids[(c - base) as usize]
            }
        };
        let changes = plan
            .changes
            .into_iter()
            .map(|(id, cells)| {
                (
                    id,
                    cells.into_iter().map(|(c, v)| (phys(self, c), v)).collect(),
                )
            })
            .collect();
        let states = self.patch_states(changes)?;
        self.only_protected(states.is_empty() && plan.append.is_empty())?;
        let first = self.new_row_ids(plan.append.len() as u32)?;
        let append = plan
            .append
            .into_iter()
            .enumerate()
            .map(|(i, r)| {
                (
                    first + i as u32,
                    Some(Edit::Full(self.to_physical(r, grow.as_ref()))),
                )
            })
            .collect();
        self.push_step(Step {
            col_insert: grow,
            states,
            append,
            ..Default::default()
        });
        Ok(())
    }

    // ---- blocks of cells: read, fill, move ----

    /// The text of shown rows `rows` (past the end: left out) in columns
    /// `cols`, exactly as held.
    pub fn read_block(
        &self,
        rows: std::ops::Range<u64>,
        cols: &[u32],
        progress: &Progress,
    ) -> Result<Vec<Vec<String>>, Error> {
        self.ready_for_bulk()?;
        let end = rows.end.min(self.row_count());
        let reader = Cols::new(self, cols);
        self.par_rows(rows.start.min(end)..end, progress, |_, id, buf| {
            reader.read(self, id, buf);
            Ok(Some(
                (0..cols.len())
                    .map(|k| reader.get(buf, k).to_string())
                    .collect(),
            ))
        })
    }

    /// Plan writing `value` into every cell of the blocks (each cell once),
    /// leaving columns `skip` (hidden ones) as they are.
    pub fn plan_fill_areas(
        &self,
        areas: &[Area],
        value: &str,
        skip: &[u32],
        progress: &Progress,
    ) -> Result<CellPlan, Error> {
        self.ready_for_bulk()?;
        let parts = crate::areas::disjoint(areas);
        let (n, mut total, mut lines) = (self.row_count(), 0u64, 0u64);
        for a in &parts {
            total = total.saturating_add(a.cells());
            lines = lines.saturating_add(a.rows);
            if a.row.checked_add(a.rows).is_none_or(|e| e > n)
                || u64::from(a.col) + u64::from(a.cols) > u64::from(MAX_EDIT_COL) + 1
            {
                return Err(Error::OutOfRange);
            }
        }
        if total > MAX_BLOCK_CELLS {
            return Err(Error::Invalid(format!(
                "at most {MAX_BLOCK_CELLS} cells can be filled at once"
            )));
        }
        let mut hid = skip.to_vec();
        hid.sort_unstable();
        progress.start(lines);
        // Blocks that do not overlap may still share rows: one entry a row.
        let mut by_row: std::collections::BTreeMap<u64, Vec<(u32, String)>> = Default::default();
        for a in &parts {
            let cols: Vec<u32> = (a.col..a.col + a.cols)
                .filter(|c| hid.binary_search(c).is_err())
                .collect();
            if cols.is_empty() {
                continue;
            }
            for r in a.row..a.row + a.rows {
                by_row
                    .entry(r)
                    .or_default()
                    .extend(cols.iter().map(|&c| (c, value.to_string())));
                if r % CHUNK as u64 == 0 {
                    progress.step(0)?;
                }
            }
            progress.step(a.rows)?;
        }
        let mut plan = CellPlan::new(self);
        plan.changes.reserve(by_row.len());
        for (r, cells) in by_row {
            plan.cells += cells.len() as u64;
            plan.changes
                .push((self.id_at(r).ok_or(Error::OutOfRange)?, cells));
        }
        Ok(plan)
    }

    /// Plan moving (or, with `copy`, copying) block `from` so its top-left
    /// cell lands on (`to_row`, `to_col`). Both places must be in the table.
    pub fn plan_move_block(
        &self,
        from: Area,
        to_row: u64,
        to_col: u32,
        copy: bool,
        progress: &Progress,
    ) -> Result<CellPlan, Error> {
        self.ready_for_bulk()?;
        let Area {
            row,
            rows,
            col,
            cols,
        } = from;
        let (n, nc) = (self.row_count(), u64::from(self.col_count()));
        let fits = |r: u64, c: u32| {
            r.checked_add(rows).is_some_and(|e| e <= n) && u64::from(c) + u64::from(cols) <= nc
        };
        if !fits(row, col) || !fits(to_row, to_col) {
            return Err(Error::OutOfRange);
        }
        if from.cells() > MAX_BLOCK_CELLS {
            return Err(Error::Invalid(format!(
                "at most {MAX_BLOCK_CELLS} cells can be moved at once"
            )));
        }
        // Moving out of or into a protected column would lose or half-move
        // values: refused (a copy just skips them).
        if !copy
            && (col..col + cols)
                .chain(to_col..to_col + cols)
                .any(|c| self.is_protected(c))
        {
            return Err(Error::Invalid(
                "cells can't be moved out of or into a protected column (right-click its heading › Protect column to switch it off)".into(),
            ));
        }
        let wanted: Vec<u32> = (col..col + cols).collect();
        let block = self.read_block(row..row + rows, &wanted, progress)?;
        let bytes: usize = block.iter().flatten().map(String::len).sum();
        if bytes > MAX_BLOCK_BYTES {
            return Err(Error::Invalid(
                "the cells hold too much text to move at once".into(),
            ));
        }
        let (src, dst) = (row..row + rows, to_row..to_row + rows);
        // The rows written, each once.
        let (first, second) = if copy {
            (dst.clone(), None)
        } else if src.start <= dst.end && dst.start <= src.end {
            (src.start.min(dst.start)..src.end.max(dst.end), None)
        } else {
            (src.clone(), Some(dst.clone()))
        };
        let mut plan = CellPlan::new(self);
        for span in std::iter::once(first).chain(second) {
            let changed = self.par_rows(span, progress, |r, id, _| {
                let into = dst.contains(&r);
                let mut cells = Vec::new();
                if !copy && src.contains(&r) {
                    for c in col..col + cols {
                        if !(into && c >= to_col && c < to_col + cols) {
                            cells.push((c, String::new()));
                        }
                    }
                }
                if into {
                    let line = &block[(r - to_row) as usize];
                    cells.extend((to_col..).zip(line.iter().cloned()));
                }
                Ok((!cells.is_empty()).then_some((id, cells)))
            })?;
            plan.cells += changed.iter().map(|c| c.1.len() as u64).sum::<u64>();
            plan.changes.extend(changed);
        }
        Ok(plan)
    }

    // ---- fill ----

    /// The starting cells of each line of a fill: a column of the block
    /// going down or up, a row of it going across (without its hidden
    /// columns: across, a series counts only the shown columns, as down
    /// counts only the shown rows). The block must be in range.
    fn fill_starts(&self, spec: &FillSpec, progress: &Progress) -> Result<Vec<Vec<String>>, Error> {
        let vertical = matches!(spec.dir, Dir::Down | Dir::Up);
        let cols: Vec<u32> = (spec.col..spec.col + spec.cols).collect();
        let reader = Cols::new(self, &cols);
        let block: Vec<Vec<String>> =
            self.par_rows(spec.row..spec.row + spec.rows, progress, |_, id, buf| {
                reader.read(self, id, buf);
                Ok(Some(
                    (0..cols.len())
                        .map(|k| reader.get(buf, k).to_string())
                        .collect(),
                ))
            })?;
        let mut hid = spec.skip_cols.clone();
        hid.sort_unstable();
        hid.dedup();
        let hidden = |c: u32| hid.binary_search(&c).is_ok();
        let lines = if vertical { cols.len() } else { block.len() };
        Ok((0..lines)
            .map(|l| {
                if vertical {
                    block.iter().map(|r| r[l].clone()).collect()
                } else {
                    block[l]
                        .iter()
                        .zip(&cols)
                        .filter(|(_, &c)| !hidden(c))
                        .map(|(v, _)| v.clone())
                        .collect()
                }
            })
            .collect())
    }

    /// Which of `saved` (the user's custom orders) an automatic fill would
    /// follow, first used first, so that only those go with it (and into a
    /// recipe). Nothing for other fills.
    pub fn fill_orders_used(
        &self,
        spec: &FillSpec,
        saved: &OrderBook,
        progress: &Progress,
    ) -> Result<Vec<usize>, Error> {
        if saved.orders().is_empty() || !matches!(spec.mode, FillMode::Auto) {
            return Ok(Vec::new());
        }
        let rows_end = spec.row.checked_add(spec.rows).ok_or(Error::OutOfRange)?;
        let cols_end = spec.col.checked_add(spec.cols).ok_or(Error::OutOfRange)?;
        if spec.rows == 0
            || spec.cols == 0
            || rows_end > self.row_count()
            || cols_end > self.col_count()
        {
            return Err(Error::OutOfRange);
        }
        if spec.rows.saturating_mul(spec.cols as u64) > MAX_BLOCK_CELLS {
            return Err(Error::Invalid(format!(
                "at most {MAX_BLOCK_CELLS} cells can be filled at once"
            )));
        }
        let mut m = OrderMatch::with_book(saved);
        let mut used = Vec::new();
        for start in self.fill_starts(spec, progress)? {
            if let Some(j) = Series::new_with(&start, spec.mode, spec.read, &mut m)?.order() {
                if !used.contains(&j) {
                    used.push(j);
                }
            }
        }
        Ok(used)
    }

    /// Plan a fill from a starting block. Down/up go over shown rows and
    /// stop at the document's ends; right/left may add columns.
    pub fn plan_fill(&self, spec: &FillSpec, progress: &Progress) -> Result<CellPlan, Error> {
        self.ready_for_bulk()?;
        let n = self.row_count();
        let rows_end = spec.row.checked_add(spec.rows).ok_or(Error::OutOfRange)?;
        let cols_end = spec.col.checked_add(spec.cols).ok_or(Error::OutOfRange)?;
        if spec.rows == 0 || spec.cols == 0 || rows_end > n || cols_end > self.col_count() {
            return Err(Error::OutOfRange);
        }
        let vertical = matches!(spec.dir, Dir::Down | Dir::Up);
        // Cells to write, after clipping at the document's ends.
        let count = match spec.dir {
            Dir::Down => spec.count.min(n - rows_end),
            Dir::Up => spec.count.min(spec.row),
            Dir::Right => spec.count.min((MAX_EDIT_COL + 1 - cols_end) as u64),
            Dir::Left => spec.count.min(spec.col as u64),
        };
        let lines = if vertical {
            spec.cols as u64
        } else {
            spec.rows
        };
        let start_cells = spec.rows.saturating_mul(spec.cols as u64);
        if count.saturating_mul(lines) > MAX_BLOCK_CELLS || start_cells > MAX_BLOCK_CELLS {
            return Err(Error::Invalid(format!(
                "at most {MAX_BLOCK_CELLS} cells can be filled at once"
            )));
        }
        let mut plan = CellPlan::new(self);
        if count == 0 {
            return Ok(plan);
        }
        let cols: Vec<u32> = (spec.col..cols_end).collect();
        let mut hid = spec.skip_cols.clone();
        hid.sort_unstable();
        hid.dedup();
        let hidden = |c: u32| hid.binary_search(&c).is_ok();
        if !vertical && cols.iter().all(|&c| hidden(c)) {
            return Ok(plan);
        }
        let mut orders = OrderMatch::new(&spec.orders);
        let series: Vec<Series> = self
            .fill_starts(spec, progress)?
            .iter()
            .map(|start| Series::new_with(start, spec.mode, spec.read, &mut orders))
            .collect::<Result<_, _>>()?;
        plan.order = series
            .iter()
            .find_map(Series::order)
            .map(|j| spec.orders[j].name.clone());
        let made = std::sync::atomic::AtomicUsize::new(0);
        let too_much = || Error::Invalid("this fill would create too much text at once".into());
        // Position k (0-based) beyond the block, as a series index.
        let len = if vertical {
            spec.rows
        } else {
            cols.iter().filter(|&&c| !hidden(c)).count() as u64
        } as i64;
        let index = |k: u64| match spec.dir {
            Dir::Down | Dir::Right => len + k as i64,
            Dir::Up | Dir::Left => -1 - k as i64,
        };
        if vertical {
            let target = match spec.dir {
                Dir::Down => rows_end..rows_end + count,
                _ => spec.row - count..spec.row,
            };
            let rows: Vec<(u32, Vec<(u32, String)>)> =
                self.par_rows(target, progress, |r, id, _| {
                    let k = match spec.dir {
                        Dir::Down => r - rows_end,
                        _ => spec.row - 1 - r,
                    };
                    let mut cells = Vec::with_capacity(lines as usize);
                    for (l, s) in series.iter().enumerate() {
                        if let Some(v) = s.at(index(k)) {
                            if made.fetch_add(v.len(), std::sync::atomic::Ordering::Relaxed)
                                + v.len()
                                > MAX_BLOCK_BYTES
                            {
                                return Err(too_much());
                            }
                            cells.push((spec.col + l as u32, v));
                        }
                    }
                    Ok((!cells.is_empty()).then_some((id, cells)))
                })?;
            plan.cells = rows.iter().map(|r| r.1.len() as u64).sum();
            plan.changes = rows;
        } else {
            for (l, s) in series.iter().enumerate() {
                let id = self.id_at(spec.row + l as u64).ok_or(Error::OutOfRange)?;
                let mut cells = Vec::new();
                let mut step = 0u64;
                for k in 0..count {
                    let c = match spec.dir {
                        Dir::Right => cols_end + k as u32,
                        _ => spec.col - 1 - k as u32,
                    };
                    if hidden(c) {
                        continue;
                    }
                    let Some(v) = s.at(index(step)) else { break };
                    step += 1;
                    if made.fetch_add(v.len(), std::sync::atomic::Ordering::Relaxed) + v.len()
                        > MAX_BLOCK_BYTES
                    {
                        return Err(too_much());
                    }
                    cells.push((c, v));
                }
                plan.cells += cells.len() as u64;
                if !cells.is_empty() {
                    plan.changes.push((id, cells));
                }
            }
        }
        if vertical {
            let target = match spec.dir {
                Dir::Down => rows_end..rows_end + count,
                _ => spec.row - count..spec.row,
            };
            plan.hidden_rows = self.hidden_between(target);
        }
        Ok(plan.without_cols(&spec.skip_cols))
    }

    // ---- data edges ----

    fn cell_empty(&self, row: u64, col: u32) -> bool {
        let Some(p) = self.phys(col) else { return true };
        let Some(id) = self.id_at(row) else {
            return true;
        };
        let mut buf = Vec::new();
        self.read_cells(id, &[p], &mut buf);
        buf[0].is_empty()
    }

    /// The block of data around a cell, bounded by empty rows and columns
    /// (Excel's current region, what Ctrl+A selects first), as
    /// `(first row, last row, first column, last column)`. `None` when the
    /// cell is empty. Rows before `first` (a header row) are left out.
    pub fn current_region(
        &self,
        row: u64,
        col: u32,
        first: u64,
    ) -> Result<Option<(u64, u64, u32, u32)>, Error> {
        let n = self.row_count();
        let w = self.col_count();
        if row >= n || col >= w {
            return Err(Error::OutOfRange);
        }
        if row < first || self.cell_empty(row, col) {
            return Ok(None);
        }
        let (mut r0, mut r1, mut c0, mut c1) = (row, row, col, col);
        // Last row of the filled run starting at `r` in `c`, going down (or up).
        let run_end = |r: u64, c: u32, down: bool| -> u64 {
            if down {
                self.seek(r..n, false, c, true).map_or(n - 1, |e| e - 1)
            } else {
                self.seek(first..r + 1, true, c, true)
                    .map_or(first, |e| e + 1)
            }
        };
        // Which of columns c0..=c1 are filled in `row`, from one read of it.
        let filled = |row: u64, c0: u32, c1: u32| -> Vec<u32> {
            let Some(id) = self.id_at(row) else {
                return Vec::new();
            };
            let mut pairs: Vec<(u32, u32)> = (c0..=c1)
                .filter_map(|c| self.phys(c).map(|p| (p, c)))
                .collect();
            pairs.sort_unstable();
            pairs.dedup_by_key(|x| x.0);
            let wanted: Vec<u32> = pairs.iter().map(|x| x.0).collect();
            let mut buf = Vec::new();
            self.read_cells(id, &wanted, &mut buf);
            pairs
                .iter()
                .zip(buf.iter())
                .filter(|(_, v)| !v.is_empty())
                .map(|((_, c), _)| *c)
                .collect()
        };
        loop {
            let mut grew = false;
            if r1 + 1 < n {
                let below = r1 + 1;
                let mut to = r1;
                for c in filled(below, c0, c1) {
                    to = to.max(run_end(below, c, true));
                }
                if to > r1 {
                    r1 = to;
                    grew = true;
                }
            }
            if r0 > first {
                let above = r0 - 1;
                let mut to = r0;
                for c in filled(above, c0, c1) {
                    to = to.min(run_end(above, c, false));
                }
                if to < r0 {
                    r0 = to;
                    grew = true;
                }
            }
            // Columns grow in one step: one read of the rows so far tells
            // which columns outside the box have data; the next ones join up
            // to the first empty column on each side.
            if c0 > 0 || c1 + 1 < w {
                let outside: Vec<u32> = (0..c0).chain(c1 + 1..w).collect();
                let has = self.cols_with_data(r0..r1 + 1, &outside);
                let (b0, width) = (c0, c1 - c0 + 1);
                let filled = |c: u32| {
                    has[if c < b0 {
                        c as usize
                    } else {
                        (c - width) as usize
                    }]
                };
                while c1 + 1 < w && filled(c1 + 1) {
                    c1 += 1;
                    grew = true;
                }
                while c0 > 0 && filled(c0 - 1) {
                    c0 -= 1;
                    grew = true;
                }
            }
            if !grew {
                return Ok(Some((r0, r1, c0, c1)));
            }
        }
    }

    /// For each of the (logical) columns `cols`, whether any shown row in
    /// `rows` has data there, reading each row once.
    fn cols_with_data(&self, rows: std::ops::Range<u64>, cols: &[u32]) -> Vec<bool> {
        let mut pairs: Vec<(u32, usize)> = cols
            .iter()
            .enumerate()
            .filter_map(|(k, &c)| self.phys(c).map(|p| (p, k)))
            .collect();
        pairs.sort_unstable();
        let mut wanted: Vec<u32> = pairs.iter().map(|x| x.0).collect();
        wanted.dedup();
        let row_has = |r: u64| -> Vec<bool> {
            let mut has = vec![false; wanted.len()];
            if let Some(id) = self.id_at(r) {
                let mut buf = Vec::new();
                self.read_cells(id, &wanted, &mut buf);
                for (h, v) in has.iter_mut().zip(buf.iter()) {
                    *h = !v.is_empty();
                }
            }
            has
        };
        let by_phys = rows.into_par_iter().map(row_has).reduce(
            || vec![false; wanted.len()],
            |mut a, b| {
                for (x, y) in a.iter_mut().zip(b) {
                    *x |= y;
                }
                a
            },
        );
        let mut out = vec![false; cols.len()];
        for (p, k) in pairs {
            let i = wanted.binary_search(&p).expect("wanted");
            out[k] = by_phys[i];
        }
        out
    }

    /// First shown row in `rows` (searched from the end when `backward`)
    /// whose cell in `col` is empty (`want_empty`) or not.
    fn seek(
        &self,
        rows: std::ops::Range<u64>,
        backward: bool,
        col: u32,
        want_empty: bool,
    ) -> Option<u64> {
        let p = self.phys(col);
        let test = |r: u64| -> bool {
            let Some(id) = self.id_at(r) else {
                return false;
            };
            let empty = match p {
                None => true,
                Some(p) => {
                    let mut buf = Vec::new();
                    self.read_cells(id, &[p], &mut buf);
                    buf[0].is_empty()
                }
            };
            empty == want_empty
        };
        let len = rows.end.saturating_sub(rows.start);
        let chunks = len.div_ceil(CHUNK as u64);
        for c in 0..chunks {
            let (s, e) = if backward {
                let e = rows.end - c * CHUNK as u64;
                (e.saturating_sub(CHUNK as u64).max(rows.start), e)
            } else {
                let s = rows.start + c * CHUNK as u64;
                (s, (s + CHUNK as u64).min(rows.end))
            };
            let hit = if backward {
                (s..e).into_par_iter().find_last(|&r| test(r))
            } else {
                (s..e).into_par_iter().find_first(|&r| test(r))
            };
            if hit.is_some() {
                return hit;
            }
        }
        None
    }

    /// Where Ctrl+arrow lands from a cell (Excel's rule): from a filled cell
    /// with a filled neighbour, the last filled cell before a blank;
    /// otherwise the next filled cell, or the edge of the table.
    pub fn edge(&self, row: u64, col: u32, dir: Dir) -> Result<(u64, u32), Error> {
        let n = self.row_count();
        let w = self.col_count();
        if row >= n.max(1) || col >= w.max(1) {
            return Err(Error::OutOfRange);
        }
        if n == 0 {
            return Ok((0, col));
        }
        match dir {
            Dir::Down | Dir::Up => {
                let down = dir == Dir::Down;
                let next = if down { row + 1 } else { row.wrapping_sub(1) };
                if (down && next >= n) || (!down && row == 0) {
                    return Ok((row, col));
                }
                let filled_run = !self.cell_empty(row, col) && !self.cell_empty(next, col);
                let target = if filled_run {
                    let range = if down { next..n } else { 0..next + 1 };
                    match self.seek(range, !down, col, true) {
                        Some(r) if down => r - 1,
                        Some(r) => r + 1,
                        None if down => n - 1,
                        None => 0,
                    }
                } else {
                    let range = if down { next..n } else { 0..next + 1 };
                    self.seek(range, !down, col, false)
                        .unwrap_or(if down { n - 1 } else { 0 })
                };
                Ok((target, col))
            }
            Dir::Left | Dir::Right => {
                let values = self.row_values(row)?;
                let empty = |c: u32| values.get(c as usize).is_none_or(String::is_empty);
                let right = dir == Dir::Right;
                if (right && col + 1 >= w) || (!right && col == 0) {
                    return Ok((row, col));
                }
                let step = |c: u32| if right { c + 1 } else { c - 1 };
                let last = if right { w - 1 } else { 0 };
                let mut c = step(col);
                if !empty(col) && !empty(c) {
                    while c != last && !empty(step(c)) {
                        c = step(c);
                    }
                } else {
                    while c != last && empty(c) {
                        c = step(c);
                    }
                }
                Ok((row, c))
            }
        }
    }

    // ---- split and merge columns ----

    /// Plan splitting a column at a separator into new columns to its right.
    pub fn plan_split_column(
        &self,
        spec: &SplitColumn,
        progress: &Progress,
    ) -> Result<ColPlan, Error> {
        self.ready_for_bulk()?;
        check_cols(self, &[spec.col])?;
        check_separator(&spec.separator)?;
        let needs_sep = matches!(
            spec.mode,
            SplitMode::Text | SplitMode::Last | SplitMode::Any
        );
        if needs_sep && spec.separator.is_empty() {
            return Err(Error::Invalid("choose a separator to split at".into()));
        }
        if spec.mode == SplitMode::Positions && spec.positions.iter().all(|&p| p == 0) {
            return Err(Error::Invalid("give the positions to split at".into()));
        }
        if spec.positions.len() > MAX_NEW_COLS as usize {
            return Err(Error::Invalid(format!(
                "a split can add at most {MAX_NEW_COLS} columns"
            )));
        }
        let cap = if spec.max_parts == 0 {
            usize::MAX
        } else {
            spec.max_parts as usize
        };
        let reader = Cols::new(self, &[spec.col]);
        let first = u64::from(spec.keep_first && self.total_rows() > 0);
        // Each new cell is counted as it is made (text plus bookkeeping), so
        // a huge split is refused before it is all in memory.
        let spent = std::sync::atomic::AtomicUsize::new(0);
        let budget = crate::find::split_budget(self);
        // Every row (hidden ones too): the new columns exist for all rows.
        let split: Vec<(u32, Vec<String>)> = self.par_all_rows(first, progress, |_, id, buf| {
            reader.read(self, id, buf);
            let v = reader.get(buf, 0);
            let Some(found) = split_parts(v, spec, cap) else {
                return Ok(None);
            };
            let parts: Vec<String> = found
                .into_iter()
                .take(MAX_NEW_COLS as usize + 2)
                .map(|p| {
                    if spec.trim {
                        p.trim().to_string()
                    } else {
                        p.to_string()
                    }
                })
                .collect();
            for p in &parts {
                if !crate::find::charge_within(&spent, p.len(), budget) {
                    return Err(Error::OutOfMemory(
                    "this split would make too many new cells at once; split fewer rows or set a limit on the parts",
                ));
                }
            }
            Ok(Some((id, parts)))
        })?;
        let most = split.iter().map(|(_, p)| p.len()).max().unwrap_or(0) as u32;
        let mut plan = ColPlan::new(self);
        if most < 2 {
            return Ok(plan);
        }
        let new = if spec.keep_original { most } else { most - 1 };
        if new > MAX_NEW_COLS {
            return Err(Error::Invalid(format!(
                "a split can add at most {MAX_NEW_COLS} columns; set a limit on the parts"
            )));
        }
        let at = spec.col + 1;
        plan.insert = Some((at, new));
        plan.cols = new;
        // Where part k goes (logical column after the insert).
        let slot = |k: usize| -> u32 {
            if spec.keep_original {
                at + k as u32
            } else if k == 0 {
                spec.col
            } else {
                at + k as u32 - 1
            }
        };
        if first == 1 {
            let id = self.doc_id_at(0).expect("a first row");
            let title = self.cell_by_id(id, spec.col).unwrap_or_default();
            let mut cells = Vec::new();
            for k in 0..most as usize {
                let s = slot(k);
                if s != spec.col {
                    cells.push((s, format!("{title} {}", k + 1)));
                }
            }
            plan.cells += cells.len() as u64;
            plan.changes.push((id, cells));
        }
        for (id, parts) in split {
            let mut cells = Vec::with_capacity(parts.len());
            for (k, p) in parts.into_iter().enumerate() {
                if slot(k) == spec.col || !p.is_empty() {
                    cells.push((slot(k), p));
                }
            }
            plan.cells += cells.len() as u64;
            plan.changes.push((id, cells));
        }
        Ok(plan)
    }

    /// Plan joining `count` columns from `col` into the first, removing the
    /// others. Every row is merged, hidden ones too.
    pub fn plan_merge_columns(
        &self,
        spec: &MergeColumns,
        progress: &Progress,
    ) -> Result<ColPlan, Error> {
        self.ready_for_bulk()?;
        check_separator(&spec.separator)?;
        let end = spec.col.checked_add(spec.count).ok_or(Error::OutOfRange)?;
        if spec.count < 2 || end > self.col_count() {
            return Err(Error::Invalid(
                "choose two or more neighbouring columns to merge".into(),
            ));
        }
        let cols: Vec<u32> = (spec.col..end).collect();
        let reader = Cols::new(self, &cols);
        let made = std::sync::atomic::AtomicUsize::new(0);
        let rows: Vec<(u32, String)> = self.par_all_rows(0, progress, |_, id, buf| {
            reader.read(self, id, buf);
            let mut out = String::new();
            let mut any = false;
            for k in 0..cols.len() {
                let v = reader.get(buf, k);
                if spec.skip_blanks && v.is_empty() {
                    continue;
                }
                if any {
                    out.push_str(&spec.separator);
                }
                out.push_str(v);
                any = true;
                if out.len() > MAX_CELL_BYTES {
                    return Err(Error::Invalid("a merged cell would be too long".into()));
                }
            }
            if out == reader.get(buf, 0) {
                return Ok(None);
            }
            if made.fetch_add(out.len(), std::sync::atomic::Ordering::Relaxed) + out.len()
                > MAX_BLOCK_BYTES
            {
                return Err(Error::Invalid(
                    "this merge would create too much text at once".into(),
                ));
            }
            Ok(Some((id, out)))
        })?;
        let mut plan = ColPlan::new(self);
        plan.cells = rows.len() as u64;
        plan.changes = rows
            .into_iter()
            .map(|(id, v)| (id, vec![(spec.col, v)]))
            .collect();
        plan.remove_cols((spec.col + 1..end).collect());
        Ok(plan)
    }

    /// Plan putting columns `col..col+count` (all with `count == 0`) in the
    /// order of their titles in the first row (natural order).
    pub fn plan_sort_columns(
        &self,
        col: u32,
        count: u32,
        descending: bool,
    ) -> Result<ColPlan, Error> {
        self.ready_for_bulk()?;
        let w = self.col_count();
        let end = if count == 0 {
            w
        } else {
            col.checked_add(count).ok_or(Error::OutOfRange)?
        };
        if col >= end || end > w {
            return Err(Error::OutOfRange);
        }
        let titles = match self.doc_id_at(0) {
            Some(_) => self.row_values(0)?,
            None => Vec::new(),
        };
        let mut keyed: Vec<(String, u32)> = (col..end)
            .map(|c| {
                let mut k = String::new();
                value::text_key(
                    titles.get(c as usize).map_or("", String::as_str),
                    false,
                    &mut k,
                );
                (k, c)
            })
            .collect();
        keyed.sort_by(|a, b| {
            let o = value::natural_cmp(a.0.as_bytes(), b.0.as_bytes());
            if descending {
                o.reverse()
            } else {
                o
            }
        });
        let mut plan = ColPlan::new(self);
        let order: Vec<u32> = (0..col)
            .chain(keyed.into_iter().map(|x| x.1))
            .chain(end..w)
            .collect();
        if order.iter().enumerate().any(|(i, &c)| i as u32 != c) {
            plan.order = Some(order);
            plan.cols = end - col;
        }
        Ok(plan)
    }

    /// Apply a [`ColPlan`] as one undo step.
    pub fn apply_cols(&mut self, plan: ColPlan) -> Result<(), Error> {
        if plan.revision != self.revision() {
            return Err(Error::Changed);
        }
        self.ready_for_bulk()?;
        let ins = match plan.insert {
            Some((at, n)) => Some((at, self.new_col_ids(n)?)),
            None => None,
        };
        // A quick clear of whole columns swaps them for empty ones: never
        // a protected one.
        if plan.swap
            && plan
                .remove
                .iter()
                .any(|&(at, n)| (at..at + n).any(|c| self.is_protected(c)))
        {
            return Err(Error::Invalid(
                "a protected column can't be cleared (right-click its heading › Protect column to switch it off)".into(),
            ));
        }
        if plan.swap {
            if let Some((at, ids)) = &ins {
                for (k, &id) in ids.iter().enumerate() {
                    if let Some(old) = self.phys(at + k as u32) {
                        self.swapped.insert(id, old);
                    }
                }
            }
        }
        let phys = |d: &Document, c: u32| -> Result<u32, Error> {
            match &ins {
                Some((at, ids)) if c >= *at => {
                    let n = ids.len() as u32;
                    if c < at + n {
                        Ok(ids[(c - at) as usize])
                    } else {
                        d.phys(c - n).ok_or(Error::OutOfRange)
                    }
                }
                _ => d.phys(c).ok_or(Error::OutOfRange),
            }
        };
        let mut changes = Vec::with_capacity(plan.changes.len());
        for (id, cells) in plan.changes {
            let mut out = Vec::with_capacity(cells.len());
            for (c, v) in cells {
                out.push((phys(self, c)?, v));
            }
            changes.push((id, out));
        }
        let states = self.patch_states(changes)?;
        self.only_protected(
            states.is_empty() && ins.is_none() && plan.remove.is_empty() && plan.order.is_none(),
        )?;
        let map = match plan.order {
            Some(order) => {
                let m = self.map_list();
                Some(order.into_iter().map(|c| m[c as usize]).collect())
            }
            None => None,
        };
        self.push_step(Step {
            col_insert: ins,
            states,
            col_remove: plan.remove,
            map,
            ..Default::default()
        });
        Ok(())
    }

    /// One cell of row `id` by logical column.
    pub(crate) fn cell_by_id(&self, id: u32, col: u32) -> Option<String> {
        let p = self.phys(col)?;
        let mut buf = Vec::new();
        self.read_cells(id, &[p], &mut buf);
        Some(buf[0].to_string())
    }
}

fn transpose(grid: Vec<Vec<String>>) -> Vec<Vec<String>> {
    let w = grid.iter().map(Vec::len).max().unwrap_or(0);
    let mut out = vec![vec![String::new(); grid.len()]; w];
    for (r, line) in grid.into_iter().enumerate() {
        for (c, v) in line.into_iter().enumerate() {
            out[c][r] = v;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smarter_splits() {
        let sp = |mode: SplitMode, sep: &str, pos: Vec<u32>, v: &str| {
            let spec = SplitColumn {
                separator: sep.into(),
                mode,
                positions: pos,
                ..Default::default()
            };
            split_parts(v, &spec, usize::MAX)
                .map(|p| p.into_iter().map(str::to_string).collect::<Vec<_>>())
        };
        assert_eq!(
            sp(SplitMode::Last, " ", vec![], "Mary Ann Lee").unwrap(),
            ["Mary Ann", "Lee"]
        );
        assert_eq!(
            sp(SplitMode::Any, ",;/", vec![], "a,b;c/d").unwrap(),
            ["a", "b", "c", "d"]
        );
        assert_eq!(
            sp(SplitMode::Positions, "", vec![5, 2], "AB123é9").unwrap(),
            ["AB", "123", "é9"]
        );
        assert_eq!(sp(SplitMode::Positions, "", vec![99], "abc"), None);
        assert_eq!(
            sp(SplitMode::LettersDigits, "", vec![], "AB-12c").unwrap(),
            ["AB-", "12", "c"]
        );
        assert_eq!(sp(SplitMode::LettersDigits, "", vec![], "abc"), None);
        assert_eq!(sp(SplitMode::Text, ",", vec![], "abc"), None);
        let mut d = Document::from_bytes(
            b"code
AB12
X
"
            .to_vec(),
            crate::OpenOptions::default(),
            Some("csv"),
        )
        .unwrap();
        let spec = SplitColumn {
            col: 0,
            mode: SplitMode::LettersDigits,
            keep_first: true,
            ..Default::default()
        };
        let plan = d.plan_split_column(&spec, &Progress::new()).unwrap();
        d.apply_cols(plan).unwrap();
        assert_eq!(d.row_values(1).unwrap(), ["AB", "12"]);
    }
    use crate::fill::DateUnit;
    use crate::OpenOptions;

    fn doc(b: &str) -> Document {
        Document::from_bytes(b.as_bytes().to_vec(), OpenOptions::default(), Some("csv")).unwrap()
    }

    fn all(d: &Document) -> Vec<Vec<String>> {
        (0..d.row_count())
            .map(|r| d.row_values(r).unwrap())
            .collect()
    }

    fn rows(v: &[&[&str]]) -> Vec<Vec<String>> {
        v.iter()
            .map(|r| r.iter().map(|s| s.to_string()).collect())
            .collect()
    }

    fn saved(d: &mut Document) -> String {
        let dir = std::env::temp_dir().join(format!("nde-ops-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join(format!("{:p}.csv", d as *const _));
        d.save(crate::SaveOptions {
            path: Some(p.clone()),
            ..Default::default()
        })
        .unwrap();
        String::from_utf8(std::fs::read(p).unwrap()).unwrap()
    }

    #[test]
    fn tsv_parsing() {
        assert_eq!(
            parse_tsv("a\tb\r\n\"x\ty\"\t\"say \"\"hi\"\"\"\n", 100).unwrap(),
            rows(&[&["a", "b"], &["x\ty", "say \"hi\""]])
        );
        assert_eq!(
            parse_tsv("\"two\nlines\"", 100).unwrap(),
            rows(&[&["two\nlines"]])
        );
        assert_eq!(parse_tsv("", 100).unwrap(), Vec::<Vec<String>>::new());
        assert!(parse_tsv("a\tb\tc", 2).is_err());
    }

    #[test]
    fn paste_values_ops_transpose_and_append() {
        let mut d = doc("a,b\n1,2\n3,x\n");
        let p = Progress::new();
        let spec = PasteSpec {
            row: 1,
            col: 0,
            op: PasteOp::Add,
            ..Default::default()
        };
        let plan = d
            .plan_paste(&spec, rows(&[&["10", "10"], &["", "5"], &["7", "8"]]), &p)
            .unwrap();
        assert_eq!((plan.cells, plan.skipped), (4, 1));
        // A text cell in an arithmetic paste is skipped, not pasted.
        let t = d
            .plan_paste(
                &PasteSpec {
                    row: 1,
                    col: 0,
                    op: PasteOp::Multiply,
                    ..Default::default()
                },
                rows(&[&["x"]]),
                &p,
            )
            .unwrap();
        assert_eq!((t.cells, t.skipped), (0, 1));
        d.apply_cells(plan).unwrap();
        assert_eq!(
            all(&d),
            rows(&[&["a", "b"], &["11", "12"], &["3", "x"], &["7", "8"]])
        );
        assert!(d.undo());
        assert_eq!(all(&d), rows(&[&["a", "b"], &["1", "2"], &["3", "x"]]));
        // Transpose, skip blanks.
        let spec = PasteSpec {
            row: 0,
            col: 1,
            transpose: true,
            skip_blanks: true,
            ..Default::default()
        };
        let plan = d.plan_paste(&spec, rows(&[&["p", "", "r"]]), &p).unwrap();
        d.apply_cells(plan).unwrap();
        assert_eq!(all(&d), rows(&[&["a", "p"], &["1", "2"], &["3", "r"]]));
        assert_eq!(saved(&mut d), "a,p\n1,2\n3,r\n");
    }

    #[test]
    fn paste_grows_mapped_columns() {
        let mut d = doc("a,b\n1,2\n");
        d.move_cols(0, 1, 1).unwrap();
        let p = Progress::new();
        let spec = PasteSpec {
            row: 1,
            col: 1,
            ..Default::default()
        };
        let plan = d.plan_paste(&spec, rows(&[&["x", "y", "z"]]), &p).unwrap();
        d.apply_cells(plan).unwrap();
        assert_eq!(all(&d), rows(&[&["b", "a", "", ""], &["2", "x", "y", "z"]]));
        assert!(d.undo());
        assert_eq!(all(&d), rows(&[&["b", "a"], &["2", "1"]]));
    }

    #[test]
    fn fill_directions_and_filters() {
        let mut d = doc("n,t\n1,Mon\n2,\n,\n,\n");
        let p = Progress::new();
        let spec = FillSpec {
            row: 1,
            col: 0,
            rows: 2,
            cols: 1,
            dir: Dir::Down,
            count: 99,
            ..Default::default()
        };
        let plan = d.plan_fill(&spec, &p).unwrap();
        assert_eq!(plan.cells, 2);
        d.apply_cells(plan).unwrap();
        assert_eq!(
            all(&d).iter().map(|r| r[0].clone()).collect::<Vec<_>>(),
            ["n", "1", "2", "3", "4"]
        );
        // Right from a day name adds a column.
        let spec = FillSpec {
            row: 1,
            col: 1,
            rows: 1,
            cols: 1,
            dir: Dir::Right,
            count: 2,
            ..Default::default()
        };
        let plan = d.plan_fill(&spec, &p).unwrap();
        d.apply_cells(plan).unwrap();
        assert_eq!(all(&d)[1], ["1", "Mon", "Tue", "Wed"]);
        // Up.
        let mut d = doc("x\n\n\n2026-11-12\n");
        let spec = FillSpec {
            row: 3,
            col: 0,
            rows: 1,
            cols: 1,
            dir: Dir::Up,
            count: 2,
            mode: FillMode::Date {
                unit: DateUnit::Day,
                step: 1,
            },
            ..Default::default()
        };
        let plan = d.plan_fill(&spec, &p).unwrap();
        d.apply_cells(plan).unwrap();
        assert_eq!(
            all(&d),
            rows(&[&["x"], &["2026-11-10"], &["2026-11-11"], &["2026-11-12"]])
        );
        // With a filter: only shown rows are filled.
        let mut d = doc("k,v\na,1\nb,\na,\na,\n");
        d.set_filter(&crate::filter::FilterSpec {
            columns: vec![crate::filter::ColumnFilter {
                enabled: true,
                negate: false,
                name: None,
                col: 0,
                rule: crate::filter::Rule::Values {
                    values: vec!["a".into()],
                    blanks: false,
                },
            }],
            keep_first: true,
            ..Default::default()
        })
        .unwrap();
        let spec = FillSpec {
            row: 1,
            col: 1,
            rows: 1,
            cols: 1,
            dir: Dir::Down,
            count: 5,
            mode: FillMode::AutoSwap,
            ..Default::default()
        };
        let plan = d.plan_fill(&spec, &p).unwrap();
        d.apply_cells(plan).unwrap();
        d.clear_filter();
        assert_eq!(
            all(&d).iter().map(|r| r[1].clone()).collect::<Vec<_>>(),
            ["v", "1", "", "2", "3"]
        );
    }

    /// A filter that shows rows whose first column is "a".
    fn filter_a(d: &mut Document) {
        use crate::filter::{ColumnFilter, FilterSpec, Rule};
        d.set_filter(&FilterSpec {
            columns: vec![ColumnFilter {
                enabled: true,
                negate: false,
                name: None,
                col: 0,
                rule: Rule::Values {
                    values: vec!["a".into()],
                    blanks: false,
                },
            }],
            keep_first: true,
            ..Default::default()
        })
        .unwrap();
    }

    fn whole(d: &mut Document) -> String {
        d.clear_filter();
        (0..d.row_count())
            .map(|r| {
                (0..d.col_count())
                    .map(|c| d.cell(r, c).unwrap_or_default())
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .collect::<Vec<_>>()
            .join("/")
    }

    #[test]
    fn filtered_paste_fills_shown_rows_and_can_stop_at_the_end() {
        let grid = |n: usize| (0..n).map(|i| vec![format!("P{i}")]).collect::<Vec<_>>();
        let p = Progress::new();
        // Taller than the shown rows, stopping at the end: nothing added.
        let mut d = doc("k,v\na,1\nb,2\na,3\nb,4\na,5\n");
        filter_a(&mut d);
        let spec = PasteSpec {
            row: 1,
            col: 1,
            stop_at_end: true,
            ..Default::default()
        };
        let plan = d.plan_paste(&spec, grid(5), &p).unwrap();
        assert_eq!(plan.cells, 3);
        d.apply_cells(plan).unwrap();
        assert_eq!(whole(&mut d), "k,v/a,P0/b,2/a,P1/b,4/a,P2");
        // Adding the rest as new rows (today's way).
        let mut d = doc("k,v\na,1\nb,2\na,3\nb,4\na,5\n");
        filter_a(&mut d);
        let plan = d
            .plan_paste(
                &PasteSpec {
                    row: 1,
                    col: 1,
                    ..Default::default()
                },
                grid(5),
                &p,
            )
            .unwrap();
        d.apply_cells(plan).unwrap();
        assert_eq!(whole(&mut d), "k,v/a,P0/b,2/a,P1/b,4/a,P2/,P3/,P4");
        // Undo (the paste, then clearing the filter) restores everything.
        while d.undo() {}
        assert_eq!(whole(&mut d), "k,v/a,1/b,2/a,3/b,4/a,5");
    }

    #[test]
    fn filtered_paste_never_touches_hidden_rows_or_columns() {
        // Many pseudo-random filters, paste points, sizes and hidden
        // columns: every hidden row and skipped column keeps its value.
        let mut seed = 7u64;
        let mut next = |n: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for _ in 0..200 {
            let rows = 3 + next(12) as usize;
            let mut body = String::from(
                "k,a,b,c
",
            );
            for r in 0..rows {
                let k = if next(2) == 0 { "a" } else { "b" };
                body.push_str(&format!(
                    "{k},{r}a,{r}b,{r}c
"
                ));
            }
            let mut d = doc(&body);
            let before: Vec<Vec<String>> = (0..d.row_count())
                .map(|r| (0..4).map(|c| d.cell(r, c).unwrap_or_default()).collect())
                .collect();
            filter_a(&mut d);
            let shown: Vec<u64> = (0..d.row_count()).filter_map(|r| d.row_number(r)).collect();
            if shown.len() < 2 {
                continue;
            }
            let skip = vec![1 + next(3) as u32];
            let h = 1 + next(6) as usize;
            let w = 1 + next(2) as usize;
            let grid = vec![vec!["P".to_string(); w]; h];
            let spec = PasteSpec {
                row: 1 + next(shown.len() as u64 - 1),
                col: 1,
                skip_cols: skip.clone(),
                stop_at_end: true,
                ..Default::default()
            };
            let Ok(plan) = d.plan_paste(&spec, grid, &Progress::new()) else {
                continue;
            };
            d.apply_cells(plan).unwrap();
            d.clear_filter();
            for (r, row) in before.iter().enumerate() {
                let hidden = !shown.contains(&(r as u64));
                for (c, v) in row.iter().enumerate() {
                    if hidden || skip.contains(&(c as u32)) || c == 0 {
                        assert_eq!(
                            d.cell(r as u64, c as u32).unwrap_or_default(),
                            *v,
                            "row {r} col {c}"
                        );
                    }
                }
            }
            assert_eq!(d.row_count() as usize, before.len(), "no rows added");
        }
    }

    #[test]
    fn hidden_rows_between_are_counted() {
        let mut d = doc("k,v
a,1
b,2
a,3
b,4
a,5
");
        assert_eq!(d.hidden_between(1..4), 0);
        filter_a(&mut d);
        // Shown rows 1..4 are file rows 1, 3, 5: two hidden between.
        assert_eq!(d.hidden_between(1..4), 2);
        let plan = d
            .plan_paste(
                &PasteSpec {
                    row: 1,
                    col: 1,
                    ..Default::default()
                },
                vec![vec!["x".into()]; 3],
                &Progress::new(),
            )
            .unwrap();
        assert_eq!(plan.hidden_rows, 2);
    }

    #[test]
    fn fill_right_numbers_shown_columns_only() {
        let p = Progress::new();
        // 1, 2 then a hidden column inside the block and one in the way.
        let mut d = doc("a,b,h,c,h2,e,f
1,2,9,,,,
");
        let spec = FillSpec {
            row: 1,
            col: 0,
            rows: 1,
            cols: 3,
            dir: Dir::Right,
            count: 4,
            skip_cols: vec![2, 4],
            ..Default::default()
        };
        let plan = d.plan_fill(&spec, &p).unwrap();
        d.apply_cells(plan).unwrap();
        // Shown cells read 1, 2, 3, 4, 5; the hidden ones keep 9 and "".
        assert_eq!(all(&d)[1], ["1", "2", "9", "3", "", "4", "5"]);
    }

    #[test]
    fn paste_and_fill_pass_over_skipped_columns() {
        let p = Progress::new();
        let mut d = doc("a,b,c,d\n1,2,3,4\n");
        let spec = PasteSpec {
            row: 1,
            col: 0,
            skip_cols: vec![1],
            ..Default::default()
        };
        let plan = d
            .plan_paste(&spec, vec![vec!["x".into(), "y".into(), "z".into()]], &p)
            .unwrap();
        d.apply_cells(plan).unwrap();
        assert_eq!(whole(&mut d), "a,b,c,d/x,2,y,z");
        // Paste Special (add) over a skipped column too.
        let spec = PasteSpec {
            row: 1,
            col: 0,
            op: PasteOp::Add,
            skip_cols: vec![0],
            ..Default::default()
        };
        let mut d = doc("a,b\n1,2\n");
        let plan = d.plan_paste(&spec, vec![vec!["5".into()]], &p).unwrap();
        d.apply_cells(plan).unwrap();
        assert_eq!(whole(&mut d), "a,b/1,7");
        // Fill down leaves a skipped column alone.
        let mut d = doc("a,b\n1,2\n,\n,\n");
        let spec = FillSpec {
            row: 1,
            col: 0,
            rows: 1,
            cols: 2,
            dir: Dir::Down,
            count: 2,
            mode: crate::fill::FillMode::Copy,
            read: Default::default(),
            skip_cols: vec![1],
            ..Default::default()
        };
        let plan = d.plan_fill(&spec, &p).unwrap();
        d.apply_cells(plan).unwrap();
        assert_eq!(whole(&mut d), "a,b/1,2/1,/1,");
    }

    #[test]
    fn current_region_is_bounded_by_empty_rows_and_columns() {
        // A ragged block (B5 only reachable through column C), an empty
        // column D, and a second block on the right.
        let d = doc("a,b,c,,x
1,2,3,,y
,,4,,
,9,5,,

7,,,,
");
        assert_eq!(d.current_region(0, 0, 0).unwrap(), Some((0, 3, 0, 2)));
        assert_eq!(d.current_region(3, 1, 0).unwrap(), Some((0, 3, 0, 2)));
        assert_eq!(d.current_region(0, 4, 0).unwrap(), Some((0, 1, 4, 4)));
        assert_eq!(d.current_region(5, 0, 0).unwrap(), Some((5, 5, 0, 0)));
        assert_eq!(d.current_region(2, 0, 0).unwrap(), None);
        assert!(d.current_region(99, 0, 0).is_err());
        // With the first row as a header, it is not part of any block.
        assert_eq!(d.current_region(1, 4, 1).unwrap(), Some((1, 1, 4, 4)));
        assert_eq!(d.current_region(0, 0, 1).unwrap(), None);
        // A wide block grows to all its columns in one pass.
        let row = vec!["v"; 3000].join(",");
        let wide = doc(&format!(
            "{row}
{row}
"
        ));
        let t = std::time::Instant::now();
        assert_eq!(
            wide.current_region(1, 1500, 0).unwrap(),
            Some((0, 1, 0, 2999))
        );
        assert!(t.elapsed().as_secs() < 2, "slow: {:?}", t.elapsed());
    }

    #[test]
    fn edges() {
        let d = doc("a,b,c,d\n1,,3,4\n2,,,\n,,,\n5,,,\n");
        assert_eq!(d.edge(0, 0, Dir::Down).unwrap(), (2, 0));
        assert_eq!(d.edge(2, 0, Dir::Down).unwrap(), (4, 0));
        assert_eq!(d.edge(4, 0, Dir::Down).unwrap(), (4, 0));
        assert_eq!(d.edge(4, 0, Dir::Up).unwrap(), (2, 0));
        assert_eq!(d.edge(0, 1, Dir::Down).unwrap(), (4, 1));
        assert_eq!(d.edge(1, 0, Dir::Right).unwrap(), (1, 2));
        assert_eq!(d.edge(1, 2, Dir::Right).unwrap(), (1, 3));
        assert_eq!(d.edge(1, 3, Dir::Left).unwrap(), (1, 2));
        assert_eq!(d.edge(1, 2, Dir::Left).unwrap(), (1, 0));
    }

    #[test]
    fn split_merge_and_sort_columns() {
        let mut d = doc("name,x\nAda Lovelace,1\nAlan,2\nGrace B Hopper,3\n");
        let p = Progress::new();
        let spec = SplitColumn {
            col: 0,
            separator: " ".into(),
            keep_first: true,
            ..Default::default()
        };
        let plan = d.plan_split_column(&spec, &p).unwrap();
        assert_eq!(plan.cols, 2);
        d.apply_cols(plan).unwrap();
        assert_eq!(
            all(&d),
            rows(&[
                &["name", "name 2", "name 3", "x"],
                &["Ada", "Lovelace", "", "1"],
                &["Alan", "", "", "2"],
                &["Grace", "B", "Hopper", "3"],
            ])
        );
        let merge = MergeColumns {
            col: 0,
            count: 3,
            separator: " ".into(),
            skip_blanks: true,
        };
        let plan = d.plan_merge_columns(&merge, &p).unwrap();
        d.apply_cols(plan).unwrap();
        assert_eq!(all(&d)[3], ["Grace B Hopper", "3"]);
        assert_eq!(all(&d)[0], ["name name 2 name 3", "x"]);
        let plan = d.plan_sort_columns(0, 0, true).unwrap();
        d.apply_cols(plan).unwrap();
        assert_eq!(all(&d)[1], ["1", "Ada Lovelace"]);
        while d.undo() {}
        assert_eq!(
            saved(&mut d),
            "name,x\nAda Lovelace,1\nAlan,2\nGrace B Hopper,3\n"
        );
    }

    #[test]
    fn stale_plans_are_refused() {
        let mut d = doc("a\n1\n");
        let p = Progress::new();
        let plan = d
            .plan_paste(&PasteSpec::default(), rows(&[&["z"]]), &p)
            .unwrap();
        d.set_cell(1, 0, "2".into()).unwrap();
        assert!(matches!(d.apply_cells(plan), Err(Error::Changed)));
        let plan = d.plan_sort_columns(0, 0, false).unwrap();
        d.set_cell(1, 0, "3".into()).unwrap();
        assert!(matches!(d.apply_cols(plan), Err(Error::Changed)));
    }

    #[test]
    fn tsv_shape_agrees_with_parse_tsv() {
        // Every text of up to 6 of these characters.
        let alphabet = ['a', '\t', '\r', '\n', '"', 'é'];
        let mut texts = vec![String::new()];
        let mut from = 0;
        for _ in 0..6 {
            let end = texts.len();
            for i in from..end {
                for c in alphabet {
                    let t = format!("{}{c}", texts[i]);
                    texts.push(t);
                }
            }
            from = end;
        }
        for t in texts {
            let g = parse_tsv(&t, 1_000).unwrap();
            let want = (
                g.len() as u64,
                g.iter().map(Vec::len).max().unwrap_or(0) as u64,
            );
            let units: Vec<u16> = t.encode_utf16().collect();
            assert_eq!(tsv_shape(&units), want, "{t:?}");
        }
    }
}
