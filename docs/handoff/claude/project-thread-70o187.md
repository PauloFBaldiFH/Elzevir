# Handoff: W1-5a, one registry of staff screens and `check-entries`

## Goal

Evolution roadmap item `W1-5a` (doc 03, "Evolution wave 1"), PR 1 of 3: one registry
declares the staff screens the header knows today (scopes, "New", modules, tools), and
`cargo xtask check-entries` compares it with the router. No screen changes: an `insta`
snapshot of addresses and shortcuts is taken before the move and must not change.
PR 2 declares the remaining routes; PR 3 draws the bar, menu and help from the registry.

## Done

- `02cbf20`: `insta` snapshot of the header's addresses and shortcuts, taken on the
  hand-written lists (`crates/elzevir-web/src/snapshots/`).
- `ecbdd02`: registry `data/elzevir/staff-screens.json` (45 screens + the four lists),
  generated `crates/elzevir-web/src/generated/staff_screens.rs`, types in
  `crates/elzevir-web/src/screens.rs`, `staff_bar.rs` reads them (snapshot unchanged),
  `screen_at` (refusal page) reads `SCREENS`; `xtask/src/screens.rs` (read, validate,
  generate) and `xtask/src/entries.rs` (`check-entries`, in `ci`); undeclared routes in
  `tools/entries-undeclared.txt` (180); entries test `what_the_header_hides_the_server_refuses`;
  spec §22 item 5; CLAUDE.md line on `check-entries`.
- Merged `origin/main` (f4ebfdf); check-entries still passes.

## Next

1. Full checks (fmt, clippy, nextest, deny, `cargo xtask ci`).
2. Wait for #1313 to merge, merge main again, delete this file, open PR 1 ready.
3. Tell the coordination thread: new screens must be declared in the registry.
4. PR 2: declare the 180 routes in `tools/entries-undeclared.txt` (support routes with
   `kind: support`), delete that file and its handling in `entries.rs`. Pages with `{id}`
   are covered segment by segment (`staff_bar::covers`).
5. PR 3: bar, menu and keyboard help drawn from the registry.

## Decisions

- The registry is JSON data generated into Rust, so `xtask` reads it without linking the
  web crate and the web crate gets typed constants with function pointers for access.
- Scope of the check: routes under `/equipe` whose method router has `get(`. A screen may
  be one value of a route parameter (`/equipe/importar/leitores` of `{classe}`).
- Hub and kind are validated in xtask but not generated into Rust yet (nothing reads them;
  W1-5b and PR 3 will).
- A list entry with a query (Repository module, "New deposit") is a view: its `access`
  only decides whom it is offered to; the route keeps the screen's access. The runtime
  test skips links with a query for that reason.
- Placeholders are accepted only when `planned` is W1-5b, W1-5c, W1-6 or W1-7.
- Reserved Alt letters: n k l i z (fixed controls), e f v s b t h (browser menus), m h
  (W1-5c check). Existing u c p d a r do not collide.
- Permission equality is checked at runtime (entries tests), not by xtask.

## Dead ends

## How to check

```sh
cargo xtask check-entries
cargo nextest run -p elzevir-web staff_bar
cargo nextest run -p elzevir --test patrons entries
```
