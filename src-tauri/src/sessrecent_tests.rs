use super::*;
use crate::sessfile::{FileTab, Place};

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("nde-rs-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn session(paths: &[&Path]) -> SessionFile {
    SessionFile {
        format: "natendo-session".into(),
        version: 1,
        saved: 0,
        layout_only: false,
        look: None,
        tabs: paths
            .iter()
            .map(|p| FileTab {
                path: p.to_string_lossy().into_owned(),
                rel: None,
                size: 0,
                modified: 0,
                title: None,
                layout_only: false,
                view: None,
                read: None,
                hidden: vec![],
                place: Place::default(),
                window: 0,
                active: false,
            })
            .collect(),
    }
}

fn q(text: &str) -> SessionQuery {
    SessionQuery {
        text: text.into(),
        ..Default::default()
    }
}

#[test]
fn searches_by_name_and_by_the_files_inside() {
    let d = dir("search");
    let r = RecentSessions::default();
    r.load(&d);
    let recent = Recent::default();
    let a = d.join("Voters work.ndsession");
    let b = d.join("Budget.ndsession");
    std::fs::write(&a, b"{}").unwrap();
    std::fs::write(&b, b"{}").unwrap();
    r.note_saved(
        &a,
        &session(&[
            &d.join("voters.csv"),
            &d.join("precincts.csv"),
            &d.join("x.csv"),
        ]),
    );
    r.note_saved(&b, &session(&[&d.join("budget.xlsx")]));
    let now = extras::now_ms();
    let names = |l: &SessionList| l.items.iter().map(|i| i.name.clone()).collect::<Vec<_>>();
    assert_eq!(
        names(&r.search(&q(""), &recent, now)),
        ["Budget.ndsession", "Voters work.ndsession"]
    );
    assert_eq!(
        names(&r.search(&q("has:voters"), &recent, now)),
        ["Voters work.ndsession"]
    );
    assert_eq!(
        names(&r.search(&q("tabs:>2"), &recent, now)),
        ["Voters work.ndsession"]
    );
    assert_eq!(
        names(&r.search(&q("tabs:1"), &recent, now)),
        ["Budget.ndsession"]
    );
    assert_eq!(
        names(&r.search(&q("budget OR voters"), &recent, now)).len(),
        2
    );
    assert_eq!(
        names(&r.search(&q("-budget"), &recent, now)),
        ["Voters work.ndsession"]
    );
    assert!(r.search(&q("tabs:many"), &recent, now).hint.is_some());
    let first = &r.search(&q("voters"), &recent, now).items[0];
    assert_eq!(first.tabs, 3);
    assert!(!first.missing);
    // Pinned go first.
    let id = first.id.clone();
    r.pin(&id, true).unwrap();
    assert_eq!(
        names(&r.search(&q(""), &recent, now))[0],
        "Voters work.ndsession"
    );
    // Survives a restart.
    let again = RecentSessions::default();
    again.load(&d);
    assert_eq!(again.paths().len(), 2);
    let _ = std::fs::remove_dir_all(&d);
}

