# Distinguishing long backup names

## Goal

Show the hidden difference between local entries that share an abbreviated label, even at 80 columns.

## Done

Checked main, #902, #1251, the current picker, keyboard and mouse dispatch, and the open PRs. #241 touches the event loop for unrelated launcher navigation. It has no changes to entry layout or selection.

## Next

Reproduce collisions with real files. Test scrolling, resizing and click targets. Implement the picker change and run local terminal and workspace checks.

## Decisions

Preserve the original entry index. Compare the full listing at a common label width and keep noncolliding rows compact.

## Dead ends

Do not replace a path with the label or expand the replacement review at the expense of the confirmation.

## How to check

Run cargo test --locked -p elzevir-panel, exercise the picker via a disposable terminal with similar archives, and run the checks in CLAUDE.md.
