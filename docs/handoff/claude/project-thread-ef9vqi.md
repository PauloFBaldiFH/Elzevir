# Handoff: task 11.6 late orders and claims, part a2

## Goal

Late orders page (docs/specs/acquisitions/late-orders.md, items 5 to 8): the list with
its filters, the expected date's change, and the CSV export. Done when the page, the date
change and the export are on `main` with tests.

## Done

- a1 merged (PR #1124): late rule, `order_line_claims` (migration 200), claim command,
  permission `receive`.
- a2a (commit "change a late line's expected date"): `LateOrderCommand::ChangeDelivery`,
  refusals `Stale`, `NotWaiting`, `NotYours`; permission `orders` (or `all_orders`) and
  the basket check in the store; audit kind `acquisitions.change_delivery_date`.
- a2b (commit "the late orders page"): `WaitingLine.details` (Koha's columns), web module
  `late_orders.rs` with `GET /equipe/aquisicao/pedidos-atrasados` and
  `POST .../data-prevista`, template `staff_late_orders.html`, tools link, Fluent
  `late-orders-*`, test `crates/elzevir/tests/late_orders_page.rs`.

## Next

1. a2c: tick boxes (tick all for a chosen vendor) and "Export as CSV" (item 7).
2. 11.6b: ORDER_CLAIM e-mail (items 10 to 12, 14).
3. 11.6c: switch and oracle proof, after 11.4e and 11.5b.

## Decisions

- The expected date's change lives in the late orders modules, not in `order_lines.rs`
  (lane rule of the phase 11 plan).
- The date field starts with the expected date shown (own or computed); saving pins it.
- Basket groups are not on `main` yet, so the page has no basket group column.

## Dead ends

- None.

## How to check

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
cargo test -p elzevir-store --test late_orders
cargo test -p elzevir --test late_orders_page
cargo clippy --workspace --all-targets -- -D warnings
```
