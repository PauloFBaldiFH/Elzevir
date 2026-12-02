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
