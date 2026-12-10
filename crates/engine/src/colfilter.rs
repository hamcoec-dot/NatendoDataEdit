//! Filter columns: which columns match a test on their name or their values.
//! Only the view changes (the page hides the rest); no data is touched.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use rayon::prelude::*;
use serde::{Deserialize, Serialize};

use crate::coltype::Reader;
use crate::document::{Document, Progress};
use crate::filter::{Rule, RuleMatcher};
use crate::value::ReadOptions;
use crate::Error;

/// Cells between two progress steps.
const STEP_CELLS: usize = 1 << 16;
/// Names tested between two looks at the cancel flag.
const NAME_STEP: usize = 256;

/// What makes a column show.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ColumnTest {
    /// Its title (its letters without a title row) passes the rule.
    Name { rule: Rule },
    /// Any shown cell passes the rule, or with `every`, all of them (blank ones too).
    Values {
        rule: Rule,
        #[serde(default)]
        every: bool,
    },
    /// Some shown cell is not empty.
    NotEmpty,
    /// The shown cells are not all the same.
    Varied,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnQuery {
    pub test: ColumnTest,
    /// The first row holds the titles.
    #[serde(default)]
    pub keep_first: bool,
    #[serde(default)]
    pub read: ReadOptions,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ColumnMatches {
    /// One per column, in order.
    pub matches: Vec<bool>,
    /// Rows looked at: fewer than all once every column is decided.
    pub rows_read: u64,
}

/// Cells the list's counts read in one step.
const FILL_CELLS: usize = 1 << 21;

/// What the Filter columns list shows and picks by, over the rows showing now
/// (the title row left out).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ColumnFill {
    /// Cells that are not empty, one per column (0: as `NotEmpty` says no).
    pub filled: Vec<u64>,
    /// The cells are all the same (as `Varied` says no).
    pub one_value: Vec<bool>,
}

/// A count under way. It is made a step at a time, so the caller can let go
/// of the file between steps.
#[derive(Debug, Default)]
pub struct FillCount {
    /// (rows showing, columns) when the count began.
    shape: Option<(usize, usize)>,
    next: usize,
    /// The first data row, for "one value".
    start: Vec<String>,
    pub fill: ColumnFill,
}

/// Spreadsheet column letters: 0 = A, 25 = Z, 26 = AA.
fn letters(col: u32) -> String {
    let mut n = u64::from(col) + 1;
    let mut out = Vec::new();
    while n > 0 {
        out.push(b'A' + ((n - 1) % 26) as u8);
        n = (n - 1) / 26;
    }
    out.iter().rev().map(|&b| char::from(b)).collect()
}

