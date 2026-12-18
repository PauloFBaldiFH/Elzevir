# Handoff: OCLC number kind and recipe destination

## Goal

Paulo chose (2026-12-18) to give the OCLC number its own identifier kind in
the model, MARC 035 with the `(OCoLC)` prefix and RDF (`bf:OclcNumber`), and
to make it a recipe destination stored as the source gives it. Done means two
draft PRs in a chain:

1. Core kind (this branch first): `IdentifierKind::OclcNumber = 8`, MARC 035
   read and write, RDF read and write, form label, a data-only migration that
   reclassifies stored 035 values that start with `(OCoLC)`, specs and tests.
2. Recipe destination `Instance.catalog.oclc` on top of it.

## Done

- Branch created from `claude/import-ean-target` (PR 1216).

## Next

1. Domain kind, MARC import and export, RDF, form label, Fluent en and pt-BR.
2. Migration 213, data only, with the rewind headers updated.
3. Specs `marc21-mapping.md` and `complete-bibframe.md`; tests.
4. Checks, PR 1; then the recipe destination as PR 2.

## Decisions

- A MARC 035 whose `$a` starts with `(OCoLC)` is read as OclcNumber with the
  value as written (prefix kept), so the round trip stays byte for byte.
- Export writes the value as stored when it starts with `(OCoLC)`, otherwise
  adds the prefix. RDF writes `rdf:value` as stored.
- Values never propose the recipe destination (an OCLC number is bare digits);
  only a label naming OCLC does, as for LCCN and EAN.

## Dead ends

None yet.

## How to check

`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
`cargo xtask ci`, `cargo test -p elzevir-domain -p elzevir-store -p elzevir-app`,
and the `elzevir` import tests.
