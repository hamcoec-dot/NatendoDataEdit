use super::*;

// 2026-12-11 15:00 UTC, in a zone 5 hours behind UTC.
const NOW: i64 = 1_797_000_000_000;
const TZ: i32 = -300;

fn opts() -> Options {
    Options {
        now_ms: NOW,
        tz_min: TZ,
        size_ok: true,
    }
}

fn q(text: &str) -> Query {
    Query::parse(text, &opts())
}

struct R {
    path: String,
    name: String,
    folder: String,
    ext: String,
    when: Option<i64>,
    size: Option<u64>,
}

fn file(folder: &str, name: &str, when: Option<i64>, size: Option<u64>) -> R {
    let ext = name.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    R {
        path: fold(&format!("{folder}\\{name}")),
        name: fold(name),
        folder: fold(folder),
        ext: fold(ext),
        when,
        size,
    }
}

fn yes(query: &str, r: &R) -> bool {
    let q = q(query);
    q.matches(&Row {
        path: &r.path,
        name: &r.name,
        folder: &r.folder,
        ext: &r.ext,
        when: r.when,
        size: r.size,
    })
}

fn plain(name: &str) -> R {
    file(r"C:\Made\Up", name, None, None)
}

fn day(y: i64, m: i64, d: i64) -> i64 {
    civil_days(y, m, d) * DAY_MS - i64::from(TZ) * 60_000
}

#[test]
fn words_and_or_not() {
    let r = plain("Turnout 2024.csv");
    assert!(yes("turnout 2024", &r));
    assert!(yes("turnout AND 2024", &r));
    assert!(!yes("turnout AND ballots", &r));
    assert!(yes("ballots OR turnout", &r));
    assert!(yes("ballots | turnout", &r));
    assert!(yes("ballots|turnout", &r));
    assert!(!yes("ballots OR roster", &r));
    assert!(yes("NOT ballots", &r));
    assert!(!yes("NOT turnout", &r));
    assert!(yes("turnout -ballots", &r));
    assert!(!yes("turnout -2024", &r));
    // NOT binds tighter than AND, AND tighter than OR.
    assert!(yes("roster OR turnout 2024", &r));
    assert!(!yes("(roster OR turnout) ballots", &r));
    assert!(yes("(roster OR turnout) 2024", &r));
    assert!(yes("NOT roster NOT ballots", &r));
    assert!(yes("NOT NOT turnout", &r));
}

#[test]
fn only_capitals_are_operators() {
    let r = plain("a or b.csv");
    assert!(yes("or", &r));
    assert!(!yes("and", &r));
    assert!(yes("or", &r));
    assert!(!yes("not", &r));
    assert!(q("x or y").hint().is_none());
    // lower case "or" is a word that must be found, like any other
    assert!(!yes("x or y", &r));
    assert!(yes("a or b", &r));
    assert!(!yes("a not b", &r));
}

#[test]
fn a_dash_negates_only_at_the_start_of_a_word() {
    let r = file(r"C:\Made", "a-b 2024-05.csv", None, None);
    assert!(yes("2024-05", &r));
    assert!(yes("a-b", &r));
    assert!(!yes("-a-b", &r));
    assert!(yes("-zzz", &r));
    assert!(yes("-", &r));
    assert!(yes("a - b", &r));
    assert!(!yes("-\"a-b\"", &r));
    assert!(!yes("-name:2024", &r));
}

#[test]
fn a_dash_or_not_before_a_bracket_negates_the_group() {
    let neither = plain("keep.csv");
    let has_a = plain("zq.csv");
    let hyphen = file(r"C:\Made", "x-y.csv", None, None);
    for s in ["-(zq OR wv)", "NOT (zq OR wv)", "NOT(zq OR wv)"] {
        assert!(yes(s, &neither), "{s}");
        assert!(!yes(s, &has_a), "{s}");
        assert!(yes(s, &hyphen), "{s}");
    }
    assert!(yes("x-y", &hyphen));
    assert!(!yes("-(x-y)", &hyphen));
    assert!(yes("keep -(zzz OR qqq)", &neither));
    // a lone dash is still a plain word
    assert!(yes("- x", &hyphen));
    assert!(!yes("- zq", &has_a));
    assert!(q("-(zq OR wv)").hint().is_none());
}

#[test]
fn only_not_terms_mean_everything_except() {
    let a = plain("keep.csv");
    let b = plain("drop.csv");
    assert!(yes("NOT drop", &a));
    assert!(!yes("NOT drop", &b));
    assert!(yes("-drop -zzz", &a));
    assert!(!yes("-drop -zzz", &b));
}