impl Document {
    /// Count the next step of `count`; true once every row is counted. A file
    /// that changed shape since the first step cancels the count.
    pub fn column_fill_step(
        &self,
        keep_first: bool,
        count: &mut FillCount,
        progress: &Progress,
    ) -> Result<bool, Error> {
        self.ready_for_bulk()?;
        let cols = self.col_count() as usize;
        let places = self.shown_places();
        let shown = places.map_or(self.total_rows() as usize, <[u32]>::len);
        let pos = |i: usize| places.map_or(i as u64, |p| u64::from(p[i]));
        let first = usize::from(keep_first && shown > 0 && pos(0) == 0);
        let rows = shown - first;
        let id_of = |i: usize| self.doc_id_at(pos(first + i)).expect("in range");
        let mut order: Vec<(u32, usize)> = (0..cols)
            .map(|c| (self.phys(c as u32).unwrap_or(c as u32), c))
            .collect();
        order.sort_unstable();
        let physical: Vec<u32> = order.iter().map(|o| o.0).collect();

        match count.shape {
            None => {
                count.shape = Some((shown, cols));
                count.fill.filled = vec![0; cols];
                count.fill.one_value = vec![true; cols];
                if rows > 0 {
                    let mut buf = Vec::new();
                    self.read_cells(id_of(0), &physical, &mut buf);
                    count.start = buf.iter().map(|s| s.to_string()).collect();
                }
                progress.start(rows as u64);
            }
            Some(shape) if shape != (shown, cols) => return Err(Error::Cancelled),
            Some(_) => {}
        }

        let from = count.next;
        let to = rows.min(from + (FILL_CELLS / cols.max(1)).max(1));
        let block = (STEP_CELLS / cols.max(1)).clamp(1, 4096);
        let start = &count.start;
        let none = || (vec![0u64; cols], vec![false; cols]);
        let (filled, varied) = (0..(to - from).div_ceil(block))
            .into_par_iter()
            .try_fold(none, |mut sum, b| -> Result<_, Error> {
                let s = from + b * block;
                let e = (s + block).min(to);
                let mut buf = Vec::new();
                for i in s..e {
                    if progress.cancel.load(Ordering::Relaxed) {
                        return Err(Error::Cancelled);
                    }
                    self.read_cells(id_of(i), &physical, &mut buf);
                    for (k, cell) in buf.iter().enumerate() {
                        sum.0[k] += u64::from(!cell.is_empty());
                        sum.1[k] |= cell.as_ref() != start[k];
                    }
                }
                progress.step((e - s) as u64)?;
                Ok(sum)
            })
            .try_reduce(none, |mut a, b| {
                for k in 0..cols {
                    a.0[k] += b.0[k];
                    a.1[k] |= b.1[k];
                }
                Ok(a)
            })?;
        for (k, &(_, col)) in order.iter().enumerate() {
            count.fill.filled[col] += filled[k];
            count.fill.one_value[col] &= !varied[k];
        }
        count.next = to;
        Ok(to >= rows)
    }

    /// The whole count in one go.
    pub fn column_fill_counts(
        &self,
        keep_first: bool,
        progress: &Progress,
    ) -> Result<ColumnFill, Error> {
        let mut count = FillCount::default();
        while !self.column_fill_step(keep_first, &mut count, progress)? {}
        Ok(count.fill)
    }

