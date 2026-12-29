//! "Put the result in a new tab": a command that would change a tab runs on an
//! unsaved copy of it instead, so the tab it started from is not changed.
//!
//! The copy is listed private when any source is, runs under the source tab's
//! job (its progress bar and Cancel, and closing the source stops it), and is
//! thrown away on an error, a cancel or when there was nothing to do. Its undo
//! history starts empty.

use super::*;
use natendo_engine::editing::Arrange;
use natendo_engine::join::{JoinWrite, KeepRows, Place, Repeats};

/// The source tab's job while its new tab is made (see [`Docs::close`]).
pub(super) const LABEL: &str = "Making a new tab";

/// What a command put in a new tab did.
#[derive(Debug, Serialize)]
pub struct NewTab {
    /// `None`: there was nothing to do, so no tab was made.
    pub info: Option<DocInfo>,
    pub report: OpReport,
    /// `true`: a header row was prepended to the new tab (Join from headerless
    /// table to a table with headers).
    pub added_header: bool,
}

/// Closes the copy unless it was kept (also on errors and panics).
struct Discard<'a>(&'a Docs, Option<u32>);

impl Drop for Discard<'_> {
    fn drop(&mut self) {
        if let Some(id) = self.1 {
            self.0.close(id);
        }
    }
}

/// New names for the columns brought in (from `mine` on) whose title one
/// before them already has: "City (other)". "" keeps a title as it is.
fn apart(titles: &[String], mine: usize) -> Vec<String> {
    let key = |t: &str| t.trim().to_lowercase();
    let mut used: std::collections::HashSet<String> =
        titles.iter().take(mine).map(|t| key(t)).collect();
    let mut out = vec![String::new(); titles.len()];
    for (i, t) in titles.iter().enumerate().skip(mine) {
        if used.insert(key(t)) {
            continue;
        }
        let mut n = 1u32;
        loop {
            let c = if n == 1 {
                format!("{t} (other)")
            } else {
                format!("{t} (other {n})")
            };
            if used.insert(key(&c)) {
                out[i] = c;
                break;
            }
            n += 1;
        }
    }
    out
}

impl Docs {
    /// Tests outside this module: tab `id` came from an encrypted file.
    #[cfg(test)]
    pub(crate) fn mark_encrypted(&self, id: u32) {
        let e = self.get(id).unwrap();
        e.encrypted_copy.store(true, Ordering::SeqCst);
    }

    /// List `doc`, made from the tabs `from`, as a new unsaved tab: private
    /// when any of them is (and offering encryption when one came from an
    /// encrypted file) from the moment it is listed, so it never gets a
    /// recovery copy or an earlier save it should not.
    pub(super) fn add_derived(&self, doc: Document, from: &[u32]) -> CmdResult<u32> {
        self.add_derived_marked(doc, from, (false, false))
    }

    /// Whether any of the tabs is (private, from an encrypted file).
    pub(super) fn secret_of(&self, from: &[u32]) -> (bool, bool) {
        let (mut private, mut encrypted) = (false, false);
        for e in from.iter().filter_map(|&f| self.get(f).ok()) {
            private |= e.private.load(Ordering::SeqCst);
            encrypted |= e.encrypted_copy.load(Ordering::SeqCst)
                || e.encrypted_from
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .is_some();
        }
        (private, encrypted)
    }

    /// Data of the tabs `from` is about to go into the open tab `dst`: call
    /// it before the change, so no recovery copy ever holds the values.
    pub(super) fn take_secrets(&self, dst: u32, from: &[u32]) {
        self.mark_secret(dst, self.secret_of(from));
    }

    /// [`Docs::take_secrets`] when what the source was is already known:
    /// (private, encrypted). The marks stay when the change is undone.
    pub(super) fn mark_secret(&self, dst: u32, (private, encrypted): (bool, bool)) {
        if !private && !encrypted {
            return;
        }
        if let Ok(e) = self.get(dst) {
            e.private.store(true, Ordering::SeqCst);
            e.private_origin.store(true, Ordering::SeqCst);
            if encrypted {
                e.encrypted_copy.store(true, Ordering::SeqCst);
            }
            crate::recovery::forget(dst);
            if let Some(p) = e.current_path() {
                crate::journal::purge_soon(p);
            }
        }
    }

