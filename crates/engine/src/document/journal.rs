//! The undo journal: a document's undo and redo history written out and read back by a later run of the app.
//!
//! A document with no unsaved changes (just saved, or just opened) has a history that holds against the file's
//! bytes (see `rebase`): row id == row number of the file, history-only rows have ids past the end. So the history
//! can be written beside the file and read back onto the same unchanged file.
//!
//! Format (little-endian, no other crates): `NDEJRNL\0`, version u32, the facts the file must still match (rows,
//! columns, source length, table start and end, encoding label), then history_pos, clean_depth, base mark, next
//! row id, the undo steps (oldest first), the redo steps (as held), the view now (hidden rows, filter) and an end
//! marker. Every step is its id and an op; ops are a tag and their fields; lists are a u32 count and their items.
//! Filter rules are JSON bytes; everything else is hand written. Column, encoding, width and note steps are not
//! written (a save cuts the history there anyway): an image holding one is not made.
//!
//! Reading checks every count against the bytes left, caps nesting and the number of ops, checks the positions of
//! the steps against the length the row order has at that point, and changes the document only when all of it holds.
//! The bytes are meant to be authenticated by the caller; this is the second line. What is not checked is whether
//! an order names a row id past the file's rows that no step gives cells to.

use super::*;
use crate::chips::SetChip;

const MAGIC: &[u8; 8] = b"NDEJRNL\0";
const VERSION: u32 = 1;
const END: u32 = 0xE0D0_C0B0;
/// Nesting of `Batch` steps allowed.
const MAX_DEPTH: usize = 64;
/// Ops (a batch and each op in it count) one image may hold.
const MAX_OPS: usize = 4 << 20;

/// What a read image gave: step ids are new (ids are unique in the process), so checkpoints made of the old ones
/// go through `steps`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedHistory {
    /// (id in the image, id now) of every undo step (oldest first), then every redo step (as held).
    pub steps: Vec<(u64, u64)>,
    pub undo_steps: usize,
    pub redo_steps: usize,
    /// The mark before the oldest undo step, in the image and now.
    pub old_base_mark: u64,
    pub base_mark: u64,
    /// Kept as written.
    pub history_pos: u64,
}

fn bad<T>(m: &str) -> Result<T, Error> {
    Err(Error::Invalid(format!("undo journal: {m}")))
}

struct W {
    out: Vec<u8>,
    max: usize,
}

impl W {
    fn u8(&mut self, v: u8) {
        self.out.push(v);
    }
    fn u32(&mut self, v: u32) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.out.extend_from_slice(&v.to_le_bytes());
    }
    fn len(&mut self, n: usize) -> Option<()> {
        self.u32(u32::try_from(n).ok()?);
        Some(())
    }
    fn bytes(&mut self, b: &[u8]) -> Option<()> {
        self.len(b.len())?;
        self.out.extend_from_slice(b);
        Some(())
    }
    fn bits(&mut self, v: &[u64]) -> Option<()> {
        self.len(v.len())?;
        self.out.reserve(v.len() * 8);
        for w in v {
            self.u64(*w);
        }
        self.ok()
    }
    fn opt_bits(&mut self, v: Option<&Vec<u64>>) -> Option<()> {
        self.u8(v.is_some() as u8);
        match v {
            Some(v) => self.bits(v),
            None => Some(()),
        }
    }
    /// Still within the size limit.
    fn ok(&self) -> Option<()> {
        (self.out.len() <= self.max).then_some(())
    }
}

fn put_state(w: &mut W, id: u32, st: &Option<Edit>) -> Option<()> {
    w.u32(id);
    match st {
        None => w.u8(0),
        Some(Edit::Full(v)) => {
            w.u8(1);
            w.len(v.len())?;
            for s in v {
                w.bytes(s.as_bytes())?;
            }
        }
        Some(Edit::Patch { width, cells }) => {
            w.u8(2);
            w.u32(*width);
            w.len(cells.len())?;
            for (c, s) in cells.iter() {
                w.u32(*c);
                w.bytes(s.as_bytes())?;
            }
        }
    }
    w.ok()
}

