# Handoff: evolution wave 3, lane K (blocks and cords)

## Goal

Roadmap items `W3-07`, `W3-11`, `W3-09` and `W3-08`, in that order, one pull request at a time.
This branch now holds **W3-07, step 1**: the list of cords and the `C` key
([spec](../../specs/catalog/cord-list.md)).

## Done

- The specification, the port (`crates/elzevir-app/src/cords.rs`) and the reading in the store
  (`crates/elzevir-store/src/cords.rs`), with `crates/elzevir-store/tests/cords.rs`.

## Next

1. The web page and dialog, the route, `data-block` on every block, the `C` key, the registry
   entries, Fluent in both languages, the interaction specification.
2. `crates/elzevir/tests/cords/`, `e2e/catalog-cords.mjs` and its CI step.
3. All checks; delete this file; open the pull request ready.
4. Then step 2 (role on the cord) and step 3 (the acceptance script), each in its own pull request.

## Decisions

- The interface says "Relationships" ("Relações"); "cord" stays the name of the drawing.
- The inverse direction of a relation between Works is read, never stored.
- An Item's line never says who has the Item.

## How to check

`cargo nextest run -p elzevir-store --test cords`, then the checks of `CLAUDE.md`.
