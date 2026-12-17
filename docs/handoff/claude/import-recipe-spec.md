# Handoff: import recipe specification (step 4k)

## Goal

Write the specification of the executable import recipe accepted in
ADR 0015, as a documentation-only pull request stacked on the ADR branch.

## Done

- Specification `docs/specs/catalog/import-recipe.md`, linked from the ADR
  and from universal import.

## Next

1. Run `cargo xtask ci` (links, English).
2. Remove this file before the pull request is marked ready.
3. Code steps after this: canonical serializer and validator, conversion of
   earlier plans, rehearsal, Staff review.

## Decisions

- Version 1 maps only Work and Instance targets from one subject member;
  Item and Hub targets wait for a later version.
- Proposals start every mapping decision as `pending`, as in phase 4g.

## Dead ends

None.

## How to check

```sh
cargo xtask ci
```
