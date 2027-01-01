# Executable import recipe, versions 1 to 4 (steps 4k to 4n)

Decision records: [ADR 0015](../../adr/0015-executable-import-recipe.md)
(the recipe), [ADR 0016](../../adr/0016-recipe-catalog-write.md) (the
first catalog write) and
[ADR 0017](../../adr/0017-import-preserved-data-and-lineage.md) (preserved
cells, lineage and batch retention) and
[ADR 0018](../../adr/0018-recipe-items.md) (Items) and
[ADR 0019](../../adr/0019-recipe-links-by-role.md) (contributions, subjects
and places) and [ADR 0020](../../adr/0020-recipe-patrons.md) (patrons).
Inference that feeds it: [structural inventory](structural-inventory.md),
phases 4a to 4j. Private batches: [universal import](universal-import-v4.md).

A recipe says what a staged source is and where each of its columns goes.
Step 4k proposes, checks, edits and rehearses recipes without writing to
the catalog. Step 4l writes the Works and Instances of a complete recipe,
as described in "Writing a recipe". Step 4m keeps the `preserve` cells and
each record's import lineage, and gives staged batches a retention period,
as described in "Keeping preserved cells and lineage". Step 4n, increment 1,
adds the copies of each title, as described in "Writing items", and
increment 2 adds the contributions, subjects and place of publication of
each title, as described in "Writing links". Increment 3 adds patrons,
as described in "Writing patrons".

## Document

A recipe is one UTF-8 JSON object of at most 256 KiB, with these fields in
this order:

