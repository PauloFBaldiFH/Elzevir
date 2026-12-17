# Executable import recipe, version 1 (steps 4k and 4l)

Decision records: [ADR 0015](../../adr/0015-executable-import-recipe.md)
(the recipe) and [ADR 0016](../../adr/0016-recipe-catalog-write.md) (the
first catalog write).
Inference that feeds it: [structural inventory](structural-inventory.md),
phases 4a to 4j. Private batches: [universal import](universal-import-v4.md).

A recipe says what a staged source is and where each of its columns goes.
Step 4k proposes, checks, edits and rehearses recipes without writing to
the catalog. Step 4l writes the Works and Instances of a complete recipe,
as described in "Writing a recipe".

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

## Writing a recipe

Step 4l writes one Work and one Instance for each row of the subject
member.

1. **What can be written.** The recipe is `complete`, its subject member
   has a `primary_key`, and a rehearsal of the same `recipe_sha256` on the
   same batch revision is offerable (no invalid row, no blank or duplicate
   key, no other key violation). Anything else is refused before the
   catalog is read. The member is read from the source-set batch, by the
   digest the recipe names; a set captured for patrons or authorities is
   refused.
2. **Records.** Each row becomes a record through the same description
   mapping as the sheet form, so a recipe and a sheet profile with the same
   decisions build the same record. Only the native targets of version 1
   are written. `preserve` columns, columns of other members and rows of
   other members are not written; the preview and the confirmation give
   their counts and say that they are not kept once the batch ends
   (until step 4m).
3. **Row identity.** The row's identity is the batch origin, the system
   `tabular.key`, and an external id: the canonical JSON array of
   `[header, value]` pairs for the key columns, in key order, each value as
   the rehearsal reads it (after `trim`; a key value is never blank). It is
   stored in `import_identities` for the Instance the row creates or keeps.
4. **Matching.** A row with a known identity is never matched again by
   identifier. Other rows can be matched by ISBN or by ISSN when the recipe
   maps that identifier; the default is ISBN when mapped, then ISSN, then
   no matching. On a match, the default keeps the stored record and binds
   the row identity to it; "create anyway" creates a new record and binds
   the identity to the new one. A row whose identifier matches more than
   one stored Instance is refused; a page that holds a refused row cannot
   be confirmed, and choosing no matching writes those rows as new.
5. **Preview.** For each row the preview gives one outcome:
   - `new`: it will be created;
   - `imported`: its identity is known and every mapped property has the
     same values on the stored Work and Instance; nothing is written;
   - `differs`: its identity is known but a mapped property has other
     values on the stored record (a changed source or a later edit); the
     row number and the property names are listed, and nothing is written;
   - `matched`: an identifier match under the chosen rule; the default
     writes only the identity;
   - `refused`: the row cannot be written, with its number and reason.

   The preview also shows the first records as they will be written. It
   returns a stamp over the actor, batch, revision, `recipe_sha256`,
   member digest, matching choice, page and the catalog evidence it read
   for each row (identities, identifier candidates and the compared
   values).
6. **Confirmation.** Repeating the request with the stamp writes one page
   of at most 1,024 rows in one writer transaction: the new records, the
   identities and the cursor in `import_catalog_cursors`. The writer reads
   the evidence again and refuses the page, writing nothing, when it
   changed. The cursor's selection digest binds the batch, `recipe_sha256`
   and the matching choice; another recipe or choice after a committed page
   is refused. The next preview starts at the cursor.
7. **Access.** Previewing and confirming need the source inventory
   permission that staging needs and the cataloguing permission that table
   batches need. The confirmation records the actor in `audit_log`.
8. **CLI.** `elzevir import recipe --data-dir DIR --operator N --write ID
   REVISION FILE` prints the preview and its stamp as JSON; adding
   `--approve STAMP` confirms the page. `--match isbn|issn|none` sets the
   rule and `--create-anyway` creates a record on a match; both are part of
   what the stamp covers, so they are repeated with `--approve`. A review
   after the last page is refused. Without `--write` the command
   rehearses, as in step 4k.
9. **Staff.** The recipe page of an offerable recipe has a "Write to
   catalog" step with the matching choice, the outcome counts, the
   `differs` and `refused` rows, the first records and a confirmation
   button that carries the stamp. The matching choice and "create a new
   record even when one matches" are posted with the confirmation, so the
   stamp covers them as in the CLI. A page with `refused` rows offers no
   confirmation. After a page is written, the screen shows what it created
   and offers the review of the next page until the member is done. The
   route is `POST /equipe/acervo/importar/{id}/receita/gravar`.
10. **Search.** Created records are indexed like any catalog record and
    found by title and by identifier.

## Out of scope for version 1

Items, holdings, several mapped members, Hubs, authorities, patrons, JSON
and SQL members, transformations other than `trim`, `null` and `separator`,
updating a record that `differs`, and keeping `preserve` cells after the
batch ends.