fn put_states(w: &mut W, rows: &[(u32, Option<Edit>)]) -> Option<()> {
    w.len(rows.len())?;
    for (id, st) in rows {
        put_state(w, *id, st)?;
    }
    Some(())
}

fn put_chip(w: &mut W, c: &SetChip) -> Option<()> {
    w.bytes(c.kind.as_bytes())?;
    w.bytes(c.label.as_bytes())?;
    w.u8(c.name.is_some() as u8);
    if let Some(n) = &c.name {
        w.bytes(n.as_bytes())?;
    }
    w.u8(c.enabled as u8);
    w.u8(c.negate as u8);
    w.bits(&c.set)?;
    w.bits(&c.looked)?;
    w.opt_bits(c.errors.as_deref())?;
    w.u64(c.error_count);
    w.u32(c.base);
    w.u64(c.made_rev);
    w.u64(c.made_at);
    w.u64(c.made_from);
    Some(())
}

fn put_part(w: &mut W, f: &FilterPart) -> Option<()> {
    w.bytes(&serde_json::to_vec(&f.spec).ok()?)?;
    w.bits(&f.bits)?;
    w.u32(f.base);
    w.len(f.sets.len())?;
    for c in &f.sets {
        put_chip(w, c)?;
    }
    w.opt_bits(f.cols.as_deref())?;
    w.u32(f.cols_base);
    w.opt_bits(f.after.as_deref())
}

fn put_op(w: &mut W, op: &Op, depth: usize, ops: &mut usize) -> Option<()> {
    *ops += 1;
    if *ops > MAX_OPS || depth > MAX_DEPTH {
        return None;
    }
    match op {
        Op::Restore(rows) => {
            w.u8(0);
            put_states(w, rows)?;
        }
        Op::Insert { at, rows } => {
            w.u8(1);
            w.u32(u32::try_from(*at).ok()?);
            put_states(w, rows)?;
        }
        Op::SetOrder(o) => {
            w.u8(2);
            w.u8(o.is_some() as u8);
            if let Some(o) = o {
                w.len(o.len())?;
                w.out.reserve(o.len() * 4);
                for id in o {
                    w.u32(*id);
                }
                w.ok()?;
            }
        }
        Op::Remove { at, count } => {
            w.u8(3);
            w.u32(u32::try_from(*at).ok()?);
            w.u32(u32::try_from(*count).ok()?);
        }
        Op::MoveRows { at, count, to } => {
            w.u8(4);
            w.u32(u32::try_from(*at).ok()?);
            w.u32(u32::try_from(*count).ok()?);
            w.u32(u32::try_from(*to).ok()?);
        }
        Op::SetHidden(h) => {
            w.u8(5);
            w.opt_bits(h.as_deref())?;
        }
        Op::SetFilter(f) => {
            w.u8(6);
            w.u8(f.is_some() as u8);
            if let Some(f) = f {
                put_part(w, f)?;
            }
        }
        Op::Batch(v) => {
            w.u8(7);
            w.len(v.len())?;
            for o in v {
                put_op(w, o, depth + 1, ops)?;
            }
        }
        // Not followed by a save, so not in a history that holds against the file.
        Op::ColInsert { .. }
        | Op::ColRemove { .. }
        | Op::MoveCols { .. }
        | Op::SetMap(_)
        | Op::SetEncoding(_)
        | Op::SetWidth(_)
        | Op::SetNotes(_) => return None,
    }
    w.ok()
}

