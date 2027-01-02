# Importing and exporting from the command line (v0)

> Status: v0, task 1.11. Based on [doc 03](../../architecture/03-reconstruction-strategy.md) §1.2 item 10 (one binary, several roles), [import](import.md), [matching](record-matching.md), and [MARC21 mapping](marc21-mapping.md) §7. Task criterion: **import the LC corpus and a database exported from Koha**.

## 1. Behavior

### `elzevir import --data-dir DIR [opções] ARQUIVO`

1. Detects the format from the contents without consuming the buffer that will be imported. Reads MARC21 ISO 2709 with `import_marc21`, the same code the import screen will use. An unsupported or unknown format exits with 1 before opening the database or creating codes. The extension does not determine the format. Parallelism follows the number of cores. `ELZEVIR_SERIAL=import` limits it to one thread ([import](import.md), item 8).
2. **Matching** ([matching](record-matching.md)):

| Option | Values | Default |
|---|---|---|
| `--match` | `isbn`, `issn`, `koha-biblionumber`, `control-number` | none: writes every record |
| `--on-match` | `ignore`, `create-new`, `replace` | `ignore` |
| `--on-no-match` | `create-new`, `ignore` | `create-new` |
| `--items` | `always-add`, `add-only-for-matches`, `add-only-for-new`, `replace`, `ignore` | `always-add` |

   The final three require `--match`. Without it, the command line rejects them.
3. `--create-codes`: before importing, reads the file once, collects item branches (home and current) and item types, and creates the missing ones using each code as its name. Existing codes stay as they are. Without the option, an item with an unknown code causes the entire record to be rejected without matching, or just that item to be rejected with matching.
4. **Report**: two lines on standard output with counts of records read, written, matched, replaced, skipped, and failed, followed by items written, replaced, and rejected, then a third with the records indexed. Standard error has a line for each rejected record (1-based position and byte offset) and each rejected item.
4a. **Search index**: the catalog's search index is built while the records go in, as the server's indexer does ([search](search.md), item 7): a run every second over what the writer committed meanwhile, and a last one when the import ends, so the catalog is searchable as soon as the command ends (task 9.9). It indexes on one thread, whatever `ELZEVIR_SERIAL` says: that keeps up with the import and leaves it the other cores. When indexing fails, the records stay and a line on standard error says so; the index keeps its cursor and the server finishes it when it starts.
4b. `--operator ID`: who imports, recorded with the import and checked as in the batch stages. Without it, the command says that the import has no author ([import](import.md), item 15).
5. The exit code is **0** when import reaches the end, even with rejected records (they appear in the report). It is **1** if the file or database cannot be opened or if reading stops partway through.

### `elzevir import ETAPA --data-dir DIR --operator ID ...`

5a. This command also covers the private batch stages of [universal import](universal-import.md): `stage`, `edit`, `preview`, `confirm`, `reopen`, and `cancel`. If a stage is specified, direct import options do not apply and the stage goes immediately after `import`. With no stage, direct import behaves as described above. Koha migration scripts continue to write directly. The batch is for review and editing before writing, as on the staff screen.

### `elzevir export --data-dir DIR [--output ARQUIVO] [--format marc21|turtle|rdfxml] [--iri-base URL] [--public-address URL]`

6. Writes the entire catalog as MARC21 ISO 2709 in UTF-8, in Instance order, to a file or standard output. The count goes to standard error to keep it separate from the MARC data.
7. The records are read from the database **1,024 at a time** (`RecordSource::records_after`), so memory use does not grow with the catalog.
8. **Unchanged records are exported with the stored bytes.** When the model still says the same thing as the mapped source record (`marc_to_bibframe`), export writes the original record unchanged. Changed records go through `bibframe_to_marc` starting from the source record ([MARC21 mapping](marc21-mapping.md) §7). This covers records accepted by readers but rejected by the ISO 2709 writer: 8 of the 250,000 LC records have a subfield delimiter inside `001`.
9. A record with no source (cataloged in Elzevir) is written solely from the model. A long note is divided ([MARC writing](../marc/writing.md), item 8). Records that still do not fit in ISO 2709 are reported and skipped.
9a. With `--format turtle` or `--format rdfxml`, writes the catalog in BIBFRAME as one document, with IRIs under `--iri-base` (required for these formats). See [complete BIBFRAME](complete-bibframe.md), item 28.
9b. With `--public-address`, each record with a published deposit gets the deposit's `856 40` ([deposit](../repository/deposit.md), item 26), and such a record is rewritten rather than copied from the stored bytes. Without it no record names a server. The address follows the rule of `server.public_address` ([configuration](../operations/configuration.md), item 2).
9c. At the end it says how many of the records written have data with no place in MARC21 ([what a MARC export leaves out](marc-left-out.md), item 13).
9d. **The file is replaced only when the new one is whole** (audit item I-7). The export is written to a hidden file in the same folder, flushed to the disk and then renamed over `--output` ([MARC writing](../marc/writing.md), item 7). When the export stops or the disk fills, the file that was there stays as it was. The new file keeps the permissions of the one it replaces, a link keeps pointing to the same file, and a pipe or a device such as `/dev/stdout` is written directly. An export that is killed may leave the hidden file, `.<name>.<number>.tmp`, which may be deleted. `export-authorities` does the same.
9e. **The exit code says how it ended:** **0** with every record in the file, **3** with the file whole but without some records, which standard error names, and **1** when the export stopped and no file was replaced. `export-authorities` uses the same codes.

