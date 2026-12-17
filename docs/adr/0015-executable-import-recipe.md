# ADR 0015: Executable import recipe, read-only

- **Status:** accepted by Paulo on 2026-12-16 for roadmap step 4k (proposed
  the same day in PR #1044).
- **Specification:** [executable import recipe](../specs/catalog/import-recipe.md),
  linked from [universal import](../specs/catalog/universal-import-v4.md).
- **Basis:** [audit part A](../evidence/import-v4/audit/part-a-map.md)
  (rows 15, 17, 39, 42 and 89), part B (B-08 and B-09), part C, sections 2
  and 5, and the roadmap in part D, step 4k.

## Context

Phases 4a to 4j infer what a source contains: column evidence, identifier
detectors (ADR 0013), keys, composite keys, paths and junctions (ADR 0014).
None of it can reach a writer. The audit counts at least ten unrelated plan
types; the ones that matter here are:

1. **Field plan (4g, `inspection::fields::Plan`).** One target per column,
   bound to one verified member. It rehearses rows but executes nothing,
   and it offers ISSN and DOI, which no executable recipe accepts (B-08).
2. **Junction plan (4f, `keys::mapping::Plan`).** Two references of one
   junction table, bound to header digests, reusable on a new export.
3. **Relation recipe (1c, `relations::Plan`, version 2).** Datasets by
   member digest, JSON Pointer keys and directed relationships.
4. **Sheet profile (`sheet::Profile`).** The only executable table recipe:
   position, exact header, target and `trim` per column.

Header aliases live in two places with different normalization (B-09): the
sheet form matches `crates/elzevir-app/data/import-header-aliases.tsv` in
lowercase only, and inspection folds accents and punctuation and adds
inline French and Spanish words before calling the same table.

Step 4l needs one reviewed object that says what the source is and where
each column goes, that CLI and Staff produce identically, and that the
writer can check against the bytes it reads.

## Decision

1. **One recipe document in two parts.** A recipe is one JSON object with
   `"recipe": "elzevir-import"`, `"version": 1`, a `source` part and a
   `mapping` part. The source part says what the files are; the mapping part
   says where columns go. They are separate so that a source description can
   be reviewed, kept or compared without any BIBFRAME decision, and so that
   later mappings (Items, authorities, patrons in 4n) extend the second part
   only. The shape follows CSV on the Web and Frictionless Table Schema,
   with members named by digest instead of URL.

2. **Source description (version 1).**
   - `members`: each staged member used, by SHA-256 of its bytes, with its
     reader (`columns-csv`, `columns-semicolon`, `columns-tsv`) and its
     columns in header order.
   - Each column: 1-based `position`, exact `header` text, and optional
     `null` tokens (default: blank and whitespace-only cells, as today) and
     `separator` for a list in one cell (default: none).
   - `primary_key` and `foreign_keys` per member, as ordered column
     positions and a referenced member and key. Version 1 records keys and
     foreign keys found by key discovery version 3 or chosen by staff; the
     native preview checks them against every row (unique, nonblank,
     resolved) and reports violations, but version 1 mappings do not follow
     them.
   - Every member and column is listed; nothing is excluded implicitly.

3. **Mapping (version 1).** Exactly one member is the `subject`: each of
   its rows describes one Work and one Instance. Every column of that
   member has one decision: a native target from the same list the
   executor accepts (Work and Instance properties and the identifier
   targets), `preserve`, or `pending`. A recipe with any `pending` is a
   draft: it can be stored, reviewed and rehearsed, never executed. Columns
   of other members are not mapped in version 1. ISSN and DOI become
   executable targets with the recognition of ADR 0013 (closes B-08); a
   target the executor cannot write is never offered.

4. **Binding and versions.** The recipe names the versions it was reviewed
   under: reader, evidence version, detector definition (`identifiers-2`),
   key discovery version (3), header thesaurus version and the pinned
   BIBFRAME ontology digest. A member digest that does not occur exactly
   once in the batch, a changed reader or a different header refuses the
   recipe without echoing it. A newer engine version refuses execution of
   an older recipe until it is reviewed again; a review can carry every
   decision forward when the evidence is the same.

5. **Reuse on a new export.** A recipe is never applied to other bytes
   as is. Staff and CLI can ask for a new draft from an old recipe on a new
   batch: matching headers and positions carry their decisions forward,
   anything else becomes `pending`, and the old and new member digests are
   both shown. The result needs its own review, as 4f plans do today.

6. **One canonical form.** Serialization uses a fixed field order, no
   optional field at its default, two-space indentation and a final line
   feed. Parsing then serializing a canonical recipe gives the same bytes,
   and `recipe_sha256` is the SHA-256 of those bytes. CLI (`import inspect
   --recipe`, `import recipe`) and Staff produce, accept and show the same
   bytes for the same decisions. Unknown fields, duplicate decisions,
   partial column lists and documents over 256 KiB are refused.

7. **Where recipes live.** Until step 4m, a recipe lives in the private
   batch directory with the batch (no database migration in 4k) and can be
   downloaded by staff with import permission. It holds headers and
   decisions, never cell values, row numbers or counts. Headers can name
   local practice, so the recipe stays private like the batch.

8. **One header thesaurus.** `crates/elzevir-app/data/import-header-thesaurus.tsv`
   replaces the alias table and the inline words. Each line is a language
   tag, an alias and a target; the file carries its version. One
   normalization (Unicode decomposition, marks removed, lowercase,
   punctuation to spaces, spaces collapsed) serves the sheet form, the CLI
   help, inspection and the recipe proposal. A thesaurus match stays a
   suggestion: it never decides a column by itself, and a sheet profile
   saved before still means what it meant.

9. **Conversion of earlier plans.** Field plans (4g) and sheet profiles
   convert into recipes without loss. Junction plans (4f) convert into the
   source part (two foreign keys of the junction member). Relation recipes
   (1c) over JSON lines are not covered in version 1: their JSON Pointer
   keys need a JSON member kind that 4l does not use. The specification
   lists every field of each plan and where it goes. The earlier plan
   formats keep working until a later step retires them.

10. **Read-only in 4k.** Step 4k validates, proposes, reviews and rehearses
    recipes. Nothing is written to the catalog; the first write from a
    recipe is step 4l, through the existing executor and matching.

## Consequences

- One reviewed object goes from inference to the writer, and the writer can
  refuse it when the bytes, readers or engine changed.
- Version 1 is deliberately narrow. Items, several mapped members, Hubs,
  authorities and patrons need a version 2 of the mapping part, which the
  `recipe` and `version` fields allow without breaking version 1 files.
- The sheet form may suggest more targets than before for headers with
  accents or punctuation; suggestions still need a choice.
- Recipes expire with their batch until 4m gives them a permanent home.

## Alternatives considered

- **Extend the sheet profile.** It is already executable, but it mixes the
  source and the mapping and cannot hold keys or several members.
- **Adopt CSVW JSON as the stored format.** It resolves tables by URL and
  has no place for review decisions or engine versions. An export of the
  source part as CSVW can be added later.
- **Keep the two alias sources.** They already disagree (B-09), and a
  recipe proposal would need a third.