struct R<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> R<'a> {
    fn left(&self) -> usize {
        self.b.len() - self.p
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        if n > self.left() {
            return bad("cut short");
        }
        let s = &self.b[self.p..self.p + n];
        self.p += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.take(1)?[0])
    }
    fn flag(&mut self) -> Result<bool, Error> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => bad("bad flag"),
        }
    }
    fn u32(&mut self) -> Result<u32, Error> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().expect("4 bytes"),
        ))
    }
    fn u64(&mut self) -> Result<u64, Error> {
        Ok(u64::from_le_bytes(
            self.take(8)?.try_into().expect("8 bytes"),
        ))
    }
    /// A count of items that each take at least `min` bytes, checked against the bytes left before anything is
    /// allocated for them.
    fn count(&mut self, min: usize) -> Result<usize, Error> {
        let n = self.u32()? as usize;
        match n.checked_mul(min) {
            Some(t) if t <= self.left() => Ok(n),
            _ => bad("a count is larger than the bytes left"),
        }
    }
    fn raw(&mut self) -> Result<&'a [u8], Error> {
        let n = self.count(1)?;
        self.take(n)
    }
    fn str(&mut self) -> Result<String, Error> {
        match std::str::from_utf8(self.raw()?) {
            Ok(s) => Ok(s.to_string()),
            Err(_) => bad("text is not valid"),
        }
    }
    fn bits(&mut self) -> Result<Vec<u64>, Error> {
        let n = self.count(8)?;
        Ok(self
            .take(n * 8)?
            .chunks_exact(8)
            .map(|c| u64::from_le_bytes(c.try_into().expect("8 bytes")))
            .collect())
    }
    fn opt_bits(&mut self) -> Result<Option<Arc<Vec<u64>>>, Error> {
        Ok(if self.flag()? {
            Some(Arc::new(self.bits()?))
        } else {
            None
        })
    }
}

/// Reading state: what the image has used so far.
struct Dec {
    ops: usize,
    /// Highest row id any step names.
    max_id: Option<u32>,
    /// Rows of the file.
    rows: u64,
}

impl Dec {
    fn id(&mut self, id: u32) {
        self.max_id = Some(self.max_id.map_or(id, |m| m.max(id)));
    }

