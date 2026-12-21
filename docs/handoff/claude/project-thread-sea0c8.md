# Handoff: W1-7, Authorities from the top bar

## Goal

Evolution roadmap item `W1-7` (doc 03): the Authorities scope of the top bar gets its
screen. Typing the start of a name or of a variant form and pressing `Enter` opens the
list of authorities, paged, walkable by keyboard. The placeholder mechanism of the screen
registry goes away with the last placeholder. Done when the checks of CLAUDE.md pass and
the PR is open ready.

## Done

- (nothing committed yet)

## Next

1. Spec: `docs/specs/catalog/authorities.md` new section (items 33 on), interface §22
   items 13 and 17.
2. Index: `AuthorityIndex::page` (count + offset) in `elzevir-search/src/authorities.rs`.
3. App: `authority_search::AuthorityLookup` port, implemented by `IndexedSuggestions`.
4. Web: `/equipe/acervo/autoridades` screen, registry entry, scope gets the screen, drop
   `ENDING_PLACEHOLDERS` / `ScopeEntry.target: Option` / `BarScope.ready`.
5. Tests: index unit tests, integration test through the binary, snapshot update.

## Decisions

- Read-only list for every staff member who can open the catalog (as the Works dialog);
  History link only for cataloguers.
- Without a connected lookup (web crate tests) the screen answers not found and the scope
  is hidden (as the reports).

## Dead ends

## How to check

`cargo nextest run -p elzevir-search authorities`, `cargo nextest run -p elzevir --test entries`.
