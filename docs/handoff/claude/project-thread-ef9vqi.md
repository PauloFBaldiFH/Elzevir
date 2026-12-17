# Handoff: task 11.6 late orders and claims, parts a2c and b

## Goal

The CSV export of ticked late lines (late-orders.md, item 7) and the claim e-mailed to the
vendor and then recorded (items 10 to 14). Done when both are on `main` with tests.

## Done

- a1 (#1124) and a2 (#1129) merged.
- a2c (commit "export ticked late orders as CSV"): tick boxes (`form="late-orders-export"`),
  `?todas=1` ticks a chosen vendor's lines, `POST /equipe/aquisicao/pedidos-atrasados/csv`.
- b (commit "claim late order lines from their vendor by e-mail"): `NoticeTextKind::OrderClaim`
  (`ORDER_CLAIM`), migration 203 `order_claim_notice.sql` (rebuilds `notice_texts`),
  `Vendor::acquisitions_claim_recipients`, app `prepare_claim`, `LateOrders::claim_text`,
  `POST .../reclamar` sending through `OrderMail` (orders sender), then the claim command.

## Next

1. b2: the line's page shows its claims with their days (item 14), in `order_line_pages.rs`
   with a minimal change (lane A's file).
2. 11.6c: switch of `aqorders_claims`, `verify-koha`, oracle proof, after 11.4e and 11.5b.

## Decisions

- The claim reuses `OrderMail` and `OrderMessage`: Koha sends orders and acquisitions claims
  from the same sender (`AcquisitionsDefaultEmailAddress`).
- The claim's vendor is the vendor of the first ticked line, as Koha's `SendAlerts`.
- A refused claim re-renders the page with the ticks kept (422); a sent claim renders the
  page with the counts (200), as the serial claims page does.

## Dead ends

- None.

## How to check

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0
cargo test -p elzevir --test late_orders_page --test order_claims_page
cargo test -p elzevir-app --lib late_orders
cargo clippy --workspace --all-targets -- -D warnings
```
