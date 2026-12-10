use super::*;
use serde_json::{json, Value};
use std::fmt::Write as _;

fn folder(name: &str) -> PathBuf {
    let d = crate::testdir::path(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn tab(docs: &Docs, dir: &Path, name: &str, text: &str) -> u32 {
    let p = dir.join(name);
    std::fs::write(&p, text).unwrap();
    let id = docs.open_path(&p, false).unwrap().id;
    for _ in 0..500 {
        if docs.info(id).unwrap().indexed {
            return id;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("indexing did not finish");
}

/// Made-up rows "n,<value(n)>" under "id,v".
fn rows(n: usize, value: impl Fn(usize) -> String) -> String {
    let mut s = String::from("id,v\r\n");
    for i in 1..=n {
        let _ = write!(s, "{i},{}\r\n", value(i));
    }
    s
}

fn ask(v: Value) -> ReportAsk {
    serde_json::from_value(v).unwrap()
}

fn make(docs: &Docs, v: Value) -> CmdResult<ReportTab> {
    docs.report_tab("t (list)", ask(v), &Progress::new())
}

fn up_to(docs: &Docs, v: Value, max: u64) -> ReportTab {
    docs.report_tab_up_to("t (list)", ask(v), &Progress::new(), max)
        .unwrap()
}

fn line(docs: &Docs, id: u32, row: u64) -> Vec<String> {
    let e = docs.get(id).unwrap();
    let d = e.read();
    (0..d.col_count())
        .map(|c| d.cell(row, c).unwrap_or_default())
        .collect()
}

fn count(docs: &Docs) -> usize {
    docs.map().len()
}

fn state(docs: &Docs, id: u32) -> (u64, u64, bool) {
    let e = docs.get(id).unwrap();
    let d = e.read();
    (d.revision(), d.history_pos(), d.is_modified())
}

fn private(docs: &Docs, id: u32) -> bool {
    docs.is_private(id).unwrap()
}

/// A tab that came out of an encrypted file.
fn from_encrypted(docs: &Docs, id: u32) {
    docs.get(id)
        .unwrap()
        .encrypted_copy
        .store(true, Ordering::SeqCst);
}

fn offers_encryption(docs: &Docs, id: u32) -> bool {
    docs.get(id).unwrap().encrypted_copy.load(Ordering::SeqCst)
}

fn find(docs: &[u32]) -> Value {
    let searches: Vec<Value> = docs
        .iter()
        .map(|d| {
            json!({"doc": d, "header": true, "spec": {
                "pattern": {"text": "hit", "kind": "plain", "match_case": false, "whole_cell": false},
                "scope": {"kind": "all"}, "skip_first": true}})
        })
        .collect();
    json!({"kind": "find", "doc": docs[0], "searches": searches})
}

#[test]
fn find_all_lists_every_hit_and_inherits_from_every_tab() {
    let dir = folder("nde-report-find");
    let docs = Docs::default();
    let n = MAX_FIND_HITS + 500;
    let a = tab(&docs, &dir, "a.csv", &rows(n, |_| "hit".into()));
    let b = tab(&docs, &dir, "b.csv", "id,v\r\n1,=hit()\r\n");
    let before = state(&docs, a);
    let r = make(&docs, find(&[a, b])).unwrap();
    assert_eq!((r.rows, r.total), (n as u64 + 1, n as u64 + 1));
    assert_eq!(r.info.name, "t (list)");
    assert!(r.info.path.is_none() && !private(&docs, r.info.id));
    assert_eq!(
        line(&docs, r.info.id, 0),
        ["File", "Row", "Column", "Text", "Hidden row"]
    );
    // A formula stays the text it was.
    assert_eq!(line(&docs, r.info.id, n as u64 + 1)[3], "=hit()");
    assert_eq!(state(&docs, a), before);

    // Part of it says so.
    let part = up_to(&docs, find(&[a, b]), 20);
    assert_eq!((part.rows, part.total), (20, n as u64 + 1));
    assert_eq!(part.info.name, "t (list) (first 20 of 10,501)");

    // Either tab private, or from an encrypted file.
    docs.set_private(b, true).unwrap();
    let r = up_to(&docs, find(&[a, b]), 5);
    assert!(private(&docs, r.info.id));
    docs.set_private(b, false).unwrap();
    from_encrypted(&docs, b);
    let r = up_to(&docs, find(&[a, b]), 5);
    assert!(private(&docs, r.info.id) && offers_encryption(&docs, r.info.id));
}

fn folder_ask(dir: &Path) -> Value {
    json!({"kind": "folder", "dir": dir, "spec": {
        "pattern": {"text": "hit", "kind": "plain", "match_case": false, "whole_cell": false},
        "subfolders": true, "types": []}})
}

#[test]
fn folder_search_lists_every_cell_and_is_private_when_a_file_is() {
    let dir = folder("nde-report-folder");
    let docs = Docs::default();
    let n = natendo_engine::folder::MAX_HITS + 100;
    std::fs::write(dir.join("a.csv"), rows(n, |_| "hit".into())).unwrap();
    std::fs::write(dir.join("b.csv"), "id,v\r\n1,hit\r\n").unwrap();
    let r = make(&docs, folder_ask(&dir)).unwrap();
    assert_eq!((r.rows, r.total), (n as u64 + 1, n as u64 + 1));
    assert_eq!(
        line(&docs, r.info.id, n as u64 + 1),
        ["b.csv", "2", "2", "hit"]
    );
    assert!(!private(&docs, r.info.id));
    assert_eq!(up_to(&docs, folder_ask(&dir), 3).total, n as u64 + 1);

    // A hit from a file in private mode.
    docs.set_private_check(Arc::new(|p: &Path| p.ends_with("b.csv")));
    let r = make(&docs, folder_ask(&dir)).unwrap();
    assert!(private(&docs, r.info.id));
    docs.set_private_check(Arc::new(|_: &Path| false));

    // A hit from a file open in a private tab.
    let t = docs.open_path(&dir.join("b.csv"), false).unwrap().id;
    docs.set_private(t, true).unwrap();
    assert!(private(
        &docs,
        make(&docs, folder_ask(&dir)).unwrap().info.id
    ));
    from_encrypted(&docs, t);
    let r = make(&docs, folder_ask(&dir)).unwrap();
    assert!(offers_encryption(&docs, r.info.id));

    // Stopped: no tab.
    let before = count(&docs);
    let stop = Progress::new();
    stop.cancel.store(true, Ordering::Relaxed);
    assert!(docs.report_tab("x", ask(folder_ask(&dir)), &stop).is_err());
    assert_eq!(count(&docs), before);
}

#[test]
fn data_checks_list_every_problem_and_inherit_from_the_other_table() {
    let dir = folder("nde-report-checks");
    let docs = Docs::default();
    let n = natendo_engine::validate::MAX_LISTED + 300;
    let a = tab(&docs, &dir, "a.csv", &rows(n, |_| "x".into()));
    let keys = tab(&docs, &dir, "keys.csv", "v\r\ny\r\n");
    let ask = json!({"kind": "checks", "doc": a, "rules": ["v is one of keys.csv"], "spec": {
        "keep_first": true,
        "checks": [{"col": 1, "kind": {"type": "foreign_key", "table": "keys.csv", "column": "v"}}]}});
    let before = state(&docs, a);
    let r = make(&docs, ask.clone()).unwrap();
    assert_eq!((r.rows, r.total), (n as u64, n as u64));
    assert_eq!(
        line(&docs, r.info.id, 1),
        ["2", "v", "v is one of keys.csv", "x"]
    );
    assert_eq!(state(&docs, a), before);
    assert!(!private(&docs, r.info.id));
    assert_eq!(up_to(&docs, ask.clone(), 7).rows, 7);
    docs.set_private(keys, true).unwrap();
    assert!(private(&docs, make(&docs, ask.clone()).unwrap().info.id));

    // Not enough memory: refused, and no tab left.
    let tabs = count(&docs);
    dup::TEST_FREE.set(Some(1));
    let err = make(&docs, ask).unwrap_err();
    dup::TEST_FREE.set(None);
    assert_eq!(err.kind, "too_large");
    assert_eq!(count(&docs), tabs);
}

#[test]
fn my_changes_and_since_a_checkpoint_are_private_with_their_tab() {
    let dir = folder("nde-report-changes");
    let docs = Docs::default();
    let a = tab(&docs, &dir, "a.csv", "id,v\r\n1,a\r\n2,b\r\n");
    let cp = docs.checkpoint_add(a, "start").unwrap()[0].id;
    docs.set_cells(a, vec![(1, 1, "=z".into())]).unwrap();
    docs.set_private(a, true).unwrap();
    let before = state(&docs, a);
    let r = make(&docs, json!({"kind": "changes", "doc": a, "header": true})).unwrap();
    assert_eq!((r.rows, r.total), (1, 1));
    assert_eq!(
        line(&docs, r.info.id, 1),
        ["Cell changed", "2", "2", "v", "a", "=z"]
    );
    assert!(private(&docs, r.info.id));
    let since = json!({"kind": "since", "doc": a, "checkpoint": cp, "header": true});
    let r = make(&docs, since).unwrap();
    assert_eq!(line(&docs, r.info.id, 1), ["2", "v", "a", "=z"]);
    assert!(private(&docs, r.info.id));
    assert_eq!(state(&docs, a), before);
}

#[test]
fn updates_list_is_whole_and_private_when_either_file_is() {
    let dir = folder("nde-report-updates");
    let docs = Docs::default();
    let a = tab(&docs, &dir, "a.csv", &rows(30, |_| "a".into()));
    let b = tab(&docs, &dir, "b.csv", &rows(32, |_| "b".into()));
    let spec = natendo_engine::updates::UpdateSpec {
        keys: vec![0],
        keep_first: true,
        ..Default::default()
    };
    docs.set_private(b, true).unwrap();
    docs.updates_find(a, b, &spec).unwrap();
    // The newer file's tab closed since: its privacy still counts.
    docs.close(b);
    let v = json!({"kind": "updates", "doc": a, "header": true});
    let before = state(&docs, a);
    let r = make(&docs, v.clone()).unwrap();
    assert_eq!((r.rows, r.total), (32, 32));
    assert_eq!(
        line(&docs, r.info.id, 1),
        ["Cell changed", "2", "v", "a", "b"]
    );
    assert!(private(&docs, r.info.id));
    assert_eq!(state(&docs, a), before);
    assert_eq!(up_to(&docs, v, 4).total, 32);
}

#[test]
fn patch_dry_run_lists_past_the_screen_and_is_private_with_the_patch() {
    let dir = folder("nde-report-patch");
    let docs = Docs::default();
    let n = natendo_engine::patch::MAX_PATCH_LINES + 200;
    let a = tab(&docs, &dir, "old.csv", &rows(n, |_| "a".into()));
    let b = tab(&docs, &dir, "new.csv", &rows(n, |_| "b".into()));
    let target = tab(&docs, &dir, "target.csv", &rows(n, |_| "a".into()));
    let file = dir.join("fix.ndpatch");
    let spec = natendo_engine::patch::PatchSpec {
        keys: vec![0],
        ..Default::default()
    };
    let phrase = "a long made-up phrase".to_string();
    docs.patch_make(a, b, &spec, &file, Some(phrase.clone()), false)
        .unwrap();
    docs.patch_preview(target, &file, Some(phrase)).unwrap();
    let v = json!({"kind": "patch", "doc": target});
    let before = state(&docs, target);
    let r = make(&docs, v.clone()).unwrap();
    assert_eq!((r.rows, r.total), (n as u64, n as u64));
    assert!(private(&docs, r.info.id));
    assert_eq!(state(&docs, target), before);
    assert!(!private(&docs, target));
    assert_eq!(up_to(&docs, v, 9).rows, 9);
}

#[test]
fn match_pairs_carry_the_values_and_inherit_from_either_list() {
    let dir = folder("nde-report-match");
    let docs = Docs::default();
    let n = natendo_engine::fuzzy::MAX_SHOWN + 10;
    let a = tab(&docs, &dir, "a.csv", &rows(n, |_| "Robinson".into()));
    let b = tab(&docs, &dir, "b.csv", &rows(n, |_| "ROBINSON".into()));
    let v = json!({"kind": "match", "doc": a, "other": b, "spec": {
        "fields": [{"col": 1, "other_col": 1, "kind": "text"}],
        "keep_first": true, "other_header": true, "min_score": 100.0}});
    from_encrypted(&docs, b);
    let r = make(&docs, v.clone()).unwrap();
    assert_eq!((r.rows, r.total), (n as u64, n as u64));
    let last = line(&docs, r.info.id, n as u64);
    assert_eq!(last.len(), 5);
    // The values as the files have them, not as compared.
    assert_eq!(&last[3..], ["Robinson", "ROBINSON"]);
    assert!(private(&docs, r.info.id) && offers_encryption(&docs, r.info.id));
    assert_eq!(up_to(&docs, v, 6).rows, 6);
}

#[test]
fn a_list_from_the_screen_is_text_and_follows_its_tab() {
    let dir = folder("nde-report-rows");
    let docs = Docs::default();
    let a = tab(&docs, &dir, "a.csv", "id,v\r\n1,a\r\n");
    let v = json!({"kind": "rows", "from": [a], "columns": ["Column", "Finding"],
        "rows": [["v", "=1+1"], ["id", ""]], "total": 5});
    let r = make(&docs, v.clone()).unwrap();
    assert_eq!(r.info.name, "t (list) (first 2 of 5)");
    assert_eq!(line(&docs, r.info.id, 1), ["v", "=1+1"]);
    assert_eq!(line(&docs, r.info.id, 2), ["id", ""]);
    docs.set_private(a, true).unwrap();
    assert!(private(&docs, make(&docs, v.clone()).unwrap().info.id));
    docs.set_private(a, false).unwrap();
    from_encrypted(&docs, a);
    assert!(offers_encryption(
        &docs,
        make(&docs, v.clone()).unwrap().info.id
    ));
    // The tab it was made from is gone: refused rather than listed unmarked.
    docs.close(a);
    let tabs = count(&docs);
    assert!(make(&docs, v).is_err());
    assert_eq!(count(&docs), tabs);
}

#[test]
fn a_long_cell_is_listed_whole() {
    let dir = folder("nde-report-whole");
    let docs = Docs::default();
    // 500 characters with the match in the middle, a tab and a line break.
    let cell = format!("{}hit\ttab\nline{}", "a".repeat(240), "b".repeat(248));
    assert_eq!(cell.chars().count(), 500);
    let a = tab(&docs, &dir, "a.csv", &format!("id,v\r\n1,\"{cell}\"\r\n"));

    let r = make(&docs, find(&[a])).unwrap();
    assert_eq!(line(&docs, r.info.id, 1)[3], cell);
    let r = make(&docs, folder_ask(&dir)).unwrap();
    assert_eq!(line(&docs, r.info.id, 1)[3], cell);

    let checks = json!({"kind": "checks", "doc": a, "rules": ["v is a number"], "spec": {
        "keep_first": true, "checks": [{"col": 1, "kind": {"type": "number"}}]}});
    let r = make(&docs, checks).unwrap();
    assert_eq!(line(&docs, r.info.id, 1)[3], cell);

    let spec = serde_json::from_value(json!({"col": 1, "keep_first": true,
        "read": {"decimal_comma": false, "date_order": "mdy"}}))
    .unwrap();
    let all = docs.column_profile_all(a, &spec).unwrap();
    assert_eq!(all.longest.as_deref(), Some(cell.as_str()));
    assert_eq!(all.shapes[0].example, cell);
    // The screen is still given the start of it only.
    let shown = docs.column_profile(a, &spec).unwrap();
    assert_eq!(shown.longest.unwrap().chars().count(), 200);
}
