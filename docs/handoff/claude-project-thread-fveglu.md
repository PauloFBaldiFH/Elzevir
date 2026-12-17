# Handoff: task 11.5 part a3 (invoice adjustments, reasons, invoices in fund totals)

## Goal

docs/specs/acquisitions/receiving.md items 6 to 8: adjustments on invoices, the
library's reasons for them (page /equipe/aquisicao/motivos-de-ajuste), and invoices'
shipping costs and adjustments in every fund total (budget page, line warnings, fund
report). Done when the checks in CLAUDE.md pass and the PR is ready.

## Done

- Adjustments and reasons: domain `acquisitions::adjustment`, app
  `invoice_adjustments.rs`, store migration 200 `invoice_adjustments.sql`, store
  `invoice_adjustments.rs`, web `invoice_adjustments.rs`, templates, Fluent keys.
- Fund totals: domain `totals::invoice_totals`, store `invoice_costs.rs`,
  `order_line_funds::own_totals` adds invoice charges, port `Invoices::budget_invoices`,
  budget page lists shipping costs and adjustments linked to the invoice.

## Next

1. When PR #1124 (lane 11.6, migration 200 `order_claims.sql`) merges, merge main and
   move this migration to 201 (schema list order, rewind headers and DROPs, digest list,
   schema test name, .sql header).
2. Run clippy, the whole suite and `cargo xtask ci`; delete this file; mark ready.

## Decisions

- The fund report (`fund_orders_v1`) now counts invoice charges, as reports.md planned
  ("revisit when invoices arrive in task 11.5"); reports.md updated.
- "N lines" under each fund became "N entries", since invoice charges are listed too.

## How to check

`cargo nextest run -p elzevir-store --test invoice_adjustments`,
`cargo nextest run -p elzevir --test invoices_page --test order_lines_page`.