    /// The window put data of tab `src` on the clipboard (`seq`: Windows'
    /// change count then). Told twice for one count (two tabs), both count.
    /// What cannot be asked counts as marked: a tab that is gone, and a
    /// count that is unknown (any later paste is taken for this copy).
    pub fn clip_copied(&self, src: u32, seq: Option<u32>) {
        let (p, e) = match self.get(src) {
            Ok(_) => self.secret_of(&[src]),
            Err(_) => (true, true),
        };
        self.clip_add((p, e), seq);
    }

    /// [`Docs::clip_copied`] for a source already asked: (private,
    /// encrypted). Late news of an older copy never replaces a newer one's.
    pub fn clip_add(&self, (p, e): (bool, bool), seq: Option<u32>) {
        let mut kept = self.clip_from.lock().unwrap_or_else(|p| p.into_inner());
        if matches!((*kept, seq), (Some((Some(k), _)), Some(s)) if k > s) {
            return;
        }
        let (kp, ke) = kept.filter(|k| k.0 == seq).map_or((false, false), |k| k.1);
        *kept = Some((seq, (p || kp, e || ke)));
    }

    /// (private, encrypted) for a file that is not open but whose values are
    /// on screen. One that cannot be read counts as marked.
    pub fn file_secret(&self, path: &Path) -> (bool, bool) {
        let mut head = [0u8; 8];
        match std::fs::File::open(path).and_then(|mut f| std::io::Read::read(&mut f, &mut head)) {
            Ok(n) => {
                let encrypted = natendo_engine::crypt::is_encrypted(&head[..n]);
                (encrypted || self.is_private_path(path), encrypted)
            }
            Err(_) => (true, true),
        }
    }

    /// The window put on the clipboard something shown from files that are
    /// not open: `files`, and the files picked for the combine `combine`.
    /// `also`: what other such sources already are.
    pub fn clip_copied_files(
        &self,
        files: &[PathBuf],
        combine: Option<u64>,
        also: (bool, bool),
        seq: Option<u32>,
    ) {
        let (mut p, mut e) = also;
        let picked = combine.map(|t| self.combine_session(t, |s| Ok(s.paths.clone())));
        let picked = match picked {
            Some(Ok(paths)) => paths,
            Some(Err(_)) => {
                (p, e) = (true, true);
                Vec::new()
            }
            None => Vec::new(),
        };
        for path in files.iter().chain(&picked) {
            let (fp, fe) = self.file_secret(path);
            p |= fp;
            e |= fe;
        }
        self.clip_add((p, e), seq);
    }

    /// Whether any file picked for the combine `token` is private or encrypted.
    /// Fails closed if the combine session is missing.
    pub fn combine_is_secret(&self, token: u64) -> bool {
        match self.combine_session(token, |s| Ok(s.paths.clone())) {
            Ok(paths) => paths.iter().any(|p| {
                let (fp, fe) = self.file_secret(p);
                fp || fe
            }),
            Err(_) => true,
        }
    }

    /// (private, encrypted) for the clipboard's text, read at count `seq`.
    pub fn clip_mark(&self, seq: Option<u32>) -> (bool, bool) {
        let kept = *self.clip_from.lock().unwrap_or_else(|p| p.into_inner());
        kept.filter(|k| k.0.is_none() || seq.is_none() || k.0 == seq)
            .map_or((false, false), |k| k.1)
    }

    /// A paste into `dst` is starting, from either window.
    pub fn clip_pasting(&self, dst: u32, seq: Option<u32>) {
        self.mark_secret(dst, self.clip_mark(seq));
    }

    /// [`Docs::add_derived`] when a source is not a tab: `also` says it is
    /// (private, encrypted).
    pub(crate) fn add_derived_marked(
        &self,
        doc: Document,
        from: &[u32],
        also: (bool, bool),
    ) -> CmdResult<u32> {
        let (p, e) = self.secret_of(from);
        let (private, encrypted) = (p || also.0, e || also.1);
        let (id, entry) = self.insert_with(doc, false, private || encrypted, encrypted)?;
        self.inherit_private(id, from, &[]);
        if also.0 || also.1 {
            entry.private_origin.store(true, Ordering::SeqCst);
        }
        crate::recovery::forget(id);
        Ok(id)
    }

