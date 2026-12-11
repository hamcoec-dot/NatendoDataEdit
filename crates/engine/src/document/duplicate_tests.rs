#![allow(clippy::single_range_in_vec_init)]
use super::duplicate::RowScope;
use super::*;
use crate::save::SaveOptions;
use proptest::prelude::*;
use std::sync::atomic::AtomicU32;

static N: AtomicU32 = AtomicU32::new(0);

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "nde-dup-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

fn doc(text: &str) -> Document {
    Document::from_bytes(
        text.as_bytes().to_vec(),
        OpenOptions::default(),
        Some("csv"),
    )
    .unwrap()
}

fn all(d: &Document) -> Vec<Vec<String>> {
    (0..d.row_count())
        .map(|r| {
            (0..d.col_count())
                .map(|c| d.cell(r, c).unwrap_or_default())
                .collect()
        })
        .collect()
}

#[test]
fn the_copy_has_the_edits_no_file_and_no_history() {
    let mut d = doc("id,city\r\n1,Ames\r\n2,Bly\r\n3,Cody\r\n");
    d.set_cell(2, 1, "Boise".into()).unwrap();
    d.insert_cols(1, 1).unwrap();
    d.set_cell(0, 1, "zip".into()).unwrap();
    d.delete_rows(3, 1).unwrap();
    d.hide_rows(1, 1).unwrap();
    let c = d.duplicate(&Progress::new()).unwrap();
    assert_eq!(all(&c), all(&d));
    assert_eq!(c.row_count(), d.row_count());
    assert_eq!(c.total_rows(), d.total_rows());
    assert!(c.path().is_none());
    assert!(c.is_modified(), "unsaved from the start");
    assert!(!c.can_undo());
    assert_eq!(c.history_pos(), 0);
    assert_eq!(c.format, d.format);
    // Save needs a path (Save As).
    let mut c = c;
    assert!(matches!(c.save(SaveOptions::default()), Err(Error::NoPath)));
    // Saved somewhere new: the file holds the rows as shown in the original.
    let p = temp("copy.csv");
    c.save(SaveOptions {
        path: Some(p.clone()),
        ..Default::default()
    })
    .unwrap();
    let mut back = Document::open_indexed(&p, OpenOptions::default(), None).unwrap();
    back.hide_rows(1, 1).unwrap();
    assert_eq!(all(&back), all(&d));
}

#[test]
fn editing_the_copy_leaves_the_original_alone_and_back() {
    let mut d = doc("a,b\r\n1,2\r\n3,4\r\n");
    d.set_cell(1, 0, "x".into()).unwrap();
    let before = all(&d);
    let mut c = d.duplicate(&Progress::new()).unwrap();
    c.set_cell(1, 0, "copy".into()).unwrap();
    c.delete_rows(2, 1).unwrap();
    assert_eq!(all(&d), before);
    d.set_cell(2, 1, "orig".into()).unwrap();
    assert_eq!(c.cell(1, 0).as_deref(), Some("copy"));
    assert_eq!(c.row_count(), 2);
    // Undo in the copy goes back to the copy's start, never past it.
    assert!(c.undo());
    assert!(c.undo());
    assert!(!c.undo());
    assert_eq!(all(&c), before);
}

#[test]
fn cancel_keeps_nothing() {
    let d = doc("a\r\n1\r\n");
    let p = Progress::new();
    p.cancel.store(true, Ordering::SeqCst);
    assert!(matches!(d.duplicate(&p), Err(Error::Cancelled)));
}

#[test]
fn still_loading_is_refused() {
    let p = temp("big.csv");
    std::fs::write(&p, "a,b\r\n1,2\r\n").unwrap();
    let d = Document::open(&p, OpenOptions::default()).unwrap();
    assert!(matches!(
        d.duplicate(&Progress::new()),
        Err(Error::StillLoading)
    ));
}