```json
{
  "recipe": "elzevir-import",
  "version": 1,
  "engine": {
    "evidence": 4,
    "detectors": "identifiers-8",
    "keys": 3,
    "thesaurus": 2,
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
  before interpretation. `clean` declares one cleaning step for the
  column's values ("Column diagnosis and declared cleaning"). All four are
  optional.
- `primary_key` is an ordered list of 1 to 8 distinct column positions.
  `foreign_keys` is a list of 1 to 64 references
  `{"columns": [...], "member": m, "key": [...]}`, each with the same number
  of distinct positions on both sides; `m` can be the member itself. Both
  are optional; an empty list is refused.
- `mapping.subject` is the member whose rows each describe one Work and one
  Instance. `mapping.columns` has exactly one decision per column of that
  member, in position order. A decision is a target from the list below,
  `preserve` (keep the cell only in the private original), `ignore`
  (leave the cell out of the record and of everything kept with it) or
  `pending`.

Targets are the description targets with a native Work or Instance
interpretation (`sheet::description_targets`). They include
`Instance.catalog.issn` and `Instance.catalog.doi`, which become executable
with this format (B-08), `Instance.catalog.ismn`, `Instance.catalog.lccn`,
`Instance.catalog.ean` and `Instance.catalog.oclc` (step 4o). Item and
Hub targets are refused in version 1. A target other than `preserve`,
`ignore` or `pending` appears at most once.

An ISSN, DOI or ISBN value must read as that identifier or the row is
refused. An ISMN, LCCN, EAN or OCLC value is written as the source gives
it, after the column's `trim` and `null` settings, with no check digit,
prefix or form check and no change of spelling (Paulo, 2026-12-18, for all
four). An OCLC value is stored under its own identifier kind, the OCLC
number, prefix or not. Search finds each by that spelling. None of them is
ever a matching rule.

The fields of the publication are targets too ("Fields of the
publication"). `mapping.fixed` gives an Item field the same value in every
copy, `mapping.leave_out` names the columns that leave a row out, and
`mapping.untitled` leaves out the rows without a title ("Values for every copy
and rows left out"). All are optional, stand after
`mapping.columns`, and are left out of the canonical form when empty.

Version 2 (step 4n) adds Items. A version 2 recipe is a version 1 recipe
with `"version": 2` and one of:

- `Item.catalog.*` targets in `mapping.columns`: the ten item fields of the
  sheet form (`barcode`, `inventory_number`, `home_branch`,
  `holding_branch`, `policy`, `call_number`, `location`, `collection`,
  `copy_number`, `price`), each at most once. Each subject row with any
  nonblank item cell describes one Item of its Instance, or one for each
  number of a cell when the column has a `separator` ("Values for every copy
  and rows left out", point 4).
- `mapping.items`, after `mapping.columns`:
  `{"member": m, "columns": [...]}`, with one decision per column of member
  `m` in position order. `m` is not the subject; it has a `primary_key` and
  exactly one foreign key whose `member` is the subject and whose `key` is
  the subject's `primary_key`. Each row of `m` describes one Item of the
  Instance its foreign key points to, so a title can have any number of
  copies. Its decisions are the ten `Item.catalog.*` targets, each at most
  once, `preserve`, `ignore` or `pending`.

A recipe uses one of the two, never both, and has at most one item member.
A version 1 recipe keeps its bytes and its `recipe_sha256`; a recipe with
Item targets or `items` must say version 2, and a version 2 recipe without
either is refused, so each recipe has one canonical form.

Version 3 (step 4n, increment 2) adds `mapping.links`, after
`mapping.columns` and `mapping.items`: a list of 1 to 16 link mappings,
described in "Writing links". A recipe with `links` must say
`"version": 3`, and a version 3 recipe without `links` is refused. A
version 3 recipe may also have Items, in either of the two forms above.
In a version 3 recipe a subject column can take the decision `link`: the
column is read only by the link mapping that names it.

`ignore` (Paulo, 2026-12-17) is the decision for a column nobody needs, or
one the personal data rule refuses to keep: its cells are not written into
the description, are not kept with the record as preserved cells, are not
read by the personal data rule, and do not count toward the write review's
preserved cells. They stay in the staged source until the batch is removed,
like every other cell, and they still count in the row's digest, so a source
row changed only in an ignored column says "changed in the source".

## Canonical form

The serializer writes the field order above with two-space indentation, one
object or array element per line, no optional field at its default (`null`
empty, no `separator`, `trim` false, no `clean`, no keys), and a final line feed. The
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

A version 2 recipe is also refused when its item member has no
`primary_key`, has no foreign key to the subject's `primary_key` or more
than one, or is the subject; or when Item targets appear in both
`mapping.columns` and `mapping.items`.

A version 3 recipe is also refused when a link mapping breaks a rule of
"Writing links", point 1 or 2, or when a subject column's decision is
`link` and no link mapping names it, or more than one does.

A version 4 recipe is also refused when `mapping.patrons` breaks a rule of
"Writing patrons", point 1 or 2.

A recipe that passes is `draft` while any decision, item decisions
and link mappings included, is `pending` or no column maps to `Work.title`, and `complete`
otherwise. A rehearsal reads
every row of the subject member once, as the phase 4g rehearsal does, and
counts valid, invalid and blank rows with the first failing logical row.
It also counts, per declared key and foreign key, duplicate and blank keys
and unresolved references. Violations are reported, never repaired. Only a
complete recipe with at least one valid row, no invalid row and no key
violation can be offered to step 4l.

The rehearsal reads only the members the recipe needs: the subject, every
member with a key and every referenced member, each once. In a version 2
recipe it also reads the item member and counts its valid, invalid and
blank rows the same way: an item row is invalid when a cell cannot take
its field (a price that is not an amount of money, a list on a field that
takes one value). When the Item targets are on the subject, the item rows
are the title rows with a nonblank Item cell, and a title row whose Item
cells are all missing counts as a blank item row (a title without a copy).
An invalid item row makes the recipe not offerable, and the personal data
rule reads the item member's `preserve` columns as it reads the subject's. Names of branches, policies, locations and collections
are read from the catalog only by the write preview, so the rehearsal does
not resolve them. An item row whose foreign key points to no subject row is
an unresolved reference, which makes the recipe not offerable. A key component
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
  incompatible and unmapped pairs stay evidence. A `candidate_with_orphans`
  pair (ADR 0022) is never preselected: the proposal lists it apart, with
  the child member and columns, the parent member and key, the orphan rows,
  the distinct orphan values, the child's nonblank rows and distinct values,
  and the first orphan row. Declaring it, and confirming that its orphan
  rows are left out, is the operator's explicit choice (see "References
  with orphans"). Child columns that are a
  candidate for more than one parent, and references past the limit of 64
  per member, are listed by position and not written. Child keys whose
  pairs are all `ambiguous` are listed as alternatives for the operator to
  choose from (see "Choosing among alternatives"). An inventory from
  another key discovery version is refused. A set captured for patrons gets
  a patron draft instead ("Writing patrons", point 13).
- **One table.** A set with one table has nothing to compare, so key
  discovery does not run on it and the draft comes from its header and from
  what the source declares.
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
  the recipe with its rehearsal as JSON. A set captured for authorities is
  refused, a set captured for patrons takes only a patron recipe (see
  "Writing patrons"), and the source set is not changed.
- **Reuse.** Given an earlier recipe and a new batch, a new draft keeps each
  decision whose member, position and header still match, and turns every
  other decision into `pending`. Both digests are shown. The new draft
  needs its own review.
- **Engine change.** A recipe refused only for its `engine` versions can be
  re-proposed with the same rule as reuse.

## Choosing among alternatives

Delivery 5a of [ADR 0036](../../adr/0036-import-step-5-review-and-binary-sources.md)
(Paulo, 2026-12-24). Key discovery leaves a reference `ambiguous` when
values alone cannot settle it: several parents hold the same small codes,
orphans are spread over many values, or every child value is used once.
The blind run of step 4p ended with six true references in that state,
each with the right parent among one to four alternatives. The proposal
puts those alternatives in front of the operator instead of leaving them
in the evidence.

1. **Which keys.** A child key (member and columns, in comparison order)
   gets alternatives when it has at least one `ambiguous` pair and no
   `candidate` or `candidate_with_orphans` pair. Its options are its
   `ambiguous` pairs, one per parent key, ordered by weight, highest
   first, then by parent member and key. Nothing is preselected and
   nothing is written into the draft. A key with exactly one option that
   is not `competing` is marked `sole` and listed before the others, in
   member and column order ([ADR 0037](../../adr/0037-competing-small-codes-and-one-to-one-references.md),
   rule 2): the operator sees it as one yes or no. `sole` puts a key first;
   it does not say the key is right. A one-to-one reference shows this way,
   since key discovery never proposes one on its own.
2. **What each option shows.** The parent member and key, `matched`,
   `orphans`, `orphan_values`, `weight`, `cardinality`, and whether parents
   `competing`; the key shows the child's nonblank rows and distinct values
   once. These are the inventory's own numbers; the proposal adds no score
   of its own.
3. **Choosing.** The operator may choose one option per child key. The
   proposal then writes it as a foreign key with `"chosen": "person"`:

   ```json
   {"columns": [3], "member": 2, "key": [1], "chosen": "person"}
   ```

   `chosen` is optional and takes only `person`. At its default it is left
   out of the canonical form, so a recipe without it keeps its bytes and
   its `recipe_sha256`, like `orphans`. It records who decided and changes
   nothing else: the rehearsal checks a chosen reference like any other,
   and with orphans it is a key violation unless the operator also confirms
   `"orphans": "leave_out"` within the review band ("References with
   orphans").
4. **Refusals.** Choosing a key or parent that was not offered, a second
   parent for a key already chosen, or a reference past the member's limit
   of foreign keys is refused, and the draft stays as it was. A draft that
   the choice would make invalid is refused the same way.
5. **CLI.** `elzevir import propose --data-dir DIR --operator N --subject K
   [--choose CHILD=PARENT ...] ID REVISION` proposes a catalog draft for a
   reviewable source set that is not captured for one class. Its members
   are the delimited members that are not a copy of an earlier one, in
   manifest order, each with the delimiter its first bytes show (as the
   patron proposal; a table whose first bytes show no delimiter takes no
   part). It runs key discovery for each of them against all the others,
   proposes the draft with `K` as the subject, applies each `--choose` in
   order and prints the source review with `positions` (the staged
   position of each proposal member) and `proposal` (the draft,
   `primary_candidates`, `unwritten`, `with_orphans` and `alternatives`,
   and what the source declares, when it does).
   Each side of a choice is `member:column[+column...]` in proposal
   numbering, for example `--choose 3:2=1:1`. A refused choice refuses the
   command. Nothing is stored or rehearsed: the operator edits the
   decisions and runs `elzevir import recipe` next. It needs the same
   permission as `import recipe`.
6. **Staff.** The source set page has a "Propose recipe" button
   (`POST /equipe/acervo/importar/{id}/receita/propor`, the source inventory
   permission, the form token and the current revision). The proposal page
   lists the tables with their proposal number, staged position and file
   name, a choice of the table that describes the titles (the first by
   default), the references in the draft and who decided each, the
   references with orphans, and one group of choices per key in doubt
   (`choose-{member}-{columns joined by +}`, empty to leave it undecided,
   or `{parent}:{key}`). "Propose again" posts the choices and runs the
   same command as the CLI; "Review this recipe" sends the draft to the
   recipe review. Names are table file names and column headers, never a
   cell. A repeated or unknown field, a malformed choice, more than 64
   choices or an option not offered refuses the form, and nothing is
   stored.
7. **Scope.** Key discovery, its weights and ADR 0022's bands do not change.

## Keys the source declares

Delivery 6a.4 of [ADR 0047](../../adr/0047-tables-of-a-dump-as-recipe-members.md)
(Paulo, 2026-12-25). A set made from tables of a dump keeps the primary and
foreign keys that the dump declares
([universal-import-v4.md](universal-import-v4.md#declared-keys-6a4)). The
catalog proposal uses them; a set of any other origin is proposed as before.

1. **Primary keys** go into the draft of each member that has one
   (`declared_primary` lists them). A key inferred from values is still only
   offered.
2. **Foreign keys** go into the draft as a `candidate` pair does, and
   `declared` lists them as the source's own, when key discovery proposes
   nothing for the same child columns or has the same parent among its
   `candidate` pairs. A declared key also settles columns that the values
   leave `ambiguous`, which are then not offered as alternatives. A reference
   of a table to itself and a key of several columns are written too.
3. **When they disagree.** If the `candidate` parents of the same columns do
   not include the declared one, or the source declares several parents for
   them, nothing is written. `disagreements` lists both sides, with the
   evidence of the inferred ones, and the operator can choose any of them as
   in "Choosing among alternatives", point 3.
4. **Checked like any other.** A dump can declare a key that its rows break
   (MyISAM tables, data loaded with the checks off), so the rehearsal checks
   declared keys as it checks all. A declared reference with orphans is
   written, stays listed in `with_orphans` when it is in the review band, and
   is a violation until the operator confirms it or takes it out.
5. **The recipe format does not change.** The draft carries no mark of who
   declared a key; `chosen` still only says that a person chose.
6. **Staff** shows the declared primary keys, says for each reference whether
   the dump, the values or the operator decided it, and offers the
   disagreements before the references in doubt.
7. **Not covered.** The proposal for a set captured for patrons does not read
   declared keys. A table with a single column shows no delimiter, takes no
   part in a proposal, and its keys go with it.

## Column diagnosis and declared cleaning

Delivery 5b of [ADR 0036](../../adr/0036-import-step-5-review-and-binary-sources.md)
(Paulo, 2026-12-24). The rehearsal says which rows a destination refuses
and gives the first one, but not which column refused it or how its values
are written. This section adds a diagnosis per column and a cleaning step
the operator can declare, both inside the recipe executor.

1. **The field.** A source column takes an optional `clean`, after `trim`,
   with one step from a closed list:

   ```json
   {"position": 2, "header": "ISBN", "clean": "identifier"}
   {"position": 5, "header": "Nascimento", "clean": {"date": "dmy"}}
   {"position": 10, "header": "titulo", "clean": "brackets"}
   ```

   Left out, it is not in the canonical form, so a recipe without it keeps
   its bytes and its `recipe_sha256`, like `orphans` and `chosen`. It needs
   no new recipe version: an engine without this section refuses the field
   as unknown. `trim` stays the field it was and counts as the third step.
2. **`identifier`** removes separators: spaces (no-break included), hyphens
   and dashes, and full stops. It applies to a value that, without them, is
   digits with an optional final `X`, and that starts with a digit and ends
   with a digit or `X`. Any other value stays as it was, so `10.1234/abc`,
   `(OCoLC)12345` and `M-2306-7118-7` are never rewritten.
3. **`date`** reads a full date in one declared order, `dmy`, `mdy` or
   `ymd`, and writes it as `YYYY-MM-DD`. The parts are separated by the
   same `/`, `-` or `.`; the day and the month have one or two digits and
   the year four. `ymd` also reads eight digits, `YYYYMMDD`. A value already
   written as `YYYY-MM-DD` reads the same under every order. A midnight time
   without a zone after the date (`00:00`, `00:00:00`, with zeros as the
   fraction) is dropped; another time, a two-digit year and a day that does
   not exist leave the value as it was.
   **`brackets`** takes away the angle brackets with which catalogs born in
   CDS/ISIS mark part of a text, and keeps every word: `<O> MITO` is read as
   `O MITO`. There the brackets hold the article that the title is not
   ordered by, and the terms to index one by one (indexing technique 2), as
   in `<CENSO><CRIANCAS>`. With `>` as the column's `separator` that cell
   gives the parts `<CENSO` and `<CRIANCAS`, and the step takes the bracket
   each one begins with. Without the step a value that begins with `<` is
   taken for a record in XML and refused. On a title, one bracket that opens
   it and holds one word also says where the title is ordered
   ([title-order.md](title-order.md), item 2), up to nine characters, so `O
   MITO` stands under M; a record already stored keeps its own. Of
   `<100=CEM> ANOS`, where ISIS shows the first text and orders by the
   second, `100 ANOS` is read; the second text stays only in the file, and
   the title is ordered by its number. The step leaves as it was, whole, a
   value where a bracket has no pair or stands inside another, and one whose
   brackets hold nothing, a quotation mark, a `/` at either end, or a `=`
   without a text on each side or with a space in the first: those are
   markup.
4. **Where it applies.** The step runs on each value after the `null`
   tokens and `separator`, wherever the executor reads the cell: a
   destination, a primary or foreign key, an item, a link or a patron
   field, in the rehearsal and in the write alike. A value the step cannot
   read is not refused by the step; its destination decides. The staged
   source does not change, `preserve` cells and the row's digest keep the
   text as read, and the personal data rule reads that text too. A step on
   a key column changes the row's identity (`external_id`), so a later
   import finds the same records only with the same step.
5. **What it fits.** On a column with a destination, `identifier` fits
   ISBN, ISSN, ISMN, EAN, OCLC, an Item's barcode and inventory number, and
   a patron's card number and CPF. It does not fit an LCCN, whose hyphen
   carries zeros. `date` fits a patron's date of birth and expiry and the
   literal properties of the Work and the Instance, and `brackets` fits
   those literal properties. Another pairing refuses
   the recipe, naming the member and column. A column without a destination
   takes any step, since a key can need one.
6. **The diagnosis.** The rehearsal, of a draft too, returns `columns`: one
   entry per column with a destination and per column of a declared key or
   reference, in member and position order. Wholly blank rows are left out.
   Each count comes with the first logical row, and an entry leaves out what
   is zero:
   - `member`, `position`, `target` (when the column has one), `clean` (when
     declared) and `required` (a title, a patron's card number or surname, a
     mapped branch or category, or a primary key column);
   - `values`: nonblank values, after `separator`;
   - `blank`: rows where the column has no value;
   - `spaced`: values with surrounding whitespace that the recipe keeps;
   - `refused`: values the destination cannot take, each looked at alone;
   - `several`: cells that give more than one value to a field that takes
     one;
   - `forms`: how the values are written, before cleaning. For identifier
     destinations and key columns: `plain`, `separated` (what `identifier`
     rewrites) or `other`. For date destinations and columns with a `date`
     step: `iso`, `day_first`, `month_first`, `day_or_month_first` (both
     read), `year_first` or `other`;
   - with a declared step, `cleaned` (values it rewrote), `refused_before`
     and `forms_after`, so the counts before and after are side by side;
   - without one, `steps`: each fitting step that would leave fewer refused
     values, with how many it would leave. It is arithmetic, not a choice:
     no step is preselected, and `dmy` and `mdy` can both be listed.

   A date of birth and an expiry are compared with the recipe's enrolment
   date when it has one. What only several rows or columns together refuse,
   such as a repeated key or card number, stays in the row counts. Link
   columns have their own counts per mapping ("Writing links", point 8) and
   appear here only when a key uses them. An entry never holds a cell or a
   header.
7. **CLI.** `elzevir import recipe` takes `--clean MEMBER:COLUMN=STEP`, any
   number of times, on a rehearsal: `STEP` is `none`, `trim`, `identifier`,
   `date-dmy`, `date-mdy`, `date-ymd` or `brackets`, and `none` takes both
   `trim` and `clean` away. The edited recipe is checked, rehearsed, stored and printed
   with its `columns` like one edited by hand. It is refused with `--write`,
   which takes the recipe as reviewed.
8. **Staff.** The recipe review lists the diagnosis per column, with the
   header for catalog columns, and a choice of step per column
   (`clean-{member}-{position}`, the CLI's names) that is applied and
   rehearsed again with the other decisions. The patron set page has the
   same list without headers.
9. **Scope.** No other step (text replacement, two-digit years, splitting a
   name) and no step proposed by the engine. Key discovery reads the staged
   values and does not see the step; the rehearsal checks each declared
   reference with it.

## Earlier plans

| Plan | Becomes |
|---|---|
| Field plan (4g), version 1 | Source part from the bound member's header; `targets` become mapping decisions one for one. ISSN and DOI become executable. |
| Sheet profile, version 1 | One member; `header` and `trim` go to the source columns; `target` to the mapping; `ignore` stays `ignore`. Item targets make the result a version 2 recipe with the Item targets in `mapping.columns`. |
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
batch; once a page is written, the import activity keeps its
`recipe_sha256` (see "Keeping preserved cells and lineage"). Each check that passes and finishes its rehearsal, from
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
   refused (patrons are written as described in "Writing patrons").
2. **Records.** Each row becomes a record through the same description
   mapping as the sheet form, so a recipe and a sheet profile with the same
   decisions build the same record. Only the native targets of version 1
   are written. `preserve` cells are kept with the record, as described in
   "Keeping preserved cells and lineage". Members other than the subject,
   the item member (see "Writing items") and the members a link mapping
   reads (see "Writing links") are not written; the preview
   and the confirmation give their counts and say that they are not kept
   once the batch ends.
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
   Rows of the source are matched with each other in the same way
   ([ADR 0048](../../adr/0048-confirming-a-whole-recipe-import.md), item 4):
   a row whose identifier an earlier row already brought is `matched` to the
   record of that row, and its copies go there. Which titles share a record
   does not depend on where a page ends. A row that shares its identifiers
   with two records, stored or created by earlier rows, is refused. "Create
   anyway" gives each row its own record, and the records that this import
   created never make a row ambiguous.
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
11. **What a page reads (6b).** The first preview of a member reads the
    whole source set, checks every member's SHA-256, and rehearses the
    recipe; a recipe that is not offerable goes no further. It then keeps
    beside the batch that the recipe was offerable, how many data rows the
    member has, and the place and SHA-256 of each block of 1,024 rows. A
    later preview or confirmation reads only the blocks its page needs and
    refuses the page when their digests differ, so the bytes written are
    still the bytes rehearsed. What is kept names the set, the recipe
    (whose digest covers the engine and every member), the member and the
    Elzevir version; any difference reads and rehearses everything again.
    It holds no cell of the source, counts against the staging quota and is
    removed with the batch. Without it, each page of a member of a million
    rows would read the million rows again
    ([measurements](../../evidence/import-v4/scale/README.md)).

## Reviewing everything at once

Delivery 2 of [ADR 0048](../../adr/0048-confirming-a-whole-recipe-import.md):
one review of every row that is still to be written. It writes nothing in the
catalog.

1. **What it covers.** The rows from the cursor to the end of the member,
   page by page, with the rules of "Writing a recipe". Each page is decided
   with the pages before it in mind: a row that shares an identifier with a
   row of an earlier page is `matched`, and a copy whose barcode or key was
   already seen is refused, as they would be with those pages written. The
   counts are therefore the sum of what the pages then do, if nothing else
   changes the catalog meanwhile.
2. **What it answers.** The counts of a page, added up, for titles, copies
   and links; the preserved columns with their cells, and the members that
   are not kept; the first records; and ten more, `spread`, the first new
   record after the middle of each tenth of the rows.
3. **Lists.** The titles and the copies that differ or are refused, and the
   rows left out because they have no usable title, all of
   them, by number and reason and never with cells. An answer shows 100 of
   each list. `listed_from` says how many come before those shown.
4. **What is kept.** The sum and the lists stay beside the batch, so
   further rows are shown without reading the source again. They name the
   question: person, batch and revision, recipe, member, matching choice,
   the choice for Items without a barcode, and first row. Another question,
   or another version of Elzevir, is reviewed again. The next review takes
   the place of the last one. The sum holds the records shown, which are
   cells of the source, so it counts against the staging quota and is
   removed with the batch. A review that was interrupted leaves nothing to
   show.
5. **Stamp.** It covers the question and the outcome of every row and copy.
   The confirmation takes it (next section).
6. **CLI.** `elzevir import recipe --write --all ...` reviews everything and
   prints it as JSON. `--listed-from 100` with the same options prints the
   rows after the first hundred of each list. `--all` cannot go with
   `--patrons`: patrons stay page by page.
7. **Staff.** The recipe page, and the page that follows a written one, have
   the button "Review all the titles left" beside the review of the next
   page (`POST /equipe/acervo/importar/{id}/receita/conferir`). It needs the
   same permissions as writing. The review goes on in the server whether or
   not the browser waits for it, and there is one at a time for each batch.
   The button waits five seconds for it; then its page,
   `GET /equipe/acervo/importar/{id}/receita/conferencia`, shows how many
   rows were gone through and is read again every three seconds until the
   review ends. The page shows what point 2 lists, the day of the last
   automatic backup, that an import can be undone by its number, and the
   lists 100 at a time (`?pagina=2`). With a refused title or copy it says
   how many there are and that the recipe or the matching has to change;
   otherwise, that every row can be written. It offers the review of the
   next page, and, when every row can be written, the confirmation of the
   next section. A review that stopped midway, and one that no longer says what
   is left because rows were written or the set changed, say so. The
   template shows titles of the source, never the cells of a listed row.

## Confirming everything at once

Delivery 3 of [ADR 0048](../../adr/0048-confirming-a-whole-recipe-import.md),
items 5 to 12, on the command line, and delivery 4, the same in Staff.

1. **What is confirmed.** The last review of everything, by its stamp, by the
   person who made it, while the set, the recipe, the matching and the first
   row are those it answers for. A review with a refused title or copy
   cannot be confirmed. The confirmation is kept in `recipe_confirmations`
   with who gave it, when, the first row and the total, and the audit log
   has `recipe.confirm`.
2. **Parts.** The rows are written in parts of at most 64 titles. A part is
   what a page is: one transaction with its records, copies, identities,
   lineage and cursor, and it also carries how far the confirmation went.
   The next part is sent only after the answer to the one before, so the
   desk is served between two of them. The whole has one import number and
   one activity. A part also goes past the rows the recipe leaves out
   around its titles, so the cursor counts every data row; a page whose rows
   are all left out moves the cursor alone.
3. **Each row is judged again** in the transaction that writes it, against
   what the review said of it:

   | The review said | Now it is | What happens |
   | --- | --- | --- |
   | new | matched, imported or different | It follows the rule of what it is, and is listed |
   | imported, matched or different | another of these | The same |
   | one of these | new, because its record was deleted | The import stops before that part |
   | anything | refused | The import stops before that part |

   The same holds for each copy. What the review said of each row is kept
   beside the batch, a letter for the title and one for each copy, and its
   digest is checked before the first part.
4. **What stops it.** A row, as above: the confirmation keeps which row and
   why, its stamp is no longer good, and the rest is reviewed and confirmed
   again. Anything else (a full disk, a lost permission, the end of the
   process) leaves the confirmation as it was after the last part.
5. **Going on.** The same command with the same stamp goes on where it
   stopped, for the same person. Nothing starts again by itself. Repeating
   it after the end writes nothing and gives the same report.
6. **Report.** The confirmation, how it stands, the number of the import, how
   many titles and copies were not what the review said, and the first
   hundred of them by row.
7. **CLI.** `elzevir import recipe --write --all --approve STAMP ...` writes
   everything, says on the standard error every ten seconds how far it is,
   and prints the report as JSON at the end. It fails when a row stopped the
   import. The commands of the desk are not blocked, but no other source set
   can be reviewed while it runs.
8. **Staff.** The page of a review that can be confirmed has one button that
   writes everything and says how many records it creates
   (`POST /equipe/acervo/importar/{id}/receita/confirmar`). It asks for the
   permissions of writing and takes the stamp shown; without a stamp, or
   with another one, nothing is written. The writing goes on in the server
   whether or not the browser waits for it. Its page is the review's own,
   shows how many titles were written, and is read again every three seconds
   until the end. "Stop" (`POST .../receita/parar`, same permissions) holds
   the import before its next part: what was written stays, and "Go on"
   continues with the same stamp. After a stop by the process itself the page
   says so and offers the same button; after a row that stopped it, the page
   names the row and offers the review of what is left. At the end it shows
   the report of point 6 with a link to the import, the changed rows 100 at
   a time.
   **8a. The way back to it** (audit of rules, BIB-14). While a confirmed
   import has more to write, the list of the batches, the page of the set and
   the [page of the import](undoing-an-import.md), item 30, say how many
   titles were written of how many there are and lead to this page. On the
   page of the import only who confirmed it has the link; anyone else reads
   that it is theirs to go on with, and once the server deleted the file,
   that the rest comes only by sending it again. When it ends, or is undone,
   all three are as before. Without them, who closed the browser when the
   server stopped read "Awaiting review" and was offered only the undoing.
9. **Undoing** takes the number of the import, as with pages
   ([undoing an import](undoing-an-import.md)), also when it stopped midway.
10. **Migration.** It adds `recipe_confirmations` and
   `recipe_confirmation_changes`.

## When something fails

What a library can count on while a recipe is being written (6c). Each line
has a test in `crates/elzevir/tests/import_recipe_operation_cli.rs`.

1. **The command or the machine stops in the middle of a page.** A page is
   one transaction with its cursor, so it is whole or absent. The next
   review starts at the first row that was not written. Nothing is written
   twice.
2. **The disk fills up.** The page is refused and nothing of it is written.
   With room again, the same review can be confirmed.
3. **An older backup is restored in the same library.** The staged set is
   not part of a backup and stays where it was, and the cursor goes back
   with the catalog. The import goes on from the page the backup had.
4. **The backup is restored on another machine.** The staged set is not
   there. Staging the same files again makes a set with another number, and
   its pages start from the first. Titles already in the backup are
   recognized by their keys and counted as `imported`, so the pages only
   write what is missing. The origin has to be written the same way, since
   it is part of a title's identity.
5. **A confirmation of everything stops midway,** because the process ended
   or the disk filled up. The parts written are whole, and the same command
   goes on after them.
6. **An older backup is restored in the same library after a confirmation of
   everything.** The confirmation goes back with the catalog, and the same
   command goes on from the part the backup had, or starts it when the
   backup is from before.

## Writing items

Step 4n, increment 1, writes the Items of a version 2 recipe with their
titles, in the same pages and the same writer transactions as "Writing a
recipe".

1. **Same item rules as the sheet form.** Each item row goes through the
   sheet form's item code for the same ten fields. Branches, circulation
   policies, shelving locations and collections are named by the readable
   name of a record staff created; an unknown or ambiguous name refuses the
   item row, and nothing is created. The recipe holds what the library
   typed, never a code list. A barcode already on another Item, in the
   catalog or earlier in the batch, refuses the row. A row without a
   barcode is refused unless staff accept Items without one; that choice is
   part of what the stamp covers, as the matching choice is.
2. **Item identity.** An item row's identity is the batch origin, the
   system `tabular.key` and the canonical JSON array of `[header, value]`
   pairs of its key columns, as for a title row. When the Item targets are
   on the subject member the key is the subject's `primary_key`, with the
   copy's number added for the second copy of a row and the next ones
   ("Values for every copy and rows left out", point 4); otherwise
   it is the item member's own. The identity is stored in `item_origins`.
3. **Outcomes.** Each item row gets one outcome, listed under its title's:
   - `new`: no identity; it will be created on the Instance its title row
     creates, keeps or matches;
   - `imported`: its identity is known and every mapped field has the same
     value on the stored Item; nothing is written;
   - `differs`: its identity is known but a mapped field has another value
     on the stored Item; the row number and the field names are listed, and
     nothing is written;
   - `matched`: no identity, and its barcode belongs to an Item of the same
     Instance; only the identity is written;
   - `refused`: with its row number and reason, for example a barcode that
     belongs to an Item of another Instance, an Item whose stored identity
     is on another Instance, or a title row that is itself refused.

   An Item never moves to another Instance, and a copy missing from a later
   export is not deleted. A title row whose outcome is `imported` or
   `differs` can still have `new` and `matched` copies, which are written.
4. **Pages.** A page is at most 1,024 title rows, with all their copies,
   and at most 8,192 Items. A page ends before the title row whose copies
   would pass 8,192 Items; a title row with more than 8,192 copies is
   refused with the reason `too_many_copies`. A page with a refused title
   or item row cannot be confirmed. The stamp
   also covers the item member's digest, the barcode choice and the catalog
   evidence read for each item row (identities, barcodes and compared
   values); the writer refuses the page, writing nothing, when it changed.
5. **Reading copies by title.** When the Item targets are on another member,
   the first write preview reads that member once and groups its rows by
   the foreign key into an index beside the batch, spilling to disk within
   the 1 GB per analysis of key discovery (ADR 0014). Later pages read their
   copies from the index, which goes with the batch, counts against its
   staging quota and is removed with it. The index records the digests of
   the recipe, the subject member and the item member, and is rebuilt when
   any of them differs, since the recipe's `null` and `trim` rules shape
   the keys. A copy whose key refers to no title, or a subject key that
   repeats, refuses the page. A page reads each title's copies in member
   order and holds at most twice the page limit of copies in memory.
6. **Preserved item cells and lineage.** When the Item targets are on the
   subject member, its `preserve` cells are the title row's, as in step 4m.
   On another member, each item row that is `new` or `matched` gets a row in
   `import_source_rows` under its Instance, with the system
   `tabular.item-key`, the item identity as external id, the SHA-256 of the
   item row as read and its preserved cells. A source row left by an earlier
   import of the same identity on that Instance, whose Item was deleted
   since, is replaced. The "Import origin" panel,
   the field 887 export, retention and the personal data rule cover these
   rows without change; the personal data rule reads `preserve` columns of
   the item member the same way.
7. **Preview and confirmation.** Both give the item counts by outcome,
   the `differs` and `refused` item rows, and the first Items as they will
   be written, under their titles. The CLI adds `--without-barcode`, which
   the stamp covers and `--approve` repeats; its JSON adds the item
   outcomes beside the title outcomes. Staff adds an "Items" part to the
   recipe page, with the item member's columns and their destinations
   (editable like the subject's) and the rehearsal's item row counts, and
   the write step shows the item counts, the `differs` and `refused` item
   rows with the reason, and a checkbox to accept Items without a barcode.
   The checkbox is carried with the confirmation, so the stamp covers it;
   while the page is not written, the Items part offers to review the same
   page again with the other choice.
8. **Search.** Created Items are indexed like any Item: staff search finds
   them by barcode and the OPAC shows them on their record.

## Fields of the publication

`X-04`, second part. A recipe wrote a publisher or a date nowhere: the
generated BIBFRAME model has them only as structured statements. Seven
targets take plain text, each at most once:

| Target | Where it goes |
|---|---|
| `Instance.catalog.subtitle` | after the title of the Instance, or of the Work when no column gives one, joined by ` : ` as MARC `245 $b` is |
| `Instance.catalog.place` | the place of publication |
| `Instance.catalog.publisher` | the publisher |
| `Instance.catalog.date` | the date of publication, as written |
| `Instance.catalog.extent` | the physical description, as written |
| `Work.catalog.ddc` | the classification of the Work, with the scheme `ddc` |
| `Work.catalog.udc` | the same with the scheme `udc`; beside a Dewey number, a `bf:ClassificationUdc` of the Work |

A value that starts with `[`, such as `[1998?]`, is text here, and in any
other target that takes text (`universal-import.md`); a JSON list of objects
still needs its own mapping there. The Dewey
number is the main one when a row has both, as in a MARC record. The write
review compares each target with the stored record like any other. Generic
column names (`Editora`, `Year`) get no suggestion yet: that needs a new
version of the header thesaurus.

## Values for every copy and rows left out

1. **`mapping.fixed`** is an object from `Item.catalog.home_branch`,
   `holding_branch`, `policy`, `location` or `collection` to a name of at
   most 256 bytes. A small system has one library and no column for it, and
   an Item needs a branch and a policy. The value goes to each copy the
   columns describe and makes no copy by itself. It is refused for a field a
   column gives, and in a recipe without Items. The name is resolved as a
   cell is, so an unknown one refuses the copy in the write review.
   - **Chosen in the recipe review.** In a recipe with Items the review has a
     list of the library's branches and one of its circulation policies, and
     says when the copies still lack one. None is preselected. The branch
     chosen fills `home_branch` and `holding_branch`. In a catalog of one
     table the columns of the titles offer the `Item.catalog.*` destinations
     too, and the lists appear once a column describes the copy.
   - A library just installed has no branch and no policy. The review says
     so and opens the registries where they are created in another tab, so
     that the recipe stays on the screen.
   - A list is not shown for what a column gives to each copy. A column
     chosen for a field that had a single value takes its place, and a recipe
     whose last Item column is taken away keeps no value.
   - What the lists show, sent back, changes nothing: two different branches
     written by hand stay, and a name this library does not have stays on the
     list until another is chosen.
   - Location and collection are still written in the recipe file.
2. **`mapping.leave_out`** lists 1 to 8 columns of the subject, in order. A
   row with a value in any of them is not written, and is not checked beyond
   its keys. The rehearsal and each page count these rows apart
   (`left_out`), on the screen as "Rows left out by the recipe". A row left
   out has no copy and no link; the links of a junction table that point to
   it still count in the rehearsal. The title and the key cannot be listed,
   nor can a recipe with an item member use it, since the copies of such a
   title would disappear without a word.
3. **`mapping.untitled`** takes only `"leave_out"`: a row without a usable
   title is not written. Old catalogs have a few of them: of the 11,754
   records of a real CDS/ISIS catalog, 80 have a blank title or an error
   message of the program in its place. One of them made the whole recipe not
   offerable, and the only way on was to edit the file.
   - **Which rows.** Not wholly blank, without a value in a `leave_out`
     column, and whose title cell, cleaned and read as the recipe says, is
     blank (`blank`) or is refused by the title when looked at alone
     (`refused`). A row with a usable title and another value that is refused
     is still an invalid row: that is repaired in the recipe, by a cleaning
     step or another destination.
   - **A choice, never a default.** Without the field such a row is invalid
     and the recipe is not offerable, as before. This keeps point 3 of
     [ADR 0048](../../adr/0048-confirming-a-whole-recipe-import.md): nothing
     is skipped by itself, and "a row left out has to be a choice made in the
     recipe, as with orphan references".
   - **The rehearsal** reports `untitled` with the `blank` and `refused` rows
     and the `first` one, whether or not the choice was made; it is absent
     when there is none. With the choice the rows count in `left_out` and not
     in `invalid`. Their keys are still checked.
   - **The list.** Each page, and the review of everything, lists every such
     row in `untitled` by number and reason, never with cells, and counts
     them in `counts.untitled`, which is part of `counts.left_out`. The review
     of everything keeps the list like its other four, 100 to an answer. The
     page of a confirmed import shows the same list.
   - **No share limit.** Orphan references stop at 5% because past it the
     reference is probably wrong. Here a wrong title column is seen in the
     titles the review shows, and in a small library one record in ten may
     lack its title. The count stands beside the choice and in the review.
   - **Staff.** The recipe review offers the choice when there is such a row,
     or when the recipe has made it: "Stop the import until they have a
     title", or "Leave them out and list them".
   - **Limits.** Refused in a recipe with an item member, for the reason of
     point 2. A copy described on the row itself is not written either, and a
     link of a junction table that points to the row still counts in the
     rehearsal. At its default the field is left out of the canonical form,
     so a recipe without it keeps its bytes and its `recipe_sha256`.

4. **Several copies in a row.** Old catalogs of one table write the numbers
   of all the copies of a title in one cell, such as `1511 - 1512`. In a
   recipe whose Items are on the subject, a `separator` on the column of
   `Item.catalog.barcode` or `Item.catalog.inventory_number` makes one copy
   for each number. In a real catalog one title in five has such a cell.
   - **The other fields** go to every copy of the row: a call number in
     another column, and the values of `fixed`. Each has one value, as
     before.
   - **One column numbers.** With a separator on both columns the barcode
     numbers the copies, and a row with two inventory numbers is invalid. On
     an item member, where each row is a copy, and on any other Item column,
     a cell with several values is still invalid.
   - **The same number twice** in a cell is one copy, and the spaces around
     a number are not part of it, even without `trim`. A cell with no number
     leaves one copy when another Item column has a value, and none
     otherwise.
   - **Identity.** The first copy has the identity of its title row, as the
     only copy of a row has. Each of the others adds the header and its
     number to it. So a catalog imported before its column had a separator
     is not doubled when it is imported again with one: the first copy is
     `differs`, listed and not changed, and the others are `new`. The limit
     is that the first number taken out of the source later makes the next
     one the first, which is then also listed as `differs`.
   - **Counts.** The rehearsal reports `items.copies`, the copies its valid
     rows describe, and the page "Copies described". Without such a column
     the field is absent. A page still has at most 8,192 copies, and a row
     with more is refused with `too_many_copies`.
   - Nothing is proposed: the separator is the person's choice, made in the
     recipe review beside the destination of the column.

## Tables Elzevir knows

A system with one fixed database has the same tables in every library.
When a set has the table of titles of Biblioteca Fácil
([5d](universal-import-v4.md#biblioteca-fácil-backup-5d)), known by the names
of three of its columns, the proposal fills in the decisions. It takes that
table as the subject unless another is asked for. The result is a draft like
any other, reviewed and changed as one, and says so (`known`).

| In Biblioteca Fácil | In Elzevir |
|---|---|
| `T09_TITULO`, `T09_SUBTITULO` | title and subtitle |
| `T09_EDICAO`, `T09_ANOEDICAO2`, `T09_PAGINAS` | edition, date, extent |
| `T09_ISBN` | ISBN, joined when it has hyphens |
| `T09_CDD`, `T09_CDU` | classifications |
| `T06_EDITORA`, `T06_LOCALIZACAO` | publisher and place |
| `T05_AUTOR`, through `T10_AUAC` | contributors, persons, the first as the main entry; the system has no kind and no role |
| `T09_PALAVRAS1` to `5` | subjects taken from no list |
| `T09_OBS1`, `T09_OBS2` | notes for staff |
| `T07_CLASSIFICACAO`, `T08_TIPOITEM`, `T14_IDIOMA` | notes for staff, with what each one is |
| `T09_TOMBO`, `T09_EXEMPLAR` | inventory number and copy number |
| `T09_EXCLUSAO`, `T09_BAIXA` | a title with a date in either is left out |
| any other column of the titles | kept with the record |

1. **Copies.** The backup names no branch and no policy. The operator chooses
   both by name (`--branch` and `--policy`, or two lists on the proposal
   page). The page chooses for a library with one of each. Without them the
   draft writes no copy and says so. The system has no barcode, so the write
   asks to accept Items without one.
2. **What is missing from the set** is left out of the draft: a set without
   `T06_EDIT` gives no publisher.
3. **Not brought:** the index of a title (`T12_INDC`), loans, holds, patrons
   and users. The proposal page says so.
4. **One row, one title.** The system has one row for each copy, with its
   inventory number, so two copies of a book are two rows and become two
   records. Rows with the same ISBN are joined when the write matches by
   ISBN.
5. **A value in the wrong place.** A word where the ISBN goes refuses the
   title, as in any recipe. The operator adds it to `null` or keeps the
   column. The sample has two such titles.

## Writing links

Step 4n, increment 2, writes the contributions, subjects and place of
publication of each title of a version 3 recipe, in the same pages and the
same writer transactions as "Writing a recipe" (Paulo approved ADR 0019 on
2026-12-17).

Links on the subject member are read from the title's own row; the N:1 and
N:N shapes are read from the link index of point 7.

1. **Link mappings.** Each entry of `mapping.links` has these fields, in
   this order:

   ```json
   {"role": "contribution", "member": 3, "via": 4, "heading": 2,
    "kind": {"member": 3, "column": 3, "values": {"p": "person", "c": "organization"}},
    "relator": {"member": 4, "column": 3},
    "identifier": {"member": 3, "column": 4},
    "primary": true}
   ```

   - `role` is `contribution`, `subject`, `place`, `publisher` or `note`.
   - `member` holds the headings and `heading` is the position of their
     column. `via` is optional and names a junction member (point 2).
   - `kind`: for `contribution`, an agent kind (`person`, `organization`,
     `meeting` or `family`), or a column with a map of 1 to 64 values, each
     of at most 64 bytes, to agent kinds; a value is looked up after the
     column's `trim` and `null` rules. For `subject`, a subject kind
     (`topic`, `place`, `person`, `title`, `genre_form`, `temporal`,
     `organization`, `meeting` or `family`). The other roles take no kind.
   - `thesaurus` (only `subject`): a code of 1 to 32 ASCII letters, digits
     or `-`, such as `lcsh` or `local`; or `"uncontrolled": true` instead.
     A subject mapping with neither is `pending`: the recipe is `draft`
     until staff state it. There is no default.
   - `relator` (only `contribution`, optional): a code of the LC relator
     list, such as `aut`, for every link, or a column.
   - `identifier` (`contribution` and `subject`, optional): a column holding
     one IRI or control number per heading.
   - `primary` (only `contribution`, optional, at most one mapping): the
     first link this mapping gives a title is its main entry.
   - `label` (only `note`, optional): 1 to 64 characters written before each
     note, followed by `: `.

   A column named in `kind`, `relator` or `identifier` is on `member` or on
   `via`. The `kind` map is written with its keys in byte order. Optional
   fields at their default are left out of the canonical form.
2. **Shapes.** A mapping is refused unless it has one of three shapes:
   - **on the subject member**: `member` is the subject and there is no
     `via`. Each column it names has the decision `link` in
     `mapping.columns`, and each of those columns is named by one mapping
     only;
   - **N:1**: `member` is another member with a `primary_key`, the subject
     has exactly one foreign key whose `key` is that `primary_key`, and
     there is no `via`;
   - **N:N**: `member` is another member with a `primary_key`, and `via` is
     a third member with exactly one foreign key to the subject's
     `primary_key` and exactly one to `member`'s.

   A member other than the subject and the item member can serve several
   mappings. Its columns not named by a mapping are left out, like
   `ignore`; `preserve` is not available there.
3. **Reading the links of a title.** On the subject member, each non-blank
   part of the heading cell, split by the column's `separator` when it has
   one, is one link, in order; a `kind`, `relator` or `identifier` column
   on the subject gives its part at the same place, or its one value to
   every part. N:1 gives the one row the foreign key points to; a blank
   reference gives no link. N:N gives one link per row of `via` whose
   subject key is the title's, in the order of `via`'s rows. A blank
   heading gives no link and is counted.
4. **What a link becomes.** After the column's `trim` and `null` rules, a
   heading goes through the clean-up MARC import applies to a heading
   before it links it.
   - A `contribution` link becomes a `NewContribution` of the row's record,
     in mapping order then link order. A relator value whose lowercase form
     is on the LC relator list is the code, and the value as written is
     kept as the relator term when it says more, as MARC `$e` is read; any
     other value is kept as the term.
   - A `subject` link becomes a `NewSubject` with the mapping's kind and
     thesaurus, or marked uncontrolled.
   - A `place` link becomes the Instance's place of publication; several
     are joined with ` ; ` in order, as MARC `260`/`264` `$a` are.
   - A `publisher` link becomes its publisher; several are joined with
     ` : `, as MARC `$b` is.
   - A `note` link becomes a general note of the Instance that only staff
     see, with the punctuation it had.
   - An identifier is passed as a MARC `$0` is (an authority record link).

   The store links each heading through the path every import uses: first
   by identifiers, then by an agent or subject already beside the same
   Work, then by kind, heading and identity. Nothing else resolves a
   heading or creates an authority row.
5. **Refused link rows.** A link row is refused, with its member, row number
   and reason, when its `kind` value is not in the map (`unknown_kind`), a
   reference points to no row (`dangling_reference`), its identifier is
   neither an `http` or `https` IRI nor a control number of at most 64
   printable characters (`bad_identifier`), a `kind`, `relator` or
   `identifier` cell gives values it cannot pair with the headings (on the
   subject member, a number of parts other than one or the heading's;
   elsewhere, more than one value, or more than one heading in the row)
   (`unpaired`), or the catalog command would refuse the heading
   (`heading`): its identifiers point, in the recipe's origin, to an
   authority of another kind or to more than one authority. The write
   preview checks the headings of each title it would create, names the
   row that holds the refused heading (the subject row, or the row of the
   authority member) and lists the title as refused rather than failing the
   page. A title with a
   refused link row is refused, and a page with a refused title cannot be
   confirmed.
6. **Outcomes.** Links are part of the record the write preview compares.
   A title already imported is `imported` only when its stored
   contributions (heading, kind, relator and main entry, in order), its
   subjects (heading, kind and thesaurus, in order) and its place read the
   same as the links; otherwise it is `differs`, naming `contribution`,
   `subject` or `place`, and nothing is written. A `matched` title keeps
   the stored record and gets no links. A `new` title is written with its
   links.
7. **Pages and the link index.** A title with more than 512 links over all
   mappings is refused with the reason `too_many_links`. A page is at most
   1,024 titles and ends before the title whose links would pass 16,384.
   Links of the N:1 and N:N shapes are read through a link index beside the
   batch, built by the first write preview as the item index is (one pass
   over each member it reads, spilling within the 1 GB per analysis of ADR
   0014, less what the item index took in the same preview). Authority rows
   meet the references to them by mapping and authority key, the first row
   standing for a repeated key as in the rehearsal; a junction row then
   meets its title by the subject's key, and a junction row whose title is
   not in the subject links nothing (the rehearsal counts it as
   `dangling_reference`). A reference whose authority row is missing is
   kept, so the title is refused with `dangling_reference`. A page reads
   the link rows of its titles in order until the next title would pass
   16,384 rows, and ends before that title. The index records the digests
   of the recipe and of every member it read, goes with the batch, counts
   against its staging quota, and is rebuilt when a digest differs. The
   stamp also covers the digest of every link member and the catalog
   evidence read for each title's links; the writer refuses the page,
   writing nothing, when it changed.
8. **Rehearsal.** The rehearsal also checks each link mapping against the
   members, and counts per mapping the link rows, blank headings and
   refused link rows, with the first refused row. A refused link row, or a
   relator column value it cannot read (`unpaired`), makes the recipe not
   offerable. Catalog evidence is read only by the write preview, so the
   rehearsal never gives the reason `heading`.
   - The rehearsal lists `links`, one entry per mapping in order, with
     `index`, `links` (links the mapping gives), `blank`, `refused` and
     `first_refused` (member, row and reason). A recipe without link
     mappings has no `links`.
   - On the subject member a link row is one heading part, at the subject
     row. For N:1 it is one subject row with a reference: a reference to no
     row is refused at the subject row, and a refused authority row is
     refused at its own row, once for each title that points to it. For
     N:N it is one row of `via` whose two references are not blank: a
     reference to no row is refused at the `via` row, and so is a `kind`,
     `relator` or `identifier` cell of `via`.
   - The first refused row is the first in the order the titles' links
     are read (subject rows for the first two shapes, `via` rows for N:N).
   - Authority rows and junction rows count toward the rehearsal's bound on
     key tuples held in memory.
9. **Preview, CLI and Staff.** The CLI preview and its JSON add, per
   mapping, the link counts and the first links of the page under their
   titles. The review's `links` lists each mapping by its place in
   `mapping.links`, counted from 1, with the number of links that the page's
   titles carry for it; a refused title adds none, and the list is left out
   when the recipe has no links. Staff adds a "Links" part to the recipe page, listing each
   mapping with its role, shape, member and columns, and the decision
   `link` for subject columns; mappings on the title's own row can be
   chosen there (point 11), and the others are added and changed in the
   recipe text. The write step shows the link counts and the titles that
   `differs` or are refused for a link, with the reason.
10. **Search and export.** Written contributions and subjects are indexed
    as any record's: staff and OPAC search find a title by an author or
    subject it got from a recipe, and MARC export writes them as 1XX, 7XX
    and 6XX, and the place in `$a` of the publication field (`260` or
    `264`).
11. **Choosing a link on the screen.** In a catalog of one table, such as
    one that comes from CDS/ISIS, the authors and the subjects are columns of
    the title's own row. The destination of such a column is chosen in the
    recipe review with every other destination, by a name:

    | Name | What the column gives |
    | --- | --- |
    | `link.main.K` | contributions of agent kind `K`, the first one the main entry |
    | `link.contribution.K` | contributions of agent kind `K` |
    | `link.subject.K.L` | subjects of kind `K` from list `L`: a thesaurus code such as `local`, or `uncontrolled` |
    | `link.subject.K` | the same with the list still to be decided: the recipe stays a draft |
    | `link.place`, `link.publisher`, `link.note` | the place, the publisher or a staff note |

    - The names are a way to write a link mapping, not a part of the format:
      the recipe keeps the mapping and the decision `link`. Choosing one
      makes the mapping, and the recipe takes the version that holds it;
      another destination takes the mapping away.
    - A mapping that says more than a name can (a relator, an identifier
      column, a column of kinds, a label) is shown as `link`, and `link` sent
      back keeps it as it is. Another destination in its place replaces it,
      and the other columns it read become `pending`, never dropped silently.
    - There is no default: the list of a subject is always the person's
      choice, and nothing proposes that a column is an author.
    - **Separator.** Beside the destination, each subject column has the
      character that separates several values in a cell (`separator`). Empty
      is one value. It is the recipe's own field and its rules are the same.
    - **Key.** In a recipe with one table, whose key no other table refers to,
      the review also offers the column that identifies each row. None is
      preselected unless the source declares it; the rehearsal counts blank
      and repeated keys, as always. A key of several columns is shown and
      stays as it is until another is chosen.

## References with orphans

A reference that key discovery found with orphans in the review band
(`candidate_with_orphans`, [ADR 0022](../../adr/0022-orphan-references-as-graded-evidence.md))
is never preselected. The operator who declares it in the recipe may also
confirm, on that foreign key, that its orphan rows are left out
(Paulo, 2026-12-20):

```json
{"columns": [2], "member": 1, "key": [1], "orphans": "leave_out"}
```

1. **The field.** `orphans` is optional and takes only `leave_out`. At its
   default it is left out of the canonical form, so a recipe without it
   keeps its bytes and its `recipe_sha256`. It needs no new recipe
   version: an engine without this section refuses the field as unknown.
2. **The rehearsal.** Each reference also reports `rows` (nonblank
   references), `unresolved_values` (distinct unresolved tuples) and
   `distinct` (distinct nonblank tuples), and `orphans: "leave_out"` when
   the recipe says so. A reference with `leave_out` keeps the recipe
   offerable while its unresolved rows are at most 5% of `rows` **and** its
   unresolved values at most 5% of `distinct`, the review band of
   definition `orphans-1`. Past either share it is a key violation, as
   every unresolved reference is without the field: a person may confirm
   orphans in the review band, not repair a reference that does not hold.
3. **Items.** On the item member's reference to the subject, an item row
   whose reference reaches no title row is **left out**: it describes no
   Item, nothing is written for it, and it is not refused. The rehearsal
   counts it in `items.left_out`; its cells are still checked like every
   item row's, so an invalid one still makes the recipe not offerable. The
   item index keeps the left-out rows, in member order. Without `leave_out` such a row
   still makes the recipe not offerable and refuses the page.
4. **Links.** On the reference a link mapping reads (the subject's foreign
   key in the N:1 shape; the junction's foreign key to the subject or to
   the link member in the N:N shape), a link row whose reference reaches no
   row is **left out**: the title is written with its other links and
   without this one, and it is not refused. The rehearsal counts it in
   that mapping's `left_out`, apart from `refused`, with the first one in
   `first_left_out` (member and row). Without `leave_out` it stays
   `dangling_reference`. Other refusals of the row (an unknown kind, a bad
   identifier, an unpaired cell) still refuse it.
5. **The report.** The write preview and its confirmation, in the CLI JSON
   and in Staff, give the left-out item rows (their count and the first 50
   logical rows of the item member) and, per link mapping, the count of
   left-out links on the page with the first left-out row. Cell values are
   never listed. A title's outcome compares only the links it keeps, so a
   re-import gives the same outcome.

## Writing patrons

Step 4n, increment 3 ([ADR 0020](../../adr/0020-recipe-patrons.md)) writes
the patrons of one member through the writer of
[patron import by source](../circulation/patron-import.md).

1. **Version 4.** A recipe may add `mapping.patrons`, after
   `mapping.links`. A recipe with it must say `"version": 4`, and a
   version 4 recipe without it is refused. `mapping.patrons` is:

   ```json
   {
     "member": 2,
     "agency": "cadastro-local",
     "branch": 1,
     "category": {"column": 5, "map": {"A": 2, "I": 3}},
     "enrolled": "2026-01-01",
     "columns": [
       {"position": 1, "target": "cardnumber"},
       {"position": 2, "target": "surname"},
       {"position": 3, "target": "cpf"},
       {"position": 4, "target": "ignore"},
       {"position": 5, "target": "category"}
     ]
   }
   ```

   - `member` has a `primary_key`. It is not the subject, the item member
     or a member a link mapping reads.
   - `agency` is 1 to 128 bytes of text with no surrounding space or
     control character, as in a registration plan. A draft may leave it
     out.
   - `branch` and `category` are each a native id (an integer of at least
     1), `{"column": p, "map": {...}}` or `"pending"`. A map reads column
     `p` of the member, whose decision is then `branch` or `category`,
     through 1 to 256 nonblank source values (each at most 64 bytes, with
     no control character) to native ids. A column whose decision is
     `branch` or `category` must be the one its map reads.
   - `enrolled` is a date, `YYYY-MM-DD`. A draft may leave it out.
   - `columns` has one decision per column of the member, in position
     order: one of the targets `cardnumber`, `surname`, `first_name`,
     `cpf`, `email`, `phone`, `address`, `date_of_birth`, `expires` and
     `staff_note`, each at most once; `branch` or `category` for the column
     a map reads; `ignore`; or `pending`. `cardnumber` and `surname` are
     required. There is no `preserve`, `link` or catalog target.

2. **Two kinds of recipe.** On a set captured for patrons, a version 4
   recipe has `mapping.patrons` and no `subject`, `columns`, `items` or
   `links`: its `mapping` is `{"patrons": {...}}`. On a set with no class
   (a mixed set), it also has the catalog mapping of versions 1 to 3, and
   may leave out `items` and `links` as those versions do. A set captured
   for authorities is refused, as before. The canonical form, the 256 KiB
   limit and the `engine` check are those of versions 1 to 3.

3. **External id.** The patron's external id comes from the member's
   `primary_key`. With one key column it is the cell as read (after `trim`,
   leading zeros kept), so a patron that a registration plan imported with
   the same origin and agency is the same patron. With more columns it is
   the canonical JSON array of `[header, value]` pairs, as in "Writing a
   recipe", point 3. An external id longer than 256 bytes, or with a
   control character, refuses the row, as in a registration plan.

4. **Status.** A version 4 recipe is `draft` while any patron decision is
   `pending`, `cardnumber` or `surname` has no column, `branch` or
   `category` is `"pending"`, or `agency` or `enrolled` is left out. It is
   `complete` otherwise; on a mixed set the catalog part must be complete
   too.

5. **Rehearsal.** The rehearsal reads the patron member once and checks
   each row as the registration writer would, before reading any patron in
   the store: the key is present and unique; `cardnumber` (at most 32
   characters) and `surname` (at most 256) are present; `cpf` has valid
   check digits; `email` has one `@` and at most 254 characters; dates
   read as `YYYY-MM-DD`, `date_of_birth` is not after `enrolled` and
   `expires` not before it; text fields keep their limits; a mapped
   `branch` or `category` value is in its map. A row whose key repeats an
   earlier row's key is refused, and the earlier row keeps its outcome. A
   card number or CPF that two rows of the set share refuses both rows. A
   row refused for several reasons counts once, for its first reason. The rehearsal returns, for
   the patron member, the counts of rows, valid rows and refused rows by
   reason, and the first refused row's number and reason. It never returns
   a cell, a header of a column whose decision is a patron target, or a
   value of a map. A refused row makes the recipe not offerable. A row
   whose cells are all missing is counted as blank and is not checked; on a
   mixed set it is no blank key either, so it does not block the recipe
   (Paulo, 2026-12-18). A row with data and no key is still refused. The
   personal data rule of "Keeping preserved cells and lineage" does not
   read the patron member.

6. **Branch, category and required fields.** The write preview, not the
   rehearsal, reads branches and categories from the store: an id that does
   not exist refuses the rows that use it, with the reason `branch` or
   `category`. A category with a required additional field refuses its rows
   with the reason `required_field`, since no target fills one.

7. **Pages.** Patrons are written in pages of at most 1,024 rows of the
   member, in row order. The preview of a page gives each row one outcome:
   - `new`: no patron has this origin, agency and external id;
   - `matched`: one has, and the projection is the same as when it was
     imported, so nothing is written;
   - `differs`: one has, and the row reads differently, so it is counted
     and nothing is overwritten;
   - `refused`: the row would break a check of the writer, and is not
     written: `cardnumber_taken` (another patron holds the card number, now
     or as a former card), `cpf_taken`, the `branch`, `category` or
     `required_field` of point 6, or `duplicate_cardnumber` or
     `duplicate_cpf` when two new rows of the page share one.

   The preview gives the counts, the refused rows' numbers and reasons, and
   no patron data. A page with only `matched`, `differs` and `refused` rows
   still advances when confirmed. Only the first page reads the whole set
   and rehearses the recipe; the others read their own rows, as in point 11
   of "Writing a recipe".

8. **Confirmation.** The stamp covers the batch, its revision,
   `recipe_sha256`, the page's first row and the digest of every row of the
   page. Confirming writes the page's `new` rows in one writer
   transaction, each through the same insert as a registration plan, with
   its row in `patron_origins`. The writer checks the operator's
   permissions and computes every outcome again; when any differs from the
   preview, it refuses the page and writes nothing. The page cursor is kept
   in `import_catalog_cursors` under the batch id followed by `#patrons`,
   so a mixed set keeps its catalog cursor and its patron cursor apart.

9. **Order on a mixed set.** The patron pages start once the catalog pages
   are done, and never share a confirmation with a catalog page.

10. **Access.** On a set captured for patrons, rehearsing, previewing and
    confirming need the `patrons` permission and a staff account with
    access to the staff interface. On a mixed set they need the source
    inventory permission (cataloguing, patrons and circulation). A
    cataloguer without the `patrons` permission is refused before the
    patron member is read. `audit_log` records the actor and the number of
    rows written, never their data.

11. **CLI.** `elzevir import recipe --data-dir DIR --operator N ID REVISION
    FILE` rehearses a version 4 recipe. `elzevir import recipe --data-dir
    DIR --operator N --write --patrons ID REVISION FILE` prints the next
    patron page's preview and stamp as JSON, and adding `--approve STAMP`
    confirms it. A recipe with patrons only writes patrons with or without
    `--patrons`; the catalog options `--match`, `--create-anyway` and
    `--without-barcode` are refused with patron pages. Once every patron
    page is written, a further `--write` is refused.

12. **Staff.** On a set captured for patrons, `/equipe/importar/leitores/{id}`
    takes a recipe as the source set page does, and shows a "Patrons" part:
    the patron member, its decisions, the fixed or mapped branch and
    category, and the rehearsal counts. The write step shows the outcome
    counts and the refused rows, and confirms with the stamp. The recipe
    goes to `/equipe/importar/leitores/{id}/receita` and each page to
    `/equipe/importar/leitores/{id}/receita/gravar`. On a mixed set
    the same part and step appear on the recipe page after the catalog
    pages, only to an operator with the `patrons` permission (taking
    sources already needs it). The part's decisions are posted as
    `patron-target-N`, and each patron page goes to
    `/equipe/acervo/importar/{id}/receita/leitores`, which refuses it
    until every catalog page is written.

13. **Proposals.** On a set captured for patrons, a proposed recipe is
    version 4, picks the member with a primary key candidate as the patron
    member, and proposes patron targets from the header thesaurus (version
    2 adds patron headers) and from the CPF and e-mail detectors. Every
    other decision, `branch`, `category`, `agency` and `enrolled` start
    `pending` or empty, for the operator to fill. In detail:
    - The members are read in manifest order, each once, until one has a
      column filled and unique on every row that is not wholly blank. A
      wholly blank row is skipped, as in the rehearsal. That member is the
      patron member and its leftmost such column its primary key; its other
      such columns are offered, and the operator can keep one of them
      instead. When no member has one, no draft is proposed. Uniqueness is
      counted on 128-bit digests, at most 16 million per proposal, and a
      column past that is not offered.
    - A column whose header the thesaurus names gets that patron field.
      Thesaurus targets under `Patron.` are read only here, so a catalog
      column named "Nome" or "CPF" gets no suggestion. A column the
      thesaurus does not name gets `cpf` when more than half of its filled
      cells are CPFs with valid check digits, and `email` when more than
      half are e-mail addresses, by the rules of point 6 of "Keeping
      preserved cells and lineage".
    - A target goes to the first column that earns it; a later column that
      would repeat it stays `pending`. The proposal lists each target it
      wrote with what it was read from (header, CPF or e-mail), and never
      returns a cell.
    - On the Staff page of a set captured for patrons, the button "Propose
      recipe" posts the set's revision to
      `/equipe/importar/leitores/{id}/receita/propor`, with the same
      permission and store check as a posted recipe (point 10). Only the
      members read as a delimited table that are not a copy of an earlier
      member take part, numbered in manifest order, each with the delimiter
      its first bytes show. The draft is rehearsed and kept as the set's
      recipe, like a posted one, and the patron recipe review shows it with
      the targets the proposal wrote, what each was read from, and the
      other key columns the operator can choose instead. When no draft can
      be proposed, the page says why without naming a cell.

14. **Search and anonymization.** Written patrons are found by the staff
    patron search like any patron. Anonymizing a patron removes its
    `patron_origins` row, so a later import of the same row creates a new
    patron.

## Keeping preserved cells and lineage

Step 4m records, for every row a confirmed page writes or binds, where it
came from and the `preserve` cells no property received.

1. **Import activity.** The first confirmed page of a member creates one
   row in `import_activities`: the batch kind, the origin, the member
   SHA-256, the `recipe_sha256`, the engine (reader, detector definition
   and recipe versions), the staff member who confirmed it, and the time it
   started. Each later page of the same cursor uses the same activity; the
   page that ends the member records the end time. The activity keeps the
   batch and the cursor's selection digest, so one activity is open per
   cursor; an ended activity that kept no source row is removed.
2. **Source row.** Each row the page creates or binds (outcomes `new` and
   `matched`) gets one row in `import_source_rows`, in the same writer
   transaction: the activity, the Instance, the row identity (the
   `tabular.key` external id), the SHA-256 of the row as read (every cell
   of the member's row, in column order, before transformations), and the
   preserved cells. Preserved cells are a JSON array of `[header, value]`
   pairs, in column order, holding each non-blank cell of a `preserve`
   column as read; blank cells are left out. Rows that are `imported`,
   `differs` or `refused` write nothing here. Columns and rows of other
   members are not kept.
3. **Lineage on the record.** Each Instance a page creates gets one
   `bf:AdminMetadata` with `bf:generationProcess` (the Elzevir import
   engine and its version: a `bf:GenerationProcess` labelled
   `Elzevir import` followed by the canonical engine JSON),
   `bf:generationDate` (the time of the page) and `bf:derivedFrom` (a
   `bf:AdminMetadata` whose `bf:identifiedBy` is a `bf:Local` with the
   external id as its value, `bf:source` the system `tabular.key` and
   `bf:assigner` the origin). A `matched` row keeps the stored
   record's description unchanged and adds no AdminMetadata; its source
   row still links to the Instance.
4. **Changed source or local edit.** In the preview, a `differs` row whose
   stored row SHA-256 equals the SHA-256 of the row now read says "edited
   in Elzevir"; a different digest says "changed in the source". A record
   with no stored source row (bound before step 4m) says neither. Nothing
   is overwritten in either case.
5. **Write review.** The preview and the confirmation list each preserved
   header and the number of non-blank cells it will keep on this page.
6. **Personal data.** A rehearsal makes the recipe not offerable, naming
   the column, when more than half of the non-blank cells of a `preserve`
   column read as one of:
   - an e-mail address (a local part, one `@`, and a domain with a dot);
   - a CPF with valid check digits, with or without its punctuation;
   - a phone number written as one: a leading `+` or a bracketed area
     code, then 8 to 13 digits in groups, that is not a valid ISBN or
     ISSN.

   The reason is shown with the column name and no cell values. Changing
   the column to `ignore` makes the recipe offerable again. The rule is a
   detector definition under ADR 0013 and has fixtures for each kind and
   for the ISBN and ISSN exclusions. It is part of definition
   `identifiers-3` ([structural inventory](structural-inventory.md#definition-identifiers-3)),
   so a recipe that names `identifiers-2` is refused as made by another
   engine and has to be drafted again. The rehearsal lists the refused columns as
   `personal`, each with its position and header.
7. **Staff display.** The staff record view shows an "Import origin"
   panel for an Instance that has source rows: per row, the activity's
   date and staff member, the origin, the row identity and the preserved
   cells, as text. It needs the cataloguing permission. The OPAC, OAI-PMH,
   SRU, Z39.50, SIP2 and the public API never read these tables, and the
   catalog search index does not include preserved cells. The panel sits
   beside History in the record's toolbar, for the family's first
   Instance, and is read from `GET /equipe/acervo/instancia/{id}/origem`
   (newest import first, at most 64 rows, `Cache-Control: no-store`); an
   Instance with no source row says so.
8. **Export.** Staff MARC export writes each preserved cell as a field 887
   with blank indicators, `$a` holding `header: value` and `$2`
   `elzevir-import`, after the record's other fields. Staff RDF export
   writes the AdminMetadata of point 3. A MARC import of a field 887 whose
   `$2` is `elzevir-import` reads it back as a preserved cell (the text
   before the first `: ` is the header), so export and import round trip.
   Public exports leave field 887 and the AdminMetadata out.
   - The staff exports are the record's MARC21 and MARCXML download, the
     batch export of selected families and the command-line export. UNIMARC
     has no field 887, so its exports write none.
   - The web downloads write field 887 only for a session with the
     cataloguing permission, as the "Import origin" panel does.
   - The cells come from every source row of the Instance, newest import
     first, each row's cells in column order. A cell the record already
     carries as a field 887 is not written twice.
   - A MARC import keeps a field 887 in the stored source record, like any
     field the mapping does not read, so it creates no source row. Each later
     export writes it again unchanged.
   - The MARCXML kept of a deleted Instance leaves field 887 out: the cells
     go with the Instance (point 9).
   - The AdminMetadata of point 3 is part of the Instance description, so the
     staff RDF export writes it. No MARC21 field carries its generation
     process, date or source row.
9. **Lifetime.** Source rows live as long as their Instance: deleting the
   Instance deletes them in the same transaction, and an activity with no
   source rows left is deleted with the last one. Cancelling, confirming or
   expiring a batch never touches activities or source rows.
10. **Batch retention.** `elzevir.toml` has an `[import]` table with
    `batch_retention_days` and `source_set_retention_days`, each a whole
    number of days from 1 to 365, default 30.
    - A catalog or table batch is removed on confirmation, as today, or
      when it has had no activity for `batch_retention_days`.
    - A source set is removed when it has had no activity for
      `source_set_retention_days`. While a recipe cursor on it is open,
      the last committed page counts as activity.
    - Activity is staging, a preview, an edit, a rehearsal or a
      confirmed page.
    - The scheduler runs the removal once a day; it uses the same lock as
      cancellation and skips a batch that is being read.
    - Implementation: the server tries ten minutes after it starts and then
      every hour, and removes once per day in the library's time zone; a try
      that finds the batches held by a command is repeated the next hour.
      Last activity is when the batch's manifest or stored recipe was last
      written: staging, a preview (also of a source set), an edit and a
      confirmed page rewrite the manifest, and a rehearsal the stored
      recipe. A batch goes as a cancellation takes it (closed, then its
      files removed). A batch whose confirmation was interrupted stays until
      an operator acknowledges it, and a manifest that cannot be read stays
      as it is. The log event `import.batches_expired` counts the batches
      removed, the source sets left because a review reads them, and the
      removals that failed.
    - Each batch page shows the date it will be removed.
    - Implementation: the Staff draft page, the source set page and the
      list of the operator's batches show "Removed on (date) if nobody
      works on it before then", the date being the last activity plus the
      retention, in the library's time zone. A batch whose confirmation
      was interrupted shows no date, since the removal leaves it. The
      command line shows none, since no daily removal runs there.
    - Staff with the source inventory permission can list every
      operator's staged batches, with owner, kind, size, last activity and
      removal date, and cancel any of them; the cancellation is recorded
      in `audit_log`.
    - Implementation: the Staff page `/equipe/acervo/importar/todos`,
      linked from the import page, lists every staged batch with the
      operator's login (or "Account removed"), its format and state, its
      size on disk, its last activity and its removal date. Without the
      permission the page and its form answer as unknown pages. A cancel
      checks the revision the list showed, so a batch worked on since is
      kept. A batch whose confirmation was interrupted cannot be cancelled
      there, since only its operator can check the catalog and acknowledge
      it. The writer first records `import.batch_cancelled` with the
      batch, its owner, its format and its size, never its contents, and
      the batch then goes as a cancellation takes it. The store checks the
      remover's current permissions both before the list and when it
      writes the record.
11. **Quota.** Today's staging limits (10 batches and 4 GiB) apply to each
    operator instead of the whole library. The library as a whole keeps a
    ceiling of 16 GiB of staged batches; staging past either limit is
    refused with the limit named.
12. **Migration.** One migration adds `import_activities` and
    `import_source_rows`, with indexes on the Instance and on the row
    identity, and its rewind file. Records imported before step 4m get no
    lineage.

## Out of scope for versions 1 to 4

Holdings statements, item status (lost, damaged, withdrawn), loans and
their history, notes on Items, more than one item member,
Hubs, JSON and SQL members, transformations other than `trim`, `null` and
`separator`, updating a record or an Item that `differs`, and keeping
columns or rows of members other than the subject and item members.
For links (ADR 0019): `preserve` on link members, authority records with
their own data beyond the heading and one identifier, relator lists other
than the LC list, Work-to-Work relations, more than one subject member, and
proposing link mappings from evidence.
For patrons (ADR 0020): passwords and their hashes, staff accounts,
guarantors, additional patron fields, reading history, loans, fines and
restrictions, more than one patron member, `preserve` on a patron member,
updating a patron that `differs`, and Koha codes.
