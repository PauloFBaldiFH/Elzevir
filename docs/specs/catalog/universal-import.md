# Universal import: staging, review, and confirmation

> Status: incremental implementation I0–I10. I2 adds CLI detection while
> preserving ISO 2709. I3 adds MARCXML to the application and I4 adds
> MarcEdit `.mrk`. I5 delivers full MARC staging through `--preview`.
> I6 adds private MARC batches, edits, and confirmation by revision.
> I7 provides review of those batches in the authenticated staff interface.
> I8 adds native CSV and TSV staging and confirmation through the CLI and
> the staff interface, with an application-generated BIBFRAME template.
> I9 adds staging and review of partial Koha dumps at the MARC boundary.
> I10 adds ZIP, gzip, and XLSX and ODS spreadsheets to the batch workflow.
> Direct CLI import retains the I2 contract.
> Based on [current import](import.md), [matching](record-matching.md),
> [complete BIBFRAME](complete-bibframe.md),
> the [universal import ADR](../../adr/0008-universal-import.md), and
> the [screen contract](../../UI_BIBFRAME_INTERACTION_SPEC.md#21-universal-import-in-the-staff-interface).
> Each I0–I10 PR depends on Paulo merging the previous one.

## 1. Behavior

### 1.1 Single entry point and write path

Staff upload a file, check detection, stage the whole batch, correct the
records, review the preview, and confirm import. The screen is web-based,
on its own staff route within `elzevir serve`. The CLI calls the same
`elzevir-app` functions and does not start another import process inside the
server.

Every record goes to `RecordSink::submit(NewRecord, Option<Matching>)`, which
uses `AddRecord` or `ImportRecord`. The writer queries, decides the match,
and writes in the existing transaction. Preview does not authorize a decision
calculated outside it. There is no other write connection, direct SQL in the
importer, new alternative write command, or SQLite tables for staging batches.

`import_marc21` retains its signature, behavior, and `ImportReport`.
The direct ISO 2709 workflow continues accepting the same files, options,
per-record rejections, and partial results. A general import function
can sit beside it after the fixed digest in I1. Any internal delegation
depends on keeping that test and the earlier tests unchanged.

### 1.2 Formats and content-based detection

| Input | Planned recognition and handling |
|---|---|
| ISO 2709 | MARC leader, directory, and delimiters. Retains the current reader. |
| MARCXML | MARC21 structure, namespace, and `collection`/`record` elements. Streamed reading, preserving order, repeats, and indicators. |
| MarcEdit `.mrk` | `=LDR` lines, control and data fields. `\` represents a blank indicator, `$` delimits a subfield, and escapes such as `{dollar}` represent literal text. |
| CSV/TSV | Consistent tabular structure. Delimiter and encoding presented for review. |
| Partial Koha SQL dump | Statements and declared tables, before examining XML within values. Read bibliographic and item data without executing SQL. |
| Full Koha backup | Inventory of an entire installation. Refuse with an explanation that restoring is a separate operation. |
| `.xlsx`/`.ods`, ZIP, and gzip | Container signature and structure with bounded member reads. Available only in I10. |

The pure detector returns `Iso2709`, `MarcXml`, `MarcText`, `Delimited`,
`KohaSqlDump`, `KohaFullBackup`, or `Unknown`, along with evidence and
ambiguities. An identified container with no reader yet is evidence of an
unsupported format rather than ISO 2709. Name and extension do not determine
the format. The ISO path uses the existing buffer (`fill_buf`) without
rereading the file.

Insufficient or conflicting evidence requires a manual choice. Changing
format repeats reading and validation. It cannot bypass limits, authorize
a full backup, or allow an authority to be treated as a bibliographic record.
Recognized but unimplemented formats are rejected before opening a new
database, creating codes, or sending commands. The CLI exits with 1.
The detector does not promise to identify every format from a prefix.
In the staged workflow, full validation confirms or rejects the hypothesis
before writing. Direct ISO keeps its current reading and per-record rejections.

**I2 delivery:** `detect_format` in `elzevir-app` examines at most
`MAX_DETECTION_BYTES` (8 KiB), without I/O, allocation proportional to file
size, or source excerpts in its result. Evidence is typed. The CLI uses
`fill_buf` on the same `BufReader` passed to import, before opening the
database or creating codes. The existing `--create-codes` option retains
its own pre-read. An empty or whitespace-only file retains the zeroed ISO
report. Numeric leaders and damaged records remain subject to the current
reader's validation.

MARCXML requires a `record`/`collection` root bound to the MARC21 namespace,
and `.mrk` requires `=LDR`. CSV/TSV requires two complete logical rows with
a consistent column count, respecting quotes. Tied delimiters return
`Unknown`. SQL requires `CREATE TABLE`/`INSERT INTO` statements rather
than names within comments or values. The combination of `biblio_metadata`,
`items`, `borrowers`, `issues`, and `systempreferences` is evidence of a
full backup in this prefix. A single private table is insufficient. An
incomplete prefix does not establish the whole inventory. ZIP/gzip return
`Unknown` with evidence of a recognized container. Other formats, inconclusive
prefixes, and containers are rejected with exit 1 without altering the
institution. The I9 SQL reader checks declarations in the whole file before
staging records for the writer.

### 1.3 Staging and preserving the source

In schema version 61, ISO export comparison remains byte for byte. The full
digest also covers the original representation received and has a regression
reference for each format.

**I3 delivery:** `MarcXmlReader` reads UTF-8 XML 1.0 documents with a `record`
or `collection` root in the MARC21 namespace, including a prefixed namespace.
It preserves order, repetition, indicators, spaces, and field text. XML
references and CDATA become UTF-8 text. The converted leader declares UTF-8.
DTD, external entities, other encodings, and authority records are rejected
without retrieving network resources or including source values in reader
diagnostics.

`XmlLimits` are enforced during reading, including before an XML event
exceeds its byte budget. In addition to the XML limits below,
`MAX_XML_INPUT_BYTES` = 512 MiB and `MAX_XML_RECORDS` = 100,000 mirror the
quotas of the new workflow and do not constrain ISO 2709. Missing fields,
invalid structure, or truncated XML interrupt that workflow with index and
position. Previously committed batches remain. ISO conversion or mapping
failures and writer rejections stay in the per-record report.

`import_marcxml` uses the same internal batch function as `import_marc21`
without changing its signature, report, or decisions. The I1 digest and
byte-for-byte export of the 200 records are the criteria for this internal
extraction. I3 does not enable MARCXML in the CLI. I2 capability tests
continue to require rejection. Exposing it in the command must resolve this
contract explicitly while preserving the importer's regression tests.

**I4 delivery** — `MarcTextReader` reads MarcEdit's UTF-8 bibliographic
mnemonic, with an optional BOM, LF or CRLF lines, and a blank line between
records. The last field can end at EOF without a newline. Each data line
starts with `=TAG` and two spaces. `=LDR` starts a record and supplies a
24-byte leader. Fields `001`–`009` carry a value. The others carry two
ASCII indicators and subfields delimited by `$`, each with an ASCII
alphanumeric code. Spaces, order, repeated fields, and repeated subfields
are preserved. Input containing only separators is empty.

In the leader, control fields, and indicators, backslash represents a
space. In subfield text it is literal. Values decode `{dollar}` as `$`,
`{bsol}` as backslash, and `{lcub}`/`{rcub}` as literal braces, in one pass
after separating subfields. Braces outside those escapes, invalid bytes, and
continuation lines are rejected. This stage covers UTF-8 and this set of
ASCII escapes. The `.mrk8` format and mnemonics in other character sets
are out of scope.
[MarcEdit examples](https://github.com/reeset/MarcEdit_tasks/blob/001c1f1d6061b38d4afb0d8693511d1f9a84c8e4/tests/m-020fixes_input.mrk)
· [Syntax in Library Carpentry](https://github.com/LibraryCarpentry/lc-marcedit/blob/9df4a60266a792f3a7077bb18a4d45ff11d0e606/episodes/03-working-with-MARC-files.md)
· [MARCMaker mnemonic table](https://metacpan.org/release/EIJABB/MARC-File-MARCMaker-0.05/source/lib/MARC/File/MARCMaker.pm).

`MrkLimits` applies limits during streaming reads. Line bytes include the
terminator. Record bytes and lines include the leader and fields. The input
budget includes separators and the BOM. A syntax, encoding, I/O, or limit
error interrupts reading with record index, physical line, and byte, without
echoing source values. The `import_marc_text` API serializes the source as
UTF-8 ISO 2709 and shares the batches, mapping, and writer used by
`import_marc21`. ISO conversion, mapping, or writer failures use the
per-record report. Committed batches remain after interruption. CLI
capability tests continue to require rejection of `.mrk`.

Staging traverses the whole file in input order, applies only explicit batch
choices, and runs the same mapping and validation as confirmation. It records
all errors and warnings, including those outside the sample.

- Unedited ISO 2709 already in UTF-8 retains the original bytes. MARC-8 and
  Latin-1 use the current conversion, as in [import §1.4](import.md).
- MARCXML, `.mrk`, and SQL produce a `Record` at the boundary, serialized as
  UTF-8 ISO 2709 for `source`. The result goes through `marc_to_bibframe`
  without changing its behavior. Unmapped fields stay in the source.
- There is no automatic cleanup of `999 $c`, `999 $d`, or `952 $9`.
  Source identifiers do not become local primary keys. `999 $c` remains
  available for `KohaBiblionumber` matching.
- Spreadsheets produce native `NewRecord` with `source: None` and never go
  through MARC. They use public creation/editing and item validation. Later
  MARC export starts from the model, as with native cataloging.

#### Biblivre items in 949

In staff MARC preview, the **Biblivre items (949)** section appears when reviewing a page with this field. Select the source installation, home and holding libraries, and circulation policy. Applying the profile interprets each `949$a` as a textual accession number from the installation and keeps the barcode empty. Choose whether `949$y` is the acquisition date (YYYY-MM-DD) or should remain only in the original. Other subfields, including `$c`, remain in the source. Review the item count before confirming.

The same choice is available in the `elzevir import edit` recipe. The numbers below are IDs from the institution's registries.

```toml
origin = "biblivre-escola"
[biblivre]
date = "acquisition"
home_branch = 1
holding_branch = 2
policy = 1
```

Use `date = "source_only"` to preserve ambiguous dates. The Instance is identified by installation, `001`, and `003` when present. An accession number already linked to the same Instance counts as zero additions on resubmission. A duplicate accession number or one with no provenance link at the home library, mismatching registry entries, different source descriptions under the same identity, and records containing `952` require review. The writer rechecks the preview before writing the unit. Without the profile, the usual MARC workflow preserves `949` without projecting it as an item.

### 1.4 Spreadsheet mapping

CSV/TSV accepts UTF-8 with or without a BOM and Latin-1. Bytes valid as UTF-8
use UTF-8. Another interpretation, a tied delimiter, or an uncertain header
requires review. Encoding is never silently corrected.

The tabular reader receives an explicit delimiter and encoding. It accepts
double quotes, doubled quotes within quoted fields, and newlines within
those fields. Empty physical lines between records are ignored. Empty fields
and repeated columns retain their positions. Errors include logical line,
column, and starting byte offset of the line in the file.

The generator produces a UTF-8 header in CSV or TSV with the template
version and ontology identity at the start. Each description column
qualifies the property by entity, following the generated LC tables in the
order the tables were generated for the vendored ontology.

Mapping is a versioned TOML profile. Each entry declares the column position
and exact header, the target, and whether to trim spaces. Columns with the
same header are identified separately. The version is required. An unknown
version or invalid target blocks staging. Without a profile, reviewing a
user-supplied spreadsheet offers suggestions by position from the
[header thesaurus](../../../crates/elzevir-app/data/import-header-thesaurus.tsv),
limited to targets a profile can hold. Headers are compared after removing
accents, case and punctuation, as in inspection (ADR 0015, decision 8).
The cataloger declares each target or uses `target = "ignore"`.

Home and current branches, location, collection, and policy are resolved by
**name** in the generic registries. Location and collection belong to the
selected branch. A missing, unknown, or ambiguous name requires review and
never creates a code, item type, or institutional default. Classes, content,
media, and carrier come from official LC lists without inference by policy.
Codes and `koha_type_statements` remain solely at the MARC boundary.

The template uses qualified headers such as `Work.title` and
`Instance.identifiedBy`. The template's two identity columns remain blank
in data rows. Use `Work.@type`, `Instance.@type`, and `Item.@type` for
classes. Cells for repeated and structured properties use JSON lists of
existing `Value` values. Title, summary, target audience, edition,
series, and every property whose value is text accept plain text. Only a
cell that opens a JSON list of objects (`[{`) is read as structure. What a
cataloger supplies in brackets, such as `[2. ed.]`, `[S.l.]`, or `[1998?]`,
is text, and so is `[1998]`, although it is a JSON list too. A structure
with a mistake is refused, never taken for text. A profile's `Instance.catalog.isbn` target
accepts the ISBN as text. Some normalized properties require a specific
form or an existing identity. Staging rejects values with no compatible
representation, and Hub association uses an existing identifier. Creation
and BIBFRAME description validators check the values.

Each row describes one Instance and can include one item. Explicit grouping
by ISBN or title combines the items and requires every row in the group to
have the same description. A matching ISBN or title does not silently merge
Works. Saved mapping contains rules and headers, never rows, samples, or
values extracted from the file. Reapplication requires checking for missing
or incompatible columns.

Each item requires `Item.catalog.home_branch`, `Item.catalog.holding_branch`,
and `Item.catalog.policy` by name. `Item.catalog.barcode` is required by
default. To accept its absence, list the data row position in
`accept_missing_barcodes`. The first data row is 1 in that list and in
`exclude`. Spreadsheet diagnostics count the header as logical line 1,
including where cells span lines. Staging rejects a duplicate barcode across
selected rows, with both positions and the code. If the catalog changes
after review, the writer can reject the item with its position and code.
[ADR 0007](../../adr/0007-native-items-in-import.md) defines the writer's
native input and compatibility for MARC writes.

#### Staging CSV or TSV

In the authenticated staff interface, open **Import CSV or TSV** and
download a template or upload your own spreadsheet. For a user-supplied
spreadsheet, the **Spreadsheet columns** section lists each header column
with a target field that filters the accepted targets (`ignore`, ISBN, and
qualified columns in the generated template). Known headers such as
`Título` or `Código de barras` have suggestions. A suggestion only applies
after it is saved. Each column needs a target. The form also has the
option to trim spaces and group by ISBN or title. Saving writes the same
versioned `table.profile`, with the delimiter and encoding read from the
file. A target outside the list is rejected without changing the recipe.
Spreadsheets that use the generated template do not show the section.
Review the preview before confirming.

On the CLI, generate the header or stage the completed file directly.
Use `--tsv` for the TSV template. The `stage` step prints the batch ID.

```sh
elzevir import-model > modelo.csv
elzevir import stage --data-dir DIR --operator 1 preenchido.csv --table
elzevir import preview --data-dir DIR --operator 1 ID
elzevir import confirm --data-dir DIR --operator 1 ID 1
```

The CLI confirmation writes as `--operator`. The audit log records that ID
as the actor of each catalog write, and the writer applies the same account
checks as Staff. Before any record is sent, the confirmation reads the
account as the writer does: a disabled account, or one without the staff
interface or cataloguing permission, is refused with a message that names
the cause, the rule (Staff profiles) and the next step (fix the account or
confirm with another `--operator`). Nothing is stored and the batch stays
ready, so it can be confirmed once the account is fixed. The account is read
at confirmation, not at preview, so a permission withdrawn after the preview
is refused too. The writer still checks every record. An ID with no staff
account is a local operator and is recorded as given, as for CLI
registrations (Paulo, 2026-12-16).

For your own file with the `Título` column, save the recipe below.
Each additional column needs a `[[table.profile.columns]]` entry.
Delimiters are `comma`, `semicolon`, and `tab`. Declare `latin1`
when the source uses ISO-8859-1. To group, declare `group_by = "isbn"`
or `group_by = "title"` in `[table]`.

```toml
[table]
delimiter = "comma"
encoding = "utf8"

[table.profile]
version = 1

[[table.profile.columns]]
position = 1
header = "Título"
target = "Work.title"
trim = true
```

```sh
elzevir import edit --data-dir DIR --operator 1 ID 1 receita.toml
elzevir import preview --data-dir DIR --operator 1 ID
elzevir import confirm --data-dir DIR --operator 1 ID 2
```

### 1.5 Editing before confirmation

For MARC sources, batch rules add, remove, or replace fields and subfields,
or replace text filtered by tag. Individual edits are also available.
Operations are structured, ordered, and execute no code. They apply to
`Record` before `marc_to_bibframe`. Preview shows before, after, scope,
and issues. The stored source is the edited version in ISO 2709. Unedited
UTF-8 ISO 2709 is not reserialized unnecessarily.

For spreadsheets, editing acts on BIBFRAME properties and items, using the
same validators as creation. No operation invents intermediate MARC fields.
Invalid values remain visible for correction. Changing format, rules,
mapping, record selection, grouping, or matching options invalidates the
earlier preview and requires staging again.

### 1.6 Preview, review, and matching

`elzevir import --data-dir DIR --preview ARQUIVO` stages ISO 2709, MARCXML,
MarcEdit, and partial Koha SQL without writing catalog, audit, codes, or
effects. The screen calls the same application function. Catalog queries
use only the read pool through `elzevir-app` ports, including registry
lookups and collisions. `--preview` exits with 1 for any error or pending
required review. A valid preview, including one with warnings, exits with 0.
Direct ISO stays the same.

CLI preview treats a missing database as an empty catalog and requires the
current schema to query an existing database. `--create-codes` is incompatible
with preview. Readers share conversion and mapping with import. Catalog reads
use a snapshot through the read pool. Structural errors in textual formats
interrupt staging. The CLI presents up to three mapped samples and emits all
validation diagnostics for inputs read to completion. On opening a SQLite
database in WAL mode, the library itself may create WAL/SHM sidecar files to
coordinate reading.

The matching actions available in the CLI also apply to prediction. Repeated
keys in the batch require review and point to the first record in that
situation, without assuming the outcome of replacements still pending.
Items discarded by the chosen action are excluded from registry and barcode
validation. For items that would be written, a missing or repeated barcode
requires review unless the collision is covered by an explicit replacement
action.

The initial sample has three records in Work / Instance / Item blocks. All
other records and diagnostics are accessible through pagination. Each block
shows all populated fields of the staged record, with the same labels and
markup as the focused catalog block ([listing](listing.md), items 42 to 45).
The cataloger sees the record as it will be cataloged. Items appear in the
grid table, with branch, location, collection, and policy by registry
**name**. If the registries could not be read, the screen shows only the
count. The MARC source appears beside the blocks (original and, if present,
edited), or below them on a narrow screen. Preview loads the actual
`NewRecord` that the writer would receive, so the blocks show what
confirmation writes.

Rejections with fixed causes (recipe incompatible with source, member
or sheet not selected, column mapping missing or stale, MARC rules on a
spreadsheet, recipe too large, format outside the list) are `BatchRefusal`
variants and appear on screen with their own Fluent message, without
English details. The CLI prints the technical text with column suggestions.
A rejected spreadsheet cell (unknown or ambiguous branch, policy, location,
or collection name, invalid item field, malformed title or identifier,
grouping conflict, and so on) and a duplicate barcode are also typed
variants (`CellReason`). The screen uses Fluent to say "Row N, column M:"
followed by the reason. The column is that of the rejected item field when
the spreadsheet maps it. Other read errors show the general message
translated, with the technical detail and position collapsed.
Each issue identifies position, field/cell, severity, and reason. Physical
lines in multiline CSV are kept distinct from logical record numbers.

An error blocks confirmation until the record is corrected or explicitly
excluded. A warning remains visible for review and does not block on its
own. A barcode missing or repeated in the file or database goes to review
with no automatic generation, renumbering, or discard. Absence can be
explicitly accepted when the model permits it. A collision must be resolved
or receive the item action already allowed by existing matching.

Options are the same as in the [current CLI](command-line.md): without a
rule, `None`; with a rule, ISBN, ISSN, or `KohaBiblionumber`, and actions
for found, not found, and items. The rules in `matching.rs` stay the same.
Preview shows possible matches, including conflicts within the batch. It
neither reserves records nor makes the final matching decision.
For the same input, options, and database state, preview and confirmation
validation must produce the same errors. The writer reevaluates current
state and effects of earlier records. Concurrent changes can change the
predicted outcome. The report distinguishes prediction from actual results.

### 1.7 Staged batch, confirmation, and outcome

In I6 the batch lives in `<data-dir>/imports/<id>/`: immutable original,
format identification, and versioned JSON for edits and choices. The ID
is opaque and system-generated, with no browser-supplied path. Private
permissions and the link to institution and operator restrict access.
Symbolic links are not followed and file names are not reused as paths.

I6 offers `stage ARQUIVO`, `edit LOTE REVISAO RECEITA.json`,
`preview LOTE`, `confirm LOTE REVISAO`, and `cancel LOTE` as subcommands
of `elzevir import`, each with `--data-dir DIR --operator ID` after the
step name (`elzevir import stage --data-dir DIR --operator ID ARQUIVO`).
Without a step, `elzevir import --data-dir DIR ARQUIVO` is still direct
ISO 2709 import. Until 2026-11-19, the steps lived in a separate command,
`elzevir import-batch`. The institution directory must already exist.
The system operator supplies the operator identity in this local CLI.
On Windows, the data directory needs the installation's private ACL.
The CLI confirms under the same writer lock as `elzevir import`, with
`elzevir serve` stopped.

Each confirmed batch, recipe file and mixed selection gets an import number, shown
with its result, and what it did to the catalog is kept so that it can be undone
([undoing an import](undoing-an-import.md)).

In I7, `/equipe/acervo/importar` opens the cataloger's batch list and
offers streaming multipart upload. The session supplies the operator and
the server supplies the institution. The CSRF token precedes the file in
the form and is also checked for edit, preview, confirm, and cancel.
The screen uses the I6 MARC readers, displays detection, and edits the
same structured JSON recipe. Changing readers invalidates the review and
validates the whole file again. Evidence of a spreadsheet, SQL, or a
container prevents selecting a MARC reader. Source review and pagination
stay on the batch route. The server calls the operation shared with the
CLI and uses its own writer to confirm, with the session operator in audit.
A batch whose records were ordered for an acquisitions basket remembers
their positions and is no longer confirmed, since those records were
created or found with their lines; it closes once every record is ordered
([orders](../acquisitions/orders.md), item 15).

After confirmation, the response redirects to the report with counts and
rejection positions. The operator can download this result as JSON. The
ten most recent reports are kept in server memory, each accessible by the
same cataloger until it ages out of the list or the server restarts.
Originals and recipes follow the I6 removal rules.

The initial revision is 1. The JSON recipe replaces the previous recipe
and contains optional `edits`, `exclude`, `accept_missing_barcodes`, and
`matching`. Record numbers start at 1. `accept_missing_barcodes` accepts
items without barcodes in the indicated records. Each rule has a tag, an
optional record, and a `change` operation with `op` and its parameters.
The example edits the first record's title using `245$a`.

```json
{
  "edits": [{"record": 1, "tag": "245", "change": {"op": "replace_subfield", "code": "a", "value": "Título corrigido"}}]
}
```

Rules apply in order. Adding a field places it at the end. Removal,
replacement, and subfield or text edits affect selected occurrences.
Source `999 $c/$d` and `952 $9` must remain intact. Editing only publishes
the new recipe and requires another preview.

On screen, the recipe is edited through a form without JSON. The **Edit
rules** section lists saved rules (scope, field, change, and detail) with a
remove button for each and a form for a new rule: record number (blank
applies to the whole batch), three-digit MARC field, change selected from
seven operations, subfield, value, text to replace, and, for a new or
replaced field, indicators (`#` or `\` for blank) and subfields in
mnemonic form `$aTexto$bMais`, with `{dollar}` for a literal dollar sign.
Control fields (001 to 009) accept neither subfields nor indicators. Each
record in the preview has an **Exclude from import** button. Excluded records
appear in a list with **Include again**. Catalog matching uses four lists
(key, action on match, action on no match, and items). Each submission
writes a new revision through the same operation as the JSON recipe,
checks CSRF and the submitted revision, and rejects invalid input with the
translated message without altering the recipe. The JSON recipe remains
available under **Advanced** for `accept_missing_barcodes`, `table`, and
`archive`. Spreadsheets do not show MARC edit rules.

The manifest binds revision, operator, institution, format, and original
SHA-256. Batch preview verifies this identity, renders a bounded temporary
copy, and marks the revision ready if full validation passes. Confirmation
repeats validation before submitting records. Unedited ISO 2709 goes
through the byte-for-byte copy. Review samples state which records changed
and show changed fields before and after. A manifest persisted as confirming
blocks resubmission after interruption. Cancelling that state requires
`--acknowledge-interrupted`.

State distinguishes staging, under review, ready, confirming, and closed.
Batch revision and original identity bind confirmation to the preview seen.
A change or incompatible version forces a new review. Only one confirmation
can consume a batch. Repeat submission, another tab, or page refresh do not
resubmit the same records.

Confirmation is explicit, after the summary of records and items, warnings,
matching, and replacements. Saving an edit never imports. Writes preserve
pipeline order and per-record transactions and promise no single file
transaction. A full queue applies existing flow control. I/O failure or an
unavailable writer interrupts import. Earlier commits remain.

The outcome adds context to the existing `ImportReport` without changing
its contract: read, staged, explicitly excluded, written, matched, replaced,
ignored, failed, and items added/replaced/rejected. Failures stay in source
order. Position and byte are used where available, line/cell in other
formats. Counts show item rejections and do not claim full success after
interruption.

When confirmation concludes, including with a known partial outcome, or the
batch is explicitly cancelled, the original and batch edits are removed. The screen
reports removal and lets the operator keep the report without copying the
source data. Cancellation prompts for confirmation. Leaving the screen
does not cancel. Batches after a process crash remain marked interrupted.
There is no automatic resubmission because confirmation may have occurred
before the crash. Resuming review or cancelling requires checking the outcome.
No new database idempotency is promised. A cleanup failure is reported and
neither erases evidence of writes nor allows confirmation again.

### 1.8 SQL, containers, and privacy

I9 reads the dump as data. `CREATE TABLE [IF NOT EXISTS]` records column order.
`INSERT INTO ... [(colunas)] VALUES (...), (...)` uses the explicit list or
the previous `CREATE TABLE` order when needed. Keywords accept either case.
ASCII identifiers may be backtick-quoted. A qualified name belongs to the
same schema throughout the read. A duplicate or missing catalog column,
or a row that does not match the declared columns, blocks staging.

The export subset accepts decimal numbers, `NULL`, and UTF-8 values in single
or double quotes, with doubled quotes and the MySQL escapes `\0`, `\b`,
`\n`, `\r`, `\t`, `\Z`, `\\`, `\'`, `\"`, `\%`, and `\_`.
A backslash before a byte above `0x7F` stands for that byte: `mysqldump`
writes it in binary columns, before a byte that could start a character and
does not (`escape_string_for_mysql` in MySQL and MariaDB).
Comments `--`, `#`, and `/* ... */` are recognized, including conditional
exporter comments. The reader treats `DROP TABLE IF EXISTS`,
`LOCK TABLES ... WRITE`, `UNLOCK TABLES`, and UTF-8 `SET NAMES` as dump
headers. Each statement ends with a semicolon. Expressions in values,
other commands, and other escape modes are outside the subset.

`biblio_metadata` requires `biblionumber` and one MARCXML 21 record per
`metadata` column. `items` requires `biblionumber` and `itemnumber`.
Association uses those identifiers and allows items to precede descriptions.
To build `952`, the reader uses the catalog columns mapped in the project
and stores `itemnumber` in `$9`. An existing `952` is recognized by `$9`
or `$p`, checking both when present as well as the mapped columns supplied
by the dump. Equivalent records preserve fields, indicators, and order.
Conflicts, duplicate identifiers, and orphan items block the batch with
a byte position. Source `999$c`, `999$d`, and `952$9` are preserved.

Tables `borrowers`, `borrower_*`, `issues`, `old_issues`, `reserves`,
`accountlines`, and others outside catalog/items are ignored without
materializing their values. None of their content goes into errors, logs,
reports, or saved profiles. A single ignored table is not proof of a full
backup. The combination `biblio_metadata`, `items`, `borrowers`, `issues`,
and `systempreferences` blocks staging even when the declarations appear
beyond the detection sample.

`elzevir import --preview` and the batch workflow accept partial SQL input.
The `import stage` step also accepts explicit `--koha-sql` when the prefix
is inconclusive. In staff, use **Import Koha catalog dump**. The reader
converts the selected catalog to UTF-8 ISO 2709 at the boundary. Recipes and
confirmation use existing MARC review and the same writer.

#### Compressed files and spreadsheets

Uploading through the batch workflow presents the member inventory and the
format detected from contents. Select one file per revision, using the exact
path in `archive.member`. Use an empty list for a root-level spreadsheet.
In XLSX and ODS, also choose the exact sheet title in `archive.sheet`.
Use the I8 recipe in `table` to map custom headers, group records, or
exclude columns. The first occupied row of the sheet is the header. Cells
retain their positions and use values saved in the file. Store identifiers
with leading zeros as text.

A cell formatted as a date is read as the day it shows, `2027-12-31`, with
the time when it has one, `2026-12-30T10:00:00`. A cell with only a time of
day or a duration is read as `10:30:00`. Excel keeps all of them as a number
of days; a number without a date format stays a number, and so does one that
Excel itself cannot show as a date.

```json
{"archive":{"member":["acervo.xlsx"],"sheet":"Livros"}}
```

On the staff screen, open **Import spreadsheet or archive**. Upload the
package, select the member or a workbook sheet in **File or sheet to import**,
map columns for a custom spreadsheet, and review the preview. Choosing a
different member or sheet discards saved column mapping, which described the
previous header. On the CLI, save the recipe above in `receita.json` and
replace `ID_DO_LOTE` with the identifier from `stage`.

```sh
elzevir import stage --data-dir ./dados --operator 1 lote.zip
elzevir import edit --data-dir ./dados --operator 1 ID_DO_LOTE 1 receita.json
elzevir import preview --data-dir ./dados --operator 1 ID_DO_LOTE
elzevir import confirm --data-dir ./dados --operator 1 ID_DO_LOTE 2
```

Confirm the revision indicated by the preview. For a member with inconclusive
detection, the same recipe accepts `archive.format` with a compatible choice
such as `"Delimited"` or `"KohaSqlDump"`. `archive.sheet` applies only to
spreadsheets.

For ZIP, the reader validates the central directory before opening members.
It accepts ordinary classic ZIP entries, stored or Deflate-compressed,
with UTF-8 relative paths. In gzip, members are read separately, with the
header name or an ordinal identifier if missing. Each member undergoes the
same detection and type validation. Quotas include both possible layers and
a spreadsheet's internal parts. Staging verifies actual sizes during
expansion. Paths identify batch members. Expansion uses bounded readers and
does not write files to the supplied paths.

XLSX and ODS are recognized by internal parts and read using `calamine`.
Package XML must be UTF-8. ODS requires a package manifest. Limits on
dimensions, cells, repetitions, and content prevent amplification by
spreadsheet coordinates and metadata before reading. LibreOffice writes the
rest of a formatted sheet as one empty row or cell repeated to the end of
the sheet. What is empty after the last saved value of a row, or after the
last saved row, takes no room and does not count toward the limits; what is
empty before one does. A file over a limit is refused in words that say to
split it or to delete the columns and rows not needed. Macros, formulas, and
external references are inert data. Preview uses saved values and shows the
selected sheet. Confirmation revalidates the original and binds member, sheet,
and recipe to the revision. Tabular records go through the same validators
and I8 writer. Logs include step, position, and issue code, with no cells or
records.

### 1.9 Planned limits

Named constants apply during reading, before allocation or expansion.
MiB/KiB are binary units. These limits belong to the new workflow and do
not reduce the limits or capacity of the existing direct ISO importer.

| Constant | Value and scope |
|---|---|
| `MAX_IMPORT_FILE_BYTES` | 512 MiB per upload or staged file, including CLI `--preview`. |
| `MAX_IMPORT_RECORDS` | 100,000 records per staged batch. |
| `MAX_PREVIEW_RECORDS` | 3 records on the first page, with full diagnostics accessible. |
| `MAX_STAGED_BATCHES` | 10 batches per operator ([import-recipe.md](import-recipe.md), point 11). |
| `MAX_STAGED_BATCH_BYTES` | 1 GiB per batch, including original, edits, and reports. |
| `MAX_OPERATOR_BYTES` | 4 GiB of staged batches per operator, reserved before accepting concurrent work. |
| `MAX_LIBRARY_BYTES` | 16 GiB of staged batches for the whole library; a batch whose manifest cannot be read counts here only. |
| `MAX_IMPORT_EDITS` | 10,000 operations per batch. |
| `MAX_BATCH_MANIFEST_BYTES` | 1 MiB of metadata and JSON recipe per batch. |
| `MAX_IMPORT_PROFILE_BYTES` | 1 MiB per TOML mapping. |
| `MAX_XML_DEPTH` | 32 levels. DTD and external entities forbidden. |
| `MAX_XML_ELEMENT_BYTES` | 1 MiB cumulative direct content per element. Descendants count toward the record. |
| `MAX_XML_RECORD_BYTES` | 1 MiB per XML record. |
| `MAX_XML_ELEMENTS_PER_RECORD` | 20,000 elements per record. |
| `MAX_TABLE_ROWS` | 1,000,000 total logical rows, including items and tables. |
| `MAX_TABLE_COLUMNS` | 1,024 columns per table. |
| `MAX_TABLE_CELL_BYTES` | 64 KiB per decoded cell. |
| `MAX_TABLE_ROW_BYTES` | 1 MiB per decoded logical row, including multiline CSV. |
| `MAX_MRK_LINE_BYTES` | 1 MiB per line. |
| `MAX_MRK_RECORD_BYTES` | 1 MiB per text record. |
| `MAX_MRK_LINES_PER_RECORD` | 20,000 lines per record. |
| `MAX_MRK_INPUT_BYTES` | 512 MiB of `.mrk` input. |
| `MAX_MRK_RECORDS` | 100,000 records per `.mrk` input. |
| `MAX_SQL_STATEMENT_BYTES` | 16 MiB per statement, including when ignoring a table. |
| `MAX_SQL_COLUMNS` | 1,024 columns per declaration or row. |
| `MAX_SQL_IDENTIFIER_BYTES` | 64 bytes per recognized SQL name. |
| `MAX_SQL_VALUE_BYTES` | 1 MiB per retained catalog value. |
| `MAX_SQL_ITEMS` | 1,000,000 items in `items` rows. |
| `MAX_SQL_DDL_DEPTH` | 32 levels of parentheses in table definitions. |
| `MAX_ARCHIVE_MEMBERS` | 1,000 members, counting directories and spreadsheet packages. |
| `MAX_ARCHIVE_EXPANDED_BYTES` | 512 MiB total expanded size per batch. |
| `MAX_ARCHIVE_RATIO` | 100:1 per member and cumulative, also checked during expansion. |
| `MAX_ARCHIVE_DEPTH` | 2 nested containers, counting the spreadsheet package. |
| `MAX_ARCHIVE_NAME_BYTES` | 256 bytes per member name. |
| `MAX_WORKBOOK_CELLS` | 1,000,000 cells in the package and the rectangular area of the sheet read. |
| `MAX_WORKBOOK_SHEETS` | 256 sheets per workbook. |

Converted MARC also follows the existing `Limits` and ISO 2709 writer
(99,999 bytes per record, 5,000 fields). BIBFRAME descriptions and values
follow the current limits and validators in [complete BIBFRAME](complete-bibframe.md).
Each batch reserves space for two manifest versions so atomic updates and
cancellation work even close to the quota. Absolute paths, traversal paths,
links, devices, and duplicate entries that would overwrite content are
rejected during extraction. Hitting a limit is an explicit error. Incomplete
validation is never reported as success. Old batches are never silently
discarded to free space.

## 2. Origin in Koha

Established references: `reference/koha/tools/stage-marc-import.pl`,
`tools/manage-marc-import.pl`, and `C4/ImportBatch.pm` (including
`_get_commit_action`), described in [matching](record-matching.md).
No Koha staging tables are ported and no Koha importers are run.
I0 made no new comparison against a Koha installation. In I9, table
structure comes from `installer/data/mysql/kohastructure.sql` in the pinned
Koha. Metadata reading and item projection follow the references
`Koha::Biblio::Metadata::record` and `Koha::Item::as_marc_field` and their
respective tests in `t/db_dependent/Koha/`.

Interaction inspiration: `PauloFBaldiFH/koha.nexus`, `docs/magic-import.md`,
`docs/field-mapping.md`, and `panel/kei_panel/screens/fieldmap.py`.
Spreadsheet-to-MARC conversion, identifier removal, item type defaults,
material inference by type, and write workflows are not copied. Marva/LC
may inspire the visual layout of the blocks, without copying code.

## 3. Parity

`livre` for detection and interaction. MARC export remains in required
parity. The existing evidence for import, matching, mapping, export,
creation, CLI, and BIBFRAME coverage stays unchanged.

| PR | Delivery and specific evidence, in addition to full regression coverage |
|---|---|
| I0 | This spec, ADR, interaction contract, and references only. Paulo's review. |
| I1 | Fixed digest of the 200 records with the setup from `the_staff_export_imports_whole`. Test only. |
| I2 | Pure detector, synthetic fixtures, and rejection of unimplemented formats before writing. |
| I3 | MARCXML with `quick-xml`, fuzzing, I1 digest, and byte-for-byte export of the 200 records converted in the test. |
| I4 | `.mrk` reader and import, escapes, and fuzzing. Generate the text version in the test and obtain the I1 digest and byte-for-byte ISO export. |
| I5 | Full staging and CLI `--preview`, identical digest before and after, and errors equivalent to confirmation. |
| I6 | Batches outside the database and editing. With no edits, retains the I1 digest. Editing one field changes only that field in export. |
| I7 | Authenticated screen, permission/CSRF, Fluent en/pt-BR, new HTML snapshots, and evidence for the function shared with the CLI. |
| I8 | CSV/TSV, fuzzing, and generated template. Twenty synthetic books, reimport by ISBN without duplication, valid MARC, registries by name, transactional rejection per item, and blocking duplicate barcodes in the batch. |
| I9 | SQL as data, fuzzing, and a synthetic dump generated from the 200 records, with I1 digest and private tables ignored. |
| I10 | `calamine` for `.xlsx`/`.ods`, ZIP/gzip, and fuzzing, with I8 evidence and rejection of a compression bomb. |

Each new reader gets a target in `fuzz/fuzz_targets/`. Approved dependencies:
`quick-xml` (MIT), `csv` (MIT/Unlicense), `calamine` (MIT, I10 only),
and Axum's `multipart` feature. I0 adds none. Another dependency requires
asking in the PR before implementation.

Each PR reports before/after tests, fmt, clippy, nextest, deny, and `xtask ci`
summaries, a diff against the base, and no changes to protected files.
Starting at I3, it also measures the import benchmark. A drop of more than
10% against the [import §4](import.md) baseline requires an explanation and
measurement conditions. New fixtures are synthetic. Old tests, existing
snapshots, and the 200-record fixture are left as they are.

## 4. Edge cases

1. Empty file or separators only: zeroed preview, with no write commands.
2. False extension, XML within SQL, short prefix, and tied detection:
   present evidence. Full validation does not accept an incompatible change.
3. Truncated record, XML with an external entity, `.mrk` with an unknown escape,
   and a cell above the limit: error with location, with no guessed fix.
4. Two identical headers, a reordered column, or an incompatible profile:
   column identity preserved and incomplete mapping blocked.
5. Missing or repeated barcode in file and catalog:
   explicit review, with no automatic generation, replacement, or omission.
6. Unknown branch, identical names in separate registries, and a location
   in another branch: resolve identity through the registry or reject.
7. Two rows with the same ISBN: stay separate without a grouping option.
   Different data within a group requires the cataloger's choice.
8. Format, edit, or matching change after preview: invalidate the old
   result even if another tab tries to confirm that revision.
9. Catalog state changed during review: the writer decides again. Actual
   rejection and prediction appear separately in the report.
10. SQL with columns out of order, quotes, multiline XML, orphan items,
    private tables, or a full schema: honor grammar, review, and rejection.
11. ZIP with traversal, links, duplicate names, excessive ratio, or nested
    spreadsheet: reject before writing beyond limits.
12. Crash, no space, batch limit, concurrent confirmation, or cleanup
    failure: preserve known state and avoid blindly resubmitting records.
13. `Esc`, navigation, expired session, or validation error: never discard
    edits silently or treat leaving the screen as confirmation.

## 5. Deviations

No new deviation in an area requiring parity. Review improvements preserve
existing matching and export. If a solution requires a behavior change to
`import_marc21`, matching, mapping, or schema, stop and ask in the PR before
making it. An uncovered real format or seemingly personal data also requires
pausing analysis and asking for guidance.

## 6. Outside the scope of the historical I0–I10 deliveries

The [v4](universal-import-v4.md) proposal adds authorities and patrons as
independent classes and optional circulation with dependencies. The exclusions
below describe the original series and the limits of its readers.

- Implementation in I0 and starting another PR before merging the previous one.
- Importing authorities (task 2.9), patrons, circulation and holds
  (Phase 3), passwords, and restoring a full Koha database.
- Dedicated Biblivre, Pergamum, and ISIS readers, UNIMARC,
  `.xls`, `.dbf`, and unspecified SQL grammars.
- Spelling correction, automatic capitalization, AI, and automatic generation
  of barcodes or institutional defaults.
- Changing `marc_to_bibframe`/`bibframe_to_marc` behavior, `matching.rs`
  rules, `MarcReader`, schema, migrations, tests, or existing snapshots.
- Changing `creating.rs` and `editing.rs`. Any public helper needs a separate
  commit with no behavior change and a scope review.
- A second writer, global batch transaction, writes from preview, or a
  new guarantee of automatic retry after an unknown outcome.