#[test]
fn the_memory_it_needs_counts_the_index_and_the_edits() {
    let mut d = doc("a,b\r\n1,2\r\n3,4\r\n");
    let plain = d.duplicate_bytes();
    assert!(plain >= d.source.bytes().len() as u64 + d.index.memory_bytes() as u64);
    d.set_cell(1, 0, "x".repeat(1000)).unwrap();
    assert!(d.duplicate_bytes() >= plain + 1000);
}

/// The original maps its file (over 32 MB). With the copy open, the original
/// still saves over its own file, and the copy keeps its rows.
#[test]
fn a_mapped_original_saves_over_itself_while_the_copy_is_open() {
    let p = temp("mapped.csv");
    let mut text = String::from("id,name\r\n");
    let mut i = 0u64;
    while text.len() < (crate::source::MAP_THRESHOLD as usize) + 1024 {
        text.push_str(&format!("{i},name {i}\r\n"));
        i += 1;
    }
    std::fs::write(&p, &text).unwrap();
    let mut d = Document::open_indexed(&p, OpenOptions::default(), None).unwrap();
    #[cfg(windows)]
    assert!(d.source.is_mapped(), "the test needs a mapped file");
    let c = d.duplicate(&Progress::new()).unwrap();
    assert!(!c.source.is_mapped());
    d.set_cell(1, 1, "changed".into()).unwrap();
    d.save(SaveOptions::default()).unwrap();
    let on_disk = std::fs::read_to_string(&p).unwrap();
    assert!(on_disk.starts_with("id,name\r\n0,changed\r\n"));
    assert_eq!(c.cell(1, 1).as_deref(), Some("name 0"));
    assert_eq!(c.row_count(), i + 1);
    drop(d);
    // The original closed: the copy still reads every row.
    assert_eq!(
        c.cell(i, 1).as_deref(),
        Some(format!("name {}", i - 1).as_str())
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    /// Random edits before and after: the copy starts equal to the original,
    /// and edits to either never show in the other.
    #[test]
    fn the_copy_and_the_original_stay_apart(
        before in proptest::collection::vec((0u64..6, 0u32..3, "[a-z]{0,3}"), 0..12),
        after in proptest::collection::vec((0u64..6, 0u32..3, "[a-z]{0,3}"), 0..12),
    ) {
        let mut d = doc("a,b,c\r\n1,2,3\r\n4,5,6\r\n7,8,9\r\n");
        for (r, c, v) in &before {
            if *r < d.row_count() {
                d.set_cell(*r, *c, v.clone()).unwrap();
            }
        }
        if before.len() % 3 == 1 {
            d.insert_rows(1, vec![vec!["n".into(), "e".into(), "w".into()]]).unwrap();
        }
        let start = all(&d);
        let mut copy = d.duplicate(&Progress::new()).unwrap();
        prop_assert_eq!(all(&copy), start.clone());
        for (r, c, v) in &after {
            if *r < copy.row_count() {
                copy.set_cell(*r, *c, format!("c{v}")).unwrap();
            }
        }
        prop_assert_eq!(all(&d), start.clone());
        let copied = all(&copy);
        for (r, c, v) in &after {
            if *r < d.row_count() {
                d.set_cell(*r, *c, format!("o{v}")).unwrap();
            }
        }
        prop_assert_eq!(all(&copy), copied);
    }
}

#[test]
#[allow(clippy::single_range_in_vec_init)]
fn a_copy_of_a_selection_takes_shown_rows_chosen_columns_and_titles() {
    let mut d = doc(
        "id,name,note\r\n1,ann,x\r\n2,bob,y\r\n3,\"c,\"\"d\"\"\",\"two\r\nlines\"\r\n4,dee,\r\n",
    );
    d.hide_rows(2, 1).unwrap();
    // Rows 1..4 of what shows (the title row is outside the selection).
    let c = d
        .copy_scoped(RowScope::Shown, &[1..4], &[1, 2], true, &Progress::new())
        .unwrap();
    assert_eq!(
        all(&c),
        [
            vec!["name", "note"],
            vec!["ann", "x"],
            vec!["c,\"d\"", "two\r\nlines"],
            vec!["dee", ""],
        ]
    );
    assert!(c.is_modified());
    assert!(c.path().is_none());
    assert_eq!(c.history_pos(), 0);
    // The title row is not copied twice, and without titles nothing is added.
    let c = d
        .copy_scoped(RowScope::Shown, &[0..2], &[0], true, &Progress::new())
        .unwrap();
    assert_eq!(all(&c), [["id"], ["1"]]);
    let c = d
        .copy_scoped(RowScope::Shown, &[1..2], &[0], false, &Progress::new())
        .unwrap();
    assert_eq!(all(&c), [["1"]]);
    assert!(
        d.copy_scoped_bytes(RowScope::Shown, &[0..4], &[0, 1, 2])
            .unwrap()
            > 40
    );
}

#[test]
#[allow(clippy::single_range_in_vec_init)]
fn a_copy_of_a_selection_has_no_cell_limit_and_can_be_cancelled() {
    let text: String = (0..300_000).map(|i| format!("{i},a,b,c\n")).collect();
    let d = doc(&text);
    let c = d
        .copy_scoped(
            RowScope::Shown,
            &[0..300_000],
            &[0, 1, 2, 3],
            false,
            &Progress::new(),
        )
        .unwrap();
    assert_eq!(c.total_rows(), 300_000);
    assert_eq!(c.col_count(), 4);
    let p = Progress::new();
    p.cancel.store(true, Ordering::Relaxed);
    assert!(matches!(
        d.copy_scoped(RowScope::Shown, &[0..300_000], &[0], false, &p),
        Err(Error::Cancelled)
    ));
}

// ---- Shown cells and hidden cells ----

fn scoped(d: &Document, scope: RowScope, cols: &[u32], header: bool) -> Vec<Vec<String>> {
    let rows = [0..u64::MAX];
    all(&d
        .copy_scoped(scope, &rows, cols, header, &Progress::new())
        .unwrap())
}

fn lines(v: &[&str]) -> Vec<Vec<String>> {
    v.iter()
        .map(|l| l.split(',').map(String::from).collect())
        .collect()
}

const FIVE: &str = "id,city\r\n1,Ames\r\n2,Bly\r\n3,Cody\r\n4,Ames\r\n";

fn city_is_ames(d: &mut Document) {
    use crate::filter::{ColumnFilter, FilterSpec, Rule};
    let rule = Rule::Values {
        values: vec!["Ames".into()],
        blanks: false,
    };
    d.set_filter(&FilterSpec {
        columns: vec![ColumnFilter::new(1, rule)],
        keep_first: true,
        ..Default::default()
    })
    .unwrap();
}

// The four cases of "hidden cells only". The window says which columns are
// hidden (by Filter columns or by hand); rows are hidden by a filter, by
// hand, or both.

fn hide_by_filter_and_hand(d: &mut Document) {
    city_is_ames(d); // 2 Bly and 3 Cody filtered out
    d.hide_rows(2, 1).unwrap(); // 4 Ames hidden by hand
}

#[test]
fn only_rows_hidden_gives_the_hidden_rows_with_every_column() {
    let mut d = doc(FIVE);
    hide_by_filter_and_hand(&mut d);
    assert_eq!(
        scoped(&d, RowScope::Hidden, &[0, 1], true),
        lines(&["id,city", "2,Bly", "3,Cody", "4,Ames"])
    );
    assert_eq!(
        scoped(&d, RowScope::Shown, &[0, 1], true),
        lines(&["id,city", "1,Ames"])
    );
    assert_eq!(d.hidden_in(&[0..u64::MAX], true), 3);
}

#[test]
fn rows_and_columns_hidden_gives_only_where_they_cross() {
    let mut d = doc(FIVE);
    hide_by_filter_and_hand(&mut d);
    assert_eq!(
        scoped(&d, RowScope::Hidden, &[1], true),
        lines(&["city", "Bly", "Cody", "Ames"])
    );
}

#[test]
fn only_columns_hidden_gives_every_row_of_those_columns() {
    let d = doc(FIVE);
    assert_eq!(d.hidden_in(&[0..u64::MAX], true), 0);
    assert_eq!(
        scoped(&d, RowScope::Shown, &[1], true),
        lines(&["city", "Ames", "Bly", "Cody", "Ames"])
    );
}

#[test]
fn nothing_hidden_gives_what_is_shown_and_no_hidden_rows() {
    let d = doc(FIVE);
    assert_eq!(scoped(&d, RowScope::Shown, &[0, 1], true), all(&d));
    assert_eq!(scoped(&d, RowScope::Hidden, &[0], true), lines(&["id"]));
}

#[test]
fn the_title_row_is_carried_even_when_it_is_hidden_and_never_twice() {
    let mut d = doc(FIVE);
    d.hide_rows(4, 1).unwrap();
    d.hide_rows(0, 1).unwrap();
    assert_eq!(
        scoped(&d, RowScope::Hidden, &[0], true),
        lines(&["id", "4"])
    );
    assert_eq!(
        scoped(&d, RowScope::Shown, &[0], true),
        lines(&["id", "1", "2", "3"])
    );
    assert_eq!(d.hidden_in(&[0..u64::MAX], true), 1);
    // Without a title row the first line is an ordinary hidden row.
    assert_eq!(
        scoped(&d, RowScope::Hidden, &[0], false),
        lines(&["id", "4"])
    );
    assert_eq!(d.hidden_in(&[0..u64::MAX], false), 2);
}

#[test]
fn hidden_rows_of_a_selection_are_those_between_its_first_and_last_rows() {
    let mut d = doc("n\r\n1\r\n2\r\n3\r\n4\r\n5\r\n6\r\n");
    d.hide_rows(2, 1).unwrap();
    d.hide_rows(4, 1).unwrap(); // shown now: n 1 3 4 6 (2 and 5 hidden)
    assert_eq!(d.hidden_in(&[1..3], true), 1);
    assert_eq!(d.hidden_in(&[2..4], true), 0);
    assert_eq!(d.hidden_in(&[1..3, 2..5], true), 2);
    let c = d
        .copy_scoped(
            RowScope::Hidden,
            &[1..3, 1..3],
            &[0],
            true,
            &Progress::new(),
        )
        .unwrap();
    assert_eq!(all(&c), lines(&["n", "2"]), "each row once");
}

#[test]
fn blank_cells_in_one_column_lose_no_rows() {
    let mut d = doc("a,b\r\n,1\r\n,2\r\n,3\r\n");
    d.hide_rows(1, 1).unwrap();
    assert_eq!(scoped(&d, RowScope::Shown, &[0], false).len(), 3);
    assert_eq!(scoped(&d, RowScope::Hidden, &[0], false).len(), 1);
}

#[test]
fn types_and_protection_follow_their_columns_and_the_source_is_not_changed() {
    let mut d = doc(FIVE);
    d.set_protected(&[1]);
    d.hide_rows(1, 1).unwrap();
    let before = (
        d.revision(),
        d.history_pos(),
        d.is_modified(),
        d.row_count(),
        d.protected_cols(),
    );
    let c = d
        .copy_scoped(
            RowScope::Hidden,
            &[0..u64::MAX],
            &[1, 0],
            true,
            &Progress::new(),
        )
        .unwrap();
    assert_eq!(c.protected_cols(), vec![0]);
    assert!(c.is_modified() && !c.can_undo() && !c.is_filtered());
    assert_eq!(
        before,
        (
            d.revision(),
            d.history_pos(),
            d.is_modified(),
            d.row_count(),
            d.protected_cols()
        )
    );
}
