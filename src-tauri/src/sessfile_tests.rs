use super::*;
use std::cell::RefCell;
use std::collections::HashMap;

/// The disk as a test sees it, counting every look at a path.
#[derive(Default)]
struct Stub {
    files: HashMap<String, (u64, u64)>,
    private: Vec<String>,
    remote: Vec<char>,
    looked: RefCell<Vec<String>>,
}

impl Stub {
    fn note(&self, p: &Path) {
        self.looked
            .borrow_mut()
            .push(p.to_string_lossy().into_owned());
    }
    fn looked_at(&self, needle: &str) -> usize {
        self.looked
            .borrow()
            .iter()
            .filter(|p| p.to_lowercase().contains(&needle.to_lowercase()))
            .count()
    }
}

impl Look for Stub {
    fn stamp(&self, p: &Path) -> Option<(u64, u64)> {
        self.note(p);
        self.files.get(&p.to_string_lossy().to_lowercase()).copied()
    }
    fn is_private(&self, p: &Path) -> bool {
        self.note(p);
        let s = p.to_string_lossy().to_lowercase();
        self.private.iter().any(|d| s.starts_with(d))
    }
    fn is_remote_drive(&self, p: &Path) -> bool {
        // Asks about the drive letter only (never the path's folders).
        p.to_string_lossy()
            .chars()
            .next()
            .is_some_and(|c| self.remote.contains(&c.to_ascii_uppercase()))
    }
}

fn tab(path: &str) -> FileTab {
    FileTab {
        path: path.into(),
        rel: None,
        size: 10,
        modified: 100,
        title: None,
        layout_only: false,
        view: None,
        read: None,
        hidden: vec![],
        place: Place::default(),
        window: 0,
        active: false,
    }
}

fn file(tabs: Vec<FileTab>) -> Vec<u8> {
    serde_json::to_vec(&SessionFile {
        format: FORMAT.into(),
        version: 1,
        saved: 1,
        layout_only: false,
        look: None,
        tabs,
    })
    .unwrap()
}

fn never_open(_: &Path) -> bool {
    false
}

// Windows path text (drives, shares).
#[cfg(windows)]
#[test]
fn paths_are_judged_from_their_text() {
    assert!(matches!(classify(r"C:\Data\a.csv"), PathKind::Local(_)));
    assert!(matches!(classify("C:/Data/a.csv"), PathKind::Local(_)));
    assert!(matches!(classify(r"\\?\C:\Data\a.csv"), PathKind::Local(_)));
    assert!(matches!(
        classify(r"\\server\share\a.csv"),
        PathKind::Network(_)
    ));
    assert!(matches!(
        classify("//server/share/a.csv"),
        PathKind::Network(_)
    ));
    assert!(matches!(
        classify(r"\\?\UNC\server\share\a.csv"),
        PathKind::Network(_)
    ));
    for bad in [
        r"\\.\PhysicalDrive0",
        r"\\.\pipe\x",
        r"\\?\GLOBALROOT\Device\HarddiskVolume1\a.csv",
        r"\\?\Volume{1234}\a.csv",
        r"\??\C:\a.csv",
        r"C:\Data\CON",
        r"C:\Data\nul.csv",
        r"C:\Data\COM1.txt",
        r"C:\lpt9",
        r"C:\Data\con .csv",
        r"C:\Data\COM¹",
        r"C:\Data\..\Windows\a.csv",
        r"C:\Data\.\a.csv",
        "relative\\a.csv",
        r"\Data\a.csv",
        "C:a.csv",
        "",
        "C:\\a\0b.csv",
    ] {
        assert!(matches!(classify(bad), PathKind::Refused(_)), "{bad}");
    }
    // Ordinary names that only start like device names are fine.
    assert!(matches!(
        classify(r"C:\Data\console.csv"),
        PathKind::Local(_)
    ));
    assert!(matches!(classify(r"C:\Data\COM10.csv"), PathKind::Local(_)));
}

