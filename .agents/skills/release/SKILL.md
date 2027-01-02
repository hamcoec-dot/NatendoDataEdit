---
name: release
description: Ship a Natendo Data Edit batch release - push main, bump the version, publish the GitHub release, install locally. Use only when reviewed work is waiting on local main.
---
# Batch release

Reviewed work merges into LOCAL main (rebase the branch first) and waits. When the batch is complete, do all of this together, without asking:

1. Bump the version in `Cargo.toml`, `package.json`, `ui/package.json`, `src-tauri/tauri.conf.json`, both lock files and the installer file name in `docs/REFERENCE.md`.
2. Move `docs/releases/next.md` notes into `docs/releases/v<version>.md`.
3. Run `pwsh scripts/ci.ps1`; commit.
4. Push main to `origin`.
5. Publish with `.github/workflows/release.yml`: push tag `v<version>` (or run the workflow with that tag). It builds the installer and reads the notes file.
6. Watch CI and the release run; fix failures.
7. Build from local main in `.worktrees\build` (`npm run build`) and install it.

If a tool safety check blocks the push or release, ask the owner to type the approval.
