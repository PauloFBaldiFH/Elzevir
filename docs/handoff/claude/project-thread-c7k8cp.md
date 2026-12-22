# Handoff: one frame for the operations panel

## Goal

Every section of the operations panel uses one frame (header, tabs, cards, command bar, message line), one
name per section, plain language, the library's time zone and an `Esc` that always goes back. Specification:
`docs/specs/operations/panel-screens.md`.

## Done

See the commits on this branch.

## Next

1. `ui/page.rs` (shared frame) and `sections.rs` (cards and commands of each section).
2. Times through `Messages::time`, zone supplied by the binary (`Institution::time_zone`).
3. Remove the messages nobody reads and correct the older specifications.
4. Walk the real panel in a terminal at 80x18, 80x24, 100x30, 120x40 and 160x50; run every check; open the PR
   ready for review; delete this file in the last commit.

## Decisions

- `Esc` goes up one level: page inside Backup, then the section, then Home.
- The library's own time zone (`[library] time_zone`) wins over the computer's.
- The demonstration keeps its text and uses the same frame.
- Paulo chose on 2026-12-21 the order for publishing on the internet: direct publishing with built-in HTTPS,
  then a tunnel in the library's own account. That is a later delivery.

## How to check

`cargo test -p elzevir-panel`, the scripts in `tools/panel/`, and the list in CLAUDE.md, "Before opening a PR".
