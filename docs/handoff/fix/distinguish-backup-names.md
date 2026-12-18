# Distinguishing long backup names

## Goal

Show the hidden difference between local entries that share an abbreviated label, even at 80 columns.

## Done

Checked main, #902, #1251, the current picker, keyboard and mouse dispatch, and the open PRs. #241 touches the event loop for unrelated launcher navigation. It has no changes to entry layout or selection.

The baseline executable hid NORTE and SUL in both languages. Added two failing tests for the specification in d085429d6. They cover 80, 120 and 240 columns, mouse press and release across multiple rows and keyboard navigation through twenty files.

The failures in 8bc4b2cb9 now pass. Cached labels by list width and listing, expanded duplicates and kept one scene rectangle per item. All 88 panel tests and panel Clippy passed, including Unicode and control handling.

The terminal exercise on 5e347483b selected SUL by clicking the continuation row and by keyboard. Full restore, sign-in and restart passed separately. The captures showed a word split near the edge, so prefer nearby spaces. The Linux CI job on 8930af167 failed to reach GitHub in checkout, before invoking tests.

## Next

Check the final wrap, local OpenSSH and workspace tests.

## Decisions

Preserve the original entry index. Compare the full listing at a common label width and keep noncolliding rows compact.

## Dead ends

Do not replace a path with the label or expand the replacement review at the expense of the confirmation.

## How to check

Run cargo test --locked -p elzevir-panel, exercise the picker via a disposable terminal with similar archives, and run the checks in CLAUDE.md.