    fn states(&mut self, r: &mut R) -> Result<Vec<(u32, Option<Edit>)>, Error> {
        let n = r.count(5)?;
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            let id = r.u32()?;
            self.id(id);
            let st = match r.u8()? {
                0 => None,
                1 => {
                    let k = r.count(4)?;
                    if k as u64 > MAX_ROW_FIELDS {
                        return bad("a row is too wide");
                    }
                    let mut v = Vec::with_capacity(k);
                    for _ in 0..k {
                        v.push(r.str()?);
                    }
                    Some(Edit::Full(v))
                }
                2 => {
                    let width = r.u32()?;
                    if u64::from(width) > MAX_ROW_FIELDS {
                        return bad("a row is too wide");
                    }
                    let k = r.count(8)?;
                    let mut cells = Vec::with_capacity(k);
                    for _ in 0..k {
                        let c = r.u32()?;
                        if c >= width {
                            return bad("a cell is past its row");
                        }
                        cells.push((c, r.str()?.into_boxed_str()));
                    }
                    Some(Edit::Patch {
                        width,
                        cells: cells.into_boxed_slice(),
                    })
                }
                _ => return bad("bad row state"),
            };
            // A file row (kept as it is, or as a patch) is one of the file's; only rows put in carry all cells.
            if !matches!(st, Some(Edit::Full(_))) && u64::from(id) >= self.rows {
                return bad("a row past the file has no cells");
            }
            out.push((id, st));
        }
        Ok(out)
    }

    fn chip(&mut self, r: &mut R) -> Result<SetChip, Error> {
        let kind = r.str()?;
        let label = r.str()?;
        let name = if r.flag()? { Some(r.str()?) } else { None };
        let enabled = r.flag()?;
        let negate = r.flag()?;
        let set = Arc::new(r.bits()?);
        let looked = Arc::new(r.bits()?);
        let errors = r.opt_bits()?;
        let error_count = r.u64()?;
        let base = r.u32()?;
        Ok(SetChip {
            kind,
            label,
            name,
            enabled,
            negate,
            set,
            looked,
            errors,
            error_count,
            base,
            made_rev: r.u64()?,
            made_at: r.u64()?,
            made_from: r.u64()?,
        })
    }

    fn part(&mut self, r: &mut R) -> Result<FilterPart, Error> {
        let spec: FilterSpec = match serde_json::from_slice(r.raw()?) {
            Ok(s) => s,
            Err(_) => return bad("filter rules are not valid"),
        };
        let bits = r.bits()?;
        let base = r.u32()?;
        // `View::passes` reads a bit for every id below `base`.
        if (bits.len() as u64) * 64 < u64::from(base) {
            return bad("filter result is shorter than its rows");
        }
        let n = r.count(40)?;
        let mut sets = Vec::with_capacity(n);
        for _ in 0..n {
            sets.push(self.chip(r)?);
        }
        let cols = r.opt_bits()?;
        let cols_base = r.u32()?;
        let after = r.opt_bits()?;
        Ok(FilterPart {
            spec,
            bits,
            base,
            sets,
            cols,
            cols_base,
            after,
        })
    }

    fn op(&mut self, r: &mut R, depth: usize) -> Result<Op, Error> {
        self.ops += 1;
        if self.ops > MAX_OPS {
            return bad("too many steps");
        }
        Ok(match r.u8()? {
            0 => Op::Restore(self.states(r)?),
            1 => {
                let at = r.u32()? as usize;
                Op::Insert {
                    at,
                    rows: self.states(r)?,
                }
            }
            2 => Op::SetOrder(if r.flag()? {
                let n = r.count(4)?;
                let ids: Vec<u32> = r
                    .take(n * 4)?
                    .chunks_exact(4)
                    .map(|c| u32::from_le_bytes(c.try_into().expect("4 bytes")))
                    .collect();
                if let Some(m) = ids.iter().max() {
                    self.id(*m);
                }
                Some(ids)
            } else {
                None
            }),
            3 => Op::Remove {
                at: r.u32()? as usize,
                count: r.u32()? as usize,
            },
            4 => Op::MoveRows {
                at: r.u32()? as usize,
                count: r.u32()? as usize,
                to: r.u32()? as usize,
            },
            5 => Op::SetHidden(r.opt_bits()?),
            6 => Op::SetFilter(if r.flag()? {
                Some(Box::new(self.part(r)?))
            } else {
                None
            }),
            7 => {
                if depth >= MAX_DEPTH {
                    return bad("steps nested too deep");
                }
                let n = r.count(1)?;
                let mut v = Vec::with_capacity(n);
                for _ in 0..n {
                    v.push(self.op(r, depth + 1)?);
                }
                Op::Batch(v)
            }
            _ => return bad("unknown step"),
        })
    }
}

/// Walk `op` over a row order of `len` rows (as `apply` would), checking every position it names.
fn walk(op: &Op, len: &mut u64, file_rows: u64) -> Result<(), Error> {
    match op {
        Op::Restore(_) | Op::SetHidden(_) | Op::SetFilter(_) => {}
        Op::Insert { at, rows } => {
            if *at as u64 > *len {
                return bad("a row put in is past the end");
            }
            *len += rows.len() as u64;
        }
        Op::SetOrder(Some(o)) => *len = o.len() as u64,
        Op::SetOrder(None) => *len = file_rows,
        Op::Remove { at, count } => {
            if (*at as u64) + (*count as u64) > *len {
                return bad("rows taken out are past the end");
            }
            *len -= *count as u64;
        }
        Op::MoveRows { at, count, to } => {
            if (*at as u64) + (*count as u64) > *len || (*to as u64) > *len - *count as u64 {
                return bad("rows moved are past the end");
            }
        }
        Op::Batch(v) => {
            for o in v {
                walk(o, len, file_rows)?;
            }
        }
        _ => return bad("unknown step"),
    }
    Ok(())
}

impl Document {
    /// The facts of the file an image must match.
    fn journal_facts(&self) -> (u64, u32, u64, u64, u64, &'static str) {
        (
            self.index.rows(),
            self.physical_width(),
            self.source.bytes().len() as u64,
            self.data_start as u64,
            self.data_end as u64,
            self.format.encoding.name(),
        )
    }

