# Handoff: W1-5a PR 2b (acquisitions and serials in the screen registry)

## Goal

Declare every GET route under `/equipe/aquisicao/` and `/equipe/periodicos/` that
`tools/entries-undeclared.txt` still lists, as a screen (with the access test its
handler applies) or as a support route. Done when the list no longer names them and
`cargo xtask ci` passes.

## Done

- Branch restarted from main `adeed36` (after #1325).
- 39 screens and 2 support routes declared; 11 access tests added next to their handlers; 11 Fluent names added (en, pt-BR) where no variable-free title existed. Undeclared: 115 -> 74.

## Next

1. Full nextest run.
2. Remove them from `tools/entries-undeclared.txt`; run the checks; delete this file; open the PR ready.

## Decisions

- Same split as PR 2a: pages are screens, fragments/files/redirects are support.

## Dead ends

None yet.

## How to check

`cargo xtask check-entries`, `cargo nextest run -p elzevir-web -p xtask`, `cargo nextest run -p elzevir --test patrons entries::`.
