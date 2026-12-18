# Stable panel navigation

## Goal

Keep section targets in the same place as operators move through the live panel. Show the full installation diagnosis in compact terminals.

## Done

Compared the overview, access, backup and general views with Section::ALL and the runtime input handlers. The overview has a private order, backup replaces the tabs, and wide sections move them beside the menu. Inspection draws a single line for the reason. Added the specification. Checked #241 and #1157 for overlap.

## Next

Before implementation, both new rendering tests and the live PTY check failed on the original navigation order and clipped inspection text. Share the live section row, wrap the diagnostic text and check both languages and actual terminal input.

## Decisions

Keep the numeric and letter shortcuts, provider text input, confirmation boundaries, demo menu and backup workspace. Keep backup controls on a second row.

## Dead ends

Changing the section enumeration would break existing shortcuts.

## How to check

Run cargo test --locked -p elzevir-panel and tools/panel/capture_dashboard.py with disposable data, then the workspace checks in CLAUDE.md.
