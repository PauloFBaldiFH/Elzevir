# Executable import recipe, version 1 (step 4k)

Decision record: [ADR 0015](../../adr/0015-executable-import-recipe.md).
Inference that feeds it: [structural inventory](structural-inventory.md),
phases 4a to 4j. Private batches: [universal import](universal-import-v4.md).

A recipe says what a staged source is and where each of its columns goes.
Step 4k proposes, checks, edits and rehearses recipes. Nothing in this step
writes to the catalog; step 4l executes a complete recipe through the
existing executor and matching.

## Document

A recipe is one UTF-8 JSON object of at most 256 KiB, with these fields in
this order:

```json
{
  "recipe": "elzevir-import",
  "version": 1,
  "engine": {
    "evidence": 4,
    "detectors": "identifiers-2",
    "keys": 3,
    "thesaurus": 1,
    "ontology_sha256": "…"
  },
  "source": {
    "members": [
      {
        "sha256": "…",
        "reader": "columns-csv",
        "columns": [
          {"position": 1, "header": "Título"},
          {"position": 2, "header": "ISBN", "null": ["s/n"], "trim": true},
          {"position": 3, "header": "Assuntos", "separator": "|"},
          {"position": 4, "header": "Código"}
        ],
        "primary_key": [4]
      }
    ]
  },
  "mapping": {
    "subject": 1,
    "columns": [
      {"position": 1, "target": "Work.title"},
      {"position": 2, "target": "Instance.catalog.isbn"},
      {"position": 3, "target": "preserve"},
      {"position": 4, "target": "pending"}
    ]
  }
}
```

- `recipe` and `version` identify the format. Any other value is refused.
- `engine` names the versions the recipe was reviewed under: inspection
  evidence, detector definition, key discovery, header thesaurus and the
  pinned BIBFRAME ontology digest.
- `source.members` lists every staged member the recipe uses, at most 64.
  A member is referred to elsewhere by its 1-based place in this list.
  `sha256` is the digest of the member's bytes; `reader` is one of
  `columns-csv`, `columns-semicolon` or `columns-tsv`.
- `columns` lists every column of the member in header order, positions
  `1` to `n` without gaps, at most 1,024. `header` is the exact decoded
  header text, which can be empty or repeated.
- `null` adds tokens that count as missing, at most 16 of at most 64 bytes
  each, compared after trimming. A blank or whitespace-only cell is always
  missing. `separator` is one character, other than the reader's delimiter,
  that splits a cell into a list. `trim` removes surrounding whitespace
  before interpretation. All three are optional.
- `primary_key` is an ordered list of 1 to 8 distinct column positions.
  `foreign_keys` is a list of 1 to 64 references
  `{"columns": [...], "member": m, "key": [...]}`, each with the same number
  of distinct positions on both sides; `m` can be the member itself. Both
  are optional; an empty list is refused.
- `mapping.subject` is the member whose rows each describe one Work and one
  Instance. `mapping.columns` has exactly one decision per column of that
  member, in position order. A decision is a target from the list below,
  `preserve` (keep the cell only in the private original) or `pending`.

Targets are the description targets with a native Work or Instance
interpretation (`sheet::description_targets`). They include
`Instance.catalog.issn` and `Instance.catalog.doi`, which become executable
with this format (B-08). Item, Hub and `ignore` targets are refused in
version 1. A target
other than `preserve` or `pending` appears at most once.

## Canonical form

The serializer writes the field order above with two-space indentation, one
object or array element per line, no optional field at its default (`null`
empty, no `separator`, `trim` false, no keys), and a final line feed. The
example above is compacted for reading; it is not the canonical layout.
Parsing a canonical recipe and writing it again gives the same bytes.
`recipe_sha256` is the SHA-256 of the canonical bytes; reports show it so
that staff can tell two recipes apart at a glance. CLI and Staff write the
same bytes for the same decisions. A recipe that is valid but not
canonical is accepted and shown in canonical form.

## Checking a recipe

A recipe is checked against one private batch. The check refuses, without
echoing the document, when:

1. the document is larger than 256 KiB, is not JSON, has an unknown or
   duplicate field, or has another `recipe` or `version`;
2. a member digest is repeated, or does not occur exactly once among the
   batch's verified members;
3. a reader does not decode the member, or a column count or header text
   differs from the member's decoded header;
4. a position, key or foreign key is out of range, empty, longer than eight
   positions, or refers to a member outside the list;
5. a mapping covers a column twice, misses one, uses an unknown target or
   repeats a target;
