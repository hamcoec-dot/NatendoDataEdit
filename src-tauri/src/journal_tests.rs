use super::*;
use serde_json::json;

fn setup(name: &str) -> (Journals, PathBuf) {
    let dir = crate::testdir::path(&format!("journal-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("data")).unwrap();
    let j = Journals::default();
    j.init(dir.join("app"));
    (j, dir)
}

fn data(dir: &Path, name: &str, body: &str) -> PathBuf {
    let p = dir.join("data").join(name);
    std::fs::write(&p, body).unwrap();
    p
}

fn journals(j: &Journals) -> usize {
    std::fs::read_dir(j.dir().unwrap())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == EXT))
        .count()
}

#[test]
fn history_comes_back_for_the_same_file_only() {
    let (j, dir) = setup("back");
    let a = data(&dir, "a.csv", "x,y\n1,2\n");
    j.write(&a, b"engine bytes", &json!({"steps": ["Sort"]}))
        .unwrap();
    let back = j.read(&a).unwrap().unwrap();
    assert_eq!(back.engine, b"engine bytes");
    assert_eq!(back.page, json!({"steps": ["Sort"]}));
    // Another file never gets it.
    let b = data(&dir, "b.csv", "x,y\n1,2\n");
    assert!(j.read(&b).unwrap().is_none());
    // The sealed file holds no plain text of the path or history.
    let raw: Vec<u8> = std::fs::read_dir(j.dir().unwrap())
        .unwrap()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == EXT))
        .flat_map(|e| std::fs::read(e.path()).unwrap())
        .collect();
    let text = String::from_utf8_lossy(&raw);
    assert!(!text.contains("a.csv") && !text.contains("engine bytes") && !text.contains("Sort"));
}

#[test]
fn a_changed_file_is_refused_and_its_journal_deleted() {
    let (j, dir) = setup("changed");
    let a = data(&dir, "a.csv", "x,y\n1,2\n");
    j.write(&a, b"h", &json!({})).unwrap();
    // Same size, different bytes: the fingerprint catches it even if the
    // time were the same.
    std::fs::write(&a, "x,y\n3,4\n").unwrap();
    assert!(j.read(&a).is_err());
    assert_eq!(journals(&j), 0);
    assert!(j.read(&a).unwrap().is_none());
}

#[test]
fn fingerprint_sees_a_change_in_the_middle_of_a_large_file() {
    let (_j, dir) = setup("print");
    let mut body = vec![b'a'; 4 << 20];
    let p = dir.join("data").join("big.csv");
    std::fs::write(&p, &body).unwrap();
    let before = fingerprint(&p).unwrap();
    // A byte inside one of the sampled blocks.
    let at = (body.len() as u64 / 17 * 8) as usize + 10;
    body[at] = b'b';
    std::fs::write(&p, &body).unwrap();
    assert_ne!(before, fingerprint(&p).unwrap());
}

#[test]
fn clear_one_and_clear_all_delete() {
    let (j, dir) = setup("clear");
    let a = data(&dir, "a.csv", "1\n");
    let b = data(&dir, "b.csv", "2\n");
    j.write(&a, b"h", &json!({})).unwrap();
    j.write(&b, b"h", &json!({})).unwrap();
    assert_eq!(journals(&j), 2);
    j.remove(&a);
    assert_eq!(journals(&j), 1);
    j.clear_all();
    assert_eq!(journals(&j), 0);
}

#[test]
fn private_files_and_folders_are_purged_and_never_listed() {
    let (j, dir) = setup("private");
    let sub = dir.join("data").join("secret");
    std::fs::create_dir_all(&sub).unwrap();
    let a = data(&dir, "a.csv", "1\n");
    let s = sub.join("s.csv");
    std::fs::write(&s, "2\n").unwrap();
    j.write(&a, b"h", &json!({})).unwrap();
    j.write(&s, b"h", &json!({})).unwrap();
    let listed = j.list(&|p: &Path| p.starts_with(&sub));
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "a.csv");
    assert!(!format!("{listed:?}").contains("s.csv"));
    // A folder whose name only starts the same is not under it.
    let near = dir.join("data").join("secretive.csv");
    std::fs::write(&near, "3\n").unwrap();
    j.write(&near, b"h", &json!({})).unwrap();
    j.purge_under(&sub);
    assert_eq!(journals(&j), 2);
    assert!(j.read(&s).unwrap().is_none());
    j.purge_under(&a);
    assert_eq!(journals(&j), 1);
    // By id from the list.
    let id = j.list(&|_: &Path| false)[0].id.clone();
    j.delete(&id).unwrap();
    assert_eq!(journals(&j), 0);
    assert!(j.delete("..\\key").is_err());
}

#[test]
fn a_half_written_or_damaged_journal_is_deleted_not_used() {
    let (j, dir) = setup("damaged");
    let a = data(&dir, "a.csv", "1\n");
    j.write(&a, b"history", &json!({})).unwrap();
    let file = std::fs::read_dir(j.dir().unwrap())
        .unwrap()
        .flatten()
        .find(|e| e.path().extension().is_some_and(|x| x == EXT))
        .unwrap()
        .path();
    let bytes = std::fs::read(&file).unwrap();
    std::fs::write(&file, &bytes[..bytes.len() - 7]).unwrap();
    let e = j.read(&a).unwrap_err();
    assert!(e.message.contains("could not be read"), "{}", e.message);
    assert!(!file.exists());
    // No temporary files are left beside the journals by a write.
    j.write(&a, b"history", &json!({})).unwrap();
    let names: Vec<String> = std::fs::read_dir(j.dir().unwrap())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        names.iter().all(|n| n.ends_with(".ndj") || n == KEY_FILE),
        "{names:?}"
    );
}

#[test]
fn too_much_page_data_is_not_kept() {
    let (j, dir) = setup("caps");
    let a = data(&dir, "a.csv", "1\n");
    let big = "x".repeat(MAX_PAGE_BYTES + 1);
    assert!(j.write(&a, b"h", &json!({ "big": big })).is_err());
    assert_eq!(journals(&j), 0);
}

#[cfg(windows)]
#[test]
fn a_key_that_cannot_be_opened_starts_again_and_says_so() {
    let (j, dir) = setup("key");
    let a = data(&dir, "a.csv", "1\n");
    j.write(&a, b"h", &json!({})).unwrap();
    // Another Windows account's key (here: junk) cannot be unwrapped.
    let keyfile = j.dir().unwrap().join(KEY_FILE);
    std::fs::write(&keyfile, b"not a dpapi blob").unwrap();
    let fresh = Journals::default();
    fresh.init(dir.join("app"));
    assert!(fresh.read(&a).unwrap().is_none());
    assert_eq!(journals(&fresh), 0);
    assert_eq!(fresh.take_notes().len(), 1);
    // The new key works.
    fresh.write(&a, b"h2", &json!({})).unwrap();
    let again = Journals::default();
    again.init(dir.join("app"));
    assert_eq!(again.read(&a).unwrap().unwrap().engine, b"h2");
}

#[test]
fn old_journals_are_pruned() {
    let (j, dir) = setup("prune");
    let a = data(&dir, "a.csv", "1\n");
    j.write(&a, b"h", &json!({})).unwrap();
    j.prune();
    assert_eq!(journals(&j), 1);
    // An unreadable stray file is removed by prune.
    std::fs::write(j.dir().unwrap().join("0123.ndj"), b"junk").unwrap();
    j.prune();
    assert_eq!(journals(&j), 1);
}