// Windows path text (drives, shares).
#[cfg(windows)]
#[test]
fn relative_paths_stay_on_their_drive() {
    let dir = Path::new(r"C:\Work\Sessions");
    assert_eq!(
        resolve_rel(dir, r"..\Data\a.csv").as_deref(),
        Some(r"C:\Work\Data\a.csv")
    );
    assert_eq!(
        resolve_rel(dir, r"a.csv").as_deref(),
        Some(r"C:\Work\Sessions\a.csv")
    );
    assert_eq!(
        resolve_rel(dir, r"..\..\..\..\a.csv"),
        None,
        "past the drive"
    );
    assert_eq!(resolve_rel(dir, r"D:\a.csv"), None);
    assert_eq!(resolve_rel(dir, r"\\server\share\a.csv"), None);
    assert_eq!(resolve_rel(dir, r"\a.csv"), None);
    assert_eq!(
        relative_to(dir, Path::new(r"C:\Work\Data\a.csv")).as_deref(),
        Some(r"..\Data\a.csv")
    );
    assert_eq!(relative_to(dir, Path::new(r"D:\Data\a.csv")), None);
    // A `..` chain resolved, then judged like any path.
    let r = resolve_rel(dir, r"..\..\Windows\..\Data\CON").unwrap();
    assert!(matches!(classify(&r), PathKind::Refused(_)));
}

/// A hostile session must not make Windows contact a server: network paths
/// (and a rel path beside a session on the network) are not looked at
/// until the user ticks them and presses Open.
// Windows path text (drives, shares).
#[cfg(windows)]
#[test]
fn network_paths_are_not_touched_before_open() {
    let mut a = tab(r"\\evil\share\a.csv");
    a.rel = Some(r"..\x.csv".into());
    let b = tab(r"Z:\mapped\b.csv");
    let c = tab(r"C:\Data\c.csv");
    let stub = Stub {
        files: [(r"c:\data\c.csv".to_string(), (10, 100))].into(),
        remote: vec!['Z'],
        ..Default::default()
    };
    let s = Sessions::default();
    let p = s
        .read_bytes(
            Path::new(r"C:\Work\s.ndsession"),
            &file(vec![a, b, c]),
            &stub,
            &never_open,
        )
        .unwrap();
    assert_eq!(stub.looked_at("evil"), 0);
    assert_eq!(stub.looked_at("mapped"), 0);
    assert_eq!(p.rows[0].status, "network");
    assert!(!p.rows[0].ticked);
    assert_eq!(p.rows[1].status, "network");
    assert!(!p.rows[1].ticked);
    assert_eq!(p.rows[2].status, "ok");
    assert!(p.rows[2].ticked);
    // Ticked and opened: only now is it looked at.
    let (path, _) = s.take_tab(0, &stub).unwrap();
    assert_eq!(path, PathBuf::from(r"\\evil\share\a.csv"));
    assert!(stub.looked_at("evil") > 0);

    // A session file on the network: its rel paths are not followed.
    let mut d = tab(r"C:\Gone\d.csv");
    d.rel = Some("d.csv".into());
    let stub = Stub::default();
    let p = s
        .read_bytes(
            Path::new(r"\\srv\share\s.ndsession"),
            &file(vec![d]),
            &stub,
            &never_open,
        )
        .unwrap();
    assert_eq!(stub.looked_at("srv"), 0);
    assert_eq!(p.rows[0].status, "missing");
}

#[test]
fn device_paths_are_refused_and_never_open() {
    let stub = Stub::default();
    let s = Sessions::default();
    let p = s
        .read_bytes(
            Path::new(r"C:\s.ndsession"),
            &file(vec![tab(r"\\.\PhysicalDrive0"), tab(r"C:\x\CON")]),
            &stub,
            &never_open,
        )
        .unwrap();
    assert!(p.rows.iter().all(|r| r.status == "refused" && !r.ticked));
    assert!(stub.looked.borrow().is_empty());
    assert!(s.take_tab(0, &stub).is_err());
    assert!(s.take_tab(1, &stub).is_err());
}