6. an `engine` version differs from the running engine.

A recipe that passes is `draft` while any decision is `pending` or no
column maps to `Work.title`, and `complete` otherwise. A rehearsal reads
every row of the subject member once, as the phase 4g rehearsal does, and
counts valid, invalid and blank rows with the first failing logical row.
It also counts, per declared key and foreign key, duplicate and blank keys
and unresolved references. Violations are reported, never repaired. Only a
complete recipe with at least one valid row, no invalid row and no key
violation can be offered to step 4l.

The rehearsal reads only the members the recipe needs: the subject, every
member with a key and every referenced member, each once. A key component
that is blank or a `null` token makes the key blank. A blank primary key is
a violation; a blank reference is counted but allowed, as an optional link.
A cell with a `separator` gives each nonblank part to its field, so a list on
a field that takes one value fails like a repeated value. Key tuples are held
as 128-bit digests, at most 16 million per rehearsal; past that the
rehearsal stops without a report instead of answering in part. A header that
differs from the recipe, or a row of another width, also stops it, naming
the member and logical row.

## Proposing and editing

- **Proposal.** Inspecting a verified member can return a proposed recipe:
  the source part comes from the member's header and the key candidates of
  key discovery version 3 (a candidate pair becomes a foreign key, a unique
  nonblank column a primary key only when the operator keeps it); every
  mapping decision starts `pending`, as in the phase 4g review. Suggestions
  from evidence and the thesaurus are shown beside each column, never
  written into the recipe. Only `candidate` pairs become structure; ambiguous,
  incompatible and unmapped pairs stay evidence. Child columns that are a
  candidate for more than one parent, and references past the limit of 64
  per member, are listed by position and not written. An inventory from
  another key discovery version is refused.
- **Editing.** The Staff review edits the mapping and the optional source
  fields and shows the canonical recipe with its digest. Its first form
  takes the recipe text on the source set page, needs the source inventory
  permission, rehearses it, and shows the counts, the key and reference
  violations and the canonical text, which can be edited and rehearsed
  again. The review also lists each subject column with its header and
  destination; a destination chosen there replaces the recipe's own for that
  position, and a field for another position or a repeated field refuses
  the form. The CLI accepts the
  same file: `elzevir import recipe --data-dir DIR --operator N ID REVISION
  FILE` checks and rehearses it against a reviewable source set and prints
  the recipe with its rehearsal as JSON. A set captured for patrons or
  authorities is refused, and the source set is not changed.
- **Reuse.** Given an earlier recipe and a new batch, a new draft keeps each
  decision whose member, position and header still match, and turns every
  other decision into `pending`. Both digests are shown. The new draft
  needs its own review.
- **Engine change.** A recipe refused only for its `engine` versions can be
  re-proposed with the same rule as reuse.

## Earlier plans

| Plan | Becomes |
|---|---|
| Field plan (4g), version 1 | Source part from the bound member's header; `targets` become mapping decisions one for one. ISSN and DOI become executable. |
| Sheet profile, version 1 | One member; `header` and `trim` go to the source columns; `target` to the mapping; `ignore` becomes `preserve`. Item targets have no place in version 1 and are listed as not converted. |
| Junction plan (4f), version 2 | Source part with the junction member's two references as foreign keys. The plan has no mapping: the first referenced parent becomes the subject, marked as assumed for review, and every decision is `pending`. |
| Relation recipe (1c), version 2 | Not converted in version 1: its JSON Pointer keys need a JSON member kind. |

A conversion never drops a decision silently: anything without a place in
version 1 is listed in the conversion report. A repeated target keeps its
first column; later ones become `pending` and are listed too. Conversion
takes the members the earlier plan is bound to, after that plan's own review
accepted them. The earlier plan formats keep
working.

## Where recipes live

A recipe is stored in the batch's private directory and removed with the
batch until step 4m. Each check that passes and finishes its rehearsal, from
the CLI or Staff, replaces the stored recipe with its canonical bytes; a
refused recipe leaves the stored one in place. The stored file counts toward
the batch quota. Staff with import permission can download it from
`/equipe/acervo/importar/{id}/receita`; a stored file that is not a canonical
recipe is refused rather than offered. It holds
headers and decisions, never cell values, row numbers or counts; the
rehearsal report is separate and stays private.

## Out of scope for version 1

Items, holdings, several mapped members, Hubs, authorities, patrons, JSON
and SQL members, transformations other than `trim`, `null` and `separator`,
and any catalog write.
