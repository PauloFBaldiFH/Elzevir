# Handoff: W1-2, PR 1 (refusal and not-found pages in the staff frame)

## Goal

Evolution roadmap item W1-2, first of three pull requests. A signed-in staff member who opens a
staff address they may not use, or one that does not exist, gets a page in the staff frame
(header working) instead of an empty answer. The refusal names the permission asked, the
profiles that have it, and the next step. Done when the inverted Pass 2 probe
(`p2_permission_refusal_pages`) passes and every check in CLAUDE.md passes. Exit class N2.

PR 2 (dead entries and false "coming soon" markers) and PR 3 (the "already done" message of a
repeated confirmation) follow, each from the latest `main`.

## Done

- Nothing committed yet besides this file.

## Next

1. Spec: `docs/specs/operations/staff-profiles.md` (items 27 on) and interaction spec §22 item 16.
2. Failing test `crates/elzevir/tests/refusal_pages/mod.rs` (module of `patrons.rs`).
3. `crates/elzevir-web/src/refusal.rs`: a layer inside `staff_bar::draw_header` that fills an
   empty 403 or 404 answered to a signed-in `GET` under `/equipe`.
4. Templates, Fluent (English, then pt-BR), checks, pull request text.

## Decisions

- One layer, no change to the about 130 handlers that answer a bare 403. The permission named
  comes from the handler when it says so (`refusal::lacks`), otherwise from the header's own
  registry (`staff_bar.rs`): the entry whose address covers the path, and the permissions that
  would make that entry's own test pass. When neither explains the refusal the page says so
  without naming a permission; it never guesses.
- A partial request (`HX-Request`) gets a one-paragraph fragment, not a whole page.
- No new command, no migration.

## Dead ends

- None yet.

## How to check

```sh
cargo nextest run -p elzevir --test patrons refusal_pages
cargo nextest run -p elzevir-web
cargo xtask ci
```
