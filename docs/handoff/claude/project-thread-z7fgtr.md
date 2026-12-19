# Handoff: evolution sub-wave 1.0, item W1-17 (nothing of the patron stays in the browser)

## Goal

Item W1-17 of the evolution roadmap (doc 03, "Evolution wave 1"): every answer with
patron data says `Cache-Control: no-store`, decided in one place of the router by the
kind of route; signing out sends `Clear-Site-Data: "cache"`. Exit class N2. Done when the
web test walks every private route and checks the header, and the browser script that
showed the patron card with "back" after signing out no longer shows it and lives in
`e2e/`.

The sub-wave continues on this branch, one pull request at a time: W1-1 is merged
(#1281); after this come W1-18, W1-19 and W1-2.

## Done

- Spec: `docs/specs/circulation/lgpd.md` items 17 to 19 and the Koha origin;
  `docs/UI_BIBFRAME_INTERACTION_SPEC.md` §18.1.
- `security::RouteClass` and the `keep_private` layer (`crates/elzevir-web/src/security.rs`,
  one line in `layered` in `lib.rs`).
- `crates/elzevir/tests/private_pages.rs`: the running server, every routed address of
  the private areas (scanned from the web crate's source), signed in and not; the patron
  record, its fragments, the CPF route, the export, refusals; signing out.

## Next

1. `e2e/patron-card-after-sign-out.mjs` (the Pass 3 script `flows6.js`, inverted), its
   `package.json` script and its step in `.github/workflows/ci.yml`.
2. The checks of CLAUDE.md; open the pull request as a draft; delete this file in the
   last commit.

## Decisions

- Private by default: the staff interface, the patron account, the patron API, and any
  address not declared public. A path-by-path mark inside `/equipe` would miss patron
  data (it appears in the catalogue, acquisitions, serials and reports too).
- The layer uses `or_insert`: a handler's own `Cache-Control` stands, so the routes that
  already say `no-store` keep it and the two file answers with their own policy keep
  theirs. The test pins those exceptions.
- No new module: the layer lives in `security.rs`, so the module list in `lib.rs` is
  untouched.

## Dead ends

- None yet.

## How to check

```sh
cargo nextest run -p elzevir --test private_pages
cargo nextest run -p elzevir-web security
```