    /// Copy tab `id` into a new tab called `title` and run `run` on the copy
    /// (it says whether anything changed). `also`: other tabs the result
    /// reads. `extra`: memory the command needs beyond the copy.
    fn on_a_copy<T>(
        &self,
        id: u32,
        title: &str,
        also: &[u32],
        extra: u64,
        run: impl FnOnce(u32) -> CmdResult<(T, bool)>,
    ) -> CmdResult<(Option<DocInfo>, T)> {
        let title = clean_title(title);
        if title.is_empty() {
            return Err(CmdError::new("invalid", "the new tab needs a name"));
        }
        let entry = self.get(id)?;
        if entry.peeking.load(Ordering::Relaxed) {
            return Err(CmdError::new(
                "peeking",
                "this tab is showing an earlier step: go back to now first",
            ));
        }
        let job = entry.start(LABEL)?;
        let copy = {
            let d = entry.read();
            if !d.is_indexed() {
                return Err(Error::StillLoading.into());
            }
            dup::new_tab_guard(d.duplicate_bytes().saturating_add(extra))?;
            d.duplicate(&job.progress)?
        };
        let mut from = vec![id];
        from.extend_from_slice(also);
        let nid = self.add_derived(copy, &from)?;
        let mut guard = Discard(self, Some(nid));
        let new = self.get(nid)?;
        // The copy's own jobs report to, and are cancelled by, the source's.
        *new.lent.lock().unwrap_or_else(|p| p.into_inner()) = Some(job.progress.clone());
        self.set_title_of(nid, title);
        let out = run(nid);
        if job.progress.cancel.load(Ordering::Relaxed) || entry.closed.load(Ordering::SeqCst) {
            return Err(Error::Cancelled.into());
        }
        let (out, changed) = out?;
        if !changed {
            return Ok((None, out));
        }
        new.write().forget_history();
        *new.recipe.lock().unwrap_or_else(|p| p.into_inner()) = RecipeLog::default();
        *new.checkpoints.lock().unwrap_or_else(|p| p.into_inner()) = Checkpoints::default();
        *new.lent.lock().unwrap_or_else(|p| p.into_inner()) = None;
        self.join_close(nid);
        let info = self.info(nid)?;
        guard.1 = None;
        Ok((Some(info), out))
    }

    /// Memory the command needs on top of the copy, judged from its size.
    fn new_tab_extra(&self, id: u32, op: &DataOp) -> CmdResult<u64> {
        let (rows, cols, bytes) = {
            let e = self.get(id)?;
            let d = e.read();
            (
                d.total_rows(),
                u64::from(d.col_count()),
                d.duplicate_bytes(),
            )
        };
        let cells = |n: u64| n.saturating_mul(dup::CELL_COST);
        Ok(match op {
            DataOp::Append { other, .. } => {
                let e = self.get(*other)?;
                let d = e.read();
                cells(d.row_count().saturating_mul(u64::from(d.col_count())))
            }
            DataOp::Join {
                other,
                list,
                list_id,
                spec,
            } => {
                let brought = match spec.write {
                    JoinWrite::Nothing => 0,
                    _ if spec.repeats == Repeats::Count => 1,
                    _ => spec.columns.len() as u64,
                };
                // Only "every match as its own row" can add rows: count them.
                let mut more = 0;
                if spec.repeats == Repeats::Every && brought > 0 {
                    check_join_text(spec)?;
                    let src = self.join_source(
                        id,
                        *other,
                        list.as_deref(),
                        *list_id,
                        spec,
                        &Progress::new(),
                    );
                    let preview = src.and_then(|s| {
                        let e = self.get(id)?;
                        let d = e.read();
                        Ok(d.preview_join(&s, spec, &Progress::new())?)
                    });
                    // The copy makes its own index: do not keep this one.
                    if let Some(j) = self
                        .joins
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .get_mut(&id)
                    {
                        j.source = None;
                    }
                    more = preview?.report.extra_rows;
                }
                cells(
                    rows.saturating_add(more)
                        .saturating_mul(brought)
                        .saturating_add(more.saturating_mul(cols)),
                )
            }
            DataOp::SplitRows { .. } | DataOp::ExplodeRows { .. } => {
                bytes.saturating_add(cells(rows))
            }
            DataOp::Arrange { .. } => 0,
            _ => cells(rows),
        })
    }

