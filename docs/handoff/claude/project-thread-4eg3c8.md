# Handoff: lane 4 of evolution wave 1 (W1-20, W1-4, W1-3, W1-16)

Branch `claude/project-thread-4eg3c8`, restarted from `main` after #1290 (W1-20 PR 1) merged.
One draft PR at a time; Paulo marks ready and merges.

## Goal

W1-20 PR 2: the staff patron search says the true total, pages in the address (`pagina`),
and is walked with the arrow keys. Done when a web test shows 120 matches say 120 and the
51st is reachable, checks pass. Then W1-4, W1-3, W1-16 (prompt:
`/mnt/project-files/elzevir-raias/raia-4-balcao-e-leitores.md`).

## Done

- Spec item 10; `PatronDesk::search_page` + `PatronPage`; store paging and count; web `pagina`, status line, previous/next; arrows in `elzevir-staff.js`; tests `patron_search_pages.rs`, store `a_search_pages_by_fifty_and_counts_every_match`, e2e `patron-search-keys.mjs` (passes in Chromium here; Firefox only in CI).

## Next

1. Full checks, release measurement of the count's cost, PR description, remove this file.

## Decisions

- No migration. Count runs only when the first page is full or a later page is asked.

## Dead ends

- None.

## How to check

```sh
export CARGO_PROFILE_DEV_DEBUG=0 CARGO_INCREMENTAL=0
cargo nextest run -p elzevir --test patron_search_pages
cargo nextest run -p elzevir-store --test patrons
```