    /// The document as the file has it: no order, columns, width or cells of its own.
    fn is_plain_file(&self) -> bool {
        self.order.is_none()
            && self.cols.is_none()
            && self.file_width.is_none()
            && self.overlay.rows.is_empty()
    }

    /// The undo and redo history as bytes for [`Document::import_history`], when it holds against the file: the
    /// document is indexed and has no unsaved changes, and has some history. `None` when there is nothing to
    /// write, the image is larger than `max_bytes`, or a step cannot be written.
    pub fn export_history(&self, max_bytes: usize) -> Option<Vec<u8>> {
        if !self.is_indexed()
            || self.is_modified()
            || (self.undo.is_empty() && self.redo.is_empty())
            || !self.is_plain_file()
            || self.undo.len() != self.undo_ids.len()
            || self.redo.len() != self.redo_ids.len()
        {
            return None;
        }
        let clean = u64::try_from(self.clean_depth?).ok()?;
        let mut w = W {
            out: Vec::with_capacity(4096),
            max: max_bytes,
        };
        w.out.extend_from_slice(MAGIC);
        w.u32(VERSION);
        let (rows, width, len, start, end, enc) = self.journal_facts();
        w.u64(rows);
        w.u32(width);
        w.u64(len);
        w.u64(start);
        w.u64(end);
        w.bytes(enc.as_bytes())?;
        w.u64(self.history_pos);
        w.u64(clean);
        w.u64(self.base_mark);
        w.u32(self.next_id);
        w.len(self.undo.len())?;
        w.len(self.redo.len())?;
        let mut ops = 0;
        for (op, id) in self.undo.iter().zip(&self.undo_ids) {
            w.u64(*id);
            put_op(&mut w, op, 0, &mut ops)?;
        }
        for (op, id) in self.redo.iter().zip(&self.redo_ids) {
            w.u64(*id);
            put_op(&mut w, op, 0, &mut ops)?;
        }
        // The view now: hidden rows and the filter are steps that leave the document saved.
        let v = self.view.as_ref();
        w.opt_bits(v.and_then(|v| v.hidden.as_deref()))?;
        let part = v.filter(|v| v.filters()).map(|v| FilterPart {
            spec: v.spec.clone(),
            bits: v.bits.clone(),
            base: v.base,
            sets: v.sets.clone(),
            cols: v.cols.clone(),
            cols_base: v.cols_base,
            after: v.after.clone(),
        });
        w.u8(part.is_some() as u8);
        if let Some(p) = &part {
            put_part(&mut w, p)?;
        }
        w.u32(END);
        w.ok()?;
        Some(w.out)
    }

    /// Drop the undo and redo history like `forget_history`, but a document with no unsaved changes stays saved
    /// (and one with unsaved changes stays unsaved).
    pub fn clear_history(&mut self) {
        let modified = self.is_modified();
        self.forget_history();
        self.clean_depth = if modified { None } else { Some(0) };
    }

