# Handoff: W3-12, the authority file leaves the system (PR 1)

- **Goal:** `elzevir export-authorities` writes every authority as MARC21 (ISO 2709 or MARCXML), and exporting, importing into an empty library and exporting again gives the same authorities, variants and links. Spec: `docs/specs/catalog/authority-export.md`.
- **Done:** see the commits of the branch.
- **Next:** the checks of `CLAUDE.md`, then delete this file and open the pull request, ready.
- **Decisions:** in the specification, section 2.
- **How to check:** `cargo nextest run -p elzevir-store --test authority_export`, `cargo nextest run -p elzevir --test cli authorities`.
- **After this pull request:** PR 2 is RDF and the staff screen; PR 3 is the scenario recorded on the oracle.