#[test]
fn phrases_are_literal() {
    let r = plain("my file 1.csv");
    assert!(yes("\"my file\"", &r));
    assert!(!yes("\"file my\"", &r));
    assert!(yes("\"my file\" 1", &r));
    assert!(!yes("\"my*file\"", &r));
    assert!(yes("name:\"my file\"", &r));
    assert!(yes("\"OR\" OR zzz", &plain("x OR y.csv")));
    assert!(q("\"OR\"").hint().is_none());
}

#[test]
fn wildcards() {
    let r = plain("Turnout 2024.csv");
    assert!(yes("turn*out", &r));
    assert!(yes("20?4", &r));
    assert!(!yes("20?5", &r));
    assert!(yes("t*t*2*4", &r));
    assert!(!yes("t*t*4*2", &r));
    assert!(yes("*", &r));
    assert!(yes("***", &r));
    assert!(yes("?", &r));
    assert!(!yes("zz*", &r));
    assert!(yes("name:*2024*", &r));
    assert!(yes("name:t?rnout", &r));
    assert!(!yes("name:t??rnout", &r));
    // a question mark is one letter, accents included
    assert!(yes("etud?", &plain("Etude.csv")));
    assert!(yes("etud?", &plain("\u{c9}tude.csv")));
    assert!(yes("etude", &plain("\u{c9}tude.csv")));
}

#[test]
fn accents_and_case_never_matter() {
    let r = plain("\u{c9}TUDE caf\u{e9}.csv");
    assert!(yes("etude", &r));
    assert!(yes("ETUDE", &r));
    assert!(yes("Cafe", &r));
    assert!(yes("caf\u{e9}", &r));
    assert!(yes("\u{c9}tude", &r));
    assert!(yes("name:CAFE", &r));
}

#[test]
fn name_folder_and_ext() {
    let r = file(r"C:\Made\Up\Elections", "roster.TSV", None, None);
    assert!(yes("name:roster", &r));
    assert!(!yes("name:elections", &r));
    assert!(yes("folder:elections", &r));
    assert!(!yes("folder:roster", &r));
    assert!(yes("folder:made*up", &r));
    assert!(yes("elections", &r));
    assert!(yes("ext:tsv", &r));
    assert!(yes("ext:.tsv", &r));
    assert!(yes("ext:csv,tsv", &r));
    assert!(yes("ext:t*", &r));
    assert!(!yes("ext:ts", &r));
    assert!(!yes("ext:csv", &r));
    assert!(yes("NAME:roster", &r));
    // empty values match everything
    assert!(yes("name:", &r));
    assert!(yes("ext:", &r));
    assert!(yes("folder:*", &r));
    assert!(q("name:").hint().is_none());
}

#[test]
fn dates_cover_whole_days_in_local_time() {
    let s = day(2026, 12, 1);
    let mid = file("C:\\M", "a.csv", Some(s + 12 * 3_600_000), None);
    let first = file("C:\\M", "a.csv", Some(s), None);
    let last = file("C:\\M", "a.csv", Some(s + DAY_MS - 1), None);
    let next = file("C:\\M", "a.csv", Some(s + DAY_MS), None);
    let before = file("C:\\M", "a.csv", Some(s - 1), None);
    for r in [&mid, &first, &last] {
        assert!(yes("opened:2026-12-01", r));
        assert!(yes("saved:=2026-12-01", r));
        assert!(yes("opened:12/1/2026", r));
        assert!(yes("opened:>=2026-12-01", r));
        assert!(yes("opened:<=2026-12-01", r));
        assert!(!yes("opened:>2026-12-01", r));
        assert!(!yes("opened:<2026-12-01", r));
    }
    assert!(!yes("opened:2026-12-01", &next));
    assert!(yes("opened:>2026-12-01", &next));
    assert!(!yes("opened:<=2026-12-01", &next));
    assert!(!yes("opened:2026-12-01", &before));
    assert!(yes("opened:<2026-12-01", &before));
    assert!(yes("opened:2026-12-1", &mid));
    assert!(yes("opened:2026-12-01", &mid) && yes("saved:2026-12-01", &mid));
}

