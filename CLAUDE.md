# Rules for Claude Code sessions in this repo

These are the owner's standing rules. They are binding for every session (main folder or a `.worktrees\<name>` worktree). Keep them short; when a rule changes, change it here.

## Repo and git
- Working repo: public `hamcoec-dot/NatendoDataEdit`. The private `natendo-data-edit` repo is a frozen archive: never push to it.
- Commit author: `287081868+hamcoec-dot@users.noreply.github.com`. Never use a personal email address.
- One branch per feature. Push work branches freely; never force-push (re-squashes go to a new branch name).
- Main only gets Reviewer-approved work. Batch releases: approved work merges into LOCAL main and waits; then push main, bump the version and publish the release together.
- Install the locally built version right away; don't wait for the GitHub release build.
- After every push or release, watch the GitHub Actions run and fix failures without being asked.
- `plans/` and `.claude/` stay local and are never committed.

## Folders
- Everything for this project stays inside the `Natendo_Data_Edit` folder: worktrees in `.worktrees\<name>` (one per builder, removed after merge), scratch files in `scratch\`.
- No project files in Google Drive (a pure backup copy of the whole projects folder is the only exception).
- Never use another builder's worktree or target directory, and never `.worktrees\build` unless you are the one building the installer.
- Only one real-app run at a time on this PC.

## Definition of done
Every feature or fix also:
- updates `README.md` (including its feature bullets);
- adds or updates the in-app command search entry and the Alt+Q launcher index (`ui/src/lib/featureIndex.ts` `FEATURE_LINKS`);
- adds right-click menu entries for new actions, and screenshots where useful;
- runs tests, build and lint in THIS session, with the output kept as proof: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, unit tests, `scripts\ci.ps1` and the relevant screen suites;
- passes a verify run and gets Reviewer approval.
Tests must pass on Linux too (reviews run in a Linux cloud box): build test paths with `Path::join` or a helper, and gate Windows-only behaviour with `#[cfg(windows)]`. Never skip, disable or loosen a failing test. Every plan is approved by the Reviewer before code is written. All review findings get fixed, including optional ones.

## Speed, security, privacy
- Performance and security come first. Speed gate: no feature may slow the app. Time new work on a 1,000,000-row file of made-up data against main; a miss is a must-fix (faster design, or set the feature aside). Long work runs as a job with progress and Cancel.
- Boundary rule: the webview is untrusted. It never sends a file path to open, write or delete; it gets ids and short labels, and Rust holds the paths.
- Privacy marks: any new tab made from data goes through `add_derived` (it stays private or encrypted when its source was); every clipboard write goes through `copiedFrom`; private and encrypted files never appear in lists, histories or logs.
- Privacy-safe defaults. Tests and screenshots use made-up data only, and screenshots never show the owner's real recent files or real data.

## Product mentality
- Power-user app (wildcards, OR/NOT, phrases and fields in search boxes; Excel/Sheets hotkeys and direct manipulation), but it must stay user-friendly: simple UI, sensible defaults, few prompts. Don't overengineer.
- Column pickers start unticked, with Select all / Unselect all.
- Anything that deletes or copies "hidden" rows or columns also counts those hidden by filters.

## Talking to the owner
- The owner is not a developer: report in plain language, a few lines.
- Never ask the owner to run `/compact`.
