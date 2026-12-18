# Long backup names

## Goal

Keep long names distinguishable in the file picker and review at 80 columns.

## Done

Inspected the current forms, restore workflow, picker and receipt view. No overlapping paths in the open PRs. The current renderer clips the right side in several places and sanitizes only the first 512 characters of picker paths.

Two failing tests reproduce the missing suffix in an actual folder with similar files and the validated source line with a double-width name.

## Next

Implement cell-aware display and verify with disposable files.

## Decisions

Only change display. Keep the selected path, review identity, form limits, click targets and validation logic unchanged.

## Dead ends

Do not wrap the review. It would displace impact and confirmation on short terminals.

## How to check

Run the panel tests, a PTY exercise with long names, and workspace checks in CLAUDE.md.
