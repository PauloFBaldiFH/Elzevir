# Handoff: ADR 0016, first catalog write from an import recipe

- **Goal:** propose ADR 0016 for roadmap step 4l and get Paulo's approval
  before any code. Done when the ADR is accepted (status line updated) and
  this file is removed.
- **Done:** ADR draft in `docs/adr/0016-recipe-catalog-write.md`.
- **Next:**
  1. Wait for Paulo's answer; apply his changes to the ADR.
  2. On approval, set the status line to accepted, remove this file and
     tell Paulo the PR can be marked ready.
  3. Then implement 4l in small stacked PRs (spec section, projection from
     recipe, `tabular.key` identity and preview, writer confirmation, CLI,
     Staff, search test).
- **Decisions:** write from the source-set batch, not a table batch; reuse
  `sheet::DescriptionMapping`; require a primary key; identity in
  `import_identities` with system `tabular.key` (no migration); rows that
  differ are listed, never overwritten; pages of at most 1,024 rows.
- **Dead ends:** the joint catalog review needs MARC originals, so it is
  reused for its stamp, cursor and identity table, not for projection.
- **How to check:** `cargo xtask check-english`.
