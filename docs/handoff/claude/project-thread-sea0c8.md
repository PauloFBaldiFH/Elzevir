# Handoff: W1-7, Authorities from the top bar

## Goal

Evolution roadmap item `W1-7` (doc 03): the Authorities scope of the top bar gets its
screen. Typing the start of a name or of a variant form and pressing `Enter` opens the
list of authorities, paged, walkable by keyboard. The placeholder mechanism of the screen
registry goes away with the last placeholder. Done when the checks of CLAUDE.md pass and
the PR is open ready.

## Done

- Spec (8773877e), index page + lookup port + screen + registry without placeholders, tests through the server, e2e step 7 in `operate-by-code.mjs`.

## Next

1. Full checks (fmt, clippy, nextest, deny, xtask ci), e2e `operate-by-code.mjs` in Chromium.
2. Delete this file, open the PR ready (body in the thread's notes).

## Decisions

- Read-only list for every staff member who can open the catalog (as the Works dialog);
  History link only for cataloguers.
- Without a connected lookup (web crate tests) the screen answers not found and the scope
  is hidden (as the reports).

## Dead ends

## How to check

`cargo nextest run -p elzevir-search authorities`, `cargo nextest run -p elzevir --test entries`.
