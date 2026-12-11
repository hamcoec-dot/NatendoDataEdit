//! "Which cells" in Export, Split, database, encrypted and share-safe copies.
//! Made-up data.

use super::*;
use natendo_engine::privacy::{ColumnAction, SafeCopy, Secret};
use natendo_engine::tools::SplitParts;
use std::sync::atomic::AtomicU32;

static N: AtomicU32 = AtomicU32::new(0);
const PASSWORD: &str = "a long enough password";
const FILE: &str = "id;city;code\r\n1;Ames;a\r\n2;Bly;b\r\n3;Cody;c\r\n4;Ames;d\r\n";

fn dir() -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "nde-cells-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Rows 2 and 3 filtered out, row 4 hidden by hand. The window says column
/// "code" is hidden.
fn tab() -> (Docs, u32, PathBuf) {
    use natendo_engine::filter::{ColumnFilter, FilterSpec, Rule};
    let docs = Docs::default();
    let d = dir();
    let p = d.join("v.csv");
    std::fs::write(&p, FILE).unwrap();
    let id = docs.open_path(&p, false).unwrap().id;
    while !docs.info(id).unwrap().indexed {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    {
        let entry = docs.get(id).unwrap();
        let mut doc = entry.write();
        let rule = Rule::Values {
            values: vec!["Ames".into()],
            blanks: false,
        };
        doc.set_filter(&FilterSpec {
            columns: vec![ColumnFilter::new(1, rule)],
            keep_first: true,
            ..Default::default()
        })
        .unwrap();
        doc.hide_rows(2, 1).unwrap();
    }
    (docs, id, d)
}

fn part(hidden_rows: bool, cols: &[u32]) -> CellsPart {
    CellsPart {
        title: String::new(),
        hidden_rows,
        cols: cols.to_vec(),
    }
}

fn shown() -> CellsPart {
    part(false, &[0, 1])
}

fn hidden() -> CellsPart {
    part(true, &[2])
}

fn state(docs: &Docs, id: u32) -> (u64, u32, u64, bool) {
    let i = docs.info(id).unwrap();
    (i.rows, i.cols, i.history_pos, i.modified)
}

fn table(d: &Document) -> Vec<String> {
    (0..d.row_count())
        .map(|r| d.row_values(r).unwrap().join("|"))
        .collect()
}

#[test]
fn export_takes_the_chosen_cells() {
    let (docs, id, d) = tab();
    let before = state(&docs, id);
    let o = ExportOptions {
        format: ExportFormat::JsonLines,
        arrays: true,
        ..Default::default()
    };
    let default = "[\"1\",\"Ames\",\"a\"]\n";
    assert_eq!(docs.export_text(id, &o).unwrap(), default);
    let p = d.join("o.jsonl");
    docs.export_file(id, &p, &o).unwrap();
    assert_eq!(std::fs::read_to_string(&p).unwrap(), default);
    for (part, want) in [
        (shown(), "[\"1\",\"Ames\"]\n"),
        (hidden(), "[\"b\"]\n[\"c\"]\n[\"d\"]\n"),
        // Only columns hidden: every row of them.
        (part(false, &[2]), "[\"a\"]\n"),
        // Only rows hidden: the hidden rows whole.
        (
            part(true, &[0, 1, 2]),
            "[\"2\",\"Bly\",\"b\"]\n[\"3\",\"Cody\",\"c\"]\n[\"4\",\"Ames\",\"d\"]\n",
        ),
    ] {
        assert_eq!(docs.export_text_cells(id, &o, Some(&part)).unwrap(), want);
        assert_eq!(
            docs.export_preview_cells(id, &o, Some(&part)).unwrap(),
            want
        );
        docs.export_file_cells(id, &p, &o, Some(&part)).unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), want);
    }
    // Excel counts its parts from the rows chosen.
    let x = ExportOptions {
        format: ExportFormat::Xlsx,
        split_files: true,
        part_rows: 1,
        widths: vec![50, 60, 70],
        ..Default::default()
    };
    let r = docs
        .export_file_cells(id, &d.join("x.xlsx"), &x, Some(&hidden()))
        .unwrap();
    assert_eq!((r.rows, r.files.len()), (3, 3));
    let (same, _) = docs
        .xlsx_part_clash(id, &d.join("x.xlsx"), &x, Some(&hidden()))
        .unwrap();
    assert_eq!(same.len(), 3);
    assert_eq!(state(&docs, id), before);
}

