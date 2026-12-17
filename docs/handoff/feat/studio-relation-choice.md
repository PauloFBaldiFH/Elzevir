# Named Work relationship choices

## Goal
Staff can set the kind of a directed Work link by name in all three parent editors. Keep the same pair of operands in SQL, blocks and saved reports.

## Done
d4fc3a08 added the failing keyboard test. Implemented synchronized native choices, including :value, using the typed targets and the same label keys as cataloging. Build, browser checks and workspace gates running.
7e192905 opened draft PR #1156. The specification and test now cover both entry paths. The old editor timed out waiting for the named combobox.
Reviewed the typed WorkLink targets, native WorkRelationKind, translated relation_key and existing keyboard tests on 0c76e3d2.

## Next
Specify the interaction, exercise the keyboard path against the old editor, implement it, check both languages and run the workspace gates.

## Decisions
Use the catalog's existing localized relationship names and exact integer codes. Keep manual entry for :value and unrecognized codes. No new lookup route or schema.

## Dead ends
None.

## How to check
Run e2e/report-studio.mjs against an isolated English test library. Check pt-BR labels, focus, undo, saved definitions and full exports. Run the checks in CLAUDE.md.
