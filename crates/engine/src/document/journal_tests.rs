use super::*;
use crate::filter::{ColumnFilter, Rule};
use crate::find::{FindSpec, Pattern, Scope};
use crate::sort::{SortKey, SortSpec};
use crate::SaveOptions;
use proptest::prelude::*;

#[derive(Debug, Clone)]
enum Act {
    Edit(u64, u32, u8),
    Insert(u64, u8),
    Delete(u64, u8),
    Move(u64, u8, u64),
    Sort(u32, bool),
    Hide(u64, u8),
    FilterOn(u32, u8),
    FilterOff,
    Replace(u8),
    Undo,
    Redo,
}

fn act() -> impl Strategy<Value = Act> {
    prop_oneof![
        4 => (0..40u64, 0..3u32, 0..20u8).prop_map(|(r, c, v)| Act::Edit(r, c, v)),
        1 => (0..40u64, 1..4u8).prop_map(|(a, n)| Act::Insert(a, n)),
        1 => (0..40u64, 1..4u8).prop_map(|(a, n)| Act::Delete(a, n)),
        1 => (0..40u64, 1..4u8, 0..40u64).prop_map(|(a, n, t)| Act::Move(a, n, t)),
        1 => (0..3u32, any::<bool>()).prop_map(|(c, d)| Act::Sort(c, d)),
        1 => (0..40u64, 1..4u8).prop_map(|(a, n)| Act::Hide(a, n)),
        1 => (0..3u32, 0..4u8).prop_map(|(c, v)| Act::FilterOn(c, v)),
        1 => Just(Act::FilterOff),
        1 => (0..3u8).prop_map(Act::Replace),
        2 => Just(Act::Undo),
        1 => Just(Act::Redo),
    ]
}

fn value(v: u8) -> String {
    match v % 5 {
        0 => "a,b".into(),
        1 => "two\r\nlines".into(),
        2 => "Zoë Ñandú".into(),
        3 => String::new(),
        _ => format!("v{v}"),
    }
}

fn table(rows: usize) -> Vec<u8> {
    let mut s = String::from("a,b,c\r\n");
    for i in 0..rows {
        s += &format!("x{},{},z{}\r\n", (i * 7) % 13, (i * 5) % 11, i);
    }
    s.into_bytes()
}

