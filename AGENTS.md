# Natendo Data Edit: rules for AI agents

A Windows desktop editor for table files (CSV, TSV, any delimiter): Tauri 2, a Rust engine and a Svelte screen. `docs/REFERENCE.md` describes every feature, the build commands, the folder layout and known limits. `README.md` is a short first-time-user guide governed by the global `team-rules` plugin. `docs/HANDOFF.md` says where the project stands.

These are the owner's standing rules and the one place they live. When a rule changes, change it here. Private rules (this PC, local paths) are in `.agents/rules/private.md`, which is not in git; read it if it is not already in your context. It is just as binding.

## Talking to the owner
- The owner is not a developer: report in plain language, a few lines.
- Tell the owner whenever you need them.
- Every decision comes with a recommendation. Ask it on its own, first line "DECISION NEEDED:", never inside a status paragraph. Several decisions: a numbered list, with the ones needing a named answer apart from "go with recommendations".

## Speed, security, privacy
- Performance and security come first. Speed gate: no feature may slow the app. Time new work on a 1,000,000-row file of made-up data against main, and check typing, scrolling and redraws too. A miss must be fixed (a faster design, or set the feature aside). Long work runs as a job with progress and Cancel.
- The webview is untrusted. It never sends a file path to open, write or delete; it sends ids and short labels, and Rust holds the paths.
- Any new tab made from data goes through `add_derived` (it stays private or encrypted when its source was). Every clipboard write goes through `copiedFrom`. Private and encrypted files never appear in lists, histories or logs.
- Defaults are privacy-safe. Tests and screenshots use made-up data only.

## Product
- A power-user app with word-processor features (wildcards, OR/NOT, phrases and fields in search boxes; Excel and Google Sheets hotkeys and direct manipulation; look for gaps against Excel and Sheets), but easy to use: simple screens, sensible defaults, few prompts. Do not overengineer.
- All code, UI, names, icons and docs are original; only the feature set of the category leader is matched. No row limits, no ads.
- Column pickers start unticked, with Select all / Unselect all.
- Anything that deletes or copies "hidden" rows or columns also counts those hidden by filters. A hidden-cells copy is hidden rows × hidden columns when both exist; with nothing hidden it copies what is shown.
- The column filter looks and behaves like the row filter (checkbox list plus conditions; hide and unhide only, no sort buttons).
- Where a function makes output, offer "put result in a new tab" when it makes sense.
- Saved sessions never ship without the encrypted undo journal (undo survives a restart).
- Closing the Find bar clears find highlights on every tab.
- Left out on purpose (ask before adding): undo a freeze, sort part of a range, filter by color, right-drag fill menu, End-key mode, Rhai/WASM, ODBC, Benford, SQL queries, Parquet/Arrow.

## Git
- Work in the public repo `hamcoec-dot/NatendoDataEdit` (remote `origin`). The `private` remote is a frozen archive: never push to it.
- Commit author: `287081868+hamcoec-dot@users.noreply.github.com`. Never a personal email address.
- One branch per feature. Any branch other than main may be pushed without asking. Never force-push.
- Tested and reviewed work may be merged into local main and pushed without asking, but only as part of a batch release (skill `release`).
- After every push or release, watch the GitHub Actions run and fix failures without being asked.
- `plans/` and `scratch/` stay local and are never committed. Everything for this project stays inside this folder: extra worktrees in `.worktrees\<name>` (remove after merge), scratch files in `scratch\`. No project files in Google Drive (a pure backup copy of the whole projects folder is the only exception).
- No hand edits to the app's databases or config unless truly necessary.
- Update the Rust toolchain only between batches.

## Before code
- Every plan gets an independent review before any code (skill `review`). Big multi-step work gets a written plan in `plans/`.

## Definition of done
- Command search entry and Alt+Q launcher index updated (`FEATURE_LINKS` in `ui/src/lib/featureIndex.ts` and matching bullet in `docs/REFERENCE.md`).
- Right-click menu entries for new actions; screenshots where useful.
- Run in this session, output kept as proof: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, unit tests, `scripts\ci.ps1` and the relevant screen suites (`scripts\ui-*.cjs`; `scripts\real-*.cjs` drive the built app, one run at a time).
- Tests must also pass on Linux: build test paths with `Path::join`, gate Windows-only behavior with `#[cfg(windows)]`.
- Never skip, disable or loosen a failing test.
- A verify run of the changed action, then a review. Fix every finding, including optional ones.