#[test]
fn split_takes_the_chosen_cells() {
    let (docs, id, d) = tab();
    let before = state(&docs, id);
    let every = SplitParts {
        guard: false,
        col: None,
        every: 10,
        keep_first: true,
    };
    let read = |n: &str| std::fs::read_to_string(d.join(n)).unwrap();
    let run = |spec: &SplitParts, base: &str, part: Option<&CellsPart>| {
        docs.split_cells(id, spec, &d, base, false, &|_| {}, part)
            .unwrap()
            .rows
    };
    run(&every, "all", None);
    assert_eq!(read("all - 1.csv"), "id;city;code\r\n1;Ames;a\r\n");
    run(&every, "s", Some(&shown()));
    assert_eq!(read("s - 1.csv"), "id;city\r\n1;Ames\r\n");
    run(&every, "h", Some(&hidden()));
    assert_eq!(read("h - 1.csv"), "code\r\nb\r\nc\r\nd\r\n");
    // Split by a column that is not written.
    let by_city = SplitParts {
        col: Some(1),
        every: 0,
        ..every
    };
    assert_eq!(run(&by_city, "c", Some(&hidden())), 3);
    assert_eq!(read("c - Bly.csv"), "code\r\nb\r\n");
    assert_eq!(read("c - Ames.csv"), "code\r\nd\r\n");
    assert_eq!(state(&docs, id), before);
}

#[test]
fn a_database_table_takes_the_chosen_cells() {
    let (docs, id, d) = tab();
    let before = state(&docs, id);
    let db = d.join("t.sqlite");
    assert_eq!(
        docs.save_sqlite(id, &db, "all_cols", true, false).unwrap(),
        1
    );
    for (name, part) in [("shown", shown()), ("hidden", hidden())] {
        docs.save_sqlite_cells(id, &db, name, true, false, Some(&part))
            .unwrap();
    }
    let read = |name: &str| {
        let t = docs.open_sqlite_report(&db, name).unwrap().0.id;
        while !docs.info(t).unwrap().indexed {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let doc = docs.get(t).unwrap();
        let out = table(&doc.read());
        out
    };
    assert_eq!(read("all_cols"), ["id|city|code", "1|Ames|a"]);
    assert_eq!(read("shown"), ["id|city", "1|Ames"]);
    assert_eq!(read("hidden"), ["code", "b", "c", "d"]);
    assert_eq!(state(&docs, id), before);
}

#[test]
fn an_encrypted_copy_takes_the_chosen_cells_and_spares_the_original() {
    let (docs, id, d) = tab();
    let before = state(&docs, id);
    let read = |p: &Path| table(&Document::open_encrypted(p, &Secret::new(PASSWORD)).unwrap());
    let all = d.join("all.ndenc");
    docs.save_encrypted(id, &all, PASSWORD).unwrap();
    assert_eq!(read(&all), ["id|city|code", "1|Ames|a"]);
    for (name, part, want) in [
        ("s.ndenc", shown(), vec!["id|city", "1|Ames"]),
        ("h.ndenc", hidden(), vec!["code", "b", "c", "d"]),
    ] {
        let p = d.join(name);
        docs.save_encrypted_cells(id, &p, PASSWORD, Some(&part), true)
            .unwrap();
        assert_eq!(read(&p), want);
    }
    assert_eq!(state(&docs, id), before);
    // A tab opened from an encrypted file: a part never goes over it, and
    // Save still goes where it did.
    let e = docs.open_encrypted(&all, PASSWORD).unwrap().id;
    let bytes = std::fs::read(&all).unwrap();
    let err = docs.save_encrypted_cells(e, &all, PASSWORD, Some(&part(false, &[0])), true);
    assert!(err.is_err());
    assert_eq!(std::fs::read(&all).unwrap(), bytes);
    let other = d.join("part.ndenc");
    docs.save_encrypted_cells(e, &other, PASSWORD, Some(&part(false, &[0])), true)
        .unwrap();
    assert_eq!(docs.encrypted_from(e).unwrap(), Some(all.clone()));
}

#[test]
fn a_share_safe_copy_keeps_its_column_choices_on_the_chosen_cells() {
    let (docs, id, d) = tab();
    let before = state(&docs, id);
    let spec = SafeCopy {
        columns: vec![ColumnAction::Keep, ColumnAction::Drop, ColumnAction::Keep],
        header: true,
        read: Default::default(),
        guard: false,
    };
    let p = d.join("safe.csv");
    let run = |part: Option<&CellsPart>| {
        docs.save_safe_copy_cells(id, &p, &spec, 0.0, part).unwrap();
        std::fs::read_to_string(&p).unwrap()
    };
    assert_eq!(run(None), "id;code\r\n1;a\r\n");
    assert_eq!(run(Some(&shown())), "id\r\n1\r\n");
    assert_eq!(run(Some(&hidden())), "code\r\nb\r\nc\r\nd\r\n");
    // The column the choice leaves out is the only one chosen: nothing.
    assert!(docs
        .save_safe_copy_cells(id, &p, &spec, 0.0, Some(&part(true, &[1])))
        .is_err());
    // Never over the file itself.
    let own = d.join("v.csv");
    assert!(docs
        .save_safe_copy_cells(id, &own, &spec, 0.0, Some(&shown()))
        .is_err());
    assert_eq!(std::fs::read_to_string(&own).unwrap(), FILE);
    assert_eq!(state(&docs, id), before);
}
