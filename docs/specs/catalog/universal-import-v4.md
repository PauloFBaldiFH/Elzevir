# Universal import of catalog, patrons, and authorities

Proposed contract following the 2026-11-28 study. Behavior delivered through
PR #304 is described in the [I0–I10 spec](universal-import.md). The order in
which deliveries are approved is in [doc 03](../../architecture/03-reconstruction-strategy.md).

## Unit of work and privacy

The operator chooses a stable institutional source and gathers one or more
exports **declared compatible**. Each member has a batch identifier, size,
SHA-256, logical path, format, and set. File name, hash, and date help identify
an export. Another export from the same installation keeps its namespace.
Copies with identical hashes are reported before aggregation. Databases from
two branches with independent local sequences need distinct namespaces.

Inventory starts with no targets selected. It distinguishes catalog
(including holdings and items), patrons, and authorities. The operator can
select any nonempty subset of the three classes. Transactions are an additional
choice, requiring circulation permission and resolved patron and item
references. Preserve references to excluded classes as typed pending entries
when the selected operation depends on them. Reject invalid links even when
another object has the same name or number.

The server checks class permissions, session, batch ownership, revision, and
CSRF on every Staff operation. The CLI enforces the same personal data access
policy and uses the same application port. When `--operator` names an existing
staff account, the CLI refuses source sets (staging, preview, inspection and
mixed review) unless the account is active and holds the permissions Staff
requires; an ID with no staff account is a local operator, as for CLI
registrations. Inspection covers every reader, column and key inspection
alike. Catalog access does not grant access
to the patron grid. Restrict mixed originals and staging to staff authorized
for the classes present, even for a bibliographic-only preview. A partial Koha
SQL dump staged as a single catalog file may declare only tables on a closed
list of catalog tables (records, items, authorities, frameworks, item types,
branches, and authorized values). Any other declared table, even one created
with no rows, or a dump that cannot be read to the end, needs mixed-source
access. Without it, staging
refuses the file and keeps no batch, and switching a staged file to the SQL
reader is refused. Show counts and technical locations to users with inventory access. Forbid credentials,
privileges, tokens, and PII in logs, exportable recipes, RDF, public search,
and AI services. Incidental secrets stay in the private original during its
retention period. Test retention, expiration, directory permissions, recovery,
and disposal before using a library's copy. The dedicated Koha migrator retains
its operational contract and permissions.

## Evidence, plan, and staging

1. Detect by signature, structure, and full validation within limits.
   Separate transport, dialect, system/version, and role by record/table.
   Report ignored or undecodable members, reason, and known count.
   Preserve physical position, lexical form, repetition, order, indicators,
   and charset. Start the spreadsheet at its first row if the header is uncertain.
2. Represent only operations needed for the approved recipe. Start with
   selection by member, column/path, and occurrence, simple/composite keys,
   joins and code resolution, filters, constants, and mapping by role.
   Missing, null, empty, and invalid values have distinct effects. Keep the
   original and transformation separate. The MVP can rescan the private source.
   Require measurement and a retention decision before adding disk-based staging.
