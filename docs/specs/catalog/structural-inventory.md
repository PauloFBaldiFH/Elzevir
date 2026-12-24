# VALUES inventory and MARCXML report (phase 1d)

Staff select a member of the private set by SHA-256 and choose the reader
based on the observed structure. The CLI and Staff use the same read. Each
report identifies the source, batch, revision, manifest digest, member digest,
and byte offsets in the original. Selection requires a unique digest and
authorization to inspect mixed sources. A revision change, cancellation, read
error, or truncation invalidates the result.

The SQL reader counts tuples, null cells, empty strings, and pending expressions
in INSERT INTO and INSERT IGNORE INTO, including multiple-tuple lists.
It accepts identifiers and values according to the MySQL subset in the samples.
For each column layout, it records the declared column order, width, and first
tuple's starting byte. A tuple without a header retains its positions. Classify
`NOW()` and `DATE(NOW())` as pending expressions. The inventory executes no
statements and reads no clock. Same-named tables in distinct members keep
independent inventories.

In the hybrid report, a physical line contains a prefix, escaped MARCXML
document, and external block. The three spans refer to preserved bytes.
The reader validates the document with the native MARCXML parser and compares
the prefix identifier with 001 and with 999$c when present. An item proposal
requires matching identity, a recognized external block, and an item identifier.
Staff must review the meaning of values and target registry entries in the
future projection. No catalog, patron, or authority records are written.

Acceptance includes 22 descriptions, 93 copies, 604 fields, and 1,299
subfields across the four OpenBiblio originals. The SLiMS sample must distinguish
15 bibliographic tuples and ten item tuples. The hybrid report must find
30 descriptions, zero internal 952 fields, and 30 external proposals. Tests
cover isolated sources, conflicting identifiers, invalid input, cancellation,
and matching results in the CLI and Staff.

## Checking in the CLI and Staff

In an existing data directory, prepare a set and note the batch, revision, and
member SHA-256 reported by the CLI.

```sh
elzevir import stage-set --data-dir DADOS --operator 2 --origin biblioteca-a \
  samples-import-tool/04-openbiblio/biblio.sql samples-import-tool/MARCXML-sample.sql
elzevir import inspect --data-dir DADOS --operator 2 LOTE REVISAO \
  --sha256 DIGEST_DO_SQL --reader sql-values
elzevir import inspect --data-dir DADOS --operator 2 LOTE REVISAO \
  --sha256 DIGEST_DO_RELATORIO --reader marcxml-report
```

In Staff, open the set, select the member and reader, and click
**Inspect source**. The screen shows source counts and up to 50 positions
with evidence. Details include the same JSON as the CLI. To repeat inspection
of identical content in another set, use `report.reader` and `report.member_sha256`
with the new set's batch and revision. Offsets start at zero relative to
the member start. In the MARCXML report, line end is exclusive and includes
the terminator when present.

A declared column uses the lowercase ASCII name. The table name retains
its source spelling. A declaration without inserts yields zero. Reading
supports up to 1,024 tables, 4,096 column layouts, 65,536 total column
names, 1,024 positions per tuple, 16 MiB per statement, and 1 MiB per value.

A dump is read as `mysqldump` or `mariadb-dump` writes it, with no edit
(W1-10). Between complete statements the inventory accepts the same closed
list of inert session lines as the named projection: the `/*!NNNNN SET … */`
lines that save, set and restore the character set, collation, time zone,
unique and foreign key checks, SQL mode and note verbosity; the MariaDB
sandbox line; `ALTER TABLE … DISABLE KEYS` and `ENABLE KEYS`;
`LOCK TABLES … WRITE`, `UNLOCK TABLES`, `COMMIT` and the autocommit pair.
None of them is executed or counted. After the dump restores its session
settings, any further statement is refused. Any other session line, a
conditional comment inside a statement, and any other statement outside
the grammar are refused. The refusal names the byte where the line or
statement starts and the reason, says that nothing was counted, and asks
for a review of the source from that byte. A truncated dump and a dump
past the 512 MiB member limit are refused the same way.

The Tramavelho Q7 family (`tools/schema-discovery/tramavelho-q7`) is the
acceptance case: its original dump gives 9 tables and 7,150 rows, each
table matching the family's answer key. That key is public, so the result
is not blind. Q7 holds fictional patron tables, so only staff with
mixed-source access can stage and inspect it (B-04).

The hybrid report supports up to 100 thousand lines of 4 MiB each, within
the 512 MiB per-member limit. A duplicate barcode removes the first
proposal too, even if the duplicate is on a later page than the one shown.
Unknown external fields, identity mismatches, and items already present
in 952 have their own outcomes. A truncated block invalidates the entire
read. The original preserves values and all three component spans.

## Column evidence without a profile (phase 4a)

Use `import inspect` with `--reader columns-csv`, `columns-semicolon` or
`columns-tsv` for a staged UTF-8 member with a header. Staff offers the same
choices. The report identifies the member by digest and the interpretation
by delimiter and evidence version. The first logical row supplies labels.
Count columns from one, including repeated and empty labels. An empty file,
wrong width, decoding failure, interrupted read or exceeded table limit
invalidates the whole inspection. A header alone supplies no value evidence.

Version 1 consumes complete decoded rows independently of the transport,
file name, system and database. For each column count nonblank cells, their
original UTF-8 byte length range, digit strings with leading zeroes and
distinct nonblank spellings before trimming. Empty and whitespace-only cells
do not vote. Keep at most 256 distinct SHA-256 digests per column in memory.
After a 257th distinct spelling report an unknown count (JSON null) and
continue all other checks to the end. Do not emit labels, samples, cell
hashes or private decoder errors. The original stays in private staging.

Keep known native sheet targets and the aliases of the
[header thesaurus](../../../crates/elzevir-app/data/import-header-thesaurus.tsv)
(version 1, Portuguese, English, Spanish and French) as lexical evidence.
The sheet form and inspection compare headers through one normalization
that ignores case, accents and separators (ADR 0015, decision 8).
Never suggest discarding a column. Independently test complete
values for ISBN syntax and check digits with the domain rules. Count
canonical ISBNs up to three, so an ISBN-10 and its ISBN-13 equivalent
cannot supply two independent examples. This first detector considers
`Instance.catalog.isbn` and records competing lexical destinations.

- A label alone, sparse coverage or conflicting signals require review
  (`ambiguous`). An ISBN label with data but no valid ISBN is `incompatible`.
  No candidate means `unmapped`.
