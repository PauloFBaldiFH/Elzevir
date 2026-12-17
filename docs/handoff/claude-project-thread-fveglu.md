# Handoff: task 11.5 part a2 (invoice pages)

## Goal

Part a2 of [receiving.md](../specs/acquisitions/receiving.md), item 9: the invoice list
`/equipe/aquisicao/notas-fiscais` with its filters, twenty to a page; a new invoice; one
invoice's page with its header form and the buttons that close, reopen and delete it; the
warning of a repeated number (item 3); the vendor list's invoice counts and the vendor
page's link. Done when the checks of CLAUDE.md pass and the pull request is ready.

## Done

- e5c4b26 port `find_invoices`, `fund_choices`; c12dbed `invoice_counts`; 309534b web
  pages, templates, Fluent, drawer link; 0bc94c0 clippy fixes. Server test
  `crates/elzevir/tests/invoices_page.rs` and store tests pass; clippy clean.

## Next

1. Whole suite passes; `cargo xtask ci`.
2. Delete this file; mark the pull request ready.
3. Part a3: adjustments, reasons page `/equipe/aquisicao/motivos-de-ajuste`, invoices in
   the fund totals (`crates/elzevir-web/src/fund_uses.rs`).

## Decisions

- The list leaves out the counts of records and copies received until part b2 links
  lines to invoices, rather than show zeros.
- The repeated-number warning re-renders the form with a hidden `confirmado`; saving again
  keeps the number. On edit it warns only when the number changes.
- Any acquisitions permission sees the pages; the forms follow the writer's permissions.

## Dead ends

None.

## How to check

```sh
cargo nextest run -p elzevir --test invoices_page
cargo nextest run -p elzevir-store --test invoices
```