// Windows path text (drives, shares).
#[cfg(windows)]
#[test]
fn private_files_are_left_out_and_never_named() {
    let stub = Stub {
        files: [(r"c:\secret\a.csv".to_string(), (10, 100))].into(),
        private: vec![r"c:\secret".into()],
        ..Default::default()
    };
    let s = Sessions::default();
    let p = s
        .read_bytes(
            Path::new(r"C:\s.ndsession"),
            &file(vec![tab(r"C:\Secret\a.csv")]),
            &stub,
            &never_open,
        )
        .unwrap();
    assert_eq!(p.rows[0].status, "private");
    assert!(!p.rows[0].name.contains("a.csv"));
    assert!(p.rows[0].folder.is_empty());
    assert!(s.take_tab(0, &stub).is_err());
}

/// [`private_files_are_left_out_and_never_named`] with paths of any system.
#[cfg(not(windows))]
#[test]
fn private_files_are_left_out_and_never_named_anywhere() {
    let stub = Stub {
        files: [("/secret/a.csv".to_string(), (10, 100))].into(),
        private: vec!["/secret".into()],
        ..Default::default()
    };
    let s = Sessions::default();
    let p = s
        .read_bytes(
            Path::new("/s.ndsession"),
            &file(vec![tab("/secret/a.csv")]),
            &stub,
            &never_open,
        )
        .unwrap();
    assert_eq!(p.rows[0].status, "private");
    assert!(!p.rows[0].name.contains("a.csv"));
    assert!(p.rows[0].folder.is_empty());
    assert!(s.take_tab(0, &stub).is_err());
}

// Windows path text (drives, shares).
#[cfg(windows)]
#[test]
fn moved_files_are_found_beside_the_session_and_count_as_changed_on_another_drive() {
    let mut a = tab(r"D:\Old\a.csv");
    a.rel = Some(r"Data\a.csv".into());
    a.hidden = vec![(1, 3)];
    let stub = Stub {
        files: [(r"c:\work\data\a.csv".to_string(), (10, 100))].into(),
        ..Default::default()
    };
    let s = Sessions::default();
    let p = s
        .read_bytes(
            Path::new(r"C:\Work\s.ndsession"),
            &file(vec![a.clone()]),
            &stub,
            &never_open,
        )
        .unwrap();
    assert_eq!(p.rows[0].status, "changed");
    assert!(p.rows[0].rel_used);
    let (path, place) = s.take_tab(0, &stub).unwrap();
    assert_eq!(path, PathBuf::from(r"C:\Work\Data\a.csv"));
    assert!(place.changed);
    assert!(place.hidden.is_empty(), "rows by number are not put back");
    // Same drive, same stamp: unchanged, rows come back.
    a.path = r"C:\Old\a.csv".into();
    let p = s
        .read_bytes(
            Path::new(r"C:\Work\s.ndsession"),
            &file(vec![a]),
            &stub,
            &never_open,
        )
        .unwrap();
    assert_eq!(p.rows[0].status, "ok");
    let (_, place) = s.take_tab(0, &stub).unwrap();
    assert_eq!(place.hidden, vec![(1, 3)]);
}

