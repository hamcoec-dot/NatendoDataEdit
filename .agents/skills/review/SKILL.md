---
name: review
description: Independent review of a Natendo Data Edit plan or code change. Use before writing code from a plan and before merging a branch.
---
# Review

Review in a fresh agent or conversation that did not write the work. If you cannot start one, ask the owner to. The reviewer only reviews; it edits nothing.

1. Plan: check it against `AGENTS.md`, look for data loss, privacy leaks, slow paths on 1M+ rows, and hidden or filtered rows being missed.
2. Code: read `git diff main...<branch>` and the callers of what changed. Run the tests yourself; a "done" claim without test output is rejected.
3. Every code review includes a side-by-side 1,000,000-row speed check against main (made-up data; `scripts/perf-gate.ps1`, plus timing the new action).
4. Watch for: broken callers, empty and huge inputs, undo and save round trips, hidden or filtered rows, privacy marks, missing tests.

Report: "VERDICT: approve" or "VERDICT: reject", why in about 3 lines, then "FIX FIRST" on a reject. Say "clear to merge" when it is. Save the report in `plans/reviews/`.
