# Handoff: where the project stands (2026-12-27)

Rules are in `AGENTS.md`. Features, build commands, layout and limits are in `README.md`. This file only covers what neither says. Update it when the state changes.

## Release state
- v0.9.4 is released on GitHub and installed (2026-12-17). `docs/releases/next.md` is empty.
- Local main is ahead of `origin/main` by documentation commits only (agent rules and this file). They go out with the next release.

## Open work
Nothing is in progress. Known items, none started:

1. **Private copies stay in Windows clipboard history.** Copies from private or encrypted tabs can be kept by Win+V and cloud clipboard. Fix design: `plans/handoff-reference/followup-clipboard-history-private.md`.
2. **Not yet tried on the real app:** pasting into real Excel, a full desktop walk-through, scrolling a 1,000,000-row file, installer screens, single-window open, print, PDF, the agent link, the features of milestones 9 to 15, and the date radar in high-contrast mode.
3. The installer is not code-signed (needs a certificate).

The one entry in `plans/follow-ups.md` (ODS leading zeros) has shipped.

Tell the owner, if not already done: in 0.6.0 and earlier, "Take changes from a newer file" compared only the shown rows. 0.7.0 fixed it, so results made with a filter on in an older version may be incomplete.

## Old notes
- `plans/` (local, not in git) holds the build plans for work already shipped. They are history, not instructions; where they disagree with the code, `README.md` or `AGENTS.md`, they are wrong. Ignore any model names, thread roles or approval steps in them.
- `plans/handoff-reference/` has copies of the reports behind the open items. The bugs in the 0.8.0 bug hunt were fixed (one was not a bug), and the size-limit audit was acted on.
- `.claude/`, `CLAUDE.md` and `.claude/context-checkpoint*.md` are left over from Claude Code. Nothing in them needs reading.
- `.worktrees/`, `scratch/` and most old local and remote branches are leftovers from merged work (squash merges make some look unmerged). Check before deleting, and ask the owner first.