    /// Read a history written by [`Document::export_history`] onto this freshly opened, indexed, unedited
    /// document. Refused (the document unchanged) when the image is not whole or valid, or any fact it recorded
    /// (rows, columns, size and layout of the file, encoding) is not the document's. Every step gets a new id; see
    /// [`ImportedHistory`].
    pub fn import_history(&mut self, bytes: &[u8]) -> Result<ImportedHistory, Error> {
        if !self.is_indexed() {
            return Err(Error::StillLoading);
        }
        if !self.undo.is_empty()
            || !self.redo.is_empty()
            || self.history_pos != 0
            || self.is_modified()
            || !self.is_plain_file()
            || self.view.is_some()
        {
            return bad("the document is not freshly opened");
        }
        let mut r = R { b: bytes, p: 0 };
        if r.take(8)? != MAGIC || r.u32()? != VERSION {
            return bad("not an undo journal of this version");
        }
        let (rows, width, len, start, end, enc) = self.journal_facts();
        if r.u64()? != rows || r.u32()? != width {
            return bad("the file has other rows or columns");
        }
        if r.u64()? != len || r.u64()? != start || r.u64()? != end {
            return bad("the file is not the same");
        }
        if r.raw()? != enc.as_bytes() {
            return bad("the file is read in another encoding");
        }
        let history_pos = r.u64()?;
        let clean = r.u64()?;
        let old_base = r.u64()?;
        let next_id = r.u32()?;
        let n_undo = r.count(10)?;
        let n_redo = r.count(10)?;
        if n_undo + n_redo > 2 * MAX_UNDO || clean > (n_undo + n_redo) as u64 {
            return bad("too many steps");
        }
        let mut dec = Dec {
            ops: 0,
            max_id: None,
            rows,
        };
        let mut undo = Vec::with_capacity(n_undo);
        let mut undo_old = Vec::with_capacity(n_undo);
        for _ in 0..n_undo {
            undo_old.push(r.u64()?);
            undo.push(dec.op(&mut r, 0)?);
        }
        let mut redo = Vec::with_capacity(n_redo);
        let mut redo_old = Vec::with_capacity(n_redo);
        for _ in 0..n_redo {
            redo_old.push(r.u64()?);
            redo.push(dec.op(&mut r, 0)?);
        }
        let hidden = r.opt_bits()?;
        let filter = if r.flag()? {
            Some(dec.part(&mut r)?)
        } else {
            None
        };
        if r.u32()? != END || r.left() != 0 {
            return bad("the end is not where it should be");
        }
        if dec.max_id.is_some_and(|m| m >= next_id) || u64::from(next_id) < rows {
            return bad("row ids are past the next id");
        }
        // The positions of every step, from the state now.
        for stack in [&undo, &redo] {
            let mut len = rows;
            for op in stack.iter().rev() {
                walk(op, &mut len, rows)?;
            }
        }
        // Not modified, as the document it was written from (see `is_modified`).
        let clean = clean as usize;
        let n = undo.len();
        let saved = if clean <= n {
            undo[clean..].iter().all(Op::view_only)
        } else {
            let k = clean - n;
            k <= redo.len() && redo[redo.len() - k..].iter().all(Op::view_only)
        };
        if !saved {
            return bad("the history does not end at a saved state");
        }
        // Nothing fails from here on.
        let mut steps = Vec::with_capacity(n_undo + n_redo);
        let base_mark = next_step_id();
        let undo_ids: std::collections::VecDeque<u64> = undo_old
            .iter()
            .map(|&o| {
                let id = next_step_id();
                steps.push((o, id));
                id
            })
            .collect();
        // The nearest redo step is the last held and the next in time.
        let mut redo_ids = vec![0; n_redo];
        for i in (0..n_redo).rev() {
            let id = next_step_id();
            steps.push((redo_old[i], id));
            redo_ids[i] = id;
        }
        steps[n_undo..].reverse();
        self.undo_bytes = undo.iter().map(Op::cost).sum();
        self.redo_bytes = redo.iter().map(Op::cost).sum();
        self.undo = undo;
        self.redo = redo;
        self.undo_ids = undo_ids;
        self.redo_ids = redo_ids;
        self.base_mark = base_mark;
        self.history_pos = history_pos;
        self.clean_depth = Some(clean);
        self.next_id = self
            .next_id
            .max(next_id)
            .max(dec.max_id.map_or(0, |m| m + 1));
        let mut v = match filter {
            Some(p) => p.view(),
            None => View::all(),
        };
        v.hidden = hidden;
        if v.filters() || v.hidden.is_some() {
            self.view = Some(v);
        }
        self.revision += 1;
        Ok(ImportedHistory {
            steps,
            undo_steps: n_undo,
            redo_steps: n_redo,
            old_base_mark: old_base,
            base_mark,
            history_pos,
        })
    }
}

#[cfg(test)]
#[path = "journal_tests.rs"]
mod tests;
