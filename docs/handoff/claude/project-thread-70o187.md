# Handoff: W1-5a, one registry of staff screens and `check-entries`

## Goal

Evolution roadmap item `W1-5a` (doc 03, "Evolution wave 1"), PR 1 of 3: one registry
declares the staff screens the header knows today (scopes, "New", modules, tools), and
`cargo xtask check-entries` compares it with the router. No screen changes: an `insta`
snapshot of addresses and shortcuts is taken before the move and must not change.
PR 2 declares the remaining routes; PR 3 draws the bar, menu and help from the registry.

## Done

- (nothing committed yet)

## Next

1. Snapshot test of the header registry on the hand-written lists.
2. `data/elzevir/staff-screens.json`, generated `crates/elzevir-web/src/generated/staff_screens.rs`.
3. `staff_bar.rs` reads the generated lists; snapshot unchanged.
4. `xtask check-entries` (routes scanned with the Rust lexer), in `cargo xtask ci`, with tests.
5. Spec: interface §22 item 5, xtask docs.
6. Checks, delete this file, open the PR ready.

## Decisions

- The registry is JSON data generated into Rust, so `xtask` reads it without linking the
  web crate and the web crate gets typed constants with function pointers for access.

## Dead ends

## How to check

```sh
cargo xtask check-entries
cargo nextest run -p elzevir-web staff_bar
cargo nextest run -p elzevir --test patrons entries
```
