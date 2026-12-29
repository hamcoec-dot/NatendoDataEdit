use super::*;
use natendo_engine::filter::{ColumnFilter, FilterSpec, Rule};
use serde_json::json;
use std::sync::atomic::AtomicU32;

static N: AtomicU32 = AtomicU32::new(0);

fn dir() -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "nde-newtab-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn open(docs: &Docs, text: &str) -> (u32, PathBuf) {
    let p = dir().join("t.csv");
    std::fs::write(&p, text).unwrap();
    let id = docs.open_path(&p, false).unwrap().id;
    for _ in 0..500 {
        if docs.info(id).unwrap().indexed {
            return (id, p);
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("not indexed");
}

/// Made-up people; the filter hides the "Bly" rows.
const PEOPLE: &str =
    "id,city,tags\r\n1,Ames,a;b\r\n1,Ames,a;b\r\n2,Bly,c;d\r\n2,Bly,c;d\r\n3,Ames,e\r\n4,Cole,\r\n";

fn filtered(docs: &Docs, text: &str) -> (u32, PathBuf) {
    let (id, p) = open(docs, text);
    docs.filter(
        id,
        FilterSpec {
            columns: vec![ColumnFilter {
                enabled: true,
                negate: true,
                name: None,
                col: 1,
                rule: Rule::Values {
                    values: vec!["Bly".to_string()],
                    blanks: false,
                },
            }],
            keep_first: true,
            ..Default::default()
        },
    )
    .unwrap();
    (id, p)
}

fn grid(docs: &Docs, id: u32) -> Vec<Vec<String>> {
    let e = docs.get(id).unwrap();
    let d = e.read();
    (0..d.row_count())
        .map(|r| {
            (0..d.col_count())
                .map(|c| d.cell(r, c).map(|v| v.to_string()).unwrap_or_default())
                .collect()
        })
        .collect()
}

/// The rows shown, and every row once the filter is off.
fn both(docs: &Docs, id: u32) -> (Vec<Vec<String>>, Vec<Vec<String>>) {
    let shown = grid(docs, id);
    docs.clear_filter(id).unwrap();
    (shown, grid(docs, id))
}

type State = (u64, u64, bool, usize, Vec<Vec<String>>, Vec<u8>);

fn state(docs: &Docs, id: u32, p: &Path) -> State {
    let shown = grid(docs, id);
    let e = docs.get(id).unwrap();
    let d = e.read();
    (
        d.revision(),
        d.history_pos(),
        d.is_modified(),
        d.history_bytes(),
        shown,
        std::fs::read(p).unwrap(),
    )
}

fn op(v: serde_json::Value) -> DataOp {
    serde_json::from_value(v).unwrap()
}

fn tabs(docs: &Docs) -> usize {
    docs.map().len()
}

/// Run `o` in place on one copy of the file and into a new tab from another:
/// the source is untouched and the results are the same.
fn same_as_in_place(text: &str, o: serde_json::Value) {
    let docs = Docs::default();
    let (place, _) = filtered(&docs, text);
    let (src, path) = filtered(&docs, text);
    let before = state(&docs, src, &path);
    docs.data_op(place, op(o.clone())).unwrap();
    let out = docs
        .data_op_new_tab(src, "t (result)", op(o), None, false)
        .unwrap();
    assert_eq!(state(&docs, src, &path), before);
    let new = out.info.expect("a new tab");
    assert!(new.modified && new.path.is_none());
    assert_eq!(new.name, "t (result)");
    {
        let e = docs.get(new.id).unwrap();
        let d = e.read();
        assert_eq!((d.history_pos(), d.history_bytes()), (0, 0));
    }
    assert!(!docs.get(new.id).unwrap().write().undo());
    assert_eq!(both(&docs, new.id), both(&docs, place));
}

#[test]
fn remove_duplicates_matches_in_place_with_a_filter() {
    same_as_in_place(
        PEOPLE,
        json!({"op":"remove_duplicates","spec":{"cols":[0],"keep_first":true}}),
    );
}

#[test]
fn merge_rows_matches_in_place_with_a_filter() {
    same_as_in_place(
        PEOPLE,
        json!({"op":"merge_rows","spec":{"keys":[0],"separator":", ","distinct":true,"match_case":false,"trim":true,"keep_first":true}}),
    );
}

#[test]
fn split_into_rows_matches_in_place_with_a_filter() {
    same_as_in_place(
        PEOPLE,
        json!({"op":"split_rows","spec":{"col":2,"separator":";","trim":true,"skip_empty":true,"keep_first":true}}),
    );
}

#[test]
fn explode_matches_in_place_with_a_filter() {
    for (how, name) in [("rows", "explode_rows"), ("columns", "explode_columns")] {
        same_as_in_place(
            PEOPLE,
            json!({"op":name,"spec":{"col":2,"keep_first":true,"kind":"list","how":how,"separator":";","kv":"=","depth":1,"keys":null,"add_new_keys":false,"keep_original":false,"trim":true,"mark":"x"}}),
        );
    }
}

#[test]
fn choose_columns_matches_in_place_with_a_filter() {
    same_as_in_place(
        PEOPLE,
        json!({"op":"arrange","spec":{"order":[2,0],"names":["Tags",""],"keep_first":true}}),
    );
}

fn append(other: u32) -> serde_json::Value {
    json!({"op":"append","other":other,"spec":{"by_name":true,"keep_first":true,"other_header":true,"add_columns":true}})
}

#[test]
fn append_matches_in_place_with_a_filter() {
    let docs = Docs::default();
    let (other, q) = open(&docs, "id,city,tags\r\n9,Dale,z\r\n");
    let (place, _) = filtered(&docs, PEOPLE);
    let (src, p) = filtered(&docs, PEOPLE);
    let before = (state(&docs, src, &p), state(&docs, other, &q));
    docs.data_op(place, op(append(other))).unwrap();
    let new = docs
        .data_op_new_tab(src, "t (appended)", op(append(other)), None, false)
        .unwrap()
        .info
        .unwrap();
    assert_eq!((state(&docs, src, &p), state(&docs, other, &q)), before);
    assert_eq!(both(&docs, new.id), both(&docs, place));
}

const LEFT: &str = "id,city,note\r\n1,Ames,x\r\n2,Bly,y\r\n3,Cole,z\r\n";
const RIGHT: &str = "id,City,score\r\n1,North,10\r\n1,South,11\r\n3,East,30\r\n";

fn join(other: u32, columns: &[u32], keep_rows: &str, repeats: &str) -> DataOp {
    let write = if columns.is_empty() { "nothing" } else { "new" };
    op(
        json!({"op":"join","other":other,"list":null,"spec":{"keys":[0],"other_keys":[0],"columns":columns,"keep_first":true,"other_header":true,"trim":true,"write":write,"keep_rows":keep_rows,"repeats":repeats,"place":"after_key","add_unmatched":true}}),
    )
}

fn rows(v: &[&str]) -> Vec<Vec<String>> {
    v.iter()
        .map(|r| r.split(',').map(str::to_string).collect())
        .collect()
}

fn joined(columns: &[u32], keep: &[u32], keep_rows: &str, repeats: &str) -> Vec<Vec<String>> {
    let docs = Docs::default();
    let (src, p) = open(&docs, LEFT);
    let (other, q) = open(&docs, RIGHT);
    let before = (state(&docs, src, &p), state(&docs, other, &q));
    let o = join(other, columns, keep_rows, repeats);
    let new = docs
        .data_op_new_tab(src, "t (joined)", o, Some(keep.to_vec()), false)
        .unwrap()
        .info
        .unwrap();
    assert_eq!((state(&docs, src, &p), state(&docs, other, &q)), before);
    assert!(!docs.get(new.id).unwrap().write().undo());
    grid(&docs, new.id)
}

#[test]
fn join_takes_the_ticked_columns_of_each_file() {
    // Same-named columns are kept apart; the key only appears when ticked.
    assert_eq!(
        joined(&[1, 2], &[1], "all", "first"),
        rows(&[
            "city,City (other),score",
            "Ames,North,10",
            "Bly,,",
            "Cole,East,30"
        ])
    );
    assert_eq!(
        joined(&[2], &[2, 0], "matched", "first"),
        rows(&["id,note,score", "1,x,10", "3,z,30"])
    );
    assert_eq!(joined(&[], &[0], "unmatched", "first"), rows(&["id", "2"]));
    assert_eq!(
        joined(&[2], &[0], "all", "every"),
        rows(&["id,score", "1,10", "1,11", "2,", "3,30"])
    );
    // Only this file's columns, every match as its own row.
    assert_eq!(
        joined(&[], &[1], "all", "every"),
        rows(&["city", "Ames", "Ames", "Bly", "Cole"])
    );
    assert_eq!(
        joined(&[], &[1], "matched", "every"),
        rows(&["city", "Ames", "Ames", "Cole"])
    );
    // Only this file's columns, every row.
    assert_eq!(
        joined(&[], &[1], "all", "first"),
        rows(&["city", "Ames", "Bly", "Cole"])
    );
}

#[test]
fn join_with_a_filter_leaves_the_same_rows_hidden_as_in_place() {
    let docs = Docs::default();
    let (other, _) = open(&docs, RIGHT);
    let (place, _) = filtered(&docs, LEFT);
    let (src, p) = filtered(&docs, LEFT);
    let before = state(&docs, src, &p);
    docs.data_op(
        place,
        op(json!({"op":"join","other":other,"list":null,"spec":{"keys":[0],"other_keys":[0],"columns":[2],"keep_first":true,"other_header":true,"trim":true}})),
    )
    .unwrap();
    let o = join(other, &[2], "all", "first");
    let new = docs
        .data_op_new_tab(src, "t (joined)", o, Some(vec![0, 1, 2]), false)
        .unwrap()
        .info
        .unwrap();
    assert_eq!(state(&docs, src, &p), before);
    assert_eq!(both(&docs, new.id), both(&docs, place));
}

#[test]
fn a_private_or_encrypted_source_makes_a_private_tab() {
    let docs = Docs::default();
    let (src, _) = open(&docs, LEFT);
    let (other, _) = open(&docs, RIGHT);
    let their = docs.get(other).unwrap();
    their.private.store(true, Ordering::SeqCst);
    let o = join(other, &[2], "all", "first");
    let new = docs
        .data_op_new_tab(src, "j", o, Some(vec![0]), false)
        .unwrap()
        .info
        .unwrap();
    assert!(docs.is_private(new.id).unwrap());
    assert!(!docs.is_private(src).unwrap());
    assert_eq!(docs.autosave(new.id).unwrap(), Autosaved::Skipped);

    their.private.store(false, Ordering::SeqCst);
    *their.encrypted_from.lock().unwrap() = Some(dir().join("e.ndenc"));
    let new = docs
        .data_op_new_tab(src, "a", op(append(other)), None, false)
        .unwrap()
        .info
        .unwrap();
    assert!(docs.is_private(new.id).unwrap());
    assert!(docs.encrypted_copy(new.id).unwrap());
}

#[test]
fn nothing_to_do_a_failure_a_cancel_or_a_closed_source_leaves_no_tab() {
    let docs = Docs::default();
    let (src, p) = open(&docs, LEFT);
    let before = state(&docs, src, &p);
    let n = tabs(&docs);
    let dedupe = json!({"op":"remove_duplicates","spec":{"cols":[0],"keep_first":true}});
    let none = docs
        .data_op_new_tab(src, "d", op(dedupe), None, false)
        .unwrap();
    assert!(none.info.is_none());
    assert_eq!(none.report.rows, 0);
    assert!(!none.added_header);
    let wrong = json!({"op":"arrange","spec":{"order":[7],"names":[],"keep_first":true}});
    assert!(docs
        .data_op_new_tab(src, "d", op(wrong), None, false)
        .is_err());
    // Cancel pressed on the source while the new tab is being made.
    let e = docs
        .on_a_copy(src, "c", &[], 0, |_| {
            docs.cancel_job(src, None)?;
            Ok(((), true))
        })
        .unwrap_err();
    assert_eq!(e.kind, "cancelled");
    assert_eq!(tabs(&docs), n);
    assert_eq!(state(&docs, src, &p), before);
    // No room.
    let one = json!({"op":"arrange","spec":{"order":[0],"names":[],"keep_first":true}});
    dup::TEST_FREE.set(Some(1));
    let e = docs
        .data_op_new_tab(src, "m", op(one), None, false)
        .unwrap_err();
    dup::TEST_FREE.set(None);
    assert_eq!(e.kind, "too_large");
    assert!(e.message.starts_with("a new tab needs about"));
    assert_eq!(tabs(&docs), n);
    // The source is closed mid-run: its job is cancelled and the copy goes.
    let e = docs
        .on_a_copy(src, "c", &[], 0, |nid| {
            docs.close(src);
            let lent = docs.get(nid)?.lent.lock().unwrap().clone().unwrap();
            assert!(lent.cancel.load(Ordering::Relaxed));
            Ok(((), true))
        })
        .unwrap_err();
    assert_eq!(e.kind, "cancelled");
    assert_eq!(tabs(&docs), n - 1);
}

#[test]
fn a_recipe_runs_on_the_copy_and_writes_no_file() {
    let docs = Docs::default();
    let (src, p) = filtered(&docs, PEOPLE);
    let (place, _) = filtered(&docs, PEOPLE);
    let recipe: Recipe = serde_json::from_value(json!({"version":1,"header":true,"steps":[
        {"op":"remove_duplicates","spec":{"cols":[0],"keep_first":true}},
        {"op":"delete_cols","at":2,"count":1}
    ]}))
    .unwrap();
    let before = state(&docs, src, &p);
    let files = || std::fs::read_dir(p.parent().unwrap()).unwrap().count();
    let had = files();
    docs.run_recipe(place, &recipe, &[], 0.0, true).unwrap();
    let new = docs
        .run_recipe_new_tab(src, "r", &recipe, &[], 0.0, true)
        .unwrap()
        .info
        .unwrap();
    assert_eq!(state(&docs, src, &p), before);
    assert_eq!(files(), had);
    assert!(!docs.get(new.id).unwrap().write().undo());
    assert_eq!(both(&docs, new.id), both(&docs, place));
    // A failing step leaves no tab behind.
    let n = tabs(&docs);
    let bad: Recipe = serde_json::from_value(json!({"version":1,"header":true,"steps":[
        {"op":"delete_cols","at":2,"count":1},
        {"op":"delete_cols","at":9,"count":1}
    ]}))
    .unwrap();
    let before = state(&docs, src, &p);
    assert!(docs
        .run_recipe_new_tab(src, "r", &bad, &[], 0.0, true)
        .is_err());
    assert_eq!(tabs(&docs), n);
    assert_eq!(state(&docs, src, &p), before);
}

#[test]
fn join_add_header_handles_mixed_collision_prefix_blank_newline_and_source_untouched() {
    let docs = Docs::default();
    let (src, p) = open(&docs, "1,Ames\r\n2,Bly\r\n");
    let (other, q) = open(
        &docs,
        "id,\"Column 1\",,\"note\nline\"\r\n1,Alpha,blankv,hi\r\n",
    );
    let before = (state(&docs, src, &p), state(&docs, other, &q));
    let o = op(json!({
        "op": "join",
        "other": other,
        "list": null,
        "spec": {
            "keys": [0],
            "other_keys": [0],
            "columns": [1, 2, 3],
            "keep_first": false,
            "other_header": true,
            "trim": true,
            "write": "new",
            "keep_rows": "all",
            "repeats": "first",
            "place": "end",
            "add_unmatched": false,
            "prefix": ""
        }
    }));
    let out = docs
        .data_op_new_tab(src, "j-head", o, Some(vec![0, 1]), true)
        .unwrap();
    assert!(out.added_header);
    assert_eq!((state(&docs, src, &p), state(&docs, other, &q)), before);
    let new = out.info.unwrap();
    assert!(!docs.get(new.id).unwrap().write().undo());
    assert_eq!(
        grid(&docs, new.id),
        vec![
            vec![
                "Column 1",
                "Column 2",
                "Column 1 (other)",
                "Column 3",
                "note\nline"
            ],
            vec!["1", "Ames", "Alpha", "blankv", "hi"],
            vec!["2", "Bly", "", "", ""],
        ]
    );

    // Prefix applied and keep=[] (only brought-in columns).
    let op_pref = op(json!({
        "op": "join",
        "other": other,
        "list": null,
        "spec": {
            "keys": [0],
            "other_keys": [0],
            "columns": [1],
            "keep_first": false,
            "other_header": true,
            "trim": true,
            "write": "new",
            "keep_rows": "all",
            "repeats": "first",
            "place": "end",
            "add_unmatched": false,
            "prefix": "r_"
        }
    }));
    let out2 = docs
        .data_op_new_tab(src, "j-only-their", op_pref, Some(vec![]), true)
        .unwrap();
    assert!(out2.added_header);
    assert_eq!(
        grid(&docs, out2.info.unwrap().id),
        vec![vec!["r_Column 1"], vec!["Alpha"], vec![""]]
    );
}

#[test]
fn join_add_header_with_filtered_row_zero_and_zero_matches() {
    let docs = Docs::default();
    let (src, _) = open(&docs, "1,HideMe\r\n2,KeepMe\r\n");
    docs.filter(
        src,
        FilterSpec {
            columns: vec![ColumnFilter {
                enabled: true,
                negate: true,
                name: None,
                col: 1,
                rule: Rule::Values {
                    values: vec!["HideMe".to_string()],
                    blanks: false,
                },
            }],
            keep_first: false,
            ..Default::default()
        },
    )
    .unwrap();
    let (other, _) = open(&docs, "id,city\r\n1,OneCity\r\n2,TwoCity\r\n");
    let o = op(json!({
        "op": "join",
        "other": other,
        "list": null,
        "spec": {
            "keys": [0],
            "other_keys": [0],
            "columns": [1],
            "keep_first": false,
            "other_header": true,
            "trim": true,
            "write": "new",
            "keep_rows": "all",
            "repeats": "first"
        }
    }));
    let out = docs
        .data_op_new_tab(src, "filt", o, Some(vec![0]), true)
        .unwrap();
    assert!(out.added_header);
    let (shown, all) = both(&docs, out.info.unwrap().id);
    assert_eq!(shown, vec![vec!["Column 1", "city"], vec!["2", "TwoCity"]]);
    assert_eq!(
        all,
        vec![
            vec!["Column 1", "city"],
            vec!["1", ""],
            vec!["2", "TwoCity"]
        ]
    );

    // KeepRows::Matched with 0 matches -> header-only 1-row result.
    let (src2, _) = open(&docs, "7,None\r\n");
    let o_none = op(json!({
        "op": "join",
        "other": other,
        "list": null,
        "spec": {
            "keys": [0],
            "other_keys": [0],
            "columns": [1],
            "keep_first": false,
            "other_header": true,
            "trim": true,
            "write": "new",
            "keep_rows": "matched",
            "repeats": "first"
        }
    }));
    let out_none = docs
        .data_op_new_tab(src2, "zero-match", o_none, Some(vec![0]), true)
        .unwrap();
    assert!(out_none.added_header);
    assert_eq!(
        grid(&docs, out_none.info.unwrap().id),
        vec![vec!["Column 1", "city"]]
    );
}

#[test]
fn join_add_header_ignored_when_ineligible_and_inherits_privacy() {
    let docs = Docs::default();
    let (src, _) = open(&docs, "1,Ames\r\n");
    let (other, _) = open(&docs, "id,city\r\n1,North\r\n");

    let cases: Vec<(serde_json::Value, bool)> = vec![
        // keep_first=true
        (
            json!({"keys":[0],"other_keys":[0],"columns":[1],"keep_first":true,"other_header":true,"write":"new","keep_rows":"all","repeats":"first"}),
            true,
        ),
        // other_header=false
        (
            json!({"keys":[0],"other_keys":[0],"columns":[1],"keep_first":false,"other_header":false,"write":"new","keep_rows":"all","repeats":"first"}),
            true,
        ),
        // repeats=count
        (
            json!({"keys":[0],"other_keys":[0],"columns":[1],"keep_first":false,"other_header":true,"write":"new","keep_rows":"all","repeats":"count"}),
            true,
        ),
        // added=0
        (
            json!({"keys":[0],"other_keys":[0],"columns":[],"keep_first":false,"other_header":true,"write":"nothing","keep_rows":"all","repeats":"first"}),
            true,
        ),
        // spare=true (repeats=every + write=nothing)
        (
            json!({"keys":[0],"other_keys":[0],"columns":[],"keep_first":false,"other_header":true,"write":"nothing","keep_rows":"all","repeats":"every"}),
            true,
        ),
        // add_header=false
        (
            json!({"keys":[0],"other_keys":[0],"columns":[1],"keep_first":false,"other_header":true,"write":"new","keep_rows":"all","repeats":"first"}),
            false,
        ),
    ];
    for (spec, add_header) in cases {
        let o = op(json!({"op":"join","other":other,"list":null,"spec":spec}));
        let out = docs
            .data_op_new_tab(src, "ignored", o, Some(vec![0]), add_header)
            .unwrap();
        assert!(
            !out.added_header,
            "expected false for {spec} add_header={add_header}"
        );
    }

    // Privacy mark inherited via add_derived.
    docs.get(other)
        .unwrap()
        .private
        .store(true, Ordering::SeqCst);
    let o_priv = op(json!({
        "op":"join",
        "other":other,
        "list":null,
        "spec":{"keys":[0],"other_keys":[0],"columns":[1],"keep_first":false,"other_header":true,"write":"new","keep_rows":"all","repeats":"first"}
    }));
    let out_priv = docs
        .data_op_new_tab(src, "priv", o_priv, Some(vec![0]), true)
        .unwrap();
    assert!(out_priv.added_header);
    assert!(docs.is_private(out_priv.info.unwrap().id).unwrap());
}
