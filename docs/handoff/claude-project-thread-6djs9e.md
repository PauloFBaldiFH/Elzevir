# Handoff: task 10.7 part e3, the routing lists oracle proof

## Goal

Spec `docs/specs/serials/routing-lists.md` item 23: a script in `tools/koha-parity/` records, on the oracle, a routing list changed step by step, the slip and its holds; a test switches the recording and replays the steps. Done when the test passes, the checks pass and the PR is merged.

## Done

- `tools/koha-parity/serials_routing.pl` recorded on the oracle on 2026-12-17 as `crates/elzevir/tests/data/koha-routing-lists-oracle.sql`. The copy was checked afterwards (counts and next ids as before; `/tmp/rt` deleted on the VM).

## Next

1. Test `crates/elzevir/tests/koha_routing_lists_proof.rs`: `switch-from-koha` on the recording (plus `PreserveSerialNotes`), then each `-- step` through `RoutingLists::change_routing_list`, comparing `-- list`, `-- note`, `-- slip-branch`, `-- slip` and `-- hold` lines.
2. Spec status for item 23, full checks, delete this file, mark the PR ready.

## Decisions

- The Item of the later issue is made first, at another branch, so only the issues' order names the slip branch.
- `AllowHoldDateInFuture` is answered off in the script's process, as Elzevir keeps it.

## Dead ends

None yet.

## How to check

`cargo nextest run -p elzevir --test koha_routing_lists_proof`, then the checks in CLAUDE.md.
