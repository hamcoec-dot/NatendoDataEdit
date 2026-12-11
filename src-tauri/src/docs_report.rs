//! "Open as a new tab" on a report: the whole list, built here, as a new
//! unsaved tab with a title row. Nothing is changed in the tabs it reads.
//!
//! The tab is private from the moment it is listed when any source is. A list
//! that cannot be given whole says "first N of M" in its name. Values go in as
//! the text they are.

use super::*;
use natendo_engine::folder::FolderSearch;
use natendo_engine::fuzzy::MatchSpec;
use natendo_engine::reshape::MAX_TABLE_BYTES;
use natendo_engine::table::Sink;

/// Most lines one list holds (a spreadsheet's worth).
pub const MAX_LINES: u64 = 1_000_000;
/// Memory one line is judged to take while the list is made and indexed.
const LINE_COST: u64 = 300;

/// One tab Find all looked in.
#[derive(Debug, Deserialize)]
pub struct FindTarget {
    pub doc: u32,
    pub spec: FindSpec,
    /// Its first row holds titles.
    pub header: bool,
}

/// Which report. `doc` is the tab asked from: its progress and Cancel.
#[derive(Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ReportAsk {
    /// A report the screen holds whole (or says how much of): its lines, and
    /// the tabs it was made from.
    Rows {
        from: Vec<u32>,
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
        total: u64,
    },
    Folder {
        dir: String,
        spec: FolderSearch,
    },
    Find {
        doc: u32,
        searches: Vec<FindTarget>,
    },
    Checks {
        doc: u32,
        spec: Box<CheckSpec>,
        /// Words for each rule, by its number.
        rules: Vec<String>,
    },
    Changes {
        doc: u32,
        header: bool,
    },
    Since {
        doc: u32,
        checkpoint: u32,
        header: bool,
    },
    Patch {
        doc: u32,
    },
    Updates {
        doc: u32,
        header: bool,
    },
    Match {
        doc: u32,
        other: Option<u32>,
        spec: MatchSpec,
    },
}

/// The tab made, and how much of the report is in it.
#[derive(Debug, Serialize)]
pub struct ReportTab {
    pub info: DocInfo,
    pub rows: u64,
    pub total: u64,
}

/// A list ready to open.
struct Made {
    table: natendo_engine::reshape::Table,
    rows: u64,
    total: u64,
    from: Vec<u32>,
    /// A source that is no tab is (private, encrypted).
    also: (bool, bool),
    /// What else the name must say.
    note: &'static str,
}

/// Lines being gathered, within the cap and free memory.
struct List {
    sink: Sink,
    lines: u64,
    max: u64,
}

impl List {
    /// `expected`: about how many lines there will be.
    fn new<S: AsRef<str>>(titles: &[S], expected: u64, max: u64) -> CmdResult<List> {
        dup::new_tab_guard(expected.min(max).saturating_mul(LINE_COST))?;
        let mut sink = Sink::new(None);
        sink.row(titles)?;
        Ok(List {
            sink,
            lines: 0,
            max,
        })
    }

    /// Add a line, unless the list is full (the name then says so).
    fn put<S: AsRef<str>>(&mut self, cells: &[S]) -> CmdResult<()> {
        if self.lines >= self.max {
            return Ok(());
        }
        self.sink.row(cells)?;
        self.lines += 1;
        // Long values can outgrow the first judgement.
        if self.lines % 20_000 == 0 {
            dup::new_tab_guard((MAX_TABLE_BYTES - self.sink.room()) as u64)?;
        }
        Ok(())
    }

    fn made(self, total: u64, from: Vec<u32>) -> Made {
        Made {
            rows: self.lines,
            total: total.max(self.lines),
            table: self.sink.finish_padded(),
            from,
            also: (false, false),
            note: "",
        }
    }
}

/// Text written within free memory.
struct Guarded {
    out: Vec<u8>,
    next: usize,
    refused: Option<CmdError>,
}

