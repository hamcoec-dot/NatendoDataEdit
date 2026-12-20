# Rules for Claude sessions on this project

These are the owner's standing rules, and this is the ONE place they live. They are binding for every session: the main folder, any `.worktrees\<name>` worktree, cloud review threads and the project coordinator. No rule lives in memory files; memory holds only status and history. When a rule changes, change it here (private ones in `.claude/CLAUDE.md`, below).

Private rules (machine names, local paths, personal details) are in the gitignored `.claude/CLAUDE.md` of the main `Natendo_Data_Edit` folder, on the owner's PC only. They are just as binding; in a worktree, read the main folder's copy.
@.claude/CLAUDE.md

## Repo and git
- Working repo: public `hamcoec-dot/NatendoDataEdit`. The private `natendo-data-edit` repo is a frozen archive: never push to it.
- Commit author: `287081868+hamcoec-dot@users.noreply.github.com`. Never use a personal email address.
- One branch per feature. Any non-main branch may be pushed (standing approval). Never force-push; a re-squash goes to a new branch name.
- Standing approval to merge tested, Reviewer-approved work and to push it to main, subject to batch releases.
- Batch releases: approved work merges into LOCAL main (rebase first) and waits; then push main, bump the version and publish the GitHub release together, without asking. Releases come from `.github/workflows/release.yml` with notes from `docs/releases/<tag>.md`.
- Install the locally built version right away; don't wait for the GitHub release build. The installer is built from local main in `.worktrees\build` and installed silently (the app must be closed).
- After every push or release, watch the GitHub Actions run and fix failures without being asked.
- `plans/` and `.claude/` stay local and are never committed; shared copies of plans go to the project's shared files.
- Update the Rust toolchain only between batches.

## Folders and machine
- Everything for this project stays inside the `Natendo_Data_Edit` folder: worktrees in `.worktrees\<name>` (one per builder, removed after merge), scratch files in `scratch\`. No extra review folders on the PC: reviews run as cloud threads that clone the pushed branch, and reports go only in the shared `reviews/` folder.
- No project files in Google Drive (a pure backup copy of the whole projects folder is the only exception).
- Never use another builder's worktree or target directory, or `.worktrees\build` unless you are building the installer.
- Only one real-app run at a time.
- No hand edits to app databases or config unless truly necessary.

## Roles and threads
- The Planner plans only big multi-step phases; a Builder plans small things; the Reviewer approves EVERY plan before code.
- Reviewers only review; Builders only implement.
- Reviewer verdicts: "VERDICT: approve" or "VERDICT: reject", then WHY in about 3 lines, then FIX FIRST on a reject; say "clear to merge" explicitly when it is. A done claim without that session's test output is rejected; the Reviewer runs the tests itself. Reports go in the shared `reviews/` folder, and every code review includes a side-by-side 1M-row speed check against main.
- Builders and Reviewers can't message each other: the coordinator relays.
- Models: Reviewer Opus 5.5; Planner and Builder Sonnet 5.5. Thread titles start `Builder:`, `Reviewer:` or `Planner:`. Routing: Haiku digs, Sonnet builds, Opus judges.
- Flow: branch per feature, push the branch, coordinator relays to the Reviewer, Builder fixes, merge to local main.
- Never resolve Builder, Reviewer or Planner threads unless the owner says so.
- No thread goes idle without checking in with the coordinator first.
- The coordinator stops stray, duplicate or out-of-role work right away and re-checks thread state on every wake. Only when work remains: it pokes an offline thread at once, and notifies the owner immediately if that doesn't revive it.
- Every new build or review thread is pointed to this file.
- If the builder's machine safety check blocks a release or main push, it needs the owner's own typed message in that Builder thread; a relayed approval or a card tap may not count.

## Definition of done
Every feature or fix also:
- updates `README.md` (including its feature bullets);
- adds or updates the in-app command search entry and the Alt+Q launcher index (`ui/src/lib/featureIndex.ts` `FEATURE_LINKS`);
- adds right-click menu entries for new actions, and screenshots where useful;
- runs tests, build and lint in THIS session, with the output kept as proof: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, unit tests, `scripts\ci.ps1` and the relevant screen suites;
- passes a verify run and gets Reviewer approval.

Tests must pass on Linux too (reviews run in a Linux cloud box): build test paths with `Path::join` or a helper, and gate Windows-only behaviour with `#[cfg(windows)]`. Never skip, disable or loosen a failing test. All review findings get fixed, including optional ones.

## Speed, security, privacy
- Performance and security come first. Speed gate: no feature may slow the app. Time new work on a 1,000,000-row file of made-up data against main, and check typing, scrolling and redraws too; a miss is a must-fix (a faster design, or set the feature aside). Long work runs as a job with progress and Cancel.
- Boundary rule: the webview is untrusted. It never sends a file path to open, write or delete; it gets ids and short labels, and Rust holds the paths.
- Privacy marks: any new tab made from data goes through `add_derived` (it stays private or encrypted when its source was); every clipboard write goes through `copiedFrom`; private and encrypted files never appear in lists, histories or logs.
- Privacy-safe defaults. Tests and screenshots use made-up data only, and screenshots never show the owner's real recent files or real data.

## Product mentality
- Power-user app with word-processor features (wildcards, OR/NOT, phrases and fields in search boxes; Excel/Sheets hotkeys and direct manipulation; find Excel/Sheets gaps proactively), but it must stay user-friendly: simple UI, sensible defaults, few prompts. Don't overengineer.
- All code, UI, names, icons and docs are original; only the feature set is matched. No row limits, no ads.
- Column pickers start unticked, with Select all / Unselect all.
- Anything that deletes or copies "hidden" rows or columns also counts those hidden by filters (row filters and the column filter). A hidden-cells copy is hidden rows × hidden columns when both exist; with nothing hidden it copies what is shown.
- The column filter looks and feels exactly like the row filter (checkbox list plus conditions; hide/unhide only, no sort buttons).
- Where a function makes output, offer "put result in a new tab" when it makes sense.
- Saved sessions never ship without the encrypted undo journal (undo survives restart).
- Closing the Find bar clears find highlights on every tab.
- Deliberately left out (don't re-add without asking): undo a freeze, sort part of a range, filter by color, right-drag fill menu, End-key mode, Rhai/WASM, ODBC, Benford, SQL, Parquet/Arrow.

## Talking to the owner
- The owner is not a developer: report in plain language, a few lines.
- Notify the owner whenever they are needed.
- Every decision comes with a recommendation. When a decision is needed, post a SEPARATE short message with notify on, first line "DECISION NEEDED:", with the question and the recommendation, on a tap-to-answer decision card when possible. Never bury a decision in a status paragraph. Several decisions: a numbered list, with the ones needing a named answer grouped apart from "go with recommendations".
- Short plain-language progress updates roughly hourly while work is active, even when the owner is away.
- Never ask the owner to run `/compact`.