    /// Which columns pass `query`, over the rows showing now (the title row
    /// left out). Nothing changes.
    pub fn columns_matching(
        &self,
        query: &ColumnQuery,
        progress: &Progress,
    ) -> Result<ColumnMatches, Error> {
        self.ready_for_bulk()?;
        let cols = self.col_count() as usize;
        let ctx = self.read_ctx(query.read);
        // Columns in the order their cells are read: (physical, logical).
        let mut order: Vec<(u32, u32)> = (0..cols as u32)
            .map(|c| (self.phys(c).unwrap_or(c), c))
            .collect();
        order.sort_unstable();
        let physical: Vec<u32> = order.iter().map(|o| o.0).collect();
        let mut matches = vec![false; cols];

        if let ColumnTest::Name { rule } = &query.test {
            let test = RuleMatcher::new(rule, ctx.reader_phys(u32::MAX))?;
            let mut titles = Vec::new();
            if query.keep_first {
                if let Some(id) = self.doc_id_at(0) {
                    self.read_cells(id, &physical, &mut titles);
                }
            }
            progress.start(cols as u64);
            for (k, &(_, col)) in order.iter().enumerate() {
                if k % NAME_STEP == 0 {
                    progress.step(NAME_STEP.min(cols - k) as u64)?;
                }
                matches[col as usize] = match titles.get(k) {
                    Some(t) => test.matches(t),
                    None => test.matches(&letters(col)),
                };
            }
            return Ok(ColumnMatches {
                matches,
                rows_read: 0,
            });
        }

        // Shown data rows, as document positions.
        let places = self.shown_places();
        let shown = places.map_or(self.total_rows() as usize, <[u32]>::len);
        let pos = |i: usize| places.map_or(i as u64, |p| u64::from(p[i]));
        let first = usize::from(query.keep_first && shown > 0 && pos(0) == 0);
        let rows = shown - first;
        let id_of = |i: usize| self.doc_id_at(pos(first + i)).expect("in range");

        // One compiled rule for each way the columns are read.
        let mut rules: Vec<(Reader, RuleMatcher)> = Vec::new();
        let mut rule_of: Vec<usize> = Vec::new();
        if let ColumnTest::Values { rule, .. } = &query.test {
            for &p in &physical {
                let rd = ctx.reader_phys(p);
                let i = match rules.iter().position(|r| r.0 == rd) {
                    Some(i) => i,
                    None => {
                        rules.push((rd, RuleMatcher::new(rule, rd)?));
                        rules.len() - 1
                    }
                };
                rule_of.push(i);
            }
        }
        // The first data row's cells, for "not all the same".
        let mut start = Vec::new();
        if query.test == ColumnTest::Varied && rows > 0 {
            self.read_cells(id_of(0), &physical, &mut start);
        }
        // Whether this cell settles column slot `k`.
        let settles = |k: usize, s: &str| match &query.test {
            ColumnTest::Values { every, .. } => rules[rule_of[k]].1.matches(s) != *every,
            ColumnTest::NotEmpty => !s.is_empty(),
            ColumnTest::Varied => s != start[k],
            ColumnTest::Name { .. } => unreachable!("answered above"),
        };

        let settled: Vec<AtomicBool> = (0..cols).map(|_| AtomicBool::new(false)).collect();
        let left = AtomicUsize::new(cols);
        let rows_read = AtomicU64::new(0);
        let step = (STEP_CELLS / cols.max(1)).clamp(1, 4096);
        progress.start(rows as u64);
        (0..rows.div_ceil(step))
            .into_par_iter()
            .try_for_each(|block| -> Result<(), Error> {
                let s = block * step;
                let e = (s + step).min(rows);
                if left.load(Ordering::Relaxed) > 0 {
                    let open = |k: &usize| !settled[*k].load(Ordering::Relaxed);
                    let mut slots: Vec<usize> = (0..cols).filter(open).collect();
                    let mut wanted: Vec<u32> = slots.iter().map(|&k| physical[k]).collect();
                    let mut buf = Vec::new();
                    for i in s..e {
                        if slots.is_empty() {
                            break;
                        }
                        if progress.cancel.load(Ordering::Relaxed) {
                            return Err(Error::Cancelled);
                        }
                        self.read_cells(id_of(i), &wanted, &mut buf);
                        rows_read.fetch_add(1, Ordering::Relaxed);
                        let mut found = false;
                        for (&k, cell) in slots.iter().zip(&buf) {
                            if settles(k, cell) {
                                if !settled[k].swap(true, Ordering::Relaxed) {
                                    left.fetch_sub(1, Ordering::Relaxed);
                                }
                                found = true;
                            }
                        }
                        if found {
                            slots.retain(open);
                            wanted.clear();
                            wanted.extend(slots.iter().map(|&k| physical[k]));
                        }
                    }
                }
                progress.step((e - s) as u64)
            })?;
        // "Every" is settled by a cell that fails; the others by one that passes.
        let every = matches!(query.test, ColumnTest::Values { every: true, .. });
        for (k, &(_, col)) in order.iter().enumerate() {
            matches[col as usize] = settled[k].load(Ordering::Relaxed) != every;
        }
        Ok(ColumnMatches {
            matches,
            rows_read: rows_read.load(Ordering::Relaxed),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter::{CmpOp, ColumnFilter, Condition, FilterSpec, TextOp};
    use crate::OpenOptions;

    fn doc(b: &str) -> Document {
        Document::from_bytes(b.as_bytes().to_vec(), OpenOptions::default(), Some("csv")).unwrap()
    }

    fn cond(first: Condition) -> Rule {
        Rule::Conditions {
            first,
            second: None,
            or: false,
        }
    }

    fn contains(text: &str) -> Rule {
        cond(Condition::Text {
            op: TextOp::Contains,
            text: text.into(),
            match_case: false,
        })
    }

    fn run(d: &Document, test: ColumnTest, keep_first: bool) -> ColumnMatches {
        let q = ColumnQuery {
            test,
            keep_first,
            read: ReadOptions::default(),
        };
        d.columns_matching(&q, &Progress::new()).unwrap()
    }

    fn values(rule: Rule, every: bool) -> ColumnTest {
        ColumnTest::Values { rule, every }
    }

    const T: &str =
        "name,city,blank,same,score\r\nann,Paris,,x,5\r\nbob,Rome,,x,\r\ncat,Paris,,x,70\r\n";

    #[test]
    fn names_with_and_without_a_title_row() {
        let d = doc(T);
        let t = ColumnTest::Name {
            rule: contains("a"),
        };
        assert_eq!(run(&d, t, true).matches, [true, false, true, true, false]);
        // No title row: the column letters.
        let t = ColumnTest::Name {
            rule: contains("b"),
        };
        assert_eq!(
            run(&d, t, false).matches,
            [false, true, false, false, false]
        );
        assert_eq!(
            (letters(25), letters(26), letters(16_383)),
            ("Z".into(), "AA".into(), "XFD".into())
        );
    }

    #[test]
    fn any_and_every_leave_the_title_row_out() {
        let d = doc(T);
        // Only a title holds "ity".
        assert_eq!(
            run(&d, values(contains("ity"), false), true).matches,
            [false; 5]
        );
        let any = run(&d, values(contains("paris"), false), true);
        assert_eq!(any.matches, [false, true, false, false, false]);
        // Blank cells count against "every".
        let over = cond(Condition::Number {
            op: CmpOp::Gt,
            value: 1.0,
        });
        assert_eq!(
            run(&d, values(over.clone(), false), true).matches,
            [false, false, false, false, true]
        );
        assert_eq!(run(&d, values(over, true), true).matches, [false; 5]);
        assert_eq!(
            run(&d, values(contains("x"), true), true).matches,
            [false, false, false, true, false]
        );
    }

    #[test]
    fn empty_and_one_value_columns() {
        let d = doc(T);
        assert_eq!(
            run(&d, ColumnTest::NotEmpty, true).matches,
            [true, true, false, true, true]
        );
        assert_eq!(
            run(&d, ColumnTest::Varied, true).matches,
            [true, true, false, false, true]
        );
    }

    #[test]
    fn rows_a_filter_hides_are_not_looked_at() {
        let mut d = doc(T);
        d.set_filter(&FilterSpec {
            columns: vec![ColumnFilter::new(0, contains("bob"))],
            keep_first: true,
            ..Default::default()
        })
        .unwrap();
        assert_eq!(
            run(&d, ColumnTest::NotEmpty, true).matches,
            [true, true, false, true, false]
        );
        assert_eq!(
            run(&d, values(contains("paris"), false), true).matches,
            [false; 5]
        );
    }

    #[test]
    fn fill_counts_agree_with_the_tests_with_a_row_filter_on() {
        let mut d = doc(T);
        let all = d.column_fill_counts(true, &Progress::new()).unwrap();
        assert_eq!(all.filled, [3, 3, 0, 3, 2]);
        assert_eq!(all.one_value, [false, false, true, true, false]);
        d.set_filter(&FilterSpec {
            columns: vec![ColumnFilter::new(1, contains("paris"))],
            keep_first: true,
            ..Default::default()
        })
        .unwrap();
        let shown = d.column_fill_counts(true, &Progress::new()).unwrap();
        assert_eq!(shown.filled, [2, 2, 0, 2, 2]);
        assert_eq!(shown.one_value, [false, true, true, true, false]);
        let not_empty = run(&d, ColumnTest::NotEmpty, true).matches;
        let varied = run(&d, ColumnTest::Varied, true).matches;
        for c in 0..5 {
            assert_eq!(shown.filled[c] > 0, not_empty[c]);
            assert_eq!(!shown.one_value[c], varied[c]);
        }
    }

    #[test]
    fn fill_counts_add_up_over_several_steps() {
        // 3 million cells: more than one step.
        let mut text = String::from("a,b,c\r\n");
        for i in 0..1_000_000u32 {
            text.push_str(if i == 999_999 { "x,,z\r\n" } else { "x,,y\r\n" });
        }
        let d = doc(&text);
        let mut count = FillCount::default();
        let mut steps = 1;
        while !d
            .column_fill_step(true, &mut count, &Progress::new())
            .unwrap()
        {
            steps += 1;
        }
        assert!(steps > 1);
        assert_eq!(count.fill.filled, [1_000_000, 0, 1_000_000]);
        assert_eq!(count.fill.one_value, [true, true, false]);
    }

    #[test]
    fn counting_a_wide_table_cancels_quickly() {
        let row = vec!["v"; 16_384].join(",");
        let d = doc(&format!("{}\r\n", vec![row; 300].join("\r\n")));
        let progress = Progress::new();
        let (cancelled, result) = std::thread::scope(|s| {
            let stop = s.spawn(|| {
                // Once rows are being counted.
                while progress.done.load(Ordering::Relaxed) == 0 {
                    std::thread::yield_now();
                }
                progress.cancel.store(true, Ordering::Relaxed);
                std::time::Instant::now()
            });
            // Its own threads, so other tests' work is not timed with it.
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(4)
                .build()
                .unwrap();
            let result = pool.install(|| d.column_fill_counts(false, &progress));
            (stop.join().unwrap(), result)
        });
        assert!(matches!(result, Err(Error::Cancelled)));
        assert!(cancelled.elapsed().as_millis() < 100);
    }

    #[test]
    fn a_column_stops_once_it_is_decided() {
        let rows = 100_000u64;
        // Column 0 changes at once; column 1 is never empty.
        let mut text = String::from("a,b\r\n");
        for i in 0..rows {
            text.push_str(if i % 2 == 0 { "x,y\r\n" } else { "z,w\r\n" });
        }
        let d = doc(&text);
        let blocks = rows / 1024;
        for test in [
            values(cond(Condition::NotBlank), false),
            values(cond(Condition::Blank), true),
            ColumnTest::NotEmpty,
            ColumnTest::Varied,
        ] {
            let got = run(&d, test.clone(), true);
            assert!(got.rows_read <= 2 * blocks, "{test:?}: {}", got.rows_read);
        }
        // Nothing settles these: every row is read.
        assert_eq!(run(&d, values(contains("q"), false), true).rows_read, rows);
    }

    #[test]
    fn a_wide_table_cancels_quickly() {
        let row = vec!["v"; 16_384].join(",");
        let d = doc(&format!("{}\r\n", vec![row; 300].join("\r\n")));
        let q = ColumnQuery {
            test: values(contains("q"), false),
            keep_first: false,
            read: ReadOptions::default(),
        };
        let progress = Progress::new();
        let (cancelled, result) = std::thread::scope(|s| {
            let stop = s.spawn(|| {
                while progress.total.load(Ordering::Relaxed) == 0 {
                    std::thread::yield_now();
                }
                progress.cancel.store(true, Ordering::Relaxed);
                std::time::Instant::now()
            });
            let result = d.columns_matching(&q, &progress);
            (stop.join().unwrap(), result)
        });
        assert!(matches!(result, Err(Error::Cancelled)));
        assert!(cancelled.elapsed().as_millis() < 100);
    }

    /// `cargo test --release -p natendo-engine --lib colfilter -- --ignored --nocapture`
    #[test]
    #[ignore = "timing: 1,000,000 rows by 40 columns"]
    fn time_a_million_rows() {
        let mut text = String::new();
        for r in 0..=1_000_000u32 {
            for c in 0..40u32 {
                if c > 0 {
                    text.push(',');
                }
                text.push_str(&format!("v{}", (r + c) % 1000));
            }
            text.push_str("\r\n");
        }
        let d = doc(&text);
        for (what, test) in [
            ("any, nothing matches", values(contains("q"), false)),
            ("every, all match", values(contains("v"), true)),
            ("not empty", ColumnTest::NotEmpty),
        ] {
            let t = std::time::Instant::now();
            let got = run(&d, test, true);
            println!("{what}: {:?}, {} rows read", t.elapsed(), got.rows_read);
        }
        let t = std::time::Instant::now();
        d.column_fill_counts(true, &Progress::new()).unwrap();
        println!("fill counts: {:?}", t.elapsed());
    }
}
