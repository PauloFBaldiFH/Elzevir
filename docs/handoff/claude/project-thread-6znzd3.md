# Handoff: report definition version 2 (`RS1-02`)

- **Goal:** `RS1-02` of doc 03 in three pull requests: the format and its check; the entities and fields that saved reports need; the conversion of revisions and templates.
- **Done:** the format and its check (`elzevir_app::reports::definition`), its specification ("Report definition" in `reports.md`); list entities, links to many rows, computed fields, and the "has some" filter; groups, measures, and the conversion (`definition/version_1.rs`).
- **Next:** open each slice after the one before it merges. Then `RS1-03`.
- **Decisions:** a definition with `entity` is version 2, without it version 1, because 2 was also a source number. A filter part is true or false, never unknown; the conversion pushes `NOT` down to keep version 1 rows. The kind of answer of a question is derived from its fields. 8,192 characters is the database limit of a revision, kept (no migration in R1).
- **Dead ends:** none.
- **How to check:** `cargo nextest run -p elzevir-app reports`, then the checks of `CLAUDE.md`.