#[test]
fn ranges_and_relative_dates() {
    let r = file("C:\\M", "a.csv", Some(day(2026, 12, 5)), None);
    assert!(yes("opened:>=2026-12-01 opened:<=2026-12-10", &r));
    assert!(!yes("opened:>=2026-12-06 opened:<=2026-12-10", &r));
    let recent = file("C:\\M", "a.csv", Some(NOW - 3 * DAY_MS), None);
    let old = file("C:\\M", "a.csv", Some(NOW - 40 * DAY_MS), None);
    assert!(yes("opened:7d", &recent));
    assert!(!yes("opened:7d", &old));
    assert!(yes("opened:<7d", &old));
    assert!(!yes("opened:<7d", &recent));
    assert!(yes("opened:2w", &recent));
    assert!(yes("opened:3m", &recent));
    assert!(!yes("opened:1m", &old));
    assert!(yes("opened:>1m", &recent));
    assert!(yes("opened:<=1M", &old));
    // an entry with no time never matches a date term
    let none = file("C:\\M", "a.csv", None, None);
    for t in [
        "opened:7d",
        "opened:<7d",
        "opened:2026-12-01",
        "saved:>2000-01-01",
    ] {
        assert!(!yes(t, &none), "{t}");
    }
}

#[test]
fn bad_dates_give_a_hint() {
    for t in [
        "opened:2026-13-01",
        "opened:2026-02-30",
        "opened:yesterday",
        "opened:>",
        "opened:26-12-01",
        "opened:1/2/26",
        "opened:xd",
        "saved:2026/12/01",
    ] {
        let x = q(t);
        assert!(x.hint().is_some(), "{t}");
    }
    assert!(q("opened:2024-02-29").hint().is_none());
    assert!(q("opened:2023-02-29").hint().is_some());
    assert!(q("opened:").hint().is_none());
}

#[test]
fn sizes() {
    let kb = |n: u64| file("C:\\M", "a.csv", None, Some(n * 1024));
    assert!(yes("size:>10kb", &kb(11)));
    assert!(!yes("size:>10kb", &kb(10)));
    assert!(yes("size:>=10KB", &kb(10)));
    assert!(yes("size:<10kb", &kb(9)));
    assert!(yes("size:<=10kb", &kb(10)));
    assert!(yes("size:10kb", &kb(10)));
    assert!(yes("size:10240", &kb(10)));
    assert!(yes("size:10240b", &kb(10)));
    assert!(yes("size:>1mb", &kb(1025)));
    assert!(!yes("size:>1mb", &kb(1024)));
    assert!(yes("size:>1gb", &kb(1024 * 1024 + 1)));
    assert!(yes("size:>0.5mb", &kb(600)));
    assert!(yes("size:>1mb size:<2mb", &kb(1500)));
    assert!(yes("size:", &kb(1)));
    for t in ["size:>x", "size:5tb", "size:1..2", "size:>"] {
        assert!(q(t).hint().is_some(), "{t}");
    }
    // a row with no size never matches
    assert!(!yes("size:>0", &plain("a.csv")));
}

#[test]
fn size_is_a_hint_where_rows_have_none() {
    let x = Query::parse(
        "size:>1mb",
        &Options {
            size_ok: false,
            ..opts()
        },
    );
    assert_eq!(
        x.hint(),
        Some("size: works in Recovery files, searching as plain words")
    );
}

#[test]
fn bad_queries_fall_back_to_plain_words_with_a_hint() {
    let cases = [
        ("\"unclosed", "Unclosed quote"),
        ("(a OR b", "Missing )"),
        ("a OR b)", "Unexpected )"),
        ("a OR", "Missing a term at the end"),
        ("a AND", "Missing a term at the end"),
        ("a NOT", "Missing a term at the end"),
        ("OR a", "Missing a term before OR/AND"),
        ("a OR OR b", "Missing a term before OR/AND"),
        ("( )", "Missing a term before )"),
        ("colour:red", "Unknown field \"colour:\""),
    ];
    for (t, want) in cases {
        let x = q(t);
        assert_eq!(
            x.hint(),
            Some(format!("{want}, searching as plain words").as_str()),
            "{t}"
        );
    }
    // the fallback is the whole text split on spaces, every symbol literal
    let r = plain("a*b (c.csv");
    assert!(yes("a*b (c", &r));
    assert!(yes("\"a*b (c", &plain("x \"a*b (c")));
    assert!(!yes("a*b (zz", &r));
    let r2 = plain("aXb.csv");
    assert!(!yes("a*b OR", &r2));
    // drive letters and times are not fields
    assert!(q("c:\\made").hint().is_none());
    assert!(q("12:30").hint().is_none());
}

#[test]
fn a_hint_never_repeats_more_than_forty_characters() {
    let long = "x".repeat(300);
    for t in [
        format!("{long}:a"),
        format!("opened:{long}"),
        format!("size:{long}"),
    ] {
        let h = q(&t).hint().unwrap().to_string();
        assert!(h.len() < 120, "{h}");
        assert!(!h.contains(&"x".repeat(41)));
    }
}

