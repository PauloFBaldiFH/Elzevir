# Handoff: report definition version 2 (`RS1-02`)

- **Goal:** `RS1-02` of doc 03 in three pull requests: the format and its check; the entities and fields that saved reports need; the conversion of revisions and templates.
- **Done:** the format and its check (`elzevir_app::reports::definition`), its specification ("Report definition" in `reports.md`).
- **Next:** open this slice after #1548 merges; then to-many relations, link entities (contribution, subject assignment, language, work relation, identifier) and counted fields in the model; then groups, measures, and the conversion.
- **Decisions:** a definition with `entity` is version 2, without it version 1, because 2 was also a source number. A filter part is true or false, never unknown; the conversion pushes `NOT` down to keep version 1 rows. The kind of answer of a question is derived from its fields. 8,192 characters is the database limit of a revision, kept (no migration in R1).
- **Dead ends:** none.
- **How to check:** `cargo nextest run -p elzevir-app reports`, then the checks of `CLAUDE.md`.
