# Handoff: W1-16, holds waiting for pickup as a work list

## Goal

Card `W1-16` of evolution wave 1 (lane D). The home count of waiting holds links to a list at `/equipe/circulacao/aguardando` (spec: `docs/specs/circulation/holds.md`, items 26 to 31). Done when: three groups (due today, waiting, past) whose sum equals the home count, branch filter, 50 rows a page, holds permission through `refusal::lacks`, the opening logged as `patrons.view_waiting_holds` and shown in each patron's History, the row links to the patron record where cancelling with a reason lives. Exit class N2. Also: `koha_switch.rs` adopts `refusal::lacks`.

## Done

- Spec items 26 to 31 (holds.md) and item 9 (holds-to-pull.md).

## Next

1. App types and pure grouping; `LoanDesk::waiting_holds`; store query.
2. Audited `PatronCommand::ViewWaitingHolds`, audit entities.
3. Web route, template, Fluent, home chip link, drawer entry.
4. Tests; checks; delete this file; draft PR.

## Decisions

- No migration (lane rule). The list reads `holds WHERE found = 'W'`, the same predicate as the home count.

## Dead ends

None yet.

## How to check

`CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0 cargo nextest run --workspace`, then the checks in CLAUDE.md.