3. Offer competing proposals with inspectable evidence and counts (distinct
   parents, non-null references, resolved, orphaned, and ambiguous). Orphan
   references are graded evidence, never a silent veto nor a silent
   acceptance: a relation with up to 5% orphans can be proposed for review,
   never preselected
   ([ADR 0022](../../adr/0022-orphan-references-as-graded-evidence.md),
   [bands](structural-inventory.md#orphan-references-as-graded-evidence-definition-orphans-1)). Qualify
   local identifiers by origin, entity, system, and lexical value. A repeated
   ISBN, label, or card requires review. Inclusion of values between columns
   alone is insufficient to link. Conflicts of role, ownership, circulation,
   or origin prevent replacement.
4. Bind the plan to the digest of all members, selection, reader version,
   recipe version, chosen registry entries, and batch revision. Invalidate
   preview if any change. Use the same deterministic staging in CLI and Staff.
   Any AI suggestion goes through the same checks and changes a proposal only
   after review. Execution depends solely on the approved plan. The
   tabular form of that plan, version 1, is the
   [executable import recipe](import-recipe.md).
5. The writer revalidates version, candidates, permission, libraries, and
   dependencies in the affected unit's transaction. It writes identity,
   pending reindex effects, and a durable outcome together with the unit.
   Persist the resume position tied to that outcome. If the process fails
   after commit and before the receipt, a retry identifies the earlier
   outcome. The unit policy must preserve atomicity of an Instance and its
   approved items.

## Rules by class

- **Catalog.** Use Work/Instance/Item and the existing bibliographic
  projections. Distinguish holdings, physical item, accession number, copy
  number, barcode, enumeration, chronology, circulation, and availability
  status. Preserve absent local fields, note privacy, repeatable 245, and MARC
  origin. Ask for the policy for unknown branches/collections and distinguish
  addition from editing. Never manufacture an item to satisfy a reference.
- **Authorities.** Identify by record (including leader/06 and MARC21 or
  UNIMARC family). Separate authorized form, variants, typed relationships,
  qualifiers, ordered subdivisions, sources, public/restricted notes,
  vocabulary, agency, $0 and $1. Record unprojected fields in the original.
  Use native Agent, Subject, and links. Allow standalone authorities and
  namesakes. Create identities before resolving reciprocal relationships or
  forward references. Catalog before or after authorities must converge to
  the same confirmed link, retaining role and origin. Transcribed authorship
  on its own only provides a mention.
- **Patrons and transactions.** Approve categories and branches, masks and
  dates under an explicit convention, without changing existing zeros. Local
  identity, card, and document may differ. Staff member, application user,
  author, and intellectual contributor have distinct roles. Import minimal
  account data and authorized dependencies. Ignore authentication and privileges.
  Historical transactions observe consent, retention, and privacy. Abstain
  for an occurrence without a patron/item, an undefined event, or an item
  already checked out. Require independent evidence of date/status and
  consistency of the circulation ledger. Historical import does not trigger
  notices, fines, or current holds as side effects.

## Streaming PostgreSQL inventory (1a approved)

For textual PostgreSQL, inventory accepted statements and data blocks,
counting lines up to the COPY terminator. Recognize schema-qualified
identifiers, column order, and lexical null. Distinguish truncated lines,
wrong column counts, incomplete blocks, and escapes. DDL and external
commands are not executable. Reject COPY PROGRAM, external files, and other
options with no proven grammar. Content that looks like a command within a
value remains data. Keep cumulative limits per batch, member, line, and
value. Report an empty table as present and empty. The test must prove
absence of writes even with malformed input and cancellation, and compare
the CLI inventory with authenticated Staff.

The local CLI offers `elzevir import inventory ARQUIVO` with JSON output.
In Staff, the inventory form requires a session with cataloging, patron, and
circulation permissions because the dump class is unknown on upload. The file
is read once. The response contains the table, COPY column order, and totals
for rows, null values, and empty fields. It returns no values. The result is
transient, with no batch ID or confirmation action that might use a stale
read. Cancelling closes the stream and discards the totals. A declaration
without COPY appears with zero rows and no COPY columns.

The reader accepts a textual source of up to 512 MiB with physical lines up to
4 MiB, fields up to 1 MiB, headers up to 64 KiB, 1,024 tables, and 256 columns
per COPY. It accepts simple ASCII identifiers, including quoted and
schema-qualified ones. It validates column count and order in each block.
It accepts UTF-8 headers and explicit UTF-8 declarations, LF/CRLF, tab
delimiters, and textual escapes in values, including literal backslash and a
tab encoded as `\t`. Modified layouts, CSV/binary data, and physical
continuations require another reader or export. DDL statements are structural
evidence. Every other statement is stepped over, as the next section says.

### Text of a current `pg_dump` (6a.3)

[ADR 0047](../../adr/0047-tables-of-a-dump-as-recipe-members.md), decision 7
(Paulo, 2026-12-25). The same reader takes the whole text that `pg_dump` and
`pg_restore -f` write, functions, triggers, views and settings included, and
gives the same rows as the custom archive. It reads table declarations and
COPY blocks, and never runs anything.

1. **Where a statement ends.** At a `;`, as `psql` finds it: one inside
   `'...'`, `E'...'` with its backslashes, `"..."`, a dollar-quoted body, a
   `--` or nested `/* */` comment, parentheses, or the `BEGIN ATOMIC ... END`
   body of a function ends nothing. Text in there that looks like a COPY
   block is not one.
2. **Stepped over whole:** every statement that is not named below, of any
   length, and the `\restrict` and `\unrestrict` lines between statements,
   which `pg_dump` writes since August 2025. Large objects are counted by the
   call that creates them, as in the archive.
3. **Refused by name, with the line,** because the rows would read
   differently: an encoding other than UTF-8, `standard_conforming_strings`
   off, a `search_path` other than the empty one, `RESET`, and a rename or a
   change of schema of a table.
4. **Refused by name, with the line,** because rows would be missing or
   wrong without a word: `INSERT` (`pg_dump --inserts`), `UPDATE`, `DELETE`,
   `MERGE`, `TRUNCATE`, `WITH`, `DO`, `CALL`, `EXECUTE` and `ROLLBACK`, a
   `DROP` after a table, `CREATE TABLE ... AS`, a query that calls anything
   outside `pg_catalog`, and every other `psql` command, such as `\connect`.
   Changes to `pg_catalog` itself, which `pg_dump` writes for statistics, are
   stepped over.
5. **Declarations.** The name counts, with its schema; `UNLOGGED`,
   `INHERITS`, `PARTITION BY` and options after the columns are taken. The
   columns come from the COPY block. A declaration or COPY header over 64 KiB
   is refused.
6. **Not covered.** `pg_dump` before March 2018 names tables without their
   schema after a `SET search_path`, and is refused by point 3. A table
   without any column has no column list in its COPY and is refused.

## PostgreSQL custom archive (5c)

Delivery 5c of [ADR 0036](../../adr/0036-import-step-5-review-and-binary-sources.md)
(Paulo, 2026-12-24). `pg_dump --format=custom` writes a binary archive that
starts with `PGDMP`. Biblivre's own backups are one. Every place that reads
a text COPY dump also reads this archive, by its first bytes: the inventory
of the CLI and Staff, the mixed review, the `copy` projections of records,
catalog, registrations and circulation. Nothing is executed and no
PostgreSQL program is needed.

1. **What is read.** The header, the table of contents and the data of each
   `TABLE DATA` entry, whose bytes are COPY text. The entry's own `COPY`
   statement gives the table and its columns, and the rows go through the
   same rules and limits as the text reader: 1,024 tables, 256 columns,
   lines up to 4 MiB, fields up to 1 MiB, simple ASCII identifiers. A
   `TABLE` entry without data appears with zero rows, as a declaration
   without COPY does. Functions, sequences, constraints and other entries
   are structure: they are skipped by length and never parsed as SQL, so an
   archive with functions is read where its text form is refused.
2. **Versions.** Only archive version 1.16 is accepted, which `pg_dump` 17
   and 18 write. Another version is refused naming the version found. A
   version is added with a fixture written by its `pg_dump` and that
   version's `pg_restore` reading as the oracle.
3. **Compression.** Data stored without compression or compressed with
   zlib (`gzip` in `pg_dump`, its default). `lz4` and `zstd` are refused by
   name.
4. **Refused by name.** The tar format, whose archive starts with a tar
   header, and the contents file of a directory dump, `toc.dat`, which
   starts with `PGDMP` and holds no rows; a dump made with `--inserts`, whose data is
   SQL and not COPY; an encoding other than UTF-8; data for an entry the
   contents do not list, or data twice for one; and an archive that ends
   before every listed table has its data. Each refusal names the way out
   when there is one (`pg_dump --format=custom --compress=gzip`).
5. **Large objects** are not table rows. They are skipped by length, and
   the inventory says that the archive holds some, since a system may keep
   files such as covers or digital copies there.
6. **Limits.** The archive as stored and its rows as text are each limited
   to 512 MiB. The contents are limited to 65,536 entries, 16 MiB of text
   in all and 1 MiB per text. Expanding stops at the limit, so a small
   archive cannot expand without bound. Sizes that are negative or larger
   than what is left are refused before anything is reserved.
7. **Errors** give the byte of the archive and the reason, never a value.

**Evidence.** The oracle is `pg_restore` 17.10 (from Ubuntu's own archive),
recorded as text so that CI needs no PostgreSQL: for each table, its rows
and the SHA-256 of its COPY lines. `biblivre_teste.dump` (`pg_dump` 17.7,
zlib) agrees on its 61 tables, byte for byte. Synthetic archives written by
`pg_dump` 17.10 from a fictional database cover data without compression,
nulls, empty text, escapes, quoted names, an empty table and large objects.
Exit class N2 for version 1.16.

## Private source set (1b)

Staff select 1 to 64 local files from the same compatible export and provide
the stable institutional source. On the CLI, use `elzevir import
stage-set --data-dir DIR --operator ID --origin ORIGEM ARQUIVO...`. On the
import screen, use the source set form with cataloging, patrons, and
circulation permissions. Those privileges and ownership also apply to
listing, review, and removal. Single-file batches created through the
previous workflow retain their original contract.

The manifest keeps the source, position (starting at 1), logical name,
size, starting byte offset, SHA-256, and the format hypothesis derived from
each member's prefix. Local member identity is batch plus position.
Duplicate names remain distinct. Identical content refers to the first
occurrence. To select members of ZIP or gzip, stage the container first with
`elzevir import stage`. In the inventory, count entries from 1.
For example, `elzevir import archive-set --data-dir DIR --operator ID
--origin ORIGEM LOTE REVISAO 3 1` creates another batch with members 3 and 1,
in that order. In Staff, open the container draft, give the origin, and
select the desired members. The revision, ownership, and original SHA-256
are checked before extraction. The reader validates the whole container,
including unselected members and names in nested containers. Repeated or
nonexistent positions invalidate the entire operation.

For each extracted member, the manifest also records the exact path at each
container level. The container SHA-256 binds the selection to the source.
The new batch contains the member bytes and can be reopened after cancelling
the container batch. A spreadsheet selected within a ZIP retains all its
sheets. Choosing just one sheet for the catalog remains available in the
mapping form.

Capture is private and all or nothing, under the existing lock and quotas.
The supplied name never becomes a storage path. Limit the set to 512 MiB in
total. A read failure or incomplete upload discards the capture. The verify
action in preview rereads the bytes and checks digests, member limits, and
the exact end of the original. The set remains available for review and
cancellation. Discovery does not authorize catalog editing or confirmation.
Links between files can be checked in the [1c relationship preview](cross-source-relationships.md).

## Biblioteca Fácil backup (5d)

Delivery 5d of [ADR 0036](../../adr/0036-import-step-5-review-and-binary-sources.md)
and first part of `X-04`. Biblioteca Fácil writes its whole database to one
`.bkp` file. Elzevir reads it as a dump: the tables are listed, chosen and
written as in "Tables of a dump as members", on the screen and on the command
line, and nothing in the file is executed. A set may keep other tables of the
same backup out, such as the users with their passwords.

1. **The file.** A fixed signature of 16 bytes, when the backup was made and
   its description, the names of the tables, and then the files of a DBISAM
   database: for each table one `.dat` with the rows and one `.idx`. Each
   file is stored in chunks of 64 KiB compressed with zlib. The indexes are
   decompressed only to check their size. Eight bytes of the header have no
   known meaning and are not read.
2. **A table.** The header states the columns, the size of a row and how many
   rows there are. A column has a name, a type, a size and a place in the
   row. A row starts with a mark that says whether it was deleted and with
   the MD5 of its own columns.
3. **Nothing disappears in silence.** The whole file is refused, naming the
   table, when the MD5 of a row is not the one it carries, when the rows are
   not as many as the header states, when a table that is listed has no
   rows file, when a file comes twice or is not listed, or when the size is
   not the one of the stated rows. MD5 finds damage here; it proves nothing
   about who wrote the file.
4. **Deleted rows.** The database keeps the space of a row its own system
   deleted. Those rows are not data: the listing counts them apart
   (`deleted`) and they are never written. A work the library marked as
   excluded or withdrawn is not one of them: it is a row like any other, and
   its `T09_EXCLUSAO` or `T09_BAIXA` has the date.
5. **Values.** Text is Windows-1252 and becomes UTF-8. Dates are written as
   `2026-09-30`, yes or no as `true` and `false`, whole numbers as digits,
   and a value the row does not have as a blank cell. A type no sample has
   shown is refused by table, column and row, unless the column is left out.
   So is a text with a byte Windows-1252 does not define, and a date outside
   the calendar.
6. **Keys.** The database declares no reference. The system numbers the rows
   of each table with one column and gives a reference the name of the column
   it holds: `T09_NUMEDITORA` holds the `T06_NUMEDITORA` of a publisher.
   Elzevir lists the counter as the primary key, and as a foreign key each
   column whose name after the first `_` is the one of the counter of exactly
   one other table. The rehearsal checks them as any declared key.
7. **What is refused.** Another signature inside the tables (another version
   of the database), a language other than Portuguese of Brazil, files stored
   without compression, and files of another kind, such as the `.blb` of a
   DBISAM table with long texts or pictures. No sample has shown one, so none
   is guessed.
8. **Limits.** 512 MiB decompressed, 256 tables, 1,024 columns.

**Evidence.** The only sample is a backup of 30 September 2026 with 15 tables,
3 works, 11 authors, 9 publishers, and no patron and no loan. There is no
report from the system itself, so the answer key is of two kinds: the number
of rows each table states, which the database wrote and not Elzevir, and a
[separate reader](../../evidence/import-v4/biblioteca-facil/README.md) that
shares no code with Elzevir and gives the same cells. Tables of patrons and
loans are empty there: their columns are read, but no row of theirs has been
seen. A real backup can show a type or a file that is refused today. Exit
class N2.

## ISIS databases (5e)

Delivery 5e of [ADR 0036](../../adr/0036-import-step-5-review-and-binary-sources.md)
for ISIS, second part of `X-04`. CDS/ISIS, WinISIS and the programs built on
them keep one database, a *base*, in a group of files with one name:
`BIBL.MST` has the records and `BIBL.XRF` says where the current version of
each one is. Elzevir reads the two together as a dump: the tables are listed,
chosen and written as in "Tables of a dump as members", on the screen and on
the command line.

1. **The files.** The operator brings the `.mst` and the `.xrf` of the base in
   one source set. The `.fdt`, when it is there, gives the names of the
   fields. The files are matched by name, whatever the case of the letters.
   The index files (`.cnt`, `.n01`, `.l01`, `.ifp` and the rest) hold only the
   search index, so they are not needed and are not read. A set without the
   `.xrf` is refused and says which file is missing: ISIS writes a shorter
   version of a record over the longer one and leaves the rest of the old
   bytes behind, so the `.mst` alone does not say where each record starts.
2. **A record** has a number, the MFN, and fields. A field has a tag, a number
   from 1 up, can come several times, and can have subfields, each after `^`
   and one letter or digit. ISIS takes `^A` and `^a` for the same subfield, and so
   does Elzevir. Text before the first subfield, such as MARC
   indicators, is a value of the field itself. A `^` before anything else is
   text.
3. **The main table** has the name of the base and one row for each record,
   in the order they are in the file. Its columns are `mfn` and one for each
   tag and subfield that some record has: `200` for the field itself and
   `200^a` for a subfield, followed by the name the `.fdt` gives to the field.
   When a field comes more than once in a record, its values are in one cell,
   in order, with a separator between them. Each subfield of that field then
   has one part for each time the field comes, blank where it lacks it, so
   that the parts stay side by side.
4. **The separator** is `|`, or the first of `~`, `\` and `` ` `` when `|` is
   in some value of the base. A base that uses all four is refused. The new
   set keeps which columns are lists, and the proposal writes the separator in
   the draft of the recipe.
5. **One table for each repeated field**, named `BIBL.990`, has the same
   values with one row for each time the field comes: `mfn`, `occurrence` and
   the columns of that field. It is there for copies, which a recipe reads
   from a table of their own. Its declared primary key is `mfn` with
   `occurrence`, and `mfn` is a declared foreign key to the main table.
6. **Deleted records.** ISIS keeps the bytes of a record it deleted, and
   later only its number. Neither is data. They are counted apart
   (`deleted`), and rows and deleted records together are always the highest
   MFN the base gave. Older versions of a record are not counted.
7. **Characters.** The files do not say how text is written. WinISIS and
   CDS/ISIS for DOS use a DOS code page, and other programs use Windows-1252
   or UTF-8. Elzevir proposes UTF-8 when all the text reads as UTF-8, and
   otherwise the one of code page 850 and Windows-1252 that makes more of the
   bytes a letter of Portuguese, Spanish, French or Italian. The page and the listing say
   which one was proposed and the operator can choose another (`--text`),
   code page 852 of Central Europe included. A value with a byte the chosen
   one does not define is refused by table, column and row. The names of the
   `.fdt` only label columns and always take the proposed one.
8. **Nothing disappears in silence.** The whole base is refused, naming the
   record, when the `.xrf` has fewer or more records than the `.mst` says,
   when it points outside the file or into another record, when the record
   there has another number, or when the sizes in the record do not add up.
9. **What is refused.** A `.mst` of another layout: the variants some programs
   write for Linux or for bases over 500 MB. No sample has shown one, so none
   is guessed.
10. **Limits.** 512 MiB for the `.mst`, 64 MiB for the `.xrf`, 1 MiB for the
    `.fdt`, and 1,023 columns besides `mfn`.
11. **What it is not.** A base whose tags are MARC21 or UNIMARC is read here
    as tables too. ISIS itself can export such a base as ISO 2709, which the
    ordinary import reads as records.

**Evidence.** Two small public bases, one written by WinISIS and one by IsisMarc,
with five records each. Every field of theirs is read the same by the Perl
module they come with and by a
[separate reader](../../evidence/import-v4/isis/README.md), whose tables
Elzevir gives cell by cell. They showed what the manual of UNESCO does not say:
lengths written negative, and the bytes that a shorter version leaves behind.
They have no patron. No base of a real library has been read, and the proposal
of characters was tried only on invented Portuguese text. Exit class N2.

## Tables of a dump as members (6a)

[ADR 0047](../../adr/0047-tables-of-a-dump-as-recipe-members.md) (Paulo,
2026-12-25). A database dump is a container of tables. The operator picks
tables of a dump that is a member of a source set, and each becomes one
CSV member of a new set, which the rest of the tool reads like any table.
Delivery 6a.1 is the command line; 6a.2 brings the same to Staff, 6a.3 the
text of a current `pg_dump`, and 6a.4 the keys the dump declares.

1. **Which dumps.** The PostgreSQL archive of 5c, the text COPY subset the
   inventory accepts, and the SQL VALUES files the structural inventory
   accepts (`mysqldump`), the backup of Biblioteca Fácil (5d), and the base of
   ISIS (5e), known by its first bytes or by the name `.mst`. The text of a current `pg_dump` is one of the COPY
   dumps since 6a.3. The archive and the backup are known by their first bytes; a text
   dump is read as COPY when its first 64 KiB have a line that starts with
   `COPY ` or name a PostgreSQL dump, and as SQL VALUES otherwise. The
   answer names the reader used.
2. **Listing.** `elzevir import tables --data-dir DIR --operator ID BATCH
   REVISION [--member N]` prints, for each table, its name, its columns in
   dump order and its rows, and the number of large objects of an archive.
   No value is printed. `--member` can be left out when the set has one
   member.
3. **Extracting.** `elzevir import table-set --data-dir DIR --operator ID
   BATCH REVISION [--member N] [--leave-out TABLE.COLUMN]... [--text CODE] TABLE...`
   creates another set with 1 to 64 tables, in the order given. Table names
   are the ones the listing prints. An unknown table or column, a repeated
   table, or a table with every column left out refuses the whole request
   before anything is staged.
4. **The member.** UTF-8 CSV with commas, `\n` line ends and the kept
   columns' names as header. A cell is quoted only when it holds a comma, a
   quote or a line break; a row of one blank cell is `""`, since an empty
   line is no row. The member is named `TABLE.csv`. The same dump and
   choices give the same bytes and so the same SHA-256.
5. **Values.** COPY escapes and SQL literals are decoded. Every other value
   keeps its text. NULL and an empty text both become a blank cell, and the
   manifest counts them apart for each table.
6. **Refused, naming the table, the column and the row** when a kept column
   has it: a value that is not UTF-8 or holds a zero byte, a cell over
   64 KiB, a row over 1 MiB, and an expression that would have to be
   evaluated, such as `NOW()`. A table is refused by name when it has more
   than 999,999 rows, when an `INSERT` gives it no column names, or when an
   `INSERT` does not list a kept column, whose value would be the default
   of the source system. Leaving the column out is the way past a refusal
   that names one. `INSERT IGNORE` is refused, since it can drop rows.
7. **What the new set keeps.** The origin and the class of the set it came
   from, so a row keeps its identity. The dump's SHA-256 as the container,
   the dump's name and the table as the member's path, and, for each
   member, the reader, its version, the columns left out, the rows and the
   two counts of point 5.
8. **Limits and privacy.** The permissions of a source set. Only the chosen tables and columns are written.
   The tables are written once to the batch's private scratch, under the
   staging quota, and removed when the set is ready or fails; the set is
   limited to 512 MiB like any other. The dump is not changed and keeps its
   own removal date.
9. **On the staff screen (6a.2).** A set whose files may hold a dump (their
   format was not recognized as records or a table) offers **See the tables
   of the dump**, `GET /equipe/acervo/importar/{id}/tabelas?member=N`. The
   page lists every table with its rows, how many there are in all, and its
   columns folded under each one; the operator marks tables, and the columns
   that stay out. A table without column names has no mark, and a column that
   some rows do not state says that it has to stay out. The same address by
   `POST` stages the set as the command does, byte for byte, with the page's
   revision. A refusal (nothing marked, more than 64 tables, or what points
   3 and 6 refuse) makes no set, says why and what to do next, and gives the
   page back with everything that was marked.
10. **Deleting the dump.** The new set opens with an offer to delete the set
    that holds the dump, naming every file that goes with it and the day the
    daily removal would delete it. Only the set whose member has the dump's
    SHA-256 can be deleted from there, and only that one: the chosen tables
    stay. The offer is made once, when the set is made; the dump's own page
    can delete it at any time.
11. **Tables of a dump captured for patrons or authorities** stay in a set of
    that class, and the page goes on to that class's import. As on the command
    line, this needs the permissions of a source set.

### Declared keys (6a.4)

[ADR 0047](../../adr/0047-tables-of-a-dump-as-recipe-members.md), decision 6.

1. **Read with the tables.** The primary and foreign keys that the dump
   declares: `ALTER TABLE ... ADD CONSTRAINT` in the text of `pg_dump`, the
   `CONSTRAINT` and `FK CONSTRAINT` entries of its archive, and, in a
   `mysqldump` file, `CREATE TABLE` and `ALTER TABLE ... ADD PRIMARY KEY`.
   `elzevir import tables` prints them with each table (`primary_key`,
   `foreign_keys`). Unique constraints and indexes are not read. A key that
   cannot be read is not declared, and never refuses the dump.
2. **Kept in the new set** when every table and column it names was
   extracted to it, by position in the members written
   (`extraction.primary_key`, `extraction.foreign_keys`). Half a key is no
   key. A set made before 6a.4 has none; making it again gives the same CSV
   bytes and adds them.
3. **In the proposal** they are written into the draft and listed as the
   source's own, as
   [import-recipe.md](import-recipe.md#keys-the-source-declares) says. Key
   discovery does not change and does not see them.

## Integration with native authorities

On `main` a0be08ba, `elzevir-app/src/authorities.rs` provides
`AuthorityReader`, `AgentView`, `SubjectView`, and link validation by
role. `elzevir-store/src/authorities.rs` applies editing, linking, version
updates, and scope. The Turtle reader in `elzevir-app/src/rdf/parse.rs` and
MADS component reading in `rdf/read.rs` support bibliographic description
interchange. The UNIMARC bibliographic converter also has a scope of its own.
The existing Turtle reader reorganizes graphs into trees, rejects shared
blank nodes, and projects text/language without keeping the datatype in the
projected literal. Reusing that result as the original would discard
information. For authorities, qualify Turtle and RDF/XML separately with
triple oracles, ordered MADS lists, and graphs with shared references.
Standalone authority projection needs a write contract in the native module
under development by Claude. Integration references:
[authorities](authorities.md) and [model](complete-bibframe.md).

| Future input | Evidence that must survive projection |
|---|---|
| MARC21 Authorities | Agency and control 003/001, 1XX, 4XX, 5XX with control subfields, subdivisions, qualifiers, 670 sources, 667/68X notes, and identifiers with their systems. |
| BIBFRAME/RDF | Agent/Subject IRI and type, typed identifiers, literal language, roles, directed relationships, origin, and administrative provenance. |
| MADS/RDF | Authorized form and typed variants, ordered lists of elements/components, scheme, hierarchical and associative relationships, and equivalences with original semantic strength. |
| UNIMARC Authorities | Select by record family and type, apply its own definitions for 2XX/4XX/5XX and notes, and retain indicators, subfields, repetition, and charset. |

Before the first authority write, check the current main revision and the
specs and commands delivered by Claude. Interactive linking by name and
role requires a Work, whereas the importer must allow standalone Agents
or Subjects and avoid merging namesakes by textual form. Agree with the
maintainer on which native contracts provide independent identity, variants,
qualifiers, provenance, notes with visibility, and links between authorities.
Where coverage is missing, leave the unit pending with its private, durable
original (bytes, format, charset/base IRI, origin, position, and digest).
Discarding a temporary batch cannot remove the sole evidence for a confirmed
partial projection. Record fields/triples with no destination and the mapping
version for idempotent reprocessing. Preserve blank node scope per document,
language tags, and literal types. Acceptance requires comparing the original,
projection, and links after the module evolves, with namesakes, variants,
and reciprocal relationships, without reidentifying by label. BIBFRAME
remains the internal model. No parallel MARC authority table is needed to
inventory sources or advance the independent readers.

## Accounting and oracles

Per class and source: read = recognized + uninterpreted. Among recognized,
distinguish selected from excluded. Each selected unit gets exactly one
final outcome: created, updated, linked, unchanged, skipped by decision,
pending, or rejected. Count relationships and effects separately. Splits
and groupings have explicit keys and cardinality. Resubmitting a file and
recipe must preserve identities after confirmation. An error in the last
member of a unit invalidates the entire unit. Partial receipts identify
units already confirmed.

Oracle for the synthetic PostgreSQL fixture in an empty database. Columns
count the descriptions, items, patrons, and authorities expected **after
implementation**. The test plan uses one Instance per description and
keeps the two namesakes.

| Selection | Descriptions | Items | Patrons | Authorities |
|---|---:|---:|---:|---:|
| Catalog | 2 | 3 | 0 | 0 |
| Patrons | 0 | 0 | 2 | 0 |
| Authorities | 0 | 0 | 0 | 2 |
| Catalog and patrons | 2 | 3 | 2 | 0 |
| Catalog and authorities | 2 | 3 | 0 | 2 |
| Patrons and authorities | 0 | 0 | 2 | 2 |
| Three classes | 2 | 3 | 2 | 2 |

With catalog and authorities, the contribution `01 → A1 (aut)` can be
resolved. `02 → A9 (ill)` remains pending. With transactions selected and
dependencies present, M1 is open, M2 returned, and M3 pending because patron
99 is missing. The operators table has zero targets in every selection.
Numbers 01 and 02 deliberately appear in different types. The separate XML
adds a variant, a source, and two reciprocal references between A1 and A2.
The sparse `mixed.sql` fixture tests dependency review. Its companion
`native-combined.sql` supplies fictional names, XML, branch and policy
codes, event times and statuses for native confirmation. It preserves the
same identifiers and graph, including M3. The seven selections commit via
Staff and replay through the CLI. Once registration 99 arrives in a separate
import, confirming the original movement plan again adds only M3.

```sh
cargo test --locked -p elzevir --test staff_import combined_oracle
```

Phase 1d extends review of a private set with SQL tuple counts and item proposals in MARCXML reports. [Member selection, readers, and review criteria](structural-inventory.md)

## Independent review of authority forms (phase 2)

At revision bd09ba01, the catalog stores agents, subjects, name qualifiers,
and occurrence identifiers. Remote draft preview shows up to three variants.
The import reader retains all occurrences in order, including those after
the third. A projected form carries the native model's class and components.
A link distinguishes the authority referenced by a control number from the
real entity identified by an IRI.

The MARC21 Authorities adapter checks each record's leader, requires a
single authorized form, and distinguishes a qualified local key from a name.
Review counts references by key across the whole set, including forward
references and cycles. Duplicate identities are ambiguous. An occurrence
with no target, uninterpreted relationship qualifiers, or an ambiguous
reference requires review. Unprojected fields have a position in the private
original. Review publishes no forms, notes, or identifiers. The interfaces
bind the read to the batch digest and revision.

## Confirmation of independent authorities

Source identity links local control number, agency, and installation to the
authority resource. The resource refers to the native agent or subject rows
used in contributions and subjects. Variant forms and directed associative
links have their own order and type. Identifiers of the record and the real
entity retain their native types. The full original and mapping stay in
private storage for review after staging is discarded. Internal notes stay
out of the public index.

Review observes catalog versions and links. Confirmation revalidates the
observation on the writer thread and makes two passes in the same transaction,
identifying authorities first and linking qualified targets second. A matching
name never authorizes a merge. An ambiguous or stale review must be repeated.
For each authority selection, the CLI and Staff report the impact on previously
imported Works from the same origin. Separate contributions from subjects.
Count each occurrence once by Work and position, even when multiple typed
identifiers agree. For each use, distinguish links made by this approval from
identified occurrences still pending afterwards. Exclude unqualified names,
previously linked nodes and other installations. The current native authority
record takes precedence even if a merge retained an imported heading's identity. The approval digest covers
these counts as well as the exact link targets and their versions. A change
in a pending count invalidates confirmation. A joint catalog selection
reports new occurrences separately. Patron-only reviews omit reconciliation.

A "see also" (`5XX`) that names no record by one qualified control number, or
whose qualifiers Elzevir does not interpret, does not stop the confirmation. It
stays in the original and counts among the fields not projected
([exporting authorities](authority-export.md), item 16). A target that is
neither in the selection nor in the library still stops it. The thesaurus of a
MARC21 authority is its `040 $f` (item 15 there).

A tabular row receives targets by position and can supply multiple variants
and references without adopting one installation's header or file names.

### Combined source dependency review

Before submitting any native commands, an operator can inspect a mixed text
COPY source from the Staff source-set screen or the CLI.

```sh
elzevir import mixed-review --data-dir DIR --operator N BATCH REV \
  --sha256 DIGEST --plan PLAN --class catalog --class authorities
```
Repeat the class option for catalog, patrons or authorities. The version 1
JSON plan binds source tables and key columns to descriptions, items, patrons,
authorities, contributions and optional movements. Bindings refer to exact
inventory names. Keys are scoped by entity kind and retain leading zeros.
Only aggregate counts leave the reader. Missing or repeated parent keys keep
dependent rows pending. The review examines dependencies within this source.
A later review against the institution is required to resolve external links.

A role may name a different member of the same private set in the plan's
`members` object. Each override binds the role to an exact member SHA-256;
other roles use the member selected on the form. Table names are local to
each member. The reader verifies each selected original to completion before
combining keys. The row limit applies to the entire review. A missing or
ambiguous member or a failed read discards all counts.

Two distinct open loan rows for one item are conflicting claims. Mark both
pending even if one has an unknown patron. Returned loans for the same item
may coexist. A later transaction review also needs to validate native loan
dates, policy and existing loans in the institution.

### Confirming patrons and authorities together

Stage the original members under the same installation with `import stage-set`.
From the Staff source-set screen, supply both class recipes in the joint
registration form. The equivalent CLI review is:

```sh
elzevir import register-both --data-dir DIR --operator N BATCH REV \
  --plan patrons.json --authority-plan authorities.json
```

Inspect the counts for each class, including partially projected authority
fields. Repeat the command with `--confirm STAMP` using the top-level stamp.
It binds both mappings, the private manifest, the revision and both native
observations. One writer transaction applies both selections, including
authority provenance and native links. A refusal in either class rolls back
the transaction. After a lost reply, review again to distinguish previously
committed identities from new ones. The optional catalog member is described
below. Circulation requires its own review.

Reproduce the rollback and replay evidence with
`cargo test --locked -p elzevir --test staff_import combined_registration`.
The test stages a synthetic CSV and a MARCXML authority document, injects
a database refusal during authority persistence and queries the database
before retrying through Staff and the CLI.

### Including a bibliographic member in the same confirmation

The optional catalog selector on the Staff joint registration form identifies
one more member of the same verified source set. In the CLI, pass its digest
with `--catalog-sha256 SHA256` to both the review and confirmation invocations
of `import register-both`. Omitting it retains the two-class operation and its
approval contract. Select the source explicitly and inspect the catalog counts
before confirming the top-level stamp.

This adapter uses the existing bibliographic readers and the institution's
type translations. It accepts up to 8 MiB of source, 1,024 bibliographic units
and 64 MiB of serialized projection in a single transaction. Each unit needs
a unique control number within its origin, format and assigning agency.
Items need distinct barcodes and known branches and policies. An already
imported source identity can be skipped only with identical original evidence
and the expected item ownership. Changed originals require reconciliation.

The review counts new instances, new items, previously imported sources and
identified headings with pending targets. Native typed identifiers link new
bibliographic occurrences to existing or newly imported authorities. Unresolved
identifiers remain on the occurrence. A record key used for
another class ([exporting authorities](authority-export.md), item 34), a stale
observation or writer failure refuses the transaction for all selected classes.
The fixture `joint-catalog.xml` contains two items, a qualified contributor and
a subject with an unresolved identifier.

Run `cargo test --locked -p elzevir --test staff_import joint_catalog` to
exercise failure at the second item, rollback, Staff confirmation and CLI replay.

### Selecting native classes from a staged source set

Use `import register-selected` with any nonempty combination of the following
options in one review and confirmation. The Staff joint form uses the same
selection. Blank recipe fields omit those classes.

| Option | Selected class |
| --- | --- |
| `--catalog-sha256 SHA256` | The bibliographic member and its items |
| `--plan patrons.json` | Registrations bound to the patron recipe |
| `--authority-plan authorities.json` | Authorities bound to the authority recipe |

For example, to import catalog and authorities from the same installation:

```sh
elzevir import register-selected --data-dir DIR --operator N BATCH REV \
  --catalog-sha256 SHA256 --authority-plan authorities.json
```

Repeat the same selection with `--confirm STAMP` after review. The stamp
covers the selected classes. Catalog-only review can resolve qualified
identifiers to existing native authorities. Unresolved identifiers remain on
their bibliographic occurrences and contribute to the pending count.

Run `cargo test --locked -p elzevir --test staff_import all_seven_native_selections`.
Each case stages the same three members in a fresh institution, confirms
through Staff, and reopens the batch through the CLI. The oracle checks the
native items, patron provenance, authority nodes, contributor link and replay.
This matrix exercises a staged CSV and two MARCXML members. The single
PostgreSQL COPY fixture above tests source-local dependency review.

### Confirming a mixed text COPY dump

Stage a single PostgreSQL text COPY dump under its installation origin. The
patron recipe selects a COPY table with the existing positional mapping.
For bibliographic records and authorities, select a table and column holding
MARCXML. Each selected cell must contain exactly one record of its class.
The single-column catalog projection includes items present in that record.
For a separate item inventory, use the [two-table binding](#confirming-a-catalog-and-external-items-from-sql-tables).

Supply the dump's digest with `--catalog-sha256` and add `--catalog-copy FILE`
where FILE contains e.g. `{"table":"editions","column":"payload"}`. The
authority recipe uses `"reader":"copy_marcxml"`, the same source digest and
a `"copy":{"table":"headings","column":"payload"}` binding. The Staff
confirmation form accepts the same catalog binding. Review and confirmation
use the existing joint selection stamp.

COPY text decoding accepts escaped backslashes, tabs, newlines and carriage
returns. Unsupported escapes, NULL or empty payloads, an absent table or
column, repeated record identities and truncated dumps refuse the selection.
Empty selected authority tables may contribute zero rows. A dump supplied
to this bounded joint adapter may occupy up to 8 MiB. After staging is
discarded, authority evidence retains the selected XML cells and the mapping
to their source. Each decoded XML cell in the evidence document is preceded
by its four-byte big-endian length. Offsets address the original record within
that document. The plan retains the SHA-256 of the complete dump.

The synthetic fixture `native-mixed.sql` uses repeated COPY blocks, a private
table and two equivalent catalog columns. Reproduce the seven selections,
late rollback and replay with the following commands.

```sh
cargo test --locked -p elzevir-app --test import_copy_xml
cargo test --locked -p elzevir --test staff_import seven_native_selections_from_one_copy_dump
```

The Koha reference uses MariaDB INSERT statements and external holdings.
Its independent source counts are verified by `python3 docs/evidence/import-v4/verify.py`.

### Selecting registrations from a MariaDB snapshot

A version 1 patron recipe can select a table with named columns from the
same staged VALUES member as a catalog and authorities. For example, use
the following fields together with the member's `source_sha256`, identifier
`agency`, native `branch`, `category` and `enrolled` date.

```json
{
  "mariadb": {"table":"people","columns":["key_id","card","family","private_data"]},
  "columns": ["external_id","cardnumber","surname","omit"]
}
```

Pair each source name with one destination in recipe order. The source
names must cover the entire selected declaration and every INSERT layout.
Reordering is safe because each layout is resolved by name. Extra, missing,
ambiguous or repeated names require another review. A declared empty table
is valid. The reader skips omitted values during decoding. Only explicitly
mapped UTF-8 literals enter the native patron validator. NULL and empty text
denote missing fields. Preserve external identifiers and leading zeroes.
Credentials and staff privileges have no destination.

Require mixed-source access even for a patron-only selection. Bind the
complete member digest, including unrelated statements. Refuse incomplete
input, unsupported expressions in mapped cells, malformed rows, duplicate
identity claims or exceeded limits before any registration is submitted.
The existing 512 MiB SQL input limit applies. The selected registration
values share an 8 MiB decoded budget and a 4,096 row limit. Combined
confirmation with a catalog also obeys its atomic source limit.

Use `register-selected --plan` or the Staff registration form. The fictional
`native-values.sql` fixture exercises all seven combinations, with a separate
holdings table, authority links, rollback and replay. Reproduce with

```sh
cargo test --locked -p elzevir-app --test import_patrons mariadb
cargo test --locked -p elzevir --test staff_import seven_native_selections_from_one_mariadb_dump
```

### Reviewing external item dependencies in a MariaDB snapshot

The private mixed dependency review accepts a version 1 plan with
`"reader":"mariadb_values"`. Tables and key columns come from the role
bindings. Each selected member uses the specified reader. Omission keeps
the PostgreSQL text COPY contract. A MariaDB member is scanned once through
EOF, including unselected tables. Each INSERT resolves its own named layout.
The review compares decoded keys exactly, keeping leading zeros. A missing
or repeated key or an unresolved parent contributes to pending counts.
Missing mapped columns, ambiguous table spellings, unsupported expressions
in mapped cells, incomplete inputs and resource limits refuse the report.
The review reports counts and binds them to staged source digests. It performs
no native writes. Native catalog confirmation with external items is a
separate step.

### Confirming a catalog and external items from SQL tables

In a staged source set, `register-selected --catalog-sha256 SHA --catalog-mapping FILE`
and the Staff registration form accept this explicit mapping of two tables.

```json
{"mariadb":{"descriptions":{"table":"editions","key":"eid","xml":"payload"},
"items":{"table":"copies","key":"cid","parent":"edition","barcode":"label",
"home":"owner","holding":"location","policy":"kind"}}}
```

For PostgreSQL text COPY replace the outer `mariadb` key with `copy`. The
single-column `{"table":"editions","column":"payload"}` form continues to
select embedded holdings. For external holdings require two distinct tables
and distinct named columns within each, including on empty COPY blocks.
Use exact inventory names, including any schema. Select by column name in
any initial order and require the same layout on subsequent blocks. Scan
the entire member, including unrelated tables, for structural errors. Only
decode mapped fields, with the same escape rules as XML cells. Preserve
the distinction between empty text and the whole-field `\N` null marker.

Keys are opaque text scoped to the import origin. Rows can arrive in either
order. By default each item needs a distinct key, a barcode, a single selected description
and resolvable native branch and policy codes. This binding handles MARC21 XML
with external holdings. Embedded 952 fields require separate reconciliation.
The joint transaction accepts up to 8 MiB and 1,024 descriptions. The original
XML cell is retained verbatim. The catalog export includes the mapped copies.
Replaying the same selection checks the relational keys, the original and the
projected holdings. Conflicting claims require reconciliation before any writes.

By default a MARC control number must agree with the relational key when
present. When distinct descriptions legitimately share a number, the operator
can set `"allow_shared_control_numbers":true` inside `descriptions`. The
origin-scoped relational key then identifies each description. Keep every
control claim with its assigning agency. Never use a shared number to merge
instances or to skip a new key. A pre-existing claim without a relational
key still blocks the selection. A replay must match the original evidence,
control claim and holdings. The review counts distinct shared numbers on
the selected page, including collisions with earlier commits. This count
can grow on replay as later pages become visible. The writer rechecks the
claims and the cursor binds the choice.

An operator can set `"preserve_null_barcodes":true` in the `items` binding
to keep SQL NULL as an absent native barcode. An empty string, whitespace
or an invalid code still requires correction. Each copy retains its distinct
external item key. The review counts selected copies with an absent barcode.
Replay verifies the exact scoped item key, its native instance and the
absence of a native barcode. A changed barcode requires reconciliation.
The same rule applies to both atomic and paged registration.

The external-item cap is 32,768 per selection. Reproduce the Staff confirmation,
MARC export, transaction rollback and CLI replay with this command.

```sh
cargo test --locked -p elzevir --test staff_import mariadb_relational_catalog
```

The synthetic `native-relational-copy.sql` exercises all seven selections.
A separate movement confirmation can then resolve the selected patron agency
and `item_system` of `relational.item` in the same installation. Registration
alone never creates a loan. Reader choice is part of the approval and page
cursor. Existing MariaDB cursor identities remain valid.

```sh
cargo test --locked -p elzevir-app --test import_copy_xml
cargo test --locked -p elzevir --test staff_import relational_copy
```

### Resuming a large relational catalog

For catalog-only registration, add `"page_size":100` inside the `mariadb` or `copy`
mapping to review and confirm up to 100 descriptions at a time (1–1,024).
The staged member can be up to the SQL reader's 512 MiB limit. Each page contains
whole families in ascending source-key order and keeps the existing per-write
item, byte and projection limits. Before selecting a page, check the entire
source for duplicate description keys, item keys, barcodes and orphaned parents.
Only the selected families undergo native semantic review for that transaction.

Repeat the same selection to review the next page. Each approval is specific
to its page and native observations. A durable cursor bound to the staged batch,
source revision and mapping advances in the same database transaction as the
native records. A writer failure leaves the page available for another review.
After an interruption or lost reply, a fresh review reports the committed count,
the end of the proposed page and the total. At completion a review reports all
three counts equal. Changing the table or column bindings after the first
commit requires a new batch. The operator can reduce the size of subsequent pages, for example when
several large families would exceed one transaction's payload budget.
Single-transaction selection remains the default. The key inventory is bounded to 500,000 source rows and 48 MiB of decoded keys. Each review and
confirmation scans the staged member twice after source-set verification.

The pinned Koha rehearsal includes 24 SQL NULL barcodes among 30,034 items.
The default catalog mapping requires a barcode for each item. Global review reports
the first missing barcode at byte 137096022, before offering the first page.
With explicit preservation, each page reports both the source-wide count and
the count on the selected page. The rehearsal verifies the uncompressed digest,
projects all 18,919 descriptions in 19 pages, and checks 30,034 distinct item
keys. It checks that 24 copies have an absent barcode after projection and
that the first belongs to the description at zero-based position 4,179.
The synthetic staff and CLI rehearsal covers confirmation, export and replay.

The full cutover rehearsal uses a disposable institution and a new CLI process
for each review and confirmation. Compare the persisted description keys,
original XML digests, Item keys, parent links, barcodes, branches and circulation
policies against a separate inventory from the Koha dump reader. Require an
intact native Work–Instance–Item graph and a completed cursor before reporting
success. Repeat from a new staged batch with the same origin and require
zero new descriptions and Items across all 19 pages.

With both options explicit, the pinned snapshot retains six claims on three
shared control numbers and 24 absent barcodes. The 421 contribution and subject
occurrences with unresolved identifiers keep their links for later review.
After replay, stage the authority XML separately under the same origin.
The independent rehearsal also exercises this selection after loading the
same catalog through the Koha dump reader with local link translation off.
Both paths check the following outcomes against the native database.

| Previously imported occurrences | Linked by this selection | Still pending |
|---|---:|---:|
| Contributions | 0 | 348 |
| Subjects | 0 | 73 |

The mapped XML creates one authority. No typed identifier in those
occurrences resolves to it. Repeating the approval must leave one node and
one copy of the original XML evidence. The Koha switch separately recognizes
one local `$9` reference and reports 21 with no record. These are a different
namespace. The universal mapping retains the original XML and does not
interpret local references without a binding. These counts do not certify
other columns or classes in the dump.

```sh
cargo test --locked -p elzevir-app --lib windows_span_the_atomic_record_limit
cargo test --locked -p elzevir --test staff_import mariadb_catalog_pages_resume
cargo test --locked -p elzevir --test staff_import relational_null_barcodes
cargo test --locked -p elzevir --test staff_import selection::cutover
ELZEVIR_TEST_KOHA_DUMP=/path/to/snapshot.sql.gz cargo test --locked -p elzevir --test staff_import catalog_pages_report_the_missing_barcode -- --ignored
ELZEVIR_TEST_KOHA_DUMP=/path/to/snapshot.sql.gz cargo test --locked -p elzevir --test staff_import full_catalog_cutover -- --ignored
ELZEVIR_TEST_KOHA_DUMP=/path/to/snapshot.sql.gz cargo test --locked -p elzevir --test staff_import full_catalog_authorities_after_independent_import -- --ignored
cargo test --locked -p elzevir-store --test import_authorities
cargo test --locked -p elzevir --test staff_import registration::
```

### Reviewing authority XML from MariaDB VALUES

For a staged SQL member, choose the authority class and a version 1 recipe with
`"reader":"mariadb_marcxml"`, the SHA-256 of the complete SQL member, and
`"mariadb":{"table":"auth_header","column":"marcxml"}`. The names come from the
operator's mapping. Use the member digest from the source set after archive
extraction. Review, confirmation, permissions, replay, native semantic projection
and length-prefixed evidence follow the same authority contract as COPY.

The reader scans the entire member (up to 512 MiB) before returning a projection.
The framed evidence budget is 8 MiB and the record limit is 8,192. It resolves
each selected position from a declaration or explicit INSERT column list.
A missing table or column, a nonliteral or empty selected cell, unknown session
directives, a changed digest or an incomplete tail refuses the selection.
An empty table requires a declaration containing the mapped column.
The reader accepts ordinary snapshot DDL and VALUES plus the supported MariaDB
dump session and index directives. It never executes SQL. Patrons, bibliographic
records, external holdings and movements in the same dump stay outside this
authority selection. MARCXML permits five spaces in each computed leader
field (record length and base address). A partially numeric field is invalid.
The retained original includes the leader supplied by the source.

### Resolving local authority references after catalog import

An authority selection can bind an opaque source key to a local reference in
previously imported Works. This is opt-in. For a MariaDB XML selection, add
`"local_references":{"marc21_9":"authid"}` alongside `"reader":"mariadb_marcxml"`.
The column name belongs to the recipe. Each key selects the authority XML
in the same row. Its qualified control remains the one in the XML. Compare
the local key exactly within the approved installation. Preserve leading
zeroes. Reject duplicate keys, empty keys and repeated references. Keep the
length-prefixed keys in row order with the private XML evidence.

The MARC21 adapter considers controlled contributions and subjects in the
native Work order. It ignores holdings and unrelated local subfields.
Use the retained source only from the same origin. Each occurrence either
names a compatible selected record, already points to it, or has no target
in this selection. Report these counts separately, without values. Reject
incompatible kinds, name-title forms, subdivisions, conflicting typed identifiers, another
native target and ambiguous or changed positions. An agreeing typed link
counts once. Approval binds the mapping and observed occurrences. The writer
rechecks the observation and updates individual Work positions in the same
transaction as the authority records. Preserve the source, roles and typed
identifiers. Never merge other uses of a shared heading by its label.
Complete the catalog import before requesting this reconciliation.

Keys must be unpadded UTF-8 strings of 1 to 256 bytes without control
characters. The 8 MiB framed evidence limit includes all key frames.
Review covers at most 100,000 retained MARC21 sources and 512 MiB in one
installation. Each local reference consumes one of the 16,384 review
slots shared with typed candidates. Missing source records, a shared Work
or a locally edited heading or Work prevent automatic reassignment.

Run the independent rehearsal above with the pinned snapshot. After the
typed-only approval, the explicit binding resolves one position and reports
21 references without a selected record. Replay reports one existing link
and zero new links. The two approvals share one native authority and keep
separate private evidence for their respective mappings.

### Confirming circulation against the institution

Stage the circulation member with the installation origin used for its patrons
and items. Select the circulation form on the Staff source-set page, or run
the two CLI invocations below with the same plan. Use the stamp returned by
the first invocation to approve its counts.

```sh
elzevir import movements --data-dir DIR --operator N BATCH REV --plan movement-plan.json
elzevir import movements --data-dir DIR --operator N BATCH REV --plan movement-plan.json --confirm STAMP
```

The version 1 delimited adapter binds the original member digest, encoding,
delimiter, positional columns, explicit status vocabulary and native issuing
and return branch IDs. Each extra column needs an explicit omission. The loan,
patron and item each have an identifier namespace within the installation.
Preserve leading zeros. The native adapter resolves patrons through
`patron_origins` and items through `item_origins`. An item with only a barcode
and no matching provenance requires reconciliation. The delimited reader
produces typed events independently of SQLite and the Staff interface.

The issued, due and returned times carry an explicit UTC offset and may also
carry a zone name. Open status requires an empty return time. Returned status
requires a return time on or after checkout. A renewal count above zero on an
open loan requires the latest renewal time. A returned loan can carry a known
count with an unknown renewal time. Both the native return and the import
preserve the latest renewal time when available. The on-site flag accepts
`true` and `false`. The original private member remains available until the
operator discards staging.

Review checks the institution's current loans and returned intervals, source
intervals for each resolved item, and the holding branch and availability of
items proposed for open loans. A shared endpoint requires reconciliation
because the source does not establish event order within that instant.
A refusal anywhere prevents the whole write. Each selection is bounded to
8 MiB, 4,096 movements and 100,000 existing return intervals for the affected
items.

The review shows counts for new open loans, identified returns, anonymous
returns and previously imported events. Identifying a return requires both
native consent and a return date inside the library's retention period in its
time zone. The running server uses the active configuration. Confirmation
rechecks permissions, identities, ledger conflicts and privacy on the writer.
The import writes the ledger directly, without executing desk workflows for
notices, charges or holds. Subsequent desk operations handle the open loans
normally.

A durable receipt binds a digest of the scoped loan key to the digest of the
approved mapping and original. It contains no patron or item reference.
Reviewing and confirming the identical source after a native checkin skips
the original event. Reusing a loan key with changed bytes or mapping requires
reconciliation, including when the newer extract has additional rows.

The fixtures `movements.csv` and `movement-plan.json` in
`crates/elzevir-store/tests/data/import-v4/` describe one open loan and two
returns. Reproduce the reader checks, native privacy decisions, transaction
rollback, and replay after a desk checkin with the following commands.

```sh
cargo test --locked -p elzevir-app --test import_movements
cargo test --locked -p elzevir --test staff_import movements_
```

### Retrying circulation after a complementary import

A missing scoped patron or item still refuses the whole selection by default.
For a staged source that will be completed later, add
`"defer_missing_references":true` to the movement plan before the first
approval. This choice applies to every transport and is part of the receipt
fingerprint. Review and confirmation report separate counts for events
missing only a patron, only an item, or both. A fourth count covers other
events held back for the same native item, including through another source
key. Keeping an item's timeline together prevents a new open loan from
blocking a deferred earlier return on replay.

An absent reference grants no permission to guess a match, import an
anonymous substitute, or suppress conflicts. Check all source intervals
including those with an unresolved patron, grouping unknown items by their
exact external key. Check known items against the current ledger and
availability, even when their patron is missing. Invalid evidence, duplicate
claims, overlapping intervals, changed receipts and other conflicts still
refuse the whole selection. Bind the observed side of an incomplete pair
and its version to the approval and recheck on the writer.

Only events reported as ready enter the ledger and get receipts, together
in the existing transaction. When pending events remain and nothing new can
be written, offer review only. Staff must show pending work after a partial
confirmation. Keep the original staged member and recipe for a new review
after registering the missing entities under the same installation and
namespaces. The same selection skips existing receipts and rechecks pending
events against current permissions, versions and privacy settings. There is
no automatic write or separate copy of unresolved personal data. Discarding
the original ends the staged retry.

### Selecting circulation from a mixed SQL member

An operator may select a single loan table from a previously staged
PostgreSQL text COPY or MariaDB VALUES member. Circulation is a separate
opt-in confirmation after the institution has accepted patrons and items.
Use the same `import movements` command or Staff circulation form. The
source table and columns are supplied by the recipe. No naming convention
implies a status, a time zone, a branch or permission to import history.

Keep the version 1 movement bindings, including the whole member SHA-256.
Replace both `delimiter` and `encoding` with exactly one of `copy` or
`mariadb`. For example, the following fragment pairs the source names
with the destination array from `movement-plan.json` in the same order.

```json
{
  "mariadb": {
    "table": "loans_archive",
    "columns": ["event", "reader", "copy", "state", "checkout", "due",
                "checkin", "renewals", "renewed", "on_site", "private_note"]
  }
}
```

Use the same named projection as for registrations. COPY blocks must
match the exact reviewed order. MariaDB resolves each INSERT by name,
including a declared layout when the statement omits the column list.
Require a decision for every column, including explicit `omit` for private
notes. Decode mapped text strictly as UTF-8. COPY escapes in mapped text
are unsupported except for the whole-field null marker. NULL and empty
text denote absence only where the event contract permits it. Event
numbers count selected rows from one across all blocks.

Scan up to 512 MiB of SQL through EOF. Count up to 8 MiB of selected COPY
row bytes or decoded, retained MariaDB values, and 4,096 events. Reject
empty selections, duplicate loan IDs, stale layouts, unsupported evidence
and truncated members before writing anything. Changes even in other
tables invalidate the source digest. A receipt also binds the named
projection. Existing delimited recipes retain their serialized form.

The fictional `movements-copy.sql` and `movements-values.sql` fixtures in
the same directory as `movements.csv` describe the same events. The two
commands above also exercise SQL parity, confirmation and replay.