/// A file made private after the session was saved is never shown or
/// matched by name; a session saved inside a private folder is not listed.
#[test]
fn private_files_are_not_shown_or_searched() {
    // The full long-name form (a temp folder can be given with 8.3 short
    // names, such as RUNNER~1 on build machines; file dialogs never do).
    let d = dir("private");
    let d = extras::place(&d).unwrap();
    let d = PathBuf::from(d.to_string_lossy().trim_start_matches(r"\\?\"));
    let secret = d.join("Secret");
    std::fs::create_dir_all(&secret).unwrap();
    let hidden_file = secret.join("ssn-list.csv");
    std::fs::write(&hidden_file, b"a").unwrap();
    let r = RecentSessions::default();
    r.load(&d);
    let recent = Recent::default();
    let s = d.join("Work.ndsession");
    r.note_saved(&s, &session(&[&hidden_file, &d.join("open.csv")]));
    let inside = secret.join("Inside.ndsession");
    r.note_saved(&inside, &session(&[&d.join("open.csv")]));
    recent.set_private(&secret, true).unwrap();
    let now = extras::now_ms();
    let l = r.search(&q(""), &recent, now);
    assert_eq!(
        l.items.len(),
        1,
        "the session in a private folder is not listed"
    );
    let item = &l.items[0];
    assert_eq!(item.tabs, 1);
    assert!(item.files.iter().all(|f| !f.name.contains("ssn")));
    assert!(r.search(&q("has:ssn"), &recent, now).items.is_empty());
    let all = r.files(&item.id, &recent).unwrap();
    assert!(all.iter().all(|f| !f.name.contains("ssn")));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn caps_pins_and_forget_all() {
    let d = dir("caps");
    let r = RecentSessions::default();
    r.load(&d);
    let recent = Recent::default();
    for i in 0..(MAX_SESSIONS + 20) {
        r.note_saved(&d.join(format!("s{i}.ndsession")), &session(&[]));
    }
    assert_eq!(r.paths().len(), MAX_SESSIONS);
    let now = extras::now_ms();
    let ids: Vec<String> = r
        .search(
            &SessionQuery {
                limit: Some(MAX_SHOWN),
                ..q("")
            },
            &recent,
            now,
        )
        .items
        .iter()
        .map(|i| i.id.clone())
        .collect();
    for id in ids.iter().take(MAX_PINS) {
        r.pin(id, true).unwrap();
    }
    assert!(r.pin(&ids[MAX_PINS], true).is_err(), "at most 100 pins");
    // Many tab names are capped.
    let many: Vec<PathBuf> = (0..900).map(|i| d.join(format!("{i}.csv"))).collect();
    let refs: Vec<&Path> = many.iter().map(PathBuf::as_path).collect();
    r.note_saved(&d.join("big.ndsession"), &session(&refs));
    let big = r.search(&q("big"), &recent, now);
    assert_eq!(big.items[0].tabs, 500);
    r.clear();
    assert!(r.paths().is_empty(), "pins go too");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_damaged_list_is_set_aside() {
    let d = dir("damaged");
    std::fs::write(d.join("recent_sessions.json"), b"{not json").unwrap();
    let r = RecentSessions::default();
    r.load(&d);
    assert!(r.paths().is_empty());
    let aside = std::fs::read_dir(&d)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().contains(".bad-"))
        .count();
    assert_eq!(aside, 1);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn rename_is_plain_and_never_replaces() {
    for bad in [
        "",
        "a\\b",
        "a/b",
        "c:x",
        "..",
        "a..b",
        "x.",
        "x ",
        "CON",
        "nul.ndsession",
        "a*b",
        &"x".repeat(201),
    ] {
        assert!(clean_name(bad).is_err(), "{bad:?}");
    }
    assert_eq!(clean_name("Monday").unwrap(), "Monday.ndsession");
    assert_eq!(clean_name("Monday.ndsession").unwrap(), "Monday.ndsession");
    let d = dir("rename");
    let r = RecentSessions::default();
    r.load(&d);
    let recent = Recent::default();
    let a = d.join("A.ndsession");
    let b = d.join("B.ndsession");
    std::fs::write(&a, b"a").unwrap();
    std::fs::write(&b, b"b").unwrap();
    r.note_saved(&a, &session(&[]));
    let now = extras::now_ms();
    let id = r.search(&q("A"), &recent, now).items[0].id.clone();
    assert!(r.rename(&id, "B").is_err(), "never over another file");
    assert_eq!(std::fs::read(&b).unwrap(), b"b");
    let new_id = r.rename(&id, "Monday").unwrap();
    assert!(d.join("Monday.ndsession").is_file());
    assert!(!a.exists());
    assert_eq!(r.path(&new_id).unwrap(), d.join("Monday.ndsession"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn network_sessions_are_not_looked_at() {
    let d = dir("net");
    let r = RecentSessions::default();
    r.load(&d);
    let recent = Recent::default();
    r.note_opened(Path::new(r"\\fileserver\share\Team.ndsession"), vec![]);
    let l = r.search(&q(""), &recent, extras::now_ms());
    assert!(l.items[0].network);
    assert!(!l.items[0].missing);
    assert!(needs_yes(Path::new(r"\\fileserver\share\Team.ndsession")));
    assert!(r.rename(&l.items[0].id, "x").is_err());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn same_files_means_same_paths_in_the_same_order() {
    let d = dir("holds");
    let r = RecentSessions::default();
    r.load(&d);
    let (a, b) = (d.join("x").join("a.csv"), d.join("y").join("a.csv"));
    let s = d.join("S.ndsession");
    r.note_saved(&s, &session(&[&a, &b]));
    assert!(r.holds_same(&s, &[a.clone(), b.clone()]));
    // Same names, other order or other folder: not the same.
    assert!(!r.holds_same(&s, &[b.clone(), a.clone()]));
    assert!(!r.holds_same(&s, &[a.clone(), d.join("z").join("a.csv")]));
    assert!(!r.holds_same(&s, std::slice::from_ref(&a)));
    assert!(!r.holds_same(&d.join("Other.ndsession"), &[a, b]));
    let _ = std::fs::remove_dir_all(&d);
}
