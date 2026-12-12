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
Initialization statements outside the grammar and conditional SQL comments
require source review.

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

Keep known native sheet targets and aliases as lexical evidence, including
case, accent and separator variants and additional French and Spanish
terms. Never suggest discarding a column. Independently test complete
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
