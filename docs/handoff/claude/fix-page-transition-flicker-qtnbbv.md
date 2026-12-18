# Handoff: staff header blinks on every page change

## Goal

Paulo reported that some elements blink for a fraction of a second when he changes pages.
Done means: the cause is named, the most visible one is fixed with tests, and the other
causes are listed for him.

## Cause found

Every staff page (113 templates extend `staff_base.html`) went out with a short header
(plain menu icon, a `<select>` of scopes, no "New" button, no tools, no operator chip) that
asked for the full header with `hx-get="/equipe/barra?…" hx-trigger="load"`. The full header
replaced it one request later, on every full load and on every in-place page change of
`prefetch.js` (which swaps in the new page's short header and has htmx process it again).

## Done

- Spec: interface §22 item 15 in `docs/UI_BIBFRAME_INTERACTION_SPEC.md`.
- `staff_bar::draw_header`, a layer in `layered` (`crates/elzevir-web/src/lib.rs`): for a
  request with a staff session and an HTML answer of known size, replaces the short header
  with the full one, drawn from the parameters of the short header's address.
- Tests updated to expect the full header inside the page: `staff_login.rs`,
  `staff_catalog/advanced_search.rs`, `crates/elzevir/tests/repository_staff/mod.rs`.

## Next

1. Run every check in "Before opening a PR" and fix what the full header inside pages
   breaks in other tests (assertions that count or exclude text the header also has).
2. Delete this file in the last commit.

## Decisions

- One response layer instead of passing header data to 113 templates: the templates keep
  one way to say which scope and search the header starts with (the short header's address).
- The short header stays in the template as the answer without a session.
- `/equipe/barra` stays: tests and the short header use it.

## Dead ends

- Fixing only `prefetch.js` (fetch the header before swapping) would leave the blink on
  the catalog and patron screens, which always load in full (`fullPage` in `prefetch.js`).
- No browser can be downloaded in the cloud session that started this work, so the change
  was checked through the server's HTML, not on screen. The CI browser job still runs.

## How to check

```sh
cargo nextest run -p elzevir-web -E 'test(staff_login) | test(advanced_search)'
cargo nextest run -p elzevir -E 'test(repository)'
```

Open any staff page signed in and view its source: one `id="staff-bar"`, with the operator
chip, and no `hx-get="/equipe/barra`.