- `likely` requires valid ISBNs in every nonblank cell and coverage of at
  least half the rows. Require either an ISBN label or at least three
  distinct canonical ISBNs including evidence in ISBN-13 form. These are
  conservative review thresholds, not calibrated probabilities.
- A second destination or another column claiming the same destination
  prevents a likely decision. Preserve alternatives and column positions.
  Never resolve a tie by input order.

The result is a suggestion for an operator. A valid checksum does not
establish ownership. Inspection never selects a mapping, creates a recipe
or authorizes any writes. Tests use synthetic development cases and do
not constitute an independent generalization benchmark.

```sh
cargo test --locked -p elzevir-app --test import_evidence
cargo test --locked -p elzevir --test staff_import inspected_source
```

## Entity evidence in table cells (phase 4b)

Version 2 of column inspection keeps the scalar suggestions from version 1
and separately reports the classes of complete records inside decoded
cells. It uses the same three readers and the same private, read-only path.
A cell beginning with `<` or `=LDR` after an optional BOM and leading space
is a probe for MARCXML or MarcEdit text. Routing is only a hint. Parse the
original cell under the transport limits. Require exactly one record and
a clean end of input before using any semantic evidence. An empty collection,
multiple records, foreign XML, DTD or broken tail counts as an invalid
probe. A broken outer table still invalidates the entire inspection.

For MARC21, require agreement between the leader and the existing native
projection. A bibliographic leader needs a bibliographic level, a single
245 with a title proper, no competing 200 and a successful BIBFRAME mapping.
An authority leader needs a blank level (position 07) and the native
authorized form. Never count a contributor as an independent
authority or a holding as a separate description. Report projected item,
variant and directed reference counts without attempting to match any
identities. Unsupported leaders, ambiguous families and records that fail
semantic validation remain unresolved. In particular, this detector does
not assign a meaning to an `x` leader shared with UNIMARC authorities.

For every probe, count its transport and outcome at its original column.
Keep the first 50 locations in row-major order (one-based logical row
including the header and one-based column), without raw values. Every row
contributes once to the table totals. Count rows with an invalid or
unresolved probe as unresolved, even when another cell is valid. Otherwise
distinguish catalog only, authorities only, both classes, and neither.
Report mixed evidence whenever both classes are seen anywhere. Report a
single class only when every data row supports it and the record columns
have no conflicting scalar targets or unexplained nonblank values.
Otherwise leave the classification undetermined. A record probe vetoes
any likely scalar suggestion on the same column. Class evidence concerns
the embedded records only and never establishes a join, an approved
mapping, or permission to write. A missing probe proves no absence.

```sh
cargo test --locked -p elzevir-app --test import_evidence
cargo test --locked -p elzevir --test staff_import inspected_source
```

## Discovering single-column relationships (phase 4c)

For a private source set of at least two UTF-8 tables with headers and the
same delimiter, select a possible child by its unique member digest. Staff
and `import inspect` offer `keys-csv`, `keys-semicolon` and `keys-tsv`.
Every other member in the same verified set is a possible parent. The
operator chooses the direction. The report identifies the revision, origin,
manifest, members and delimiter. A different export requires a fresh scan.

Version 1 compares every child column with every column of every other
member. Index the original decoded strings. Whitespace-only cells are blank.
Preserve significant spaces, leading zeroes, case and Unicode spelling.
No label, position, filename, system profile or row order establishes a
match. Report one-based member and column positions, data row counts,
distinct nonblank values and blanks for both sides. Never emit cell values,
column names or the private index. For each pair count child rows with
one parent, multiple parents or no parent. Together with child blanks these
partition the rows. Locate the first match (child and parent), orphan and
multiple match by logical row, with the header at row one.

- No common nonblank value gives no proposal. An orphan, duplicate or
  blank parent key makes the relationship incompatible, even when the
  offending parent is unreferenced. Version 3 grades orphans instead
  (see "Orphan references as graded evidence"); the parent side stays as
  written here.
- For complete unique parents and covered references, report observed
  one-to-one or many-to-one cardinality. Flag competing columns across
  all members when more than one contains all nonblank child values.
- Keep one-to-one coincidences, integer references (including signs), blank child
  cells, fewer than three distinct references and competing alternatives
  ambiguous. Only the remaining many-to-one patterns are structural
  candidates for review. These conservative thresholds are provisional.
  Even a complete match cannot determine role or ownership. No choice,
  approval, saved mapping, write or identity link follows from inspection.

The decoded-row engine visits each table once. It retains only the child
and one parent index at a time. Fail the entire request on a malformed
table, changed member, cancellation or exceeded limit. In addition to
the existing table and batch limits, allow 400,000 distinct entries and
48 MiB of key bytes per table, 2,048 column pairs and four million indexed
lookups over at most 256 MiB of lookup keys per request. Staff shows the
first 50 overlapping pairs. JSON retains all comparisons.

```sh
cargo test --locked -p elzevir-app --test import_keys
cargo test --locked -p elzevir --test staff_import key_evidence
```

## Composite keys and two-step references (phase 4d)

Choose `composite-csv`, `composite-semicolon` or `composite-tsv` in
`import inspect` or the corresponding Staff option. Version 2 of key
discovery starts at the selected member of one verified source set. The
single-column readers retain their version 1 contract and streaming limits.

1. Compare single columns with every other table. Within each parent table,
   try pairs of distinct columns whose corresponding components each share
   at least one value. Skip supersets of complete unique parent keys. Keep
   child positions in ascending order and test both possible parent orders
   when eligible. The optional `second` position belongs to the same row
   as `column`. Compare exact tuples, preserving component boundaries and
   spelling. A missing component counts the row as blank. Count partially
   blank tuples separately within that total.
2. Apply the single-column vetoes to whole tuples. Two integer components
   count as numeric. Complete alternatives for the same ordered child key
   compete across files and alignments before any candidate is shown.
   Report every comparison, including eligible pairs whose components
   overlap separately but never together. JSON orders the root comparisons
   first, then the direct candidate parents in member order.
3. Compare each direct candidate parent against all peers under the same
   rules. A path requires two candidate relationships and three different
   members. Report the one-based positions of both comparisons in `pairs`
   and one witness of the three logical rows. Follow the actual middle row
   reached from the first child. Each edge has full coverage across all
   rows. A path describes structure only. No semantic roles, identity
   assignments, transitive merges or writes follow from it.