impl std::io::Write for Guarded {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.out.extend_from_slice(buf);
        if self.out.len() >= self.next {
            self.next += 16 << 20;
            let over = (self.out.len() > MAX_TABLE_BYTES)
                .then(|| CmdError::new("too_large", "the new table would be too large"));
            if let Some(e) = over.or_else(|| dup::new_tab_guard(self.out.len() as u64).err()) {
                self.refused = Some(e);
                return Err(std::io::Error::other("stopped"));
            }
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// 1234567 as "1,234,567".
fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

impl Docs {
    /// Open a report as a new tab called `title`. `folder` is the running
    /// folder search's progress and Cancel.
    pub fn report_tab(
        &self,
        title: &str,
        ask: ReportAsk,
        folder: &Progress,
    ) -> CmdResult<ReportTab> {
        self.report_tab_up_to(title, ask, folder, MAX_LINES)
    }

    pub(super) fn report_tab_up_to(
        &self,
        title: &str,
        ask: ReportAsk,
        folder: &Progress,
        max: u64,
    ) -> CmdResult<ReportTab> {
        let name = clean_title(title);
        if name.is_empty() {
            return Err(CmdError::new("invalid", "the new tab needs a name"));
        }
        let made = match ask {
            ReportAsk::Rows {
                from,
                columns,
                rows,
                total,
            } => {
                for &f in &from {
                    self.get(f)?;
                }
                let mut list = List::new(&columns, rows.len() as u64, max)?;
                for r in &rows {
                    list.put(r)?;
                }
                list.made(total, from)
            }
            ReportAsk::Folder { dir, spec } => self.folder_list(&dir, &spec, folder, max)?,
            ReportAsk::Find { doc, searches } => self.find_list(doc, &searches, max)?,
            ReportAsk::Checks { doc, spec, rules } => self.checks_list(doc, &spec, &rules, max)?,
            ReportAsk::Changes { doc, header } => self.changes_made(doc, header)?,
            ReportAsk::Since {
                doc,
                checkpoint,
                header,
            } => self.since_made(doc, checkpoint, header, max)?,
            ReportAsk::Patch { doc } => self.patch_list(doc, max)?,
            ReportAsk::Updates { doc, header } => self.updates_made(doc, header, max)?,
            ReportAsk::Match { doc, other, spec } => self.match_list(doc, other, &spec, max)?,
        };
        if made.rows == 0 {
            return Err(CmdError::new("invalid", "there is nothing to list"));
        }
        let mut tail = String::new();
        if made.rows < made.total {
            tail = format!(
                " (first {} of {})",
                thousands(made.rows),
                thousands(made.total)
            );
        }
        tail.push_str(made.note);
        let mut name: String = name.chars().take(120 - tail.chars().count()).collect();
        name.push_str(&tail);
        let doc = made.table.into_document()?;
        let id = self.add_derived_marked(doc, &made.from, made.also)?;
        self.set_title_of(id, name);
        Ok(ReportTab {
            info: self.info(id)?,
            rows: made.rows,
            total: made.total,
        })
    }

    /// (private, encrypted) when any of these files is.
    pub(super) fn secret_files(&self, paths: &[PathBuf]) -> (bool, bool) {
        paths.iter().fold((false, false), |a, p| {
            let b = self.secret_file(p);
            (a.0 || b.0, a.1 || b.1)
        })
    }

    /// (private, encrypted) for a file a report read from disk.
    fn secret_file(&self, path: &Path) -> (bool, bool) {
        let mut head = Vec::new();
        let sealed = std::fs::File::open(path)
            .and_then(|f| std::io::Read::read_to_end(&mut std::io::Read::take(f, 64), &mut head))
            .is_ok()
            && natendo_engine::crypt::is_encrypted(&head);
        let open: Vec<u32> = self
            .map()
            .iter()
            .filter(|(_, e)| {
                e.current_path()
                    .is_some_and(|p| natendo_engine::save::same_path(&p, path))
            })
            .map(|(k, _)| *k)
            .collect();
        let (private, encrypted) = self.secret_of(&open);
        (
            private || sealed || self.is_private_path(path),
            encrypted || sealed,
        )
    }

    fn folder_list(
        &self,
        dir: &str,
        spec: &FolderSearch,
        progress: &Progress,
        max: u64,
    ) -> CmdResult<Made> {
        use natendo_engine::folder::search_folder_up_to;
        let dir = PathBuf::from(dir);
        if !dir.is_dir() {
            return Err(CmdError::new("invalid", "choose a folder to search"));
        }
        // Counted first, so a list too big for memory is refused up front.
        let count = search_folder_up_to(&dir, spec, 0, 0, progress)?;
        let most = usize::try_from(count.cells.min(max)).unwrap_or(usize::MAX);
        let mut list = List::new(&["File", "Row", "Column", "Text"], count.cells, u64::MAX)?;
        let found = search_folder_up_to(&dir, spec, most, most, progress)?;
        let short = |p: &Path| p.strip_prefix(&dir).unwrap_or(p).display().to_string();
        let mut also = (false, false);
        let mut seen: Option<&Path> = None;
        for h in &found.hits {
            if seen != Some(h.path.as_path()) {
                seen = Some(h.path.as_path());
                let (p, e) = self.secret_file(&h.path);
                also = (also.0 || p, also.1 || e);
            }
            list.put(&[
                short(&h.path),
                (h.row + 1).to_string(),
                (h.col + 1).to_string(),
                h.text.clone(),
            ])?;
        }
        for (path, why) in &found.skipped {
            list.put(&[
                short(path),
                String::new(),
                String::new(),
                format!("(could not be read: {why})"),
            ])?;
        }
        let beside = found.skipped.len() as u64;
        let mut made = list.made(found.cells + beside, Vec::new());
        made.also = also;
        if found.too_many_files {
            made.note = " (only the first files of the folder)";
        }
        Ok(made)
    }

    fn find_list(&self, doc: u32, searches: &[FindTarget], max: u64) -> CmdResult<Made> {
        let entry = self.get(doc)?;
        let job = entry.start(newtab::LABEL)?;
        let mut total = 0u64;
        for s in searches {
            let e = self.get(s.doc)?;
            let d = e.read();
            total += d.find_all(&s.spec, 0, &job.progress)?.cells;
        }
        let mut list = List::new(&["File", "Row", "Column", "Text", "Hidden row"], total, max)?;
        for s in searches {
            let room = max - list.lines;
            if room == 0 {
                break;
            }
            let file = self.info(s.doc)?.name;
            let e = self.get(s.doc)?;
            let d = e.read();
            let room = usize::try_from(room).unwrap_or(usize::MAX);
            let found = d.find_all_whole(&s.spec, room, &job.progress)?;
            let all: Vec<u32> = (0..d.col_count()).collect();
            let titles = d.titles(&all, s.header);
            for h in found.hits {
                list.put(&[
                    file.as_str(),
                    &(h.number + 1).to_string(),
                    titles.get(h.col as usize).map_or("", String::as_str),
                    &h.text,
                    if h.hidden { "yes" } else { "" },
                ])?;
            }
        }
        done(&entry, &job)?;
        Ok(list.made(total, searches.iter().map(|s| s.doc).collect()))
    }

    fn checks_list(
        &self,
        doc: u32,
        spec: &CheckSpec,
        rules: &[String],
        max: u64,
    ) -> CmdResult<Made> {
        let entry = self.get(doc)?;
        let job = entry.start(newtab::LABEL)?;
        // The other tabs the rules read are sources too.
        let names = self.tab_names();
        let mut from = vec![doc];
        for c in &spec.checks {
            if let CheckKind::ForeignKey { table, .. } = &c.kind {
                from.extend(tab_named(&names, table).ok());
            }
        }
        for c in &spec.table_checks {
            if let natendo_engine::tablecheck::TableCheckKind::RowCountSameAs { table } = &c.kind {
                from.extend(tab_named(&names, table).ok());
            }
        }
        let spec = &self.with_keys(doc, spec, Some(&job.progress))?;
        let d = entry.read();
        let count = d.run_checks_listing(spec, 0, &job.progress)?.problems;
        let mut list = List::new(&["Row", "Column", "Rule", "Value"], count, max)?;
        let most = usize::try_from(count.min(max)).unwrap_or(usize::MAX);
        let report = d.run_checks_listing(spec, most, &job.progress)?;
        let all: Vec<u32> = (0..d.col_count()).collect();
        let titles = d.titles(&all, spec.keep_first);
        let rule = |i: u32| {
            rules
                .get(i as usize)
                .cloned()
                .unwrap_or_else(|| format!("Rule {}", i + 1))
        };
        // Whole-table results first, so a long list never pushes them out.
        let mut extra = 0u64;
        for t in report.table.iter().filter(|t| t.ok != Some(true)) {
            let found = match t.ok {
                None => "did not run".to_string(),
                _ => format!("{} (wants {})", t.actual, t.expected),
            };
            list.put(&["", "(whole table)", &t.name, &found])?;
            extra += 1;
        }
        for n in &report.not_run {
            list.put(&["", "", &rule(n.check), &format!("did not run: {}", n.why)])?;
            extra += 1;
        }
        for p in &report.listed {
            let column = p.col.map_or("(the row)", |c| {
                titles.get(c as usize).map_or("", String::as_str)
            });
            list.put(&[&(p.row + 1).to_string(), column, &rule(p.check), &p.value])?;
        }
        drop(d);
        done(&entry, &job)?;
        Ok(list.made(report.problems + extra, from))
    }

    fn changes_made(&self, doc: u32, header: bool) -> CmdResult<Made> {
        let entry = self.get(doc)?;
        let job = entry.start(newtab::LABEL)?;
        let d = entry.read();
        let counts = d.change_list(&job.progress)?;
        let expected = counts
            .cells_total
            .saturating_add(counts.added_total)
            .saturating_add(counts.deleted_total);
        dup::new_tab_guard(expected.saturating_mul(LINE_COST))?;
        let titles: Vec<String> = (0..d.col_count())
            .map(|c| {
                header
                    .then(|| d.cell(0, c))
                    .flatten()
                    .filter(|t| !t.is_empty())
                    .unwrap_or_else(|| format!("Column {}", c + 1))
            })
            .collect();
        let mut out = Guarded {
            out: Vec::new(),
            next: 16 << 20,
            refused: None,
        };
        let list = d.write_change_report(&mut out, &titles, false, &job.progress);
        if let Some(e) = out.refused.take() {
            return Err(e);
        }
        let list = list?;
        let past = (list.added_total - list.added_rows.len() as u64)
            + (list.deleted_total - list.deleted_rows.len() as u64);
        let rows = list.cells_total
            + (list.added_rows.len()
                + list.deleted_rows.len()
                + list.added_cols.len()
                + list.cleared_cols.len()
                + list.deleted_cols.len()) as u64
            + u64::from(list.moved_cols)
            + u64::from(list.reordered);
        drop(d);
        done(&entry, &job)?;
        Ok(Made {
            table: natendo_engine::reshape::Table {
                bytes: out.out,
                rows: rows + 1,
                cols: 6,
            },
            rows,
            total: rows + past,
            from: vec![doc],
            also: (false, false),
            note: "",
        })
    }

    fn since_made(&self, doc: u32, cp: u32, header: bool, max: u64) -> CmdResult<Made> {
        let entry = self.get(doc)?;
        self.with_since(&entry, cp, header, |d, plan, mark| {
            let job = entry.start(newtab::LABEL)?;
            let total = plan.totals.entries;
            let mut list = List::new(&["Row now", "Column", "Was", "Now"], total, max)?;
            since_lines(d, plan, mark, header, max, |f| {
                if job.progress.cancel.load(Ordering::Relaxed) {
                    return Err(Error::Cancelled.into());
                }
                list.put(f)
            })?;
            done(&entry, &job)?;
            Ok(list.made(total, vec![doc]))
        })
    }

    fn patch_list(&self, doc: u32, max: u64) -> CmdResult<Made> {
        let entry = self.get(doc)?;
        let job = entry.start(newtab::LABEL)?;
        let (patch, mut report, revision, secret) = {
            let kept = entry.patch.lock().unwrap_or_else(|p| p.into_inner());
            let k = kept
                .as_ref()
                .ok_or_else(|| CmdError::new("invalid", "choose the patch file again"))?;
            let secret = (k.private, k.encrypted);
            (k.patch.clone(), k.report.clone(), k.revision, secret)
        };
        let total = report.lines_total;
        dup::new_tab_guard(total.min(max).saturating_mul(LINE_COST))?;
        // The dry run kept only its first lines: run it again for them all,
        // while the table is as it was then.
        if total > report.lines.len() as u64 {
            let d = entry.read();
            if d.revision() == revision {
                let most = usize::try_from(total.min(max)).unwrap_or(usize::MAX);
                report = Arc::new(d.plan_patch_listing(&patch, most, &job.progress)?.1);
            }
        }
        let most = usize::try_from(max).unwrap_or(usize::MAX);
        if report.lines.len() > most {
            Arc::make_mut(&mut report).lines.truncate(most);
        }
        let table = report.table()?;
        done(&entry, &job)?;
        Ok(Made {
            table,
            rows: report.lines.len() as u64,
            total,
            from: vec![doc],
            also: secret,
            note: "",
        })
    }

    fn updates_made(&self, doc: u32, header: bool, max: u64) -> CmdResult<Made> {
        let entry = self.get(doc)?;
        let job = entry.start(newtab::LABEL)?;
        let held = entry.updates.lock().unwrap_or_else(|p| p.into_inner());
        let kept = held
            .as_ref()
            .ok_or_else(|| CmdError::new("invalid", "compare with the newer file again"))?;
        let d = entry.read();
        let all: Vec<u32> = (0..d.col_count()).collect();
        let titles = d.titles(&all, header);
        let columns = ["Change", "Row here", "Column", "Value here", "Newer value"];
        let mut sink: Option<List> = None;
        // Counted first, for the memory judgement.
        let count = d.update_lines::<CmdError>(&kept.updates, &titles, 0, |_| Ok(()))?;
        let list = sink.insert(List::new(&columns, count, max)?);
        let total = d.update_lines::<CmdError>(&kept.updates, &titles, max, |f| {
            if job.progress.cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled.into());
            }
            list.put(f)
        })?;
        let (also, other) = (kept.other_secret, kept.other_tab);
        drop(d);
        drop(held);
        done(&entry, &job)?;
        let mut made = sink.expect("made above").made(total, vec![doc, other]);
        made.also = also;
        Ok(made)
    }

