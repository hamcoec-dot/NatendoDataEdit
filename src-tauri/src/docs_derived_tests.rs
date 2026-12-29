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
        let r = docs
            .data_op_new_tab(ids[0], "both", op, None, false)
            .unwrap();
        vec![r.info.unwrap().id]
    });
}

#[test]
fn join_into_a_new_tab() {
    check("join", 2, |docs, ids, _| {
        let op = json!({"op":"join","other":ids[1],"list":null,"spec":{"keys":[0],"other_keys":[0],"columns":[1],"keep_first":true,"other_header":true,"write":"new"}});
        let op: DataOp = serde_json::from_value(op).unwrap();
        let r = docs.data_op_new_tab(ids[0], "joined", op, Some(vec![0]), false);
        vec![r.unwrap().info.unwrap().id]
    });
}

#[test]
fn remove_duplicates_into_a_new_tab() {
    check("dups", 1, |docs, ids, _| {
        let op = json!({"op":"remove_duplicates","spec":{"cols":[0],"keep_first":true}});
        // Rows 1 and 2 differ in `id`, so repeat one first.
        docs.set_cells(ids[0], vec![(2, 0, "1".into())]).unwrap();
        let op: DataOp = serde_json::from_value(op).unwrap();
        let r = docs.data_op_new_tab(ids[0], "once", op, None, false);
        vec![r.unwrap().info.unwrap().id]
    });
}

#[test]
fn recipe_into_a_new_tab() {
    check("recipe", 1, |docs, ids, _| {
        let recipe: Recipe = serde_json::from_value(
            json!({"version":1,"header":true,"steps":[{"op":"delete_cols","at":1,"count":1}]}),
        )
        .unwrap();
        let r = docs.run_recipe_new_tab(ids[0], "r", &recipe, &[], 0.0, true);
        vec![r.unwrap().info.unwrap().id]
    });
}

/// Data â€º Refresh pivot table builds the pivot again from its source.
#[test]
fn pivot_refresh() {
    check("pivot-refresh", 1, |docs, ids, _| {
        let spec = pivot_spec();
        let first = docs.pivot_table(ids[0], &spec).unwrap().id;
        docs.close(first);
        vec![docs.pivot_table(ids[0], &spec).unwrap().id]
    });
}

// ---- data brought into a tab that is already open ----

