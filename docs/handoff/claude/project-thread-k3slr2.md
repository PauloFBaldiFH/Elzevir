# Handoff: lane R (holds, evolution wave 2), branch `claude/project-thread-k3slr2`

## Goal
W2-20 in three PRs (onshelfholds; opacitemholds; decreaseloanholds and its four choices), then W2-22 (after W2-01) and W2-21 (after W2-04 and W2-06). One PR at a time, opened ready only when complete; this file is deleted in each PR's last commit.

## Done
- PR 1 (onshelfholds) in progress: domain `check_shelf` in `hold.rs`, store `instance_items` with `HoldShelf`, Fluent messages, API reason `on_shelf`, spec `holds.md` item 4.8 and 6, `rules.md` counts, oracle recording `tools/koha-parity/on_shelf_holds.pl` and its replay `crates/elzevir-store/tests/holds_on_shelf.rs`.

## Next
1. Fix existing tests that hold Items on the shelf without an `onshelfholds` rule (add the rule "1", as the oracle's MAIN rule).
2. Run all checks; open PR 1.

## Decisions
- No rule means 0, as Koha's `get_onshelfholds_policy`; Elzevir installs no rules (like `reservesallowed`).
- The whole of `IsAvailableForItemLevelRequest` is ported (lost, withdrawn, positive not for loan refuse).
- API and OPAC decide as the desk; Koha's REST API ignores the rule, Elzevir's API is the OPAC's (api.md item 16), so no deviation. SIP2 places no holds.

## How to check
`cargo nextest run -p elzevir-store --test holds_on_shelf`; the recording: feed `perl <<'PERLEOF' ... PERLEOF` to `koha-shell library` on the oracle.