#[test]
fn hostile_files_are_bounded() {
    // Not ours, newer, or not JSON.
    assert!(parse(b"{}").is_err());
    assert!(
        parse(br#"{"format":"natendo-session","version":2,"tabs":[]}"#)
            .unwrap_err()
            .message
            .contains("newer")
    );
    assert!(parse(br#"{"format":"x","version":1,"tabs":[]}"#).is_err());
    assert!(parse(b"\xff\xfe").is_err());
    assert!(parse(&vec![b' '; (MAX_FILE + 1) as usize]).is_err());
    // Too many tabs, duplicates, long strings, a bad separator and encoding, bad runs.
    let mut tabs: Vec<FileTab> = (0..MAX_TABS + 20)
        .map(|i| tab(&format!(r"C:\d\{i}.csv")))
        .collect();
    tabs.insert(1, tab(r"c:\D\0.CSV"));
    tabs[0].title = Some("x".repeat(10_000));
    tabs[0].read = Some(ReadSettings {
        layout: Some(Layout {
            delimiter: "ééé".into(),
            quote: None,
            escape: None,
            merge: false,
            skip_lines: 0,
        }),
        encoding: Some("klingon".into()),
        line_by_line: false,
    });
    tabs[2].hidden = vec![(5, 3)];
    tabs[3].hidden = vec![(4, 8), (6, 9)];
    tabs[4].place.blocks = vec![[0, 0, 1, 1]; 10_000];
    tabs[5].window = 9;
    let (f, notes) = parse(&file(tabs)).unwrap();
    assert_eq!(f.tabs.len(), MAX_TABS);
    assert_eq!(f.tabs[1].path, r"C:\d\1.csv", "duplicate dropped");
    assert_eq!(
        f.tabs[0].title.as_ref().unwrap().chars().count(),
        MAX_TITLE_CHARS
    );
    let r = f.tabs[0].read.as_ref().unwrap();
    assert!(r.layout.is_none() && r.encoding.is_none());
    assert!(f.tabs[1].hidden.is_empty() && f.tabs[2].hidden.is_empty());
    assert_eq!(f.tabs[3].place.blocks.len(), MAX_BLOCKS);
    assert_eq!(f.tabs[4].window, 0);
    assert!(notes.iter().any(|n| n.contains("only the first")));
    assert!(notes.iter().any(|n| n.contains("encoding")));
    assert!(notes.iter().any(|n| n.contains("hidden by hand")));
    // A filter the engine cannot read is dropped; the rest of the view stays.
    let mut t = tab(r"C:\d\a.csv");
    t.view = Some(serde_json::json!({"widths":[1], "filter": {"columns": 7}, "freeze_rows": 2}));
    let (f, notes) = parse(&file(vec![t])).unwrap();
    let v = f.tabs[0].view.as_ref().unwrap();
    assert!(v["filter"].is_null());
    assert_eq!(v["freeze_rows"], 2);
    assert!(notes.iter().any(|n| n.contains("filter")));
}

#[test]
fn hidden_runs_are_capped_across_all_tabs() {
    let runs: Vec<(u64, u64)> = (0..(MAX_HIDDEN_RUNS as u64 / 2 + 10))
        .map(|i| (i * 2, i * 2 + 1))
        .collect();
    let mut a = tab(r"C:\a.csv");
    a.hidden = runs.clone();
    let mut b = tab(r"C:\b.csv");
    b.hidden = runs;
    let mut f: SessionFile = serde_json::from_slice(&file(vec![a, b])).unwrap();
    let notes = bound(&mut f);
    assert!(f.tabs[0].hidden.len() + f.tabs[1].hidden.len() <= MAX_HIDDEN_RUNS);
    assert!(f.tabs[1].hidden.is_empty());
    assert!(notes.iter().any(|n| n.contains("hidden by hand")));
}

#[test]
fn cancel_leaves_no_trace() {
    let stub = Stub {
        files: [(r"c:\a.csv".to_string(), (10, 100))].into(),
        ..Default::default()
    };
    let s = Sessions::default();
    s.read_bytes(
        Path::new(r"C:\s.ndsession"),
        &file(vec![tab(r"C:\a.csv")]),
        &stub,
        &never_open,
    )
    .unwrap();
    s.cancel();
    assert!(s.take_tab(0, &stub).is_err());
    assert_eq!(s.finish(true), None);
    assert_eq!(s.current().name, None, "the session in use is unchanged");
}

fn facts(path: &str) -> SessionFacts {
    SessionFacts {
        path: Some(PathBuf::from(path)),
        hidden: Some(vec![(2, 4)]),
        ..Default::default()
    }
}

/// Saving: private tabs (by mark or by folder, checked now) are left out
/// and never named; encrypted/marked tabs and the tick keep no value text.
#[test]
fn saving_keeps_no_value_text_where_it_must_not() {
    let dir = std::env::temp_dir().join(format!("nde-sess-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mk = |n: &str| {
        let p = dir.join(n);
        std::fs::write(&p, b"a\n").unwrap();
        p.to_string_lossy().into_owned()
    };
    let (plain, enc, marked, private_dir_file) = (
        mk("plain.csv"),
        mk("enc.ndenc"),
        mk("marked.csv"),
        mk("pf.csv"),
    );
    let secret = "SECRET-VALUE-42";
    let view = serde_json::json!({
        "name": secret,
        "columns": [{"title": secret, "width": 80, "hidden": false}],
        "filter": {"text": secret},
        "sort": {"by": secret},
        "highlights": [{"rule": secret}],
        "checks": [{"x": secret}],
        "record_pins": [secret],
        "freeze_rows": 1
    });
    let tabs: Vec<SaveTab> = (1..=5)
        .map(|doc| SaveTab {
            doc,
            view: Some(view.clone()),
            read: None,
            place: Place::default(),
            title: Some(secret.into()),
            window: 0,
            active: doc == 1,
        })
        .collect();
    let facts_of = |doc: u32| -> Option<SessionFacts> {
        Some(match doc {
            1 => facts(&plain),
            2 => SessionFacts {
                encrypted: true,
                ..facts(&enc)
            },
            3 => SessionFacts {
                encrypted: true,
                private: false,
                ..facts(&marked)
            },
            4 => SessionFacts {
                private: true,
                ..facts(&plain)
            },
            _ => facts(&private_dir_file),
        })
    };
    let private_now = |p: &Path| p.to_string_lossy().contains("pf.csv");
    let name_of = |d: u32| format!("tab{d}");
    let at = dir.join("s.ndsession");
    let (f, notes) = Sessions::build(
        tabs.clone(),
        None,
        false,
        &at,
        &facts_of,
        &private_now,
        &name_of,
    );
    assert_eq!(
        f.tabs.len(),
        3,
        "the private tab and the tab in a private folder are left out"
    );
    assert_eq!(notes.iter().filter(|n| n.why == "private").count(), 2);
    assert!(notes
        .iter()
        .filter(|n| n.why == "private")
        .all(|n| n.name.is_empty()));
    let text = |f: &SessionFile, i: usize| serde_json::to_string(&f.tabs[i]).unwrap();
    assert!(
        text(&f, 0).contains(secret),
        "a plain tab keeps its filter as typed"
    );
    assert_eq!(f.tabs[0].hidden, vec![(2, 4)]);
    for i in [1, 2] {
        assert!(!text(&f, i).contains(secret), "tab {i} is layout only");
        assert!(f.tabs[i].layout_only && f.tabs[i].hidden.is_empty());
        assert_eq!(f.tabs[i].view.as_ref().unwrap()["freeze_rows"], 1);
    }
    assert!(!serde_json::to_string(&f).unwrap().contains("pf.csv"));
    // The tick: no value text anywhere in the written file.
    let s = Sessions::default();
    let (f, _) = Sessions::build(tabs, None, true, &at, &facts_of, &private_now, &name_of);
    s.write(&at, &f, false, false).unwrap();
    let written = std::fs::read_to_string(&at).unwrap();
    assert!(!written.contains(secret));
    assert!(written.contains("plain.csv"));
    // Update on quit writes only on a change.
    assert!(!s.write(&at, &f, true, true).unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reserved_names_cover_superscript_ports() {
    assert!(reserved("COM¹"));
    assert!(reserved("lpt3.txt"));
    assert!(!reserved("COMMON"));
}
