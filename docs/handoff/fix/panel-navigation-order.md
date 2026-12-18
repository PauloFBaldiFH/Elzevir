# Stable panel navigation

## Goal

Keep section targets in the same place as operators move through the live panel. Show the full installation diagnosis in compact terminals.

## Done

Compared the overview, access, backup and general views with Section::ALL and the runtime input handlers. The overview has a private order, backup replaces the tabs, and wide sections move them beside the menu. Inspection draws a single line for the reason. Added the specification. Checked #241 and #1157 for overlap.

Before implementation, both new rendering tests and the live PTY check failed on the original navigation order and clipped inspection text. The shared live section row, backup context and wrapped inspection guidance are implemented. The 79 panel tests passed. Reviewed the updated tab rows and menu geometry. The terminal exercise passed the click, number, focus and context checks.

The live exercise also confirmed restore, export without overwrite, local scheduling, service loss and HTTP checks. The invalid configuration screen labeled a file as a library folder. Reproduced it with a malformed TOML, added inspection labels based on the typed diagnosis and extended the first-use fixture.

## Next

The full run exposed an unrelated assumption in basket_groups_page after #1174. The global scope radio is also checked. Verify only the selected basket IDs. A restore capture read the summary before the dialog finished drawing and hit the underlying return control. Wait for the dialog button and rerun both checks. Remove this file before integration.

## Decisions

Keep the numeric and letter shortcuts, provider text input, confirmation boundaries, demo menu and backup workspace. Keep backup controls on a second row.

## Dead ends

Changing the section enumeration would break existing shortcuts.

## How to check

Run cargo test --locked -p elzevir-panel and tools/panel/capture_dashboard.py with disposable data, then the workspace checks in CLAUDE.md.
