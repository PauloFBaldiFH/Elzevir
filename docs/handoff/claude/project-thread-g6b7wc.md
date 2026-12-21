# Handoff: evolution wave 2, lane C (W2-09, W2-26, W2-25, W2-31)

## Goal

Lane C of evolution wave 2, one PR at a time. W2-09 PR 1 (#1437) is on main.
Current PR: **W2-09 PR 2**, the mark "patron data" per route in the screen registry and the
boundary probe over every staff route. Done when `patron_boundary.rs` passes and the spec
(lgpd.md items 19, 28 to 30) says so.

## Done

- Registry field `patron_data`, generated `PATRON_DATA_ROUTES`, `screens::shows_patron_data`,
  `keep_private` forces `no-store` on marked routes.
- Leak fixed: purchase suggestions named the patron to staff without patrons/circulation.
- Probe `crates/elzevir/tests/patron_boundary.rs`; shared helpers in
  `crates/elzevir/tests/running_server/mod.rs`.

## Next

1. Full suite, `cargo xtask ci`, deny; delete this file; open the PR ready.
2. W2-09 PR 3: report projections per domain.

## Decisions

- "May see patrons" is `patrons::sees_patrons` (patrons OR circulation), as the routing lists
  already used; the boundary account lacks both.
- Searches in the probe use the first name, because a page echoes what was typed.

## Dead ends

## How to check

`cargo nextest run -p elzevir --test patron_boundary --test private_pages`
