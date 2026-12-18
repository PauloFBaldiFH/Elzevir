# Handoff: import recipe links by role (step 4n, increment 2)

## Goal

Write contributions, subjects and places of publication from an import
recipe (ADR 0019), on the subject member, through an N:1 authority member,
or through an N:N junction. Done when the spec section "Writing links",
the code, CLI, Staff, search test and MARC export test are merged.

## Done

- PR 1133 (merged): ADR 0019, proposed.
- Paulo approved ADR 0019 on 2026-12-17 21:32Z, in the main chat.
- PR 1141 (`claude/import-recipe-links-spec`): ADR accepted, spec section
  "Writing links".
- Branch `claude/import-recipe-links-parse` (on top of 1141): `mapping.links`
  parsed and validated in `crates/elzevir-app/src/import/recipe/links.rs`,
  decision `link`, `Status::Draft` for a subject mapping without a
  thesaurus; `Projector::new` refuses a recipe with links
  (`ProjectionError::LinksNotWritten`) until step 3 below lands. Tests:
  `crates/elzevir-app/tests/import_recipe_links.rs`. PR 1142.
- Branch `claude/import-recipe-links-rehearse` (on top of 1142): the
  rehearsal counts each link mapping (`Rehearsal.links`, module
  `rehearse/links.rs`; `rehearse.rs` moved to `rehearse/mod.rs` for the
  workspace's `mod.rs` lint). Spec point 5 gains the reason `unpaired`,
  point 8 the report fields. Tests:
  `crates/elzevir-app/tests/import_recipe_link_rehearsal.rs`. PR 1143.
- Branch `claude/import-recipe-links-project` (on top of 1143): links on
  the subject member go into the record (module `recipe/link_values.rs`,
  shared with the rehearsal); `ProjectedRow.link_refusal` and `links`;
  `PAGE_LINKS` and `too_many_links`; `Refusal::Link` and `Listed.link`;
  `contribution`, `subject` and `place` targets compared in order.
  `LinksNotWritten` now refuses only N:1 and N:N mappings. Tests:
  `crates/elzevir-app/tests/import_recipe_link_projection.rs`,
  `crates/elzevir-store/tests/import_recipe_link_write.rs`. PR 1146.
- Branch `claude/import-recipe-links-outside` (on top of 1146): the
  projector takes the rows of other members (`link_values::LinkRow`,
  `LinkRows`; `Projector::linked`, `project_linked`, `window_linked`,
  `reads_other_members`). `Projector::new` still refuses N:1 and N:N.
  Tests: `crates/elzevir-app/tests/import_recipe_link_outside.rs`. PR 1149.
- Branch `claude/import-recipe-links-index` (on top of 1149): the link
  index beside the batch (`crates/elzevir/src/import_batches/link_index.rs`,
  keys from `recipe/link_keys.rs`), built in `relations.rs` after the item
  index and paged with `LinkRows::Later`; `ProjectionError::LinksNotWritten`
  removed, `Projector::linked` folded into `new`. Tests: unit tests in
  `link_index.rs`, `crates/elzevir/tests/import_recipe_link_member_cli.rs`
  (N:N contributions with relators, N:1 place, search by author). PR 1152.
- Branch `claude/import-recipe-links-heading` (on top of 1152): the reason
  `heading`. `ProjectedRow.heading_rows` names where each linked heading
  was read; the store's preview (`recipe_catalog::refused_heading`) asks
  `authority_matching::resolve` for each title it would create and lists
  it as refused; `Outcome::Refused` carries the refused link row. Tests:
  `crates/elzevir-store/tests/import_recipe_link_heading.rs`. PR 1153.
- Branch `claude/import-recipe-links-cli` (on top of 1153): the review's
  `links` (per mapping, 1-based index and the links of titles that are not
  refused), counted from `ProjectedRow.mapping_links`; the CLI prints it in
  its JSON. MARC export test of written links in
  `crates/elzevir-store/tests/import_recipe_link_write.rs` (100, 700, 653,
  260 or 264 `$a`).

## Next

1. Staff "Links" part (spec point 9): the recipe page lists each mapping
   with role, shape, member and columns; the write step shows the link
   counts and titles refused for a link, with the reason. Delete this file
   in that pull request.

## Decisions

- Heading resolution reuses the store path every import uses
  (`link_contributions_at_from`, `link_subjects_at_from`); nothing new
  matches headings.
- Agent kind codes of a source live in the recipe's value map, never in
  the core.
- A subject column used by a link mapping takes the new decision `link`,
  so `ignore` keeps its meaning (left out of everything).
- Column references in a mapping are `{"member", "column"}` pairs, on
  `member` or `via`, so relators on junction rows need no extra field.
- Orphan junction rows link nothing in the index; the rehearsal counts
  them as dangling, so such a recipe is not offered. A repeated authority
  key keeps its first row.
- The link index decides which titles it read for a page; a title it left
  for later (`LinkRows::Later`) ends the window, so subject-member links
  and indexed links share one page budget.

- "A relator column value it cannot read" (spec point 8) is read as
  `unpaired`: a `kind`, `relator` or `identifier` cell whose values cannot
  be paired with the headings, or two headings in a row that gives one link.
  Any relator value can be kept as a term, so nothing else is unreadable.
- The rehearsal leaves the reason `heading` to the write preview, which is
  the step that reads the catalog. The only refusal the store's heading
  path gives today is an authority identifier of another kind or of more
  than one authority, in the record's origin; the preview checks only
  titles it would create (`new`, or `matched` unless kept).
- Pairing is judged on the parts as read; a part whose heading the MARC
  clean-up leaves empty is then dropped, so it gives no link.
- The main entry is the first link of the `primary` mapping.
- A refused row of another member is named at the member that holds the
  cell: a junction row for its own cells and for a reference to no row,
  the authority row for its cells, the subject row for an N:1 reference
  to no row (as the rehearsal does).
- `differences` compares link targets in order (heading, kind, relator code
  and term, main entry; heading, kind, thesaurus, uncontrolled; place);
  identifiers are not compared, since the store may link a heading to an
  authority by them.

## Dead ends

- None yet.

## How to check

```sh
cargo xtask ci
CARGO_INCREMENTAL=0 cargo test -p elzevir-app --test 'import_recipe*'
CARGO_INCREMENTAL=0 cargo test -p elzevir-store --test 'import_recipe*'
```