    /// Run `op` on a copy of tab `id` in a new tab called `title`. `keep`
    /// (Join only): this table's columns that go into the result.
    /// `add_header` (Join only): prepend a header row when this table has no
    /// header and the other table does.
    pub fn data_op_new_tab(
        &self,
        id: u32,
        title: &str,
        op: DataOp,
        keep: Option<Vec<u32>>,
        add_header: bool,
    ) -> CmdResult<NewTab> {
        let also = match &op {
            DataOp::Join { other, .. } => other.iter().copied().collect(),
            DataOp::Append { other, .. } => vec![*other],
            DataOp::RemoveDuplicates { .. }
            | DataOp::MergeRows { .. }
            | DataOp::SplitRows { .. }
            | DataOp::ExplodeRows { .. }
            | DataOp::ExplodeColumns { .. }
            | DataOp::Arrange { .. } => Vec::new(),
            _ => {
                return Err(CmdError::new(
                    "invalid",
                    "this command cannot put its result in a new tab",
                ))
            }
        };
        // Every match as its own row with nothing to bring in: the key is
        // joined in to make the rows, and left out of the result after.
        let mut op = op;
        let mut spare = false;
        if let DataOp::Join { spec, .. } = &mut op {
            if spec.repeats == Repeats::Every
                && spec.write == JoinWrite::Nothing
                && spec.keep_rows != KeepRows::Unmatched
            {
                spec.write = JoinWrite::New;
                spec.columns = spec.other_keys.iter().take(1).copied().collect();
                spare = true;
            }
        }
        let extra = self.new_tab_extra(id, &op)?;
        let (info, (mut report, added_header)) =
            self.on_a_copy(id, title, &also, extra, |nid| {
                let (report, added_header) = match op {
                    DataOp::Join {
                        other,
                        list,
                        list_id,
                        spec,
                    } => {
                        // A pasted list is kept under the source tab.
                        let list = match list_id {
                            Some(l) => Some(self.kept_list(id, l)?),
                            None => list,
                        };
                        self.join_on_copy(
                            nid,
                            other,
                            list,
                            spec,
                            keep.unwrap_or_default(),
                            spare,
                            add_header,
                        )?
                    }
                    op => (self.data_op(nid, op)?, false),
                };
                let changed = self.get(nid)?.read().revision() > 0;
                Ok(((report, added_header), changed))
            })?;
        report.info = None;
        let made = info.is_some();
        Ok(NewTab {
            info,
            report,
            added_header: made && added_header,
        })
    }

    fn kept_list(&self, doc: u32, list: u64) -> CmdResult<String> {
        let joins = self.joins.lock().unwrap_or_else(|p| p.into_inner());
        joins
            .get(&doc)
            .and_then(|j| j.lists.iter().find(|(i, _)| *i == list))
            .map(|(_, t)| t.to_string())
            .ok_or_else(|| Error::Invalid("paste the list again".into()).into())
    }