The decoded tables are private to one invocation. Limit the set to two
million cells and 48 MiB of decoded values. Bound the search to 2,048
comparisons and 256 paths. Index construction across all comparisons and
witness checks may visit four million keys and 256 MiB of components.
Refuse the entire inspection on excess work, cancellation or invalid input.
Staff summarizes the paths and shows up to 50 overlapping comparisons.
The complete JSON is available in both interfaces.

```sh
cargo test --locked -p elzevir-app --test import_keys
cargo test --locked -p elzevir --test staff_import key_evidence
```

## Key discovery in one pass (version 3)

Status: accepted with [ADR 0014](../../adr/0014-key-discovery-in-one-pass.md)
for roadmap step 4j. Versions 1 and 2 above stay in force until the code
for version 3 merges.

- Read each member once and group every nonblank value by a stable hash
  into buckets, one bucket in memory at a time. Every child and parent
  column pair that shares a value gets the same counts and first rows as
  versions 1 and 2 give for inputs they accept. Assessments differ only
  where the frequency weight below replaces the integer veto.
- Bucket files live in a scratch subdirectory of the batch's staging
  directory, through a port that the binary implements. They are removed
  when the inspection ends, on error or cancellation too, and at start-up
  after a crash.
- Budgets are named: memory for one bucket, spill bytes per inspection
  (no more than the staging quota has left) and comparison pairs. Reaching
  one returns `complete: false` with the budget and what was dropped, and
  no pair in such a result is a `candidate`. Invalid input, a changed
  member and cancellation still refuse.
- A blank cell never equals any value, another blank included, and the
  inventory reports `nulls: "never_equal"`.