/// Run `act(docs, dst, src, dir)` twice, with a plain source and with one from
/// an encrypted file, and check the marks on `dst` (also after Undo).
/// `private`: the user made `dst` private first (a drag needs that).
fn into(name: &str, texts: [&str; 2], private: bool, act: impl Fn(&Docs, u32, u32, &Path)) {
    let dir = crate::testdir::path(&format!("nde-into-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let paths = [dir.join("dst.csv"), dir.join("src.csv")];
    for (p, t) in paths.iter().zip(texts) {
        std::fs::write(p, t).unwrap();
    }
    for secret in [false, true] {
        let docs = Docs::default();
        let (dst, src) = (tab(&docs, &paths[0]), tab(&docs, &paths[1]));
        if private {
            docs.set_private(dst, true).unwrap();
        }
        if secret {
            let e = docs.get(src).unwrap();
            *e.encrypted_from.lock().unwrap() = Some(dir.join("made-up.ndenc"));
            e.private.store(true, Ordering::SeqCst);
        }
        act(&docs, dst, src, &dir);
        for step in ["done", "undone"] {
            assert_eq!(docs.encrypted_copy(dst).unwrap(), secret, "{name} {step}");
            assert_eq!(
                docs.is_private(dst).unwrap(),
                secret || private,
                "{name} {step}"
            );
            let _ = docs.undo(dst);
        }
        if secret {
            assert_eq!(docs.autosave(dst).unwrap(), Autosaved::Skipped);
        }
    }
}

const TWO: [&str; 2] = ["id,v\r\n1,x\r\n2,y\r\n", "id,w\r\n1,p\r\n3,q\r\n"];

fn run(docs: &Docs, dst: u32, op: serde_json::Value) {
    docs.data_op(dst, serde_json::from_value(op).unwrap())
        .unwrap();
}

#[test]
fn join_into_an_open_tab() {
    into("join", TWO, false, |docs, dst, src, _| {
        run(
            docs,
            dst,
            json!({"op":"join","other":src,"list":null,"spec":{"keys":[0],"other_keys":[0],"columns":[1],"keep_first":true,"other_header":true,"write":"new"}}),
        );
    });
}

#[test]
fn append_into_an_open_tab() {
    into("append", TWO, false, |docs, dst, src, _| {
        run(
            docs,
            dst,
            json!({"op":"append","other":src,"spec":{"by_name":true,"keep_first":true,"other_header":true,"add_columns":true}}),
        );
    });
}

#[test]
fn value_list_read_from_another_tab() {
    into("map", TWO, false, |docs, dst, src, _| {
        let op = DataOp::MapValues {
            spec: MapValues {
                cols: vec![0],
                keep_first: true,
                ..Default::default()
            },
            from: Some(MapFrom {
                doc: src,
                old: 0,
                new: 1,
                header: true,
            }),
        };
        docs.data_op(dst, op).unwrap();
    });
}

const LOOKUP: &str = "LOOKUP([id], \"src\", \"id\", \"w\", \"-\")";

#[test]
fn lookup_column() {
    into("lookup", TWO, false, |docs, dst, _, _| {
        let spec = ComputeSpec {
            expr: LOOKUP.into(),
            title: "w".into(),
            keep_first: true,
            ..Default::default()
        };
        docs.data_op(dst, DataOp::Compute { spec }).unwrap();
    });
}

#[test]
fn recipe_step_that_reads_another_tab() {
    into("recipe-lookup", TWO, false, |docs, dst, _, _| {
        let spec = ComputeSpec {
            expr: LOOKUP.into(),
            title: "w".into(),
            keep_first: true,
            ..Default::default()
        };
        let recipe: Recipe = serde_json::from_value(json!({"version":1,"header":true,"steps":[
            {"op":"compute","spec":serde_json::to_value(&spec).unwrap()}
        ]}))
        .unwrap();
        docs.run_recipe(dst, &recipe, &[], 0.0, true).unwrap();
    });
}

#[test]
fn changes_taken_from_a_newer_file_even_when_it_is_closed() {
    into("updates", TWO, false, |docs, dst, src, _| {
        use natendo_engine::updates::{Choice, UpdateChoice, UpdateSpec};
        let spec = UpdateSpec {
            keys: vec![0],
            keep_first: true,
            ..Default::default()
        };
        docs.updates_find(dst, src, &spec).unwrap();
        docs.close(src);
        let all = Choice {
            all: true,
            picked: vec![],
        };
        let choice = UpdateChoice {
            cells_skip_hidden: false,
            removed_skip_hidden: false,
            cells: all.clone(),
            added: all.clone(),
            removed: all,
        };
        docs.updates_accept(dst, &choice).unwrap();
    });
}

#[test]
fn matched_columns_even_when_the_other_list_is_closed() {
    let texts = [
        "first,last\r\nWilliam,Sample\r\n",
        "given,family,ward\r\nBill,Sample,4\r\n",
    ];
    into("match", texts, false, |docs, dst, src, _| {
        use natendo_engine::fuzzy::{FieldKind, MatchField, MatchSpec};
        let field = |c| MatchField {
            col: c,
            other_col: c,
            kind: FieldKind::Name,
            weight: 1.0,
        };
        let spec = MatchSpec {
            fields: vec![field(0), field(1)],
            min_score: 80.0,
            ..Default::default()
        };
        let rep = docs.match_find(dst, Some(src), &spec, &[2]).unwrap();
        let c = &rep.listed[0];
        docs.close(src);
        docs.match_accept(dst, &[(c.id, c.other_row, c.score)])
            .unwrap();
    });
}

#[test]
fn street_index_columns() {
    let texts = [
        "addr\r\n12 Sample Ave\r\n",
        "street,lo,hi,pct\r\nSample Avenue,1,99,0101\r\n",
    ];
    into("streets", texts, false, |docs, dst, src, _| {
        use natendo_engine::streets::{IndexCols, StreetSpec};
        let cols = IndexCols {
            street: 0,
            low: 1,
            high: 2,
            side: None,
            area: None,
            bring: vec![3],
            header: true,
        };
        let spec = StreetSpec {
            address: 0,
            keep_first: true,
            ..Default::default()
        };
        docs.street_lookup(dst, src, &cols, &spec).unwrap();
    });
}

#[test]
fn a_patch_protected_with_a_phrase() {
    let dir = crate::testdir::path("nde-into-patch");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (dir.join("a.csv"), dir.join("b.csv"));
    std::fs::write(&a, "id,n\r\n1,a\r\n").unwrap();
    std::fs::write(&b, "id,n\r\n1,z\r\n").unwrap();
    for phrase in [None, Some("a long made-up phrase".to_string())] {
        let docs = Docs::default();
        let (old, new, dst) = (tab(&docs, &a), tab(&docs, &b), tab(&docs, &a));
        let file = dir.join(format!("{}.ndpatch", phrase.is_some()));
        let spec = natendo_engine::patch::PatchSpec {
            keys: vec![0],
            ..Default::default()
        };
        docs.patch_make(old, new, &spec, &file, phrase.clone(), true)
            .unwrap();
        docs.patch_preview(dst, &file, phrase.clone()).unwrap();
        docs.patch_apply(dst).unwrap();
        let secret = phrase.is_some();
        assert_eq!(docs.encrypted_copy(dst).unwrap(), secret);
        assert_eq!(docs.is_private(dst).unwrap(), secret);
    }
}

#[test]
fn columns_dragged_or_sent() {
    into("cols", TWO, true, |docs, dst, src, _| {
        docs.xfer_cols(src, 1, 1, true, dst, 1, true, false)
            .unwrap();
    });
}

#[test]
fn rows_dragged_or_sent() {
    into("rows", TWO, true, |docs, dst, src, _| {
        docs.xfer_rows(
            src,
            1,
            1,
            true,
            dst,
            None,
            true,
            natendo_engine::xfer::Wider::Cut,
            true,
        )
        .unwrap();
    });
}

fn block() -> crate::drops::Area {
    crate::drops::Area {
        row: 1,
        rows: 1,
        col: 0,
        cols: 2,
    }
}

fn paste_at() -> natendo_engine::ops::PasteSpec {
    serde_json::from_value(
        json!({"row":1,"col":0,"op":"none","skip_blanks":false,"transpose":false}),
    )
    .unwrap()
}

#[test]
fn cells_dragged_or_sent() {
    into("cells", TWO, true, |docs, dst, src, _| {
        docs.xfer_cells(src, &[block()], &[], dst, paste_at(), false)
            .unwrap();
    });
}

#[test]
fn cells_dropped_from_the_other_window() {
    into("drop", TWO, false, |docs, dst, src, _| {
        docs.paste_blocks(src, &[block()], &[], dst, paste_at())
            .unwrap();
    });
}

#[test]
fn copied_rows_inserted() {
    into("ins-rows", TWO, true, |docs, dst, src, _| {
        let wider = natendo_engine::xfer::Wider::Cut;
        docs.insert_copied_rows(dst, 1, "9\tk", Some(src), wider)
            .unwrap();
    });
}

#[test]
fn copied_columns_inserted() {
    into("ins-cols", TWO, true, |docs, dst, src, _| {
        docs.insert_copied_cols(dst, 1, "k", vec!["t".into()], true, Some(src))
            .unwrap();
    });
}

#[test]
fn pasted_from_the_clipboard_while_it_holds_the_copy() {
    into("clip", TWO, false, |docs, dst, src, _| {
        docs.clip_copied(src, Some(7));
        docs.clip_pasting(dst, Some(7));
    });
    // Something else was copied since: nothing is marked.
    let docs = Docs::default();
    let (src, dst) = (
        docs.new_document().unwrap().id,
        docs.new_document().unwrap().id,
    );
    docs.mark_encrypted(src);
    docs.clip_copied(src, Some(7));
    docs.clip_pasting(dst, Some(8));
    assert!(!docs.encrypted_copy(dst).unwrap());
    assert!(!docs.is_private(dst).unwrap());
    // The count cannot be asked: taken for the marked copy.
    docs.clip_pasting(dst, None);
    assert!(docs.encrypted_copy(dst).unwrap());
    assert!(docs.is_private(dst).unwrap());
}

#[test]
fn a_copy_from_two_tabs_or_a_gone_one_stays_marked() {
    let docs = Docs::default();
    let new = || docs.new_document().unwrap().id;
    let (secret, plain) = (new(), new());
    docs.mark_encrypted(secret);
    docs.clip_copied(secret, Some(7));
    docs.clip_copied(plain, Some(7));
    assert!(docs.clip_mark(Some(7)).1);
    // The next copy starts afresh; a tab that cannot be asked counts as marked.
    docs.clip_copied(plain, Some(8));
    assert_eq!(docs.clip_mark(Some(8)), (false, false));
    docs.clip_copied(u32::MAX, Some(9));
    assert_eq!(docs.clip_mark(Some(9)), (true, true));
}
