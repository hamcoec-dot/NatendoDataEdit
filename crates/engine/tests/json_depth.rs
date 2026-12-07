//! A specially made rules (checks) or recipe file must be refused with an error, never close the app.
//! The payload is the one from RUSTSEC-2026-0650: layers of "$serde_json::private::RawValue" that slipped past
//! serde_json's nesting limit and overflowed the stack (serde_json before 1.0.157). Each read runs on a thread
//! with the default 2 MB stack, and again on 1 MB (a Windows main thread), so a stack overflow, which aborts the
//! whole test run, shows up in CI. The plain `Value` read is the one serde_json before 1.0.157 crashes on, so it
//! fails if an affected version ever comes back.

use natendo_engine::checkfile::ChecksFile;
use natendo_engine::recipe::Recipe;

fn payload(layers: usize) -> String {
    let mut nested = "1".to_string();
    for _ in 0..layers {
        let text = format!("{}{nested}{}", "[".repeat(120), "]".repeat(120))
            .replace('\\', "\\u005c")
            .replace('"', "\\u0022");
        nested = format!(r#"{{"$serde_json::private::RawValue":"{text}"}}"#);
    }
    nested
}

/// Runs `read` on a thread with a default (2 MB) stack, then on a 1 MB one.
fn on_small_stacks(read: impl Fn() -> bool + Send + Sync + Clone + 'static) {
    let again = read.clone();
    assert!(std::thread::spawn(read).join().expect("the read panicked"));
    let one_mb = std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(again)
        .unwrap();
    assert!(one_mb.join().expect("the read panicked"));
}

#[test]
fn deep_json_value_is_refused() {
    let p = payload(400);
    on_small_stacks(move || serde_json::from_str::<serde_json::Value>(&p).is_err());
}

#[test]
fn deep_rules_file_is_refused() {
    let p = payload(400);
    let file = format!(r#"{{"version":1,"rules":[{p}]}}"#);
    let file2 = format!(r#"{{"version":1,"rules":[],"table_checks":[{p}]}}"#);
    on_small_stacks(move || ChecksFile::from_bytes(file.as_bytes()).is_err());
    on_small_stacks(move || ChecksFile::from_bytes(file2.as_bytes()).is_err());
}

#[test]
fn deep_recipe_is_refused() {
    let p = payload(400);
    let file = format!(r#"{{"version":1,"steps":[{p}]}}"#);
    let file2 = format!(r#"{{"version":1,"steps":[],"questions":[{p}]}}"#);
    on_small_stacks(move || Recipe::from_json(file.as_bytes()).is_err());
    on_small_stacks(move || Recipe::from_json(file2.as_bytes()).is_err());
}