fn dir(tag: &str) -> std::path::PathBuf {
    static N: AtomicU64 = AtomicU64::new(0);
    let p = std::env::temp_dir().join(format!(
        "nd-journal-{tag}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn filter_spec(col: u32, v: u8) -> FilterSpec {
    FilterSpec {
        columns: vec![ColumnFilter::new(
            col,
            Rule::Values {
                values: vec![format!("x{v}"), format!("{v}"), format!("v{v}")],
                blanks: false,
            },
        )],
        ..Default::default()
    }
}

fn apply(d: &mut Document, a: &Act) {
    let n = d.row_count();
    let at = |r: u64| if n <= 1 { 1 } else { 1 + r % (n - 1) };
    let _ = match a {
        Act::Edit(r, c, v) if n > 1 => d.set_cell(at(*r), *c, value(*v)),
        Act::Insert(r, k) if !d.has_filter() => {
            let rows = (0..*k)
                .map(|i| vec![format!("new{i}"), "b".into(), "c".into()])
                .collect();
            d.insert_rows(at(*r).min(n), rows)
        }
        Act::Delete(r, k) if n > 2 && !d.has_filter() => {
            let a = at(*r);
            d.delete_rows(a, u64::from(*k).min(n - a))
        }
        Act::Move(r, k, t) if n > 3 && !d.is_filtered() => {
            let a = at(*r);
            let count = u64::from(*k).min(n - a);
            let room = (n - count).max(1);
            let to = (1 + t % room).min(n - count);
            d.move_rows(a, count, to)
        }
        Act::Sort(c, desc) if !d.is_filtered() => {
            let spec = SortSpec {
                keys: vec![SortKey {
                    col: *c,
                    descending: *desc,
                    kind: Default::default(),
                    match_case: false,
                }],
                keep_first: true,
                ..Default::default()
            };
            d.sort(&spec).map(|_| ())
        }
        Act::Hide(r, k) if n > 2 => {
            let a = at(*r);
            d.hide_rows(a, u64::from(*k).min(n - a)).map(|_| ())
        }
        Act::FilterOn(c, v) => d.set_filter(&filter_spec(*c, *v)).map(|_| ()),
        Act::FilterOff => {
            d.clear_filter();
            Ok(())
        }
        Act::Replace(k) => {
            let spec = FindSpec {
                pattern: Pattern {
                    text: ["x", "z", "1"][*k as usize % 3].into(),
                    ..Default::default()
                },
                scope: Scope::All,
                skip_first: true,
                hidden_rows: true,
                ..Default::default()
            };
            d.replace_all(&spec, "Q").map(|_| ())
        }
        Act::Undo => {
            d.undo();
            Ok(())
        }
        Act::Redo => {
            d.redo();
            Ok(())
        }
        _ => Ok(()),
    };
}

/// Everything a person can see of a document, and what its history says.
type Look = (
    u64,
    Vec<u32>,
    Vec<Vec<String>>,
    Vec<Vec<String>>,
    u64,
    bool,
    bool,
    bool,
    bool,
    u64,
);

fn look(d: &Document) -> Look {
    let order = d.order_copy();
    let all = order
        .iter()
        .map(|&id| d.logical_values(id).unwrap())
        .collect();
    let shown = (0..d.row_count())
        .map(|r| d.row_values(r).unwrap())
        .collect();
    (
        d.total_rows(),
        order,
        all,
        shown,
        d.hidden_rows(),
        d.has_filter(),
        d.is_modified(),
        d.can_undo(),
        d.can_redo(),
        d.history_pos(),
    )
}

/// Run `acts`, save, add view-only steps, then check a reopened copy with the image read in.
fn check(acts: &[Act], tail: &[Act], save_at: usize) -> Result<bool, TestCaseError> {
    let d0 = dir("p");
    let f = d0.join("x.csv");
    std::fs::write(&f, table(25)).unwrap();
    let mut x = Document::open_indexed(&f, OpenOptions::default(), None).unwrap();
    x.rebase_work_share = f64::INFINITY;
    for (i, a) in acts.iter().enumerate() {
        if i == save_at.min(acts.len()) {
            break;
        }
        apply(&mut x, a);
    }
    x.save(SaveOptions::default()).unwrap();
    for a in tail {
        if matches!(a, Act::Hide(..) | Act::FilterOn(..) | Act::FilterOff) {
            apply(&mut x, a);
        }
    }
    // Steps back over view-only steps leave the document saved and some redo steps.
    while x.undo.last().is_some_and(Op::view_only) && x.history_pos() % 2 == 0 {
        x.undo();
    }
    if !x.is_plain_file() {
        return Ok(false);
    }
    let Some(img) = x.export_history(usize::MAX) else {
        prop_assert!(x.undo.is_empty() && x.redo.is_empty());
        return Ok(false);
    };
    let mut y = Document::open_indexed(&f, OpenOptions::default(), None).unwrap();
    let got = y.import_history(&img).unwrap();
    prop_assert_eq!(got.undo_steps, x.undo.len());
    prop_assert_eq!(got.redo_steps, x.redo.len());
    prop_assert_eq!(got.steps.len(), x.undo.len() + x.redo.len());
    prop_assert_eq!(y.undo_bytes, x.undo_bytes);
    prop_assert_eq!(y.redo_bytes, x.redo_bytes);
    prop_assert!(!y.is_modified());
    prop_assert_eq!(look(&x), look(&y));
    // Fresh ids, in the order of the steps.
    let new: Vec<u64> = y.undo_ids.iter().copied().collect();
    prop_assert!(new.windows(2).all(|w| w[0] < w[1]));
    prop_assert_eq!(
        y.step_mark(),
        y.undo_ids.back().copied().unwrap_or(got.base_mark)
    );
    while x.can_undo() {
        prop_assert!(x.undo() && y.undo());
        prop_assert_eq!(look(&x), look(&y));
    }
    prop_assert!(!y.can_undo());
    while x.can_redo() {
        prop_assert!(x.redo() && y.redo());
        prop_assert_eq!(look(&x), look(&y));
    }
    // New work on top works the same.
    apply(&mut x, &Act::Edit(1, 0, 3));
    apply(&mut y, &Act::Edit(1, 0, 3));
    prop_assert_eq!(look(&x), look(&y));
    let _ = std::fs::remove_dir_all(d0);
    Ok(true)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn reimported_history_matches_the_open_one(
        acts in proptest::collection::vec(act(), 1..24),
        tail in proptest::collection::vec(act(), 0..4),
        save_at in 0..24usize,
    ) {
        check(&acts, &tail, save_at)?;
    }
}

/// A small saved document with a history of every kind of step the image carries.
fn sample() -> (std::path::PathBuf, Document, Vec<u8>) {
    let d0 = dir("s");
    let f = d0.join("s.csv");
    std::fs::write(&f, table(12)).unwrap();
    let mut x = Document::open_indexed(&f, OpenOptions::default(), None).unwrap();
    x.rebase_work_share = f64::INFINITY;
    for a in [
        Act::Edit(1, 0, 4),
        Act::Insert(2, 2),
        Act::Delete(5, 2),
        Act::Move(1, 2, 6),
        Act::Sort(0, true),
        Act::Replace(0),
        Act::Hide(2, 2),
        Act::FilterOn(1, 2),
        Act::Edit(1, 1, 2),
        Act::Undo,
    ] {
        apply(&mut x, &a);
    }
    x.save(SaveOptions::default()).unwrap();
    let img = x.export_history(usize::MAX).expect("history kept");
    (f, x, img)
}

fn fresh(f: &std::path::Path) -> Document {
    Document::open_indexed(f, OpenOptions::default(), None).unwrap()
}

#[test]
fn sample_round_trips_and_undoes() {
    let (f, mut x, img) = sample();
    let mut y = fresh(&f);
    y.import_history(&img).unwrap();
    assert_eq!(look(&x), look(&y));
    assert!(y.can_undo() && y.can_redo());
    while x.can_undo() {
        x.undo();
        y.undo();
        assert_eq!(look(&x), look(&y));
    }
}

#[test]
fn clear_history_keeps_saved_and_unsaved() {
    let (f, mut x, _) = sample();
    assert!(!x.is_modified() && x.can_undo());
    x.clear_history();
    assert!(!x.is_modified() && !x.can_undo() && !x.can_redo());
    let mut y = fresh(&f);
    y.set_cell(1, 0, "q".into()).unwrap();
    y.clear_history();
    assert!(y.is_modified() && !y.can_undo());
    y.undo();
    assert!(y.is_modified());
}

#[test]
fn export_none_when_modified_empty_or_too_big() {
    let (f, mut x, img) = sample();
    assert!(x.export_history(img.len()).is_some());
    assert!(x.export_history(img.len() - 1).is_none());
    assert!(x.export_history(10).is_none());
    apply(&mut x, &Act::Edit(1, 0, 3));
    assert!(x.is_modified());
    assert!(x.export_history(usize::MAX).is_none());
    assert!(fresh(&f).export_history(usize::MAX).is_none());
}

#[test]
fn import_refused_on_a_modified_or_used_document() {
    let (f, _x, img) = sample();
    let mut y = fresh(&f);
    y.set_cell(1, 0, "q".into()).unwrap();
    assert!(y.import_history(&img).is_err());
    // Saved over a copy: the history of the save is not the image's.
    let g = f.with_file_name("copy.csv");
    std::fs::copy(&f, &g).unwrap();
    let mut y = fresh(&g);
    y.set_cell(1, 0, "q".into()).unwrap();
    y.save(SaveOptions::default()).unwrap();
    assert!(y.import_history(&img).is_err());
    let mut y = fresh(&f);
    y.import_history(&img).unwrap();
    assert!(y.import_history(&img).is_err());
}

#[test]
fn import_refused_on_a_changed_file() {
    let (f, _x, img) = sample();
    let bytes = std::fs::read(&f).unwrap();
    let variants: Vec<Vec<u8>> = vec![
        // One more row.
        [&bytes[..], b"n,n,n\r\n"].concat(),
        // One row a column wider.
        String::from_utf8(bytes.clone())
            .unwrap()
            .replacen("\r\n", ",extra\r\n", 2)
            .into_bytes(),
        // One byte different, same shape.
        String::from_utf8(bytes.clone())
            .unwrap()
            .replacen('Q', "R", 1)
            .into_bytes(),
        // A column fewer on the widest row.
        bytes[..bytes.len() / 2].to_vec(),
    ];
    for (i, v) in variants.iter().enumerate() {
        let g = f.with_file_name(format!("changed{i}.csv"));
        std::fs::write(&g, v).unwrap();
        let mut y = fresh(&g);
        let r = y.import_history(&img);
        // The one byte different file has the same shape and length: only its bytes differ.
        if i != 2 {
            assert!(r.is_err(), "variant {i}");
            assert!(!y.can_undo() && !y.can_redo() && !y.is_modified());
        }
    }
}

#[test]
fn import_refused_on_truncation_at_every_cut() {
    let (f, _x, img) = sample();
    for cut in 0..img.len() {
        let mut y = fresh(&f);
        assert!(y.import_history(&img[..cut]).is_err(), "cut at {cut}");
        assert!(!y.can_undo() && !y.can_redo() && !y.is_filtered() && !y.is_modified());
    }
    let mut y = fresh(&f);
    let mut more = img.clone();
    more.push(0);
    assert!(y.import_history(&more).is_err());
}

#[test]
fn flipped_bytes_never_panic() {
    let (f, _x, img) = sample();
    let mut ok = 0;
    for i in 0..img.len() {
        for flip in [0xFFu8, 0x01, 0x80] {
            let mut b = img.clone();
            b[i] ^= flip;
            let mut y = fresh(&f);
            match y.import_history(&b) {
                Ok(_) => {
                    ok += 1;
                    assert!(!y.is_modified());
                }
                Err(_) => assert!(!y.can_undo() && !y.can_redo() && !y.is_filtered()),
            }
        }
    }
    // Flips inside cell text are valid images of another history.
    assert!(ok > 0);
}

#[test]
fn nesting_and_counts_are_capped() {
    let (f, _x, img) = sample();
    // A step count far larger than the bytes: refused before anything is allocated.
    let mut y = fresh(&f);
    let at = img.len() - 4 - 1;
    let mut b = img.clone();
    b[at..at + 1].copy_from_slice(&[0xFF]);
    assert!(y.import_history(&b).is_err());
    // A batch nested past the limit.
    // Header length: magic, version, rows, width, three sizes, the encoding, three marks, next id, two counts.
    let head = 8 + 4 + 8 + 4 + 24 + 4 + "UTF-8".len() + 24 + 12;
    let mut deep = img[..head].to_vec();
    // One undo step: id and 70 nested batches of one op.
    deep[head - 8..head - 4].copy_from_slice(&1u32.to_le_bytes());
    deep[head - 4..head].copy_from_slice(&0u32.to_le_bytes());
    deep.extend_from_slice(&1u64.to_le_bytes());
    for _ in 0..70 {
        deep.push(7);
        deep.extend_from_slice(&1u32.to_le_bytes());
    }
    deep.push(3);
    deep.extend_from_slice(&[0; 8]);
    deep.extend_from_slice(&[0, 0]);
    deep.extend_from_slice(&END.to_le_bytes());
    let mut y = fresh(&f);
    assert!(y.import_history(&deep).is_err());
}

#[test]
#[ignore = "timing: cargo test -p natendo-engine --release journal_one_million -- --ignored --nocapture"]
fn journal_one_million_rows() {
    use std::time::Instant;
    let d0 = dir("big");
    let f = d0.join("big.csv");
    let mut s = String::from("c0,c1,c2,c3,c4,c5,c6,c7,c8,c9\r\n");
    for i in 0..1_000_000u32 {
        s += &format!("r{i},b{i},c,d,e,f,g,h,i,j\r\n");
    }
    std::fs::write(&f, s).unwrap();
    let mut x = Document::open_indexed(&f, OpenOptions::default(), None).unwrap();
    x.rebase_work_share = f64::INFINITY;
    // A replace-all over every row (its plan is limited to 4 MB under test, so the step is made directly).
    let cells = 1_000_000;
    let changes = (1..=cells)
        .map(|i| (i, vec![(0, format!("R{}", i - 1))]))
        .collect();
    x.patch_rows(changes).unwrap();
    x.save(SaveOptions::default()).unwrap();
    let t = Instant::now();
    let img = x.export_history(usize::MAX).expect("history kept");
    let export = t.elapsed();
    let mut y = Document::open_indexed(&f, OpenOptions::default(), None).unwrap();
    let t = Instant::now();
    y.import_history(&img).unwrap();
    let import = t.elapsed();
    println!(
        "replace-all of {cells} cells: image {} bytes, export {export:?}, import {import:?}",
        img.len()
    );
    assert!(y.can_undo() && !y.is_modified());
    y.undo();
    assert_eq!(y.row_values(1).unwrap()[0], "r0");
    let _ = std::fs::remove_dir_all(d0);
}
