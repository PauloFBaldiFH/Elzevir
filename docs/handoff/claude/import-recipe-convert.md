# Handoff: convert earlier plans into recipes (step 4k)

## Goal

Convert field plans (4g), sheet profiles and junction plans (4f) into recipe
version 1 drafts, listing every decision that does not carry over.

## Done

- `recipe.rs` moved to `recipe/mod.rs`; `recipe/convert.rs` with
  `from_field_plan`, `from_sheet_profile`, `from_junction_plan`.
- Junction plan accessors in `evidence/keys/mapping.rs`.
- Tests: `tests/import_recipe_convert.rs` (5) and one unit test for junctions.

## Next

1. Push, open the draft pull request.
2. Remove this file before the pull request is marked ready.
3. Then: proposal from a verified member, rehearsal, Staff review.

## Decisions

- A junction plan has no mapping: the first referenced parent becomes the
  subject, flagged with `subject_assumed`.
- A repeated target keeps its first column; later ones become `pending`.
- `ignore` in a field plan becomes `preserve`.

## Dead ends

- A junction test plan with two identical layout bindings is refused by the
  plan's own validation (layout must be strictly sorted).

## How to check

```sh
cargo test -p elzevir-app --test import_recipe_convert --test import_recipe
cargo test -p elzevir-app --lib recipe
cargo xtask ci
```
