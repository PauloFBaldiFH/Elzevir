# Handoff: task 11.5 part a1 (invoices kept)

## Goal

Part a1 of [receiving.md](../specs/acquisitions/receiving.md) (task 11.5): invoices
kept on SQLite with their commands (add, edit, close, reopen, delete), the permissions
`invoices`, `reopen_invoices` and `delete_invoices` with their Koha mapping, a read port
(one invoice, a vendor's invoices, invoices with the same number), and the refusals to
delete a vendor or a fund that invoices name (items 1 to 5, without merging, which is
part a4). Done when the checks of CLAUDE.md pass and the pull request is open.

## Done

- Spec PR #1110 approved by Paulo on 2026-12-17 (four permissions), merged.
- Steps 1 to 5 of the list below: commit 94b9a37 (migration 199 `invoices.sql`), clippy
  fix c127998. Targeted tests pass (domain invoice, store `invoices`, `permissions`,
  schema migrations); clippy clean.

## Next

1. Domain `elzevir_domain::acquisitions::invoice`: number rules, draft, duplicate key.
2. App `elzevir_app::invoices`: ids, commands, outputs, refusals, read port.
3. Store: migration `invoices.sql` (tables and permission grants), `invoices.rs`, writer
   dispatch, rewind files, digest list.
4. Permissions: enum, ALL, names, Fluent labels, commands.rs gating, Koha mapping,
   staff-profiles.md table, tests/permissions.rs.
5. Vendor and fund delete refusals count invoices.
6. Whole suite, `cargo deny check`, `cargo xtask ci`; delete this file; mark ready.
7. Part a2: pages `/equipe/aquisicao/notas-fiscais` and `/{id}`.

## Decisions

- No line is linked to an invoice before part b2, so deleting an invoice is never
  refused for lines in a1; b2 adds that refusal.
- The duplicate-number warning is a read (the page asks to confirm, part a2); the writer
  does not refuse a repeated number.

## Dead ends

- If main takes migration 199 first, renumber: schema.rs order, rewind headers and DROP
  order in both `tests/data/rewind_*.sql`, the schema test name and range.

## How to check

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo nextest run --workspace
cargo deny check
cargo xtask ci
```