- Overlap is weighted by value frequency (definition `keys-1`, kept by
  `keys-2`) in place of
  the integer veto. For a child column and a parent column, each distinct
  child value that the parent column holds adds
  log2((O + 2) / (o + 1)), where `o` counts the cells holding that value in
  every compared column except these two and `O` counts all nonblank cells
  of those other columns. The weight is in whole centibits (hundredths of a
  bit, computed with integers, rounded down) and one value adds at most
  2,000. A value repeated across the set, like "1" or "2", adds little; a
  value held by these two columns alone adds the most the set can show. A
  tuple's weight is the sum of its components' weights. A pair whose
  weight is below 600 centibits (shared values that chance alone would
  give about once in 64) is `ambiguous` where version 1 would have made a
  numeric column ambiguous; `numeric_only` stays in the
  profile but no longer decides. Each pair reports `weight`, and the
  inventory reports `weights: "keys-2"` (see "Competing small codes by
  coverage"). Any change to these numbers is a
  new definition version.
- The engine is `keys::pass` with the scratch port in `import::scratch`.
  Until it replaces the pairwise engine, `tests/import_keys_pass.rs`
  compares both on generated source sets and requires identical counts.
- The `keys-*` readers in the CLI and Staff run `keys::pass` and report
  version 3: `complete`, `dropped` (each left-out member with its column
  count and `budget`, `spill`, `pairs` or `tuples`) and `nulls: "never_equal"`. A
  member that would pass the spill or pair budget is left out whole, while
  it is still read to the end and validated, so every reported count stays
  exact; later members that fit are still compared. If the child is left
  out, nothing is compared and every peer is listed as left out. Staff
  shows how many files were left out. The binary keeps its buckets as private files in the
  batch's `key-scratch` subdirectory, which counts against the staging quota
  while it exists. The spill budget is 1 GiB or the quota left, whichever is
  smaller. The subdirectory is removed when the inspection ends, by the next
  analysis of that batch, by cleanup, and when the batches are opened while
  no analysis holds the relation lock.
- A bucket of more than 64 MiB is read back in 1 MiB chunks and grouped
  with one entry per value, member and column, so a value repeated in
  millions of rows costs one entry. When those entries still pass 64 MiB
  (64 bytes plus the value each), the bucket is split in two classes by the
  second byte of the value's SHA-256, then in two again, up to 256 classes.
  Each value falls in one class, so the counts are the same. A class that
  still passes the budget at 256 classes refuses the inspection.
- Composite keys of two to four columns follow the single columns in the
  same inventory, peer by peer. Two columns compare exactly as version 2
  does in its first step: each component pair shares at least one value,
  the parent column is not a complete unique key, child positions ascend
  and both parent orders are tried. A tuple of three or four columns is
  compared only when every tuple one column shorter inside it, aligned
  with the same parent columns, was compared, has no orphans, shares at
  least one value and has a parent tuple that is not a complete unique
  key. The positions after `column` are `second`, `third` and `fourth`.
  A tuple with any blank component counts as blank and never equals
  anything; `partial` counts blank tuples with some but not all components
  blank. A tuple is numeric when every component is an integer. The
  single-column vetoes apply to whole tuples, and alternatives compete per
  ordered child tuple, as in version 2.
- Tuples compare position list indexes built from the buckets after the
  single columns are counted: a second read of the buckets gives each
  distinct value of a needed column a number, exact on the value bytes,
  and a vector of those numbers by row replaces the values. A bucket whose
  numbering passes 64 MiB is split by classes as above. A tuple budget
  bounds this work: a 4-byte number per row of each needed column within 256 MiB,
  64 million row visits to build indexes, and the 2,048 comparisons shared
  with single columns. A peer that does not fit is listed in `dropped`
  with `budget: "tuples"` and the count of its columns that a tuple would
  use; its single-column comparisons stand, it has no tuple comparison,
  and the result is incomplete. Once the budget runs out, every later peer
  with a tuple to compare is listed the same way.
- The `composite-*` readers run `keys::pass::discover` and report
  version 3 with paths. It analyzes the selected child once, then each
  direct candidate parent once, in member order, with the same scratch
  storage; buckets are removed after each analysis, so the spill budget
  bounds the peak of the whole inspection. `pairs` lists the child's
  comparisons first, then each candidate parent's. `complete` and
  `dropped` cover every analysis (a member left out twice for the same
  budget is listed once). When any analysis is incomplete, no pair is a
  `candidate` and no path is reported.
- A path needs a candidate from the child to a middle member and a
  candidate from that middle member to a third member. A candidate has no
  blank child key and no orphan, so every middle row reached has a key for
  the second comparison and the third member holds it. The witness is the
  first match of the first comparison (child row and middle row) and the
  first row of the third member with the middle row's key, as in version 2.
  It is found by reading the middle and third members again one row at a
  time, each once for all paths through it, never by holding a member.
  More than 256 paths still refuses the inspection.
- The `roles-*` readers report version 2 of the junction rules with the
  same coverage fields. The comparisons are one one-pass analysis of the
  selected junction. Each member is then profiled by reading it once more
  with the column evidence reader. Associations are counted exactly
  without holding the junction: each row's two keys, length-prefixed, go to
  a scratch bucket chosen by the SHA-256 of the pair, and each bucket is
  grouped on its own, so `distinct`, `repeated` and `first_repeat` are the
  same as in version 1. A complete analysis already spilled every cell of
  the junction, so its associations fit the same spill budget; a bucket
  whose distinct associations pass 64 MiB refuses the inspection. The rules
  of phase 4e are otherwise unchanged. An incomplete analysis has no
  candidate and therefore no junction. Junction plans move to version 2,
  and a version 1 plan is refused and needs a fresh review.

## Orphan references as graded evidence (definition `orphans-1`)

Status: accepted with [ADR 0022](../../adr/0022-orphan-references-as-graded-evidence.md)
(option C, Paulo, 2026-12-20). It changes the version 3 rule "an orphan
makes the relationship incompatible" for the child side only. The
inventory stays version 3 and reports `orphans: "orphans-1"` beside
`weights`; any change to the numbers below is a new definition.

- Each pair reports `orphan_values`, the distinct nonblank child values
  (or tuples) that no parent holds, beside `orphans`, the child rows that
  hold them. The row share is `orphans` over the child's nonblank rows;
  the distinct share is `orphan_values` over the child's `distinct`.
  Shares are compared with integers (`100 · part ≤ 5 · whole`).
- The **band** of a pair:
  - `0`: no orphan;
  - `5`: both shares at most 5%;
  - `20`: outside band `5`, with a row share below 20%;
  - `refused`: a row share of 20% or more.

  Both shares guard the review band: the row share alone can hide many
  distinct broken values behind one frequent valid value, and the
  distinct share alone can hide one broken value repeated on many rows.
  The refused band reads rows, where one row in five has no parent (the
  ADR's reason for 20%); a column whose distinct share alone is high stays
  `ambiguous`, with its counts shown, for a person to judge.
- A duplicate or blank parent key still makes the pair `incompatible`,
  whatever its band. The band does not relax the parent side.
- Band `0` keeps every version 3 rule. Band `refused` is `incompatible`,
  as before. Band `20` is `ambiguous`, with the orphan counts shown.
- Band `5` is `candidate_with_orphans` when the pair meets every other
  condition of a `candidate` (many-to-one, no blank child cell, at least
  three distinct references, a weight of at least 600 centibits, no
  competing parent) and has at least 50 matched rows. Otherwise it is
  `ambiguous`. `candidate_with_orphans` is never merged into
  `candidate`: no recipe, path or junction is built from it.
- Many-to-one means more matched rows than distinct matched values (the
  child's `distinct` minus `orphan_values`); with no orphan this is the
  version 3 test unchanged.
- **Competition.** A pair in band `0` covers the child, as before, and
  competes only with the other band `0` covers of the same child, so
  nothing proposed before is lost. A pair in band `5` covers the child up
  to its orphans. It competes with every band `0` cover of the same child
  and with every other band `5` pair of that child whose parent key is
  complete and unique (a parent with a blank or duplicate key could not
  be the target and is incompatible anyway): two such parents, or one of
  them beside a clean cover, leave the band `5` pair `ambiguous`. The one
  with fewer orphans does not win by that alone.
- **Composite keys.** A tuple is an orphan when no parent tuple equals it,
  and tuples take the same bands. A tuple of three or four columns is
  compared only when every tuple one column shorter inside it is in band
  `0` or `5` (in place of "has no orphans"), with the other conditions of
  version 3. A tuple in band `5` is `candidate_with_orphans` only when
  every shorter tuple inside it, single columns aligned with the same
  parent columns included, is in band `0` or `5`; otherwise it is
  `ambiguous`.
- An incomplete inventory leaves no `candidate_with_orphans`, as it
  leaves no `candidate`.
- **Paths and junctions** still need clean `candidate` pairs, so a two-step
  path never crosses a reference with orphans.
- The count, the first orphan row and the shares stay in the report. Staff
  labels the pair "Candidate with orphans · review each missing parent" and shows
  the missing-parent count in its column. Nothing is written or chosen.
- A proposed recipe never preselects a `candidate_with_orphans` pair (see
  [import-recipe.md](import-recipe.md), "Proposing and editing").

```sh
cargo test --locked -p elzevir-app --test import_keys_orphans
python3 -I docs/evidence/import-v4/holdout/keys.py score PREDICTIONS ORACLE
```

## Competing small codes by coverage (definition `keys-2`)

Status: accepted with [ADR 0037](../../adr/0037-competing-small-codes-and-one-to-one-references.md)
(rule 1, Paulo, 2026-12-24). It changes when a version 3 pair counts as
`competing`, and nothing else. The inventory stays version 3 and reports
`weights: "keys-2"`; the weights of `keys-1` are unchanged.

- A small code table (4 branches, 8 staff members) hides behind every other
  key column that numbers from 1: the child's values sit in all of them,
  with almost the same weight. Values still tell them apart: the child uses
  every branch code, and only a few of the other numbers.
- The **share** of a pair is the parent key's distinct values the child
  uses (`distinct` less `orphan_values`, over the parent's `distinct`).
- The tie-break applies to a single-column child whose nonblank values
  repeat (more nonblank rows than distinct values) and to a pair that the
  version 3 rules make `competing`: a clean cover among two or more clean
  covers, or a pair in the review band among two or more rivals (ADR 0022,
  competition), with a unique parent key. Its rivals are those same pairs
  of the same child whose parent key is unique too: a column with repeated
  values cannot be referenced, is `incompatible` whatever it covers, and
  is no parent to win against (it still makes the version 3 rules count
  the child as competing).
- The pair wins when its share is at least 90% and every rival's share is
  at most half of its own. Shares are compared with integers
  (`100 · used ≥ 90 · distinct`, `2 · used′ · distinct ≤ used · distinct′`).
  A winning pair is not `competing` and reports `share`: `used`,
  `distinct`, and `runner_up_used` and `runner_up_distinct` of the rival
  with the largest share. Every other rule still applies, so the pair can
  become `candidate`, `candidate_with_orphans` within ADR 0022's bands, or
  stay `ambiguous` for another reason (blanks, fewer than 3 distinct
  values, a weight below 600 centibits). The rivals keep competing.
- Composite children, children whose values are each used once, and a child
  with one parent are not touched. Labels play no part: only values count.
- The pairwise engine (versions 1 and 2) and composite pairs keep their
  rules. `tests/import_keys_pass.rs` compares the engines with the
  tie-break read as competing.
- A recipe's `engine.keys` stays `3`. A recipe records reviewed foreign
  keys, which the rehearsal checks against the data whatever proposed
  them; the tie-break only adds proposals, so a recipe drafted under
  `keys-1` is not refused for it.

## Evidence for junction tables (phase 4e)

Select a possible junction in a verified set and choose `roles-csv`,
`roles-semicolon` or `roles-tsv` in the CLI or Staff. Version 1 of the
`roles` report combines the complete record classification from phase 4b
for **each** member with the direct key comparisons from phase 4d. A common
delimiter and headers are required. The existing readers remain unchanged.

1. Consider each unordered pair of direct candidate references from the
   selected member to two different parent members. Retain every direct
   comparison, including refusals. A numeric coincidence, an orphan or
   another complete key competing for the same reference cannot be rescued
   by the record classes.
2. Count distinct associations using both exact keys from the same row.
   Record the number of repeated associations and the first repeated row.
   The distinct association count must exceed each side's distinct reference
   count to demonstrate branching in both directions. Report the one-based
   comparison positions and the first left parent, junction and right
   parent rows as a witness. Headers count as row one.
3. Keep every alternative ambiguous when there is more than one possible
   junction. Also withhold a suggestion for shared key components, repeated
   associations, missing branching, any record probe in the junction or
   conflicting parent evidence. A parent with probes must contain exactly
   one supported record of a single class per row. Count the projections
   independently of the bounded page of probe locations.
4. Without vetoes, report a structural candidate. When one parent carries
   catalog records and the other authorities, suggest a catalog–authority
   association for review. This cannot establish identity, the meaning
   of an extra field, or a BIBFRAME role such as contribution, subject or
   place of publication. Never create links, mappings or catalog records.

Reuse the set and key budgets from phase 4d. Charge both keys on each
association visit and refuse more than 256 possible junctions. Any failure
invalidates the report. Staff shows member classes and the first 50
junctions. JSON includes all positions, counts and reasons without headers,
cell values or lookup keys.

```sh
cargo test --locked -p elzevir-app --test import_roles --test import_keys --test import_evidence
cargo test --locked -p elzevir --test staff_import key_evidence
```

## Reusing a junction mapping (phase 4f)

The three roles readers can propose a review plan (version 2 since key
discovery version 3) for a single junction without vetoes. Save the plan separately from the private report.
For a new export, stage a fresh set and select the junction by its current
digest. In Staff, copy the proposed JSON and paste it into the optional plan
field on the new set. The equivalent CLI steps are

```sh
elzevir import inspect "$id" "$rev" --operator "$operator" --reader roles-csv --sha256 "$sha" |
  jq -e '.report.mapping.plan' >junction.json
elzevir import inspect "$next" "$revision" --operator "$operator" --reader roles-csv --sha256 "$digest" --plan junction.json
```

* Bind the exact declared origin and ordered, decoded header fields with
  domain-separated SHA-256 and length-prefixed UTF-8. Treat the plan as
  private. Hashes can reveal likely labels by guessing. Omit source names,
  file digests, cell values, row numbers and instance identifiers.
* Sort the whole set by header digest and record evidence. Require unique
  slots, including for tables outside the junction, and nonblank, distinct
  headers within each table. Distinguish ordinary
  tables from catalog and authority records. Require a single consistent
  record column wherever probes occur. Keep both ordered key tuples and
  the delimiter. All positions start at one. The report maps plan slots
  to current manifest positions separately in `members_by_slot`.
* Recompute evidence over every row before comparing plans. A change to
  names, order of files, row order, counts or values alone is acceptable
  if all conditions still hold. Only exact agreement gives `compatible`.
  Any drift or veto leaves the evidence available for review and withholds
  a replacement plan. Request a new proposal explicitly by omitting the
  plan. Reject malformed, oversized (over 16 KiB), unsupported or misplaced
  plans without echoing their contents.
* This read-only check cannot verify the declared provenance, detect a
  change of meaning invisible to the observed structure, or authorize
  identity, a BIBFRAME predicate, or a catalog write. Existing relation
  plans and executable import recipes keep their separate contracts.

Run the phase 4e test commands above to reproduce the checks.

## Reviewing description fields (phase 4g)

For a verified set the three `columns` readers return an editable, version 1
field plan alongside the phase 4b evidence. All columns start at `pending`,
including likely suggestions. Decisions follow the exact header order, even
for repeated or unnamed columns. Select a native Work or Instance text
destination, the ISBN shortcut, or `preserve` to leave a column solely in the
private original. Show the aggregate number of preserved nonempty cells.
Never offer an implicit exclusion. No header, sample, raw validation error
or value hash belongs in the plan or diagnostics.

The operator can choose each field in Staff or supply the same JSON through
`import inspect --plan`. For a three-column file with a title, ISBN and a
local field, an example using the private inspection output is

```sh
jq -e '.report.fields.plan | .targets = ["Work.title","Instance.catalog.isbn","preserve"]' review.json >fields.json
elzevir import inspect "$id" "$rev" --operator "$operator" --reader columns-csv --sha256 "$sha" --plan fields.json
```

Bind these explicit decisions to the batch, revision, manifest digest (including
origin and every member), member position, separator and versions of the plan
and inspection, and the pinned BIBFRAME ontology digest. Another export needs its own approval. Reject unknown targets,
duplicate assignments, partial vectors, stale bindings, unsupported versions
and plans above 64 KiB. The URL-encoded inspection form allows 256 KiB, including
escaping. The junction reader keeps its 16 KiB plan limit.

Only a complete selection with a Work title enters a read-only rehearsal.
Use the native sheet interpretation and creation checks on every nonblank
row. Refuse embedded records and structured arrays in mapped columns.
Require the complete ISBN spelling to satisfy the same syntax and checksum
as the evidence reader. A valid number with an appended note needs review.
Report valid, invalid and blank rows separately with the first failing logical
row. An empty rehearsal cannot pass. Continue counting after a refusal and
discard the entire report on a reader error. Keep one row at a time.
No grouping, lookup, authority assignment, Item, relationship, catalog write,
or approval of a future write follows from a successful check. The staged
bytes remain subject to the existing private batch lifecycle.

```sh
cargo test --locked -p elzevir-app --test import_fields --test import_evidence --test import_roles
cargo test --locked -p elzevir --test staff_import field_review
```

## Bibliographic identifier evidence (phase 4h)

Version 3 of column evidence extends the private column readers and the
description review above. Each detector considers the entire trimmed value
without consulting a network, profile or filename. Keep the ISBN rules.
Report counts, competing destinations and at most three distinct canonical
examples per scheme as a count only. No examples, labels or digests of
individual values leave the inspector.

- `Instance.catalog.issn` uses the native ISSN checksum. Accept eight
  characters with an optional single hyphen or space after digit four.
  Fold a final x to X. Reject the all-zero placeholder. Report checksum
  matches even for compact numbers. An isolated match on a short numeric
  code is weak. Suggest this destination only with an ISSN heading, a
  hyphenated match or at least three distinct valid examples covering
  every nonblank cell. Without an ISSN heading, a likely suggestion also
  requires all those values to use the hyphenated spelling.
- `Instance.catalog.doi` recognizes a conservative subset of bare DOI names,
  up to 256 ASCII bytes. Require `10.`, four to nine digits, one slash and
  a suffix starting and ending with an alphanumeric character. Internal
  dots, hyphens, underscores and single slashes are allowed. Exclude lists,
  resolver URLs and annotations. Fold ASCII case only for counting distinct
  evidence. A syntax match makes no assertion about registration. An
  unfamiliar heading requires three distinct examples for a likely proposal.

A likely proposal requires at least half the rows filled, every filled
cell supported, one destination, no competing position or record probe.
A named identifier with data and no supporting values is incompatible.
Keep all supported alternatives in a mixed column. Empty headers and
duplicate labels retain their positions. Every choice starts pending.

An operator can rehearse these identifiers as native Instance identifiers
together with a Work title. Apply the same full-cell tests to explicit
choices. An unrecognized spelling stays in the private original and fails
that row when mapped. Earlier field plans need a fresh review because the
evidence version is part of the binding. Executable sheet profiles,
authority identity, junction plans and catalog data remain unchanged.

```sh
cargo test --locked -p elzevir-app --test import_evidence --test import_fields
cargo test --locked -p elzevir --test staff_import field_review
```

## Identifier detector contract (version 4)

Status: accepted with [ADR 0013](../../adr/0013-identifier-detector-contract.md)
(Paulo, 2026-12-16) for roadmap step 4i. ISBN, ISSN and DOI follow it from
evidence version 4.

Version 4 keeps the destinations, coverage rules, vetoes and privacy rules
of version 3 and changes how a column earns a likely proposal.

- Test every whole trimmed cell against every scheme (ISBN, ISSN, DOI). A
  value may support one scheme and refute another; length alone never
  chooses the scheme.
- Each scheme has named features with an m and a u probability and a
  weight of log2(m / u) in integer centibits. Features cover the check
  digit (pass or fail), the spelling (ISBN-13 form, hyphen after the fourth
  ISSN digit, compact short number), the DOI syntax and a heading that names
  the destination. A feature whose u is zero refutes the scheme for the
  whole column: the 979-0 prefix refutes ISBN, and the all-zero ISSN
  refutes ISSN.
- Value features count once per distinct canonical value, up to a bounded
  number of distinct values. Repeated spellings add coverage only.
- A column's score for a scheme is the prior, plus the heading weight, plus
  the weights of its distinct values. A heading is one feature and never
  corroborates alone, so one row with a heading and a valid check digit
  stays ambiguous.
- `likely` needs the score to reach the threshold and every version 3 veto
  to pass. A named identifier with data and no supporting values stays
  incompatible.
- The prior, threshold, distinct cap, features, m, u and weights form one
  detector definition with its own version. The inventory reports it. Any
  change to a value changes that version.
- Each column lists its hypotheses: destination, score, features with counts
  and weights, a refutation flag and the decision. No values, labels,
  examples or digests leave the inspector. Staff lists the contributions in
  order so a reviewer sees why a column was proposed.
- The evidence version becomes 4. Plans reviewed under version 3 need a
  fresh review. The version 3 counters remain in the output for now.

### Definition `identifiers-2`

Definition `identifiers-1` covered ISBN alone; `identifiers-2` adds ISSN
and DOI and keeps every ISBN value. Staff does not list the contributions
yet.

| Value | m | u | Centibits |
|---|---|---|---|
| Prior, λ = 1/20 | | | −425 |
| Threshold | | | 1000 |
| `heading` names the destination | 9/10 | 1/50 | +549 |
| `isbn13_check_digit`, per distinct value | 99/100 | 1/100 | +663 |
| `isbn10_check_digit`, per distinct value | 99/100 | 1/11 | +344 |
| `invalid_check_digit`, per distinct spelling | 1/100 | 10/11 | −651 |
| `ismn_prefix` (979-0), per cell | | 0 | refutes ISBN |
| `issn_check_digit_hyphenated`, per distinct value | 4/5 | 1/50 | +532 |
| `issn_check_digit_compact`, per distinct value | 1/2 | 1/11 | +246 |
| `issn_placeholder` (all zeros), per cell | | 0 | refutes ISSN |
| `doi_syntax`, per distinct name | 99/100 | 1/100 | +663 |

A distinct value seen in both forms counts as ISBN-13, and an ISSN seen
with and without its hyphen or space counts as hyphenated. DOI names fold
ASCII case before counting. Up to 16 distinct values and 16 distinct
failing spellings carry weight per scheme. An ISBN-shaped spelling has ten
or thirteen digits, a final X allowed for ten, with optional hyphens or
spaces. An ISSN-shaped spelling has eight characters, a final X allowed,
with an optional hyphen or space after the fourth. A 979-0 value no longer
counts as a valid ISBN. The u for a hyphenated ISSN is high on purpose:
year ranges such as 1998-2005 pass the check digit one time in eleven.

What this means for a column with no other veto:

- A heading and one value: ISBN at most 787, ISSN at most 656 and DOI 787,
  so ambiguous (closes B-12 for all three).
- A heading and two distinct values: ISBN-13 1450, hyphenated ISSN 1188 and
  DOI 1450, likely.
- No heading: three distinct ISBN-13 values (1564), hyphenated ISSNs (1171)
  or DOI names (1564) are likely, two are not, and ISBN-10 values alone need
  at least five.
- Compact ISSNs need a heading and four distinct values (1108). Without a
  heading, the version 3 rule still requires every value to be hyphenated
  for a likely proposal, whatever the score.

The false-positive rates on synthetic numeric columns are in the
[import evidence](../../evidence/import-v4/README.md#identifier-detector-false-positives-step-4i);
no column without an identifier heading reached `likely`.

### Definition `identifiers-3`

Definition `identifiers-3` keeps every weight, threshold and veto of
`identifiers-2`, so its scores and false-positive rates still hold. It adds
the personal-data rules that a recipe rehearsal applies to `preserve`
columns ([import recipe](import-recipe.md#keeping-preserved-cells-and-lineage),
point 6). The cell is trimmed and read whole; a value inside a longer text
never counts.

| Kind | Reads as personal data when the cell is |
|---|---|
| E-mail | one `@` between a local part and a domain, neither with spaces, the domain holding a dot between non-empty labels |
| CPF | 11 digits, bare or as `000.000.000-00`, not all the same digit, with both mod-11 check digits valid |
| Phone | a leading `+` or an area code of 1 to 4 digits in brackets, then digits separated only by spaces, hyphens, dots or brackets, 8 to 13 digits in all with the area code |

A phone whose digits form a valid ISBN-10, ISBN-13 or ISSN never counts.
A column is refused when the personal cells are more than half of its
non-blank cells; a cell equal to one of the column's missing-value tokens is
blank. Exactly half is not refused, and a column with no non-blank cell
never is.

### Definition `identifiers-4`

Definition `identifiers-4` (roadmap step 4o) keeps every weight,
threshold, veto and personal-data rule of `identifiers-3` and adds an
ISMN hypothesis, `Instance.catalog.ismn`, for printed music numbers. It
is evidence only: ISMN is not yet a destination. The column gets no
candidate, no assessment and no field review row from it, and no recipe
can map a column to it, because how a stored ISMN is written and checked
is a domain rule still to be decided (B-02, domain side). A recipe drafted
under `identifiers-3` is refused as made by another engine and has to be
drafted again.

| Value | m | u | Centibits |
|---|---|---|---|
| `heading` names ISMN | 9/10 | 1/50 | +549 |
| `ismn13_check_digit`, per distinct value | 99/100 | 1/100 | +663 |
| `ismn10_check_digit`, per distinct value | 99/100 | 1/10 | +331 |
| `invalid_check_digit`, per distinct spelling | 1/100 | 10/11 | −651 |

- An ISMN-13 is 13 digits starting `9790`, with optional hyphens or
  spaces, whose EAN-13 check digit passes. It is the same value that the
  `ismn_prefix` feature counts against ISBN.
- The ten-character form used before 2008 is `M` (either case) and nine
  digits, with optional hyphens or spaces. It counts as the ISMN-13 made of
  `9790` and the same nine digits: ISO 10957 chose the prefix so that the
  check digit stays the same. A value seen in both forms is one distinct
  value and counts as ISMN-13.
- A failing spelling is one of those two shapes whose check digit fails.
  A failing 13-digit `9790` spelling still also counts against ISBN.
- The heading feature applies when the label, trimmed, in ASCII lower case
  and without spaces, hyphens, underscores and dots, is `ismn`. It is read
  from the label directly, not through the header thesaurus, so it never
  proposes a destination.
- Up to 16 distinct values and 16 distinct failing spellings carry weight,
  as for the other schemes.

With the other schemes' arithmetic, a heading and two distinct ISMN-13
values score 1450 and three ISMN-13 values without a heading score 1564,
so the hypothesis reports `passes_threshold`; ten-character values alone
need at least five. Passing changes nothing else until ISMN becomes a
destination.

### Definition `identifiers-5`

Definition `identifiers-5` keeps every weight, threshold, veto and
personal-data rule of `identifiers-4` and makes ISMN a destination.
Paulo decided on 2026-12-18 that a stored ISMN is kept as the source gives
it, without a check, so the destination accepts any value
([import recipe](import-recipe.md#document)). The detector still checks
values, because it only weighs how likely the column is to hold ISMNs.

- A label that `ismn` names, by the heading rule of `identifiers-4`, sets
  `header_target` to `Instance.catalog.ismn`. The header thesaurus is not
  used, so its version does not change.
- `valid_ismns` counts the cells that read as a valid ISMN-13 or as a
  valid ten-character ISMN. A column with at least one is offered
  `Instance.catalog.ismn` as a candidate, after the header target and
  in the order ISBN, ISSN, DOI, ISMN.
- The assessment follows the other schemes. The column is `likely` when
  ISMN is its only candidate, no other column claims it, at least half of
  the rows are filled, every filled cell is a valid ISMN and the ISMN
  hypothesis passes the threshold. A column whose label names ISMN and
  holds no valid ISMN is `incompatible`. Like `incompatible` for the other
  schemes, that is a warning: the operator can still map the column.
- A 979-0 value still refutes ISBN, so a column of music numbers under an
  ISBN heading is `incompatible` and is offered ISMN as a second
  candidate.
- `Scheme::recognize` never reads a cell as ISMN. A 979-0 value in an ISBN
  column keeps the domain ISBN rule (B-02, domain side), which this
  definition does not change.

A recipe drafted under `identifiers-4` is refused as made by another engine
and has to be drafted again.

### Definition `identifiers-6`

Definition `identifiers-6` keeps every weight, threshold, veto and
personal-data rule of `identifiers-5` and makes the Library of Congress
Control Number a destination, `Instance.catalog.lccn`. Paulo decided on
2026-12-18 that a stored LCCN is kept as the source gives it, without a
check, like ISMN ([import recipe](import-recipe.md#document)).

An LCCN has an optional prefix of one to three letters, a year of two
digits (to 2000) or four digits (from 2001) and a serial number of six
digits ([LCCN namespace](https://www.loc.gov/marc/lccn-namespace.html)).
It has no check digit, so its values prove much less than an ISBN, an ISSN
or an ISMN, and an eight- or ten-digit inventory number looks the same.
The definition therefore lets only a label propose LCCN.

- A label names LCCN when, trimmed, in ASCII lower case and without
  spaces, hyphens, underscores and dots, it is `lccn`. It sets
  `header_target` to `Instance.catalog.lccn`. As for ISMN, the label is
  read directly and the header thesaurus does not change.
- A cell reads as an LCCN when, after the namespace normalization, it is
  zero to three ASCII letters followed by eight digits, or by ten digits
  whose first four are a year from 2001 to 2099. The normalization removes
  blanks, drops a `/` and everything after it, and, when a hyphen is left,
  removes it and pads the digits after it to six with leading zeros; at
  most six digits may follow the hyphen. `valid_lccns` counts those cells.
- Values never add LCCN as a candidate, and no LCCN hypothesis is built for
  a column whose label does not name LCCN. Unlabelled columns therefore
  keep the output of `identifiers-5`.
- Under an LCCN label the hypothesis has the heading and one value feature:

| Value | m | u | Centibits |
|---|---|---|---|
| `heading` names LCCN | 9/10 | 1/50 | +549 |
| `lccn_hyphenated`, per distinct value | 1/2 | 1/10 | +232 |

- `lccn_hyphenated` counts distinct normalized values first written with
  a two-digit year, a hyphen and three to six digits, such as `79-12345`.
  A four-digit year with a hyphen counts as a valid LCCN but carries no
  weight, because year ranges such as `2003-2005` have the same shape.
  Plain digits carry no weight either: inventory numbers look the same.
  Up to 16 distinct values carry weight.
- With the heading, four distinct hyphenated values score 1052 and pass
  the threshold; three score 820 and do not. The column is `likely` when
  LCCN is its only candidate, no other column claims it, at least half of
  the rows are filled, every filled cell reads as an LCCN and the
  hypothesis passes. Plain-digit LCCNs under the label stay `ambiguous`,
  so the operator confirms the column.
- A column whose label names LCCN and holds no cell that reads as an LCCN
  is `incompatible`, a warning as for the other schemes.

A recipe drafted under `identifiers-5` is refused as made by another engine
and has to be drafted again.

### Definition `identifiers-7`

Definition `identifiers-7` keeps every weight, threshold, veto and
personal-data rule of `identifiers-6` and makes the EAN a destination,
`Instance.catalog.ean`, for the article numbers printed on CDs, DVDs, games
and other material without an ISBN. Paulo decided on 2026-12-18 that a
stored EAN is kept as the source gives it, without a check, like ISMN and
LCCN ([import recipe](import-recipe.md#document)). The detector still checks
values, because it only weighs how likely the column is to hold EANs.

- An EAN-13 is 13 digits, with optional hyphens or spaces, whose EAN-13
  check digit passes. A value that starts with `978` or `979` is an ISBN
  or an ISMN, never an EAN here, so the EAN reader ignores it whether its
  check digit passes or not. EAN-8 and UPC-A are not read.
- A failing spelling is a 13-digit value outside `978` and `979` whose
  check digit fails.
- The heading feature applies when the label, trimmed, in ASCII lower case
  and without spaces, hyphens, underscores and dots, is `ean` or `ean13`.
  It sets `header_target` to `Instance.catalog.ean`. The label is read
  directly, so the header thesaurus does not change.
- `valid_eans` counts the cells that read as a valid EAN-13. Like LCCN,
  values alone never propose EAN and its hypothesis exists only under a
  heading that names it: retail barcodes and the EAN-13 labels many
  libraries print for their copies pass the same check digit, and the
  retail barcode column of the [detector rates](../../evidence/import-v4/detector-rates.md)
  must stay below `likely`.

| Value | m | u | Centibits |
|---|---|---|---|
| `heading` names EAN | 9/10 | 1/50 | +549 |
| `ean13_check_digit`, per distinct value | 99/100 | 1/20 | +431 |
| `invalid_check_digit`, per distinct spelling | 1/100 | 10/11 | −651 |

- u for a valid EAN is five times the u of an ISBN-13: nothing but the
  check digit constrains an EAN, and a local 13-digit code passes it one
  time in ten. A heading and two distinct values score 986 and fall short;
  a heading and three score 1417. Up to 16 distinct values and 16 distinct
  failing spellings carry weight.
- The assessment follows LCCN: `likely` when the heading names EAN, no
  other candidate or column claims it, at least half of the rows are
  filled, every filled cell is a valid EAN-13 and the hypothesis passes. A
  column whose label names EAN and holds no valid EAN-13 is
  `incompatible`, a warning.
- `Scheme::recognize` never reads a cell as an EAN, so an item barcode
  column keeps its own heading as the first candidate.

A recipe drafted under `identifiers-6` is refused as made by another engine
and has to be drafted again.

### Definition `identifiers-8`

Definition `identifiers-8` keeps every weight, threshold, veto and
personal-data rule of `identifiers-7` and makes the OCLC number a
destination, `Instance.catalog.oclc`, stored under its own identifier kind
(Paulo, 2026-12-18) and as the source gives it, like ISMN, LCCN and EAN
([import recipe](import-recipe.md#document)).

- A cell reads as an OCLC number when, trimmed and in ASCII lower case, it
  is 1 to 12 digits, optionally after `(OCoLC)` and then after `ocm`, `ocn`
  or `on`. Cells longer than 64 bytes or outside ASCII are not read.
  `valid_oclcs` counts them.
- Bare digits carry no weight: inventory, accession and record numbers look
  the same. Only the literal `(OCoLC)` prefix weighs, because no other
  scheme writes it, and it is the one value feature that proposes the
  destination without a heading.
- The heading feature applies when the label, trimmed, in lower case and
  without spaces, hyphens, underscores and dots, is `oclc`, `oclcnumber`,
  `oclcno`, `ocolc` or `numerooclc` (with or without the accent). It sets
  `header_target` to `Instance.catalog.oclc`. The label is read directly,
  so the header thesaurus does not change.
- The hypothesis exists under such a heading or when at least one distinct
  value carries the prefix.

| Value | m | u | Centibits |
|---|---|---|---|
| `heading` names OCLC | 9/10 | 1/50 | +549 |
| `oclc_prefixed`, per distinct value | 1/2 | 1/1000 | +897 |

- m for the prefix is one half because many exports drop it. A heading and
  one prefixed value score 1021 and pass; two prefixed values without a
  heading score 1369 and pass; one prefixed value alone scores 472 and
  does not. Up to 16 distinct prefixed values carry weight.
- The assessment follows EAN: `likely` when OCLC is the only candidate, no
  other column claims it, at least half of the rows are filled, every
  filled cell reads as an OCLC number and the hypothesis passes. A column
  whose label names OCLC and holds no cell that reads as one is
  `incompatible`, a warning.
- `Scheme::recognize` never reads a cell as an OCLC number.

A recipe drafted under `identifiers-7` is refused as made by another engine
and has to be drafted again.
