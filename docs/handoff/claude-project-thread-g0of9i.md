# Handoff: import step 5b, column diagnosis and declared cleaning

- **Goal:** ADR 0036, 5b, in the recipe core and the CLI; the Staff screen
  is the next pull request, then 5c.
- **Done:** spec section "Column diagnosis and declared cleaning";
  `recipe/clean.rs` (steps), `rehearse/columns.rs` (diagnosis),
  `--clean` in `import recipe`, tests `import_recipe_clean` and the CLI one.
- **Next:** full checks, open the pull request ready (not draft), then Staff.
- **Decisions:** `clean` is one optional field, left out by default, so old
  recipes keep their digest. No step is preselected; `steps` is arithmetic.
  The personal data rule reads the uncleaned cell.
- **Dead ends:** none.
- **How to check:** `cargo test -p elzevir-app --test import_recipe_clean`,
  `cargo test -p elzevir --test import_recipe_cli`.
