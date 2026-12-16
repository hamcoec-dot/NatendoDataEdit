use super::*;

fn dir(name: &str) -> PathBuf {
    let d = crate::testdir::path(&format!("docs-journal-{name}"));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn setup() {
    journal::init(crate::testdir::path("docs-journal-store"));
}

fn open(docs: &Docs, p: &Path) -> u32 {
    let id = docs.open_path(p, false).unwrap().id;
    for _ in 0..500 {
        if docs.info(id).unwrap().indexed {
            return id;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("not indexed");
}

fn edited_and_saved(name: &str) -> (Docs, u32, PathBuf) {
    setup();
    let docs = Docs::default();
    let p = dir(name).join("v.csv");
    std::fs::write(&p, "id,city\r\n1,Ames\r\n2,Bly\r\n").unwrap();
    let id = open(&docs, &p);
    docs.set_cells(id, vec![(1, 1, "Boise".into())]).unwrap();
    docs.save(id, None, false, false, None).unwrap();
    assert!(!docs.info(id).unwrap().modified);
    (docs, id, p)
}

#[test]
fn undo_survives_closing_and_coming_back() {
    let (docs, id, p) = edited_and_saved("back");
    assert!(docs
        .keep_history(id, &serde_json::json!({"checkpoints": []}))
        .unwrap());
    docs.close(id);
    let later = Docs::default();
    let id2 = open(&later, &p);
    let r = later.restore_history(id2).unwrap().expect("history back");
    assert_eq!(r.undo_steps, 1);
    later.undo(id2).unwrap();
    assert_eq!(
        later.get(id2).unwrap().read().cell(1, 1).as_deref(),
        Some("Ames")
    );
    // Used once.
    let again = Docs::default();
    let id3 = open(&again, &p);
    assert!(again.restore_history(id3).unwrap().is_none());
}

#[test]
fn a_file_changed_since_gets_no_history_back() {
    let (docs, id, p) = edited_and_saved("changed");
    assert!(docs.keep_history(id, &serde_json::json!({})).unwrap());
    docs.close(id);
    std::fs::write(&p, "id,city\r\n1,Zed\r\n2,Bly\r\n").unwrap();
    let later = Docs::default();
    let id2 = open(&later, &p);
    let e = later.restore_history(id2).unwrap_err();
    assert_eq!(e.kind, "journal");
    assert!(!later.info(id2).unwrap().can_undo);
}

#[test]
fn private_and_encrypted_tabs_keep_nothing() {
    let (docs, id, _) = edited_and_saved("private");
    docs.set_private(id, true).unwrap();
    assert!(!docs.keep_history(id, &serde_json::json!({})).unwrap());
    let (docs, id, _) = edited_and_saved("marked");
    docs.mark_secret(id, (false, true));
    assert!(!docs.keep_history(id, &serde_json::json!({})).unwrap());
}

#[test]
fn clear_undo_history_drops_it_and_keeps_the_tab_saved() {
    let (docs, id, p) = edited_and_saved("clear");
    assert!(docs.keep_history(id, &serde_json::json!({})).unwrap());
    let info = docs.clear_history(id).unwrap();
    assert!(!info.modified && !info.can_undo);
    docs.close(id);
    let later = Docs::default();
    let id2 = open(&later, &p);
    assert!(later.restore_history(id2).unwrap().is_none());
}

#[test]
fn rows_and_columns_removed_by_another_program_get_no_history_back() {
    let (docs, id, p) = edited_and_saved("outside");
    assert!(docs.keep_history(id, &serde_json::json!({})).unwrap());
    docs.close(id);
    // Another program drops a column and a row.
    std::fs::write(&p, "id\r\n1\r\n").unwrap();
    let later = Docs::default();
    let id2 = open(&later, &p);
    let e = later.restore_history(id2).unwrap_err();
    assert_eq!(e.kind, "journal");
    // Nothing of it was applied: no undo, the file's values as they are.
    let info = later.info(id2).unwrap();
    assert!(!info.can_undo && !info.modified);
    assert_eq!(
        later.get(id2).unwrap().read().cell(1, 0).as_deref(),
        Some("1")
    );
    // And it is gone, not tried again.
    let again = Docs::default();
    let id3 = open(&again, &p);
    assert!(again.restore_history(id3).unwrap().is_none());
}

#[test]
fn a_history_put_onto_a_different_file_is_refused_whole_by_the_engine_too() {
    // The second line: even if the store's checks were passed, the engine
    // refuses an image whose file facts (rows, columns, length) differ and
    // changes nothing.
    let (docs, id, _) = edited_and_saved("engine");
    let image = docs
        .get(id)
        .unwrap()
        .read()
        .export_history(1 << 20)
        .unwrap();
    let other = dir("engine-other").join("w.csv");
    std::fs::write(&other, "id\r\n1\r\n2\r\n3\r\n").unwrap();
    let id2 = open(&docs, &other);
    assert!(docs
        .get(id2)
        .unwrap()
        .write()
        .import_history(&image)
        .is_err());
    let info = docs.info(id2).unwrap();
    assert!(!info.can_undo && !info.modified);
}

#[test]
fn a_file_changed_by_another_program_while_open_keeps_no_history() {
    let (docs, id, p) = edited_and_saved("open-change");
    assert!(docs.keep_history(id, &serde_json::json!({})).unwrap());
    // Another program rewrites the file while the tab is open and unedited.
    std::thread::sleep(std::time::Duration::from_millis(20));
    std::fs::write(&p, "id,city\r\n1,Ames\r\n2,Bly\r\n3,Cove\r\n").unwrap();
    assert!(!docs.keep_history(id, &serde_json::json!({})).unwrap());
    // The older journal went too, so nothing comes back for the new bytes.
    docs.close(id);
    let later = Docs::default();
    let id2 = open(&later, &p);
    assert!(later.restore_history(id2).unwrap().is_none());
}

#[test]
fn a_late_write_after_the_file_was_saved_again_is_dropped() {
    let (docs, id, p) = edited_and_saved("late");
    // What closing takes under the lock...
    let (path, image, seen) = docs.history_image(id).unwrap().unwrap();
    docs.close(id);
    // ...then, before the write lands, the file is reopened, edited and saved.
    let other = Docs::default();
    let id2 = open(&other, &p);
    other.set_cells(id2, vec![(2, 1, "Cove".into())]).unwrap();
    other.save(id2, None, false, false, None).unwrap();
    other.close(id2);
    let e = journal::global()
        .write_seen(&path, &seen, &image, &serde_json::json!({}))
        .unwrap_err();
    assert_eq!(e.kind, "journal");
    let later = Docs::default();
    let id3 = open(&later, &p);
    assert!(later.restore_history(id3).unwrap().is_none());
}