    fn match_list(
        &self,
        doc: u32,
        other: Option<u32>,
        spec: &MatchSpec,
        max: u64,
    ) -> CmdResult<Made> {
        use natendo_engine::fuzzy::{find_matches_up_to, MatchSide};
        if spec.fields.is_empty() || spec.fields.len() > natendo_engine::fuzzy::MAX_FIELDS {
            return Err(CmdError::new("invalid", "choose the columns to compare"));
        }
        let (here, there, kinds) = spec.columns();
        let other = other.filter(|&o| o != doc);
        let entry = self.get(doc)?;
        let job = entry.start(newtab::LABEL)?;
        // Two tabs are never locked together.
        let other_side = match other {
            Some(o) => {
                let e = self.get(o)?;
                let d = e.read();
                let side = MatchSide::build(
                    &d,
                    &there,
                    &kinds,
                    &[],
                    spec.other_header,
                    spec.read,
                    &job.progress,
                )?;
                Some((e.clone(), side, d.revision()))
            }
            None => None,
        };
        let (side, revision) = {
            let d = entry.read();
            let s = MatchSide::build(
                &d,
                &here,
                &kinds,
                &[],
                spec.keep_first,
                spec.read,
                &job.progress,
            )?;
            (s, d.revision())
        };
        let most = usize::try_from(max).unwrap_or(usize::MAX);
        let report = find_matches_up_to(
            &side,
            other_side.as_ref().map(|o| &o.1),
            spec,
            most,
            &job.progress,
        )?;
        let changed = || CmdError::new("changed", "a table changed while matching; try again");
        // The values as they are in the files (not as they were compared).
        let values = |d: &Document, row: u64, cols: &[u32]| -> Vec<String> {
            cols.iter()
                .map(|&c| d.cell(row, c).unwrap_or_default())
                .collect()
        };
        let there_titles;
        let there_values: Vec<Vec<String>> = {
            let (e, rev, titles_header) = match &other_side {
                Some((e, _, r)) => (e.clone(), *r, spec.other_header),
                None => (entry.clone(), revision, spec.keep_first),
            };
            let d = e.read();
            if d.revision() != rev {
                return Err(changed());
            }
            there_titles = d.titles(&there, titles_header);
            let cells = (report.listed.len() * there.len()) as u64;
            dup::new_tab_guard(cells.saturating_mul(LINE_COST))?;
            report
                .listed
                .iter()
                .map(|c| values(&d, c.other_row, &there))
                .collect()
        };
        let d = entry.read();
        if d.revision() != revision {
            return Err(changed());
        }
        let here_titles = d.titles(&here, spec.keep_first);
        let mut columns = vec!["Score".to_string(), "Row here".into(), "Row there".into()];
        for (a, b) in here_titles.iter().zip(&there_titles) {
            columns.push(format!("{a} (here)"));
            columns.push(format!("{b} (there)"));
        }
        let mut list = List::new(&columns, report.listed.len() as u64, max)?;
        for (c, theirs) in report.listed.iter().zip(there_values) {
            let mut line = vec![
                c.score.to_string(),
                (c.row + 1).to_string(),
                (c.other_row + 1).to_string(),
            ];
            for (a, b) in values(&d, c.row, &here).into_iter().zip(theirs) {
                line.push(a);
                line.push(b);
            }
            list.put(&line)?;
        }
        drop(d);
        done(&entry, &job)?;
        let mut from = vec![doc];
        from.extend(other);
        Ok(list.made(report.total, from))
    }
}

/// Cancelled, or the tab asked from was closed: no new tab.
fn done(entry: &Entry, job: &JobGuard<'_>) -> CmdResult<()> {
    if job.progress.cancel.load(Ordering::Relaxed) || entry.closed.load(Ordering::SeqCst) {
        return Err(Error::Cancelled.into());
    }
    Ok(())
}

#[cfg(test)]
#[path = "docs_report_tests.rs"]
mod tests;