### `elzevir export-authorities --data-dir DIR [--output FILE] [--format marc21|marcxml|turtle|rdfxml] [--iri-base URL] [--class CLASS]... [--agency CODE]`

Writes the authority file as MARC21 authority records or as MADS/RDF. See [exporting authorities](authority-export.md).

### `elzevir koha-codes --data-dir DIR --url URL --user USUÁRIO`

Imports branch, item type, location, and collection names from Koha. See [code tables](code-tables.md).

### Data directory lock

10. Each role that opens the database (`serve`, `staff`, `import`, `export`, `export-authorities`, `join-authorities`) locks `DIR/elzevir.lock` with an exclusive system lock (`File::try_lock`) until it finishes. A second process in the same directory stops with "another Elzevir process is using DIR." This enforces one writer per database as designed. Import with the server running is deferred to import through the screen, which runs inside the server. The lock is released when the process ends, even on a crash.

## 2. Origin in Koha

- Import: `misc/migration_tools/bulkmarcimport.pl` (matching options `-match`, `-insert`, `-update`) and the `tools/stage-marc-import.pl` screen. Elzevir uses the screen's action names (`_get_commit_action`) for both.
- Export: `misc/export_records.pl` and `tools/export.pl`. Koha regenerates MARC from `biblio_metadata` and adds items (952) and `999`. Elzevir keeps the source record with its items and rewrites only what changed.

## 3. Parity

`livre` (MARC export is on the required parity list, but the requirement covers record content, covered by round-trip mapping. Invocation is unrestricted). Evidence:

- `crates/elzevir/tests/cli.rs`, running the binary:
  - the Koha export (200 records, 253 items) goes in with `--create-codes` and comes out **byte for byte identical**, both to a file and to standard output;
  - reimporting with `--match koha-biblionumber` writes nothing and rejects the 253 items;
  - without `--create-codes`, items with an unknown branch are rejected;
  - `--on-match` without `--match` is rejected;
  - a directory locked by another process is rejected, and works again when released.
- `crates/elzevir-store/tests/export.rs`: byte-for-byte round trip in batches of 1,024 and 7. An item added after import appears in the export. The LC record with a delimiter in `001` is exported unchanged.

**LC corpus** (measured on 2026-11-13, 4-core container, `release` build): `BooksAll.2016.part01.utf8` from the Library of Congress MDSConnect, 250,000 records, 242 MB, no items.

| Step | Result |
|---|---|
| `import` | 250,000 written, 0 failures, 94 s (around 2,650 records/s), 1.7 GB database |
| `export` | 250,000 written, 0 failures, 31 s, file **byte for byte identical** to the original |
| `import --match isbn --on-no-match ignore` | 0 written, 172,016 matched, 77,984 skipped (no ISBN), 13 s |

The LC file is excluded from the repository (242 MB). Only the record with a delimiter in `001` became a fixture.

## 4. Outside this version

- Importing MARCXML and UNIMARC from the command line (the reader exists, but the role is missing).
- Exporting only part of the catalog (by branch, date, or ID list), as in `export_records.pl`.
- Adding `999 $c` with the Elzevir ID on export.
- Importing through the screen, on the server.

## 5. Compatibility

The v0 contract above continues to describe the available commands. New
formats and options are added in separate PRs. Direct ISO 2709 import, its
matching actions, exit codes, and directory lock are preserved.

## 6. Universal import preview

`elzevir import --data-dir DIR --preview ARQUIVO` accepts ISO 2709, MARCXML,
and UTF-8 MarcEdit. Preview queries the catalog read-only, shows up to three
samples, and exits with 1 if an issue needs review. `--create-codes` is
incompatible with preview. Direct import continues to accept ISO 2709. See
the [universal import spec](universal-import.md).
