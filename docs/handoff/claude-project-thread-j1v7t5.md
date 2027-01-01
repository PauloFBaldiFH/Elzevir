# Handoff: code audit, batch 6

## Goal

Two approved fixes of the code audit, plus one left from batch 2, one commit each, in one pull request
that opens only after Paulo's approval:

1. **C2:** a loan or hold that cannot be read does not stop the run of fines, automatic renewals,
   notices and long overdue Items. The task screen says how many were left.
2. **B30:** a task that began and never ended is late too.
3. **Forms of one field that is a whole list** warn when somebody else changed the list.

## Done

All three, with specs and tests (`git log origin/main..`): relationships, unread records, never-done
tasks, and the browser check of one-field forms. Merged with main after PR 2312.

## Next

Clippy, `xtask ci` and the whole suite on the merged tree; the explanation for Paulo; his approval;
delete this file; the pull request.

## Decisions

- Only what cannot be read is left behind (`FailureCause::UnreadableValue`). A full disk or a busy
  database still stops the run.
- More than 100 unreadable records stop the run, as in the search index.
- The log has the number of the loan or hold, never of a patron.
- No migration: `task_runs.left_out` keeps the count.

## Dead ends

The staff catalog listing (`/equipe/acervo`) answers 503 when it shows a title whose loan cannot be
read. It is older than this batch and outside what was approved: told to Paulo, not fixed here.

## How to check

The commands of CLAUDE.md, "Before opening a PR", and `e2e/lost-updates.mjs`.
