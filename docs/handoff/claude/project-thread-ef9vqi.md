# Handoff: task 11.6 late orders and claims

## Goal

Task 11.6 of doc 03 (Phase 11), spec `docs/specs/acquisitions/late-orders.md` (approved, PR #1109). Parts: 11.6a1 (this branch: late rule, claims storage, claim command, permission `receive`), 11.6a2 (page `/equipe/aquisicao/pedidos-atrasados`, expected date change, CSV), 11.6b (claim e-mail `ORDER_CLAIM`), 11.6c (switch of `aqorders_claims`, `verify-koha`, oracle proof, after 11.4e and 11.5b).

## Done

- 11.6a1 on this branch: domain `acquisitions::late_order` (Delay, Window, LineWait: `claimable`, `expected_on`, `is_late`, `days_since_closed`, Koha's `filter_by_late` counts as unit tests); app `late_orders` (WaitingLine, LateQuery, `late_list`, LateOrderCommand::Claim(OrderClaim), ClaimRecorded, LateOrderRefusal, LateOrders port); store `late_orders.rs` (read of claimable lines with claims, claim recording, writer dispatch) and migration 200 `order_claims.sql` (`order_line_claims`, grants `receive` to administration holders); Permission::ReceiveOrders (`receive`, Koha `order_receive`) with its Koha switch mapping; tests `crates/elzevir-store/tests/late_orders.rs`, permissions test, schema test.

## Next

1. Delete this file in the last commit of a1 and mark the PR ready.
2. 11.6a2: web page with filters (delay, window, vendor), Koha's columns, totals, the expected-date command (`LateOrderCommand::ChangeDelivery`, basket management rule of orders.md item 4, row_version check, audit `acquisitions.change_delivery_date`), CSV export, drawer entry, Fluent texts.
3. 11.6b: `NoticeTextKind::OrderClaim` (`ORDER_CLAIM`, placeholders vendor/contact/lines), `Vendor::acquisitions_claim_recipients`, send via `VendorMailer::orders`, page button, claims on the line's page.

## Decisions

- `receive` comes with the claim-recording command because `tests/permissions.rs` needs a writer command per permission; 11.5b reuses it.
- Lane rule: 11.6 never edits `order_lines.rs` (app or store).
- The store reads every claimable line in SQL and the pure domain rule picks the late ones.
- A claim refuses whole for an unknown vendor, empty, repeated, unknown or other-vendor line; a line no longer claimable is kept (named), not refused, since the e-mail already went.
- Audit kinds follow the code's convention: `acquisitions.claim_order_lines`, `acquisitions.change_delivery_date` (spec updated).

## Dead ends

- Migration 199 was taken by 11.5a1 (`invoices.sql`) while this was written; renumbered to 200.

## How to check

```sh
cargo test -p elzevir-domain --lib late_order
cargo test -p elzevir-store --test late_orders --test permissions
cargo test -p elzevir-store --lib migration_200
```
