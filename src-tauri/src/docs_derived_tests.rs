//! Every command that puts one tab's data in a new tab keeps what the source
//! was: from an encrypted file means private (no recovery copy) and offering
//! encryption on save. Made-up data.

use super::*;
use serde_json::json;

fn tab(docs: &Docs, path: &Path) -> u32 {
    let id = docs.open_path(path, false).unwrap().id;
    for _ in 0..500 {
        if docs.info(id).unwrap().indexed {
            return id;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("indexing did not finish");
}

/// Run `make` on `n` tabs, first all plain, then with only the last one from
/// an encrypted file, and check every result tab.
fn check(name: &str, n: usize, make: impl Fn(&Docs, &[u32], &[PathBuf]) -> Vec<u32>) {
    let dir = crate::testdir::path(&format!("nde-derived-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let paths: Vec<PathBuf> = (0..n).map(|i| dir.join(format!("{i}.csv"))).collect();
    for (i, p) in paths.iter().enumerate() {
        std::fs::write(p, format!("id,v\r\n1,x\r\n2,y\r\n{},z\r\n", i + 5)).unwrap();
    }
    for secret in [false, true] {
        let docs = Docs::default();
        let ids: Vec<u32> = paths.iter().map(|p| tab(&docs, p)).collect();
        if secret {
            let e = docs.get(ids[n - 1]).unwrap();
            *e.encrypted_from.lock().unwrap() = Some(dir.join("made-up.ndenc"));
        }
        let made = make(&docs, &ids, &paths);
        assert!(!made.is_empty());
        for id in made {
            assert!(!ids.contains(&id));
            assert_eq!(docs.encrypted_copy(id).unwrap(), secret, "{name} {id}");
            assert_eq!(docs.is_private(id).unwrap(), secret, "{name} {id}");
        }
    }
}

/// One `TableOp`, written as the window sends it.
fn table(name: &str, op: serde_json::Value) {
    check(name, 1, |docs, ids, _| {
        let op: TableOp = serde_json::from_value(op.clone()).unwrap();
        let r = docs.new_table_report(ids[0], op).unwrap();
        std::iter::once(r.info.id)
            .chain(r.record.map(|d| d.id))
            .collect()
    });
}

#[test]
fn counts() {
    table(
        "counts",
        json!({"op": "counts", "spec": {"cols": [1], "keep_first": true}}),
    );
}

#[test]
fn table_pivot() {
    table(
        "table-pivot",
        json!({"op": "pivot", "spec": {"rows": [0], "col": 1, "value": 0, "keep_first": true}}),
    );
}

#[test]
fn unpivot() {
    table(
        "unpivot",
        json!({"op": "unpivot", "spec": {"ids": [0], "values": [1], "keep_first": true}}),
    );
}

#[test]
fn subtotals() {
    table(
        "subtotals",
        json!({"op": "subtotals", "spec": {"by": 1, "cols": [0], "total": "sum", "keep_first": true}}),
    );
}

#[test]
fn reshape() {
    table(
        "reshape",
        json!({"op": "reshape", "spec": {"col": 1, "per_row": 2, "keep_first": true}}),
    );
}

#[test]
fn stack() {
    table(
        "stack",
        json!({"op": "stack", "spec": {"cols": [0, 1], "keep_first": true}}),
    );
}

#[test]
fn sample_and_its_record() {
    table(
        "sample",
        json!({"op": "sample", "spec": {"size": {"kind": "rows", "n": 2}, "seed": 1, "keep_first": true}}),
    );
}

#[test]
fn gaps() {
    table(
        "gaps",
        json!({"op": "gaps", "spec": {"col": 0, "keep_first": true}}),
    );
}

#[test]
fn compare() {
    check("compare", 2, |docs, ids, _| {
        let op =
            json!({"op": "compare", "other": ids[1], "spec": {"keys": [0], "keep_first": true}});
        let op: TableOp = serde_json::from_value(op).unwrap();
        vec![docs.new_table(ids[0], op).unwrap().id]
    });
}

#[test]
fn compare_by_key() {
    check("diff", 2, |docs, ids, _| {
        let spec = natendo_engine::diff::DiffSpec {
            keys: vec![0],
            keep_first: true,
            ..Default::default()
        };
        vec![docs.diff_files(ids[0], ids[1], spec).unwrap().info.id]
    });
}

fn pivot_spec() -> natendo_engine::pivot::PivotSpec {
    natendo_engine::pivot::PivotSpec {
        rows: vec![natendo_engine::pivot::PivotField {
            col: 1,
            ..Default::default()
        }],
        ..Default::default()
    }
}

#[test]
fn pivot_table_and_drill_down() {
    check("pivot", 1, |docs, ids, _| {
        let spec = pivot_spec();
        vec![
            docs.pivot_table(ids[0], &spec).unwrap().id,
            docs.pivot_drill(ids[0], &spec, &["x".into()], &[])
                .unwrap()
                .id,
        ]
    });
}

#[test]
fn compare_lists() {
    check("sets", 2, |docs, ids, _| {
        let list = natendo_engine::sets::SetList {
            cols: vec![0],
            header: true,
        };
        let spec = SetsSpec {
            lists: vec![list.clone(), list],
            ..Default::default()
        };
        let run = docs.sets_run(ids[0], ids, &spec).unwrap();
        vec![
            docs.sets_table(run.id).unwrap().id,
            docs.sets_open(run.id, 1, 0, false).unwrap().id,
            docs.sets_open(run.id, 1, 0, true).unwrap().id,
        ]
    });
}

#[test]
fn find_rows_copy() {
    check("find-rows", 1, |docs, ids, _| {
        let spec = serde_json::from_value(json!({
            "pattern": {"text": "x", "kind": "plain", "match_case": false, "whole_cell": false},
            "scope": {"kind": "all"}, "skip_first": true}))
        .unwrap();
        let r = docs.find_rows(ids[0], spec, FindRowsAction::Copy, None);
        vec![r.unwrap().info.id]
    });
}

#[test]
fn golden_records_and_merged_away() {
    use natendo_engine::fuzzy::{FieldKind, MatchField, MatchSpec};
    check("golden", 1, |docs, ids, _| {
        let id = ids[0];
        docs.set_cells(id, vec![(1, 1, "Zebedee".into()), (2, 1, "Zebedee".into())])
            .unwrap();
        let spec = MatchSpec {
            fields: vec![MatchField {
                col: 1,
                other_col: 1,
                kind: FieldKind::Name,
                weight: 1.0,
            }],
            keep_first: true,
            other_header: true,
            min_score: 90.0,
            ..Default::default()
        };
        let rep = docs.match_find(id, None, &spec, &[]).unwrap();
        let accepted: Vec<(u32, u64, f32)> = rep
            .listed
            .iter()
            .map(|c| (c.id, c.other_row, c.score))
            .collect();
        docs.golden_plan(id, &accepted, Default::default()).unwrap();
        let made = docs.golden_create(id, true).unwrap();
        vec![made.info.id, made.away.unwrap().id]
    });
}

const STACKED: Combine = Combine {
    header: true,
    by_title: true,
    source: false,
};

#[test]
fn combine_files() {
    check("combine", 2, |docs, _, paths| {
        vec![docs.combine_files(paths, &STACKED).unwrap().id]
    });
}

#[test]
fn combine_with_a_column_map() {
    check("combine-map", 2, |docs, _, paths| {
        let start = docs.combine_start(paths.to_vec(), &STACKED).unwrap();
        vec![docs.combine_run(start.token, start.plan, false).unwrap().id]
    });
}

#[test]
fn disk_compare() {
    check("disk", 1, |docs, ids, _| {
        let (copy, report) = docs.disk_compare(ids[0], true).unwrap();
        vec![copy.id, report.id]
    });
}

#[test]
fn duplicate_and_selection() {
    check("duplicate", 1, |docs, ids, _| {
        vec![
            docs.duplicate(ids[0], "copy").unwrap().id,
            docs.copy_selection(ids[0], &[(1, 2)], &[0], true)
                .unwrap()
                .id,
        ]
    });
}

#[test]
fn append_into_a_new_tab() {
    check("append", 2, |docs, ids, _| {
        let op =
            json!({"op": "append", "other": ids[1], "spec": {"header": true, "by_title": true}});
        let op: DataOp = serde_json::from_value(op).unwrap();
        let r = docs.data_op_new_tab(ids[0], "both", op, None).unwrap();
        vec![r.info.unwrap().id]
    });
}