    /// The join on the copy `id`, then only the columns kept: `keep` of this
    /// table's (in file order), then the ones brought in (`spare`: those
    /// only made rows, and are left out). Returns `(report, added_header)`.
    #[allow(clippy::too_many_arguments)]
    fn join_on_copy(
        &self,
        id: u32,
        other: Option<u32>,
        list: Option<String>,
        mut spec: JoinSpec,
        mut keep: Vec<u32>,
        spare: bool,
        add_header: bool,
    ) -> CmdResult<(OpReport, bool)> {
        if matches!(spec.write, JoinWrite::Overwrite | JoinWrite::FillBlanks) {
            return Err(CmdError::new(
                "invalid",
                "a join into a new tab adds columns; it does not write over any",
            ));
        }
        spec.place = Place::End;
        spec.add_unmatched = false;
        spec.targets.clear();
        let keep_first = spec.keep_first;
        let other_header = spec.other_header;
        let repeats = spec.repeats;
        let prefix = spec.prefix.clone();
        let width = self.get(id)?.read().col_count();
        keep.sort_unstable();
        keep.dedup();
        if keep.last().is_some_and(|&c| c >= width) {
            return Err(Error::OutOfRange.into());
        }
        // Every row kept and nothing brought in: only the columns to choose.
        let (mut report, their_raw_titles) =
            if spec.write == JoinWrite::Nothing && spec.keep_rows == KeepRows::All {
                (OpReport::default(), Vec::new())
            } else {
                self.data_op_join_titles(
                    id,
                    DataOp::Join {
                        other,
                        list,
                        list_id: None,
                        spec,
                    },
                )?
            };
        if let Some(j) = report.join.as_mut().filter(|_| spare) {
            j.cols = 0;
        }
        let added = report.join.as_ref().map_or(0, |j| j.cols);
        let mine = keep.len();
        let mut order = keep;
        order.extend(width..width + added);
        if order.is_empty() {
            return Err(CmdError::new(
                "invalid",
                "tick at least one column for the new tab",
            ));
        }
        let make_header = add_header
            && !keep_first
            && other_header
            && other.is_some()
            && added > 0
            && repeats != Repeats::Count
            && !spare;
        if make_header && their_raw_titles.len() != added as usize {
            return Err(CmdError::new(
                "invalid",
                "header column count does not match joined columns",
            ));
        }
        let entry = self.get(id)?;
        let (names, header_row, protected) = {
            let d = entry.read();
            let names = if keep_first {
                apart(&d.titles(&order, true), mine)
            } else {
                Vec::new()
            };
            let header_row = if make_header {
                let mut h = d.titles(&order[..mine], false);
                h.extend(their_raw_titles.into_iter().map(|t| format!("{prefix}{t}")));
                let renamed = apart(&h, mine);
                for (slot, r) in h.iter_mut().zip(renamed) {
                    if !r.is_empty() {
                        *slot = r;
                    }
                }
                Some(h)
            } else {
                None
            };
            (names, header_row, d.protected_cols())
        };
        // Protected columns left out must not stop the copy being cut down.
        entry.write().set_protected(&[]);
        self.data_op(
            id,
            DataOp::Arrange {
                spec: Arrange {
                    order: order.clone(),
                    names,
                    keep_first,
                },
            },
        )?;
        let still: Vec<u32> = (0u32..)
            .zip(&order)
            .filter(|(_, c)| protected.contains(c))
            .map(|(i, _)| i)
            .collect();
        entry.write().set_protected(&still);
        if let Some(row) = header_row {
            entry.write().prepend_row(row)?;
        }
        Ok((report, make_header))
    }

    /// [`Docs::run_recipe`] on a copy of tab `id` in a new tab: a run that
    /// fails leaves no tab, and the source as it was.
    pub fn run_recipe_new_tab(
        &self,
        id: u32,
        title: &str,
        recipe: &Recipe,
        answers: &[(String, String)],
        now: f64,
        force: bool,
    ) -> CmdResult<NewTab> {
        let (extra, types) = {
            let e = self.get(id)?;
            let d = e.read();
            (
                d.duplicate_bytes()
                    .saturating_add(d.total_rows().saturating_mul(dup::CELL_COST)),
                d.type_overlay().clone(),
            )
        };
        let (info, notes) = self.on_a_copy(id, title, &[], extra, |nid| {
            let info = self.run_recipe(nid, recipe, answers, now, force)?;
            let new = self.get(nid)?;
            let d = new.read();
            let changed = d.revision() > 0 || *d.type_overlay() != types;
            Ok((info.run_notes, changed))
        })?;
        let info = info.map(|mut i| {
            i.run_notes = notes;
            i
        });
        Ok(NewTab {
            info,
            report: OpReport::default(),
            added_header: false,
        })
    }
}

#[cfg(test)]
#[path = "docs_newtab_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "docs_derived_tests.rs"]
mod derived_tests;