#[test]
fn limits() {
    // five levels of brackets are fine, six are not
    assert!(q("((((( a )))))").hint().is_none());
    let h = q("(((((( a ))))))").hint().unwrap().to_string();
    assert!(h.contains("brackets"));
    // the fallback searches the brackets as plain words
    assert!(yes("(((((( a ))))))", &plain("(((((( a )))))).csv")));
    let twenty: Vec<String> = (0..20).map(|i| format!("w{i}")).collect();
    assert!(q(&twenty.join(" OR ")).hint().is_none());
    let more: Vec<String> = (0..21).map(|i| format!("w{i}")).collect();
    assert!(q(&more.join(" OR "))
        .hint()
        .unwrap()
        .starts_with("Too many terms"));
    // long text is cut at 500 characters
    let x = q(&"a ".repeat(400));
    assert!(x.hint().unwrap().starts_with("Too many terms"));
}

#[test]
fn pathological_wildcards_finish() {
    let name = "a".repeat(259) + "b";
    let r = plain(&name);
    let stars: String = "*a".repeat(248);
    assert!(stars.chars().count() <= 500);
    assert!(!yes(&format!("{stars}*z"), &r));
    assert!(yes(&format!("{stars}*b"), &r));
    let ors: Vec<String> = (0..20)
        .map(|i| format!("{}*{}z", "*a".repeat(9), if i % 2 == 0 { "" } else { "?" }))
        .collect();
    assert!(!yes(&ors.join(" OR "), &r));
    let qs: String = "a?".repeat(100) + "z";
    assert!(!yes(&format!("*{qs}*"), &r));
    let nasty = "*a?".repeat(160) + "z";
    assert!(!yes(&nasty, &r));
}

#[test]
fn private_style_rows_only_offer_their_label() {
    let r = R {
        path: fold("Private file"),
        name: fold("Private file"),
        folder: String::new(),
        ext: String::new(),
        when: Some(NOW),
        size: Some(5),
    };
    assert!(yes("private", &r));
    assert!(yes("size:5 opened:7d", &r));
    assert!(!yes("folder:made", &r));
    assert!(!yes("ext:csv", &r));
    assert!(!yes("roster", &r));
}

#[test]
fn empty_and_blank_match_everything() {
    assert!(q("").is_empty());
    assert!(q("   ").is_empty());
    assert!(yes("", &plain("a.csv")));
    assert!(!q("a").is_empty());
}

#[test]
fn random_strings_never_panic() {
    let alphabet: Vec<char> = "*?\"()|-:<>=. aAbORNTD0123456789/\\\u{e9}"
        .chars()
        .collect();
    let words = [
        "OR", "AND", "NOT", "name:", "ext:", "opened:", "size:", "folder:", "-",
    ];
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let r = file(
        r"C:\Made\Up\Elections",
        "Turnout 2024-05 (1).csv",
        Some(NOW - DAY_MS),
        Some(5_000),
    );
    for _ in 0..2000 {
        let len = (next() % 80) as usize;
        let mut s = String::new();
        for _ in 0..len {
            let n = next();
            if n % 7 == 0 {
                s.push_str(words[(n >> 8) as usize % words.len()]);
            } else {
                s.push(alphabet[(n >> 8) as usize % alphabet.len()]);
            }
        }
        let x = q(&s);
        let _ = x.matches(&Row {
            path: &r.path,
            name: &r.name,
            folder: &r.folder,
            ext: &r.ext,
            when: r.when,
            size: r.size,
        });
        if let Some(h) = x.hint() {
            assert!(!h.contains('\n'));
        }
    }
}

/// A summer date searched from a winter "now" uses the summer offset of this
/// machine's zone, for both day edges.
#[cfg(windows)]
#[test]
fn dates_use_the_offset_of_their_own_day() {
    let winter = civil_days(2026, 12, 11) * DAY_MS + 15 * 3_600_000;
    let tz_min = win_tz::offset_at(winter).unwrap();
    let o = Options {
        now_ms: winter,
        tz_min,
        size_ok: true,
    };
    let edge = |d: i64| {
        let wall = civil_days(2026, 7, d) * DAY_MS;
        let noon = wall + 12 * 3_600_000;
        // Offset in force around that midnight (zones change at night or not at all).
        let off = win_tz::offset_at(noon - 12 * 3_600_000 - 3_600_000).unwrap();
        wall - i64::from(off) * 60_000
    };
    let q = Query::parse("opened:2026-07-04", &o);
    let row = |when| Row {
        when: Some(when),
        ..Default::default()
    };
    assert!(q.matches(&row(edge(4))));
    assert!(q.matches(&row(edge(5) - 1)));
    assert!(!q.matches(&row(edge(4) - 1)));
    assert!(!q.matches(&row(edge(5))));
}
