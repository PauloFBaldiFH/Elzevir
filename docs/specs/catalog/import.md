# MARC21 batch import (v0)

> Status: v0, task 1.7. Based on [doc 03](../../architecture/03-reconstruction-strategy.md) §1.2 (items 2, 3, and 8) and §2.2, [MARC21 mapping](marc21-mapping.md), and the [bibliographic model](bibliographic-model.md). The `elzevir import` command line is task 1.11 ([command line](command-line.md)). Matching against existing records is task 1.10.

## 1. Behavior

`import_marc21(entrada, destino, opções)` reads an ISO 2709 file and writes each record as a Work, an Instance, and Items. It returns a report giving the numbers of records read and written and of items written, followed by each rejected record in file order with its position, byte offset, and reason.

1. **Streaming reads**: `MarcReader` with the bounds in `Limits` (99,999 bytes, 5,000 fields). Memory use does not grow with the file. Only one batch of records is in memory at a time.
2. **Pure parallel precomputation**: each batch (1,024 records by default) is divided into contiguous slices, one per thread. Each record is converted to UTF-8 (`marc21_to_utf8`, task 1.4) and mapped (`marc_to_bibframe`, task 1.6). This work reads neither the database, the clock, nor the environment.
   - **2a. Separators between records are not records.** Line breaks, spaces, `NUL` and the end-of-file mark of DOS (`0x1A`) between one record and the next are passed over, as in files that were opened and saved again, or joined. They count as no record, and the byte offsets that are reported still come from the original file.
   - **2b. The character set of an ISO 2709 file is found out record by record, or chosen.** The review of a prepared import offers "find out", UTF-8, MARC-8 and Latin-1 (read as Windows writes it, with bytes `0x80` to `0x9F`), and keeps the choice in the recipe (`charset`: `utf8`, `marc8` or `latin1`). With a choice, a record already in UTF-8 with accents is not converted again, and one that is not in the character set chosen is an unreadable record (item 2e), never changed in silence. How it is found out is in [character conversion](../marc/character-conversion.md), items 1, 2 and 2a.
   - **2c. The review says what it found**: how many records were read in each character set.
   - **2d. The review warns of words with letters Portuguese does not have.** A Latin-1 file can also be valid MARC-8: `ção` becomes `ȯ̂`. When a record read as MARC-8 has such a word, the review shows the first one, its record, and how many records are like it, and says to try Latin-1. It is a warning: a catalog with titles in other languages has those letters rightly.
   - **2e. A damaged record is named, and may be left out.** In the review of a prepared import (ISO 2709, MARCXML and mnemonic text), a record that cannot be read does not end the reading: it is a problem of its own, with its position, its byte and what is wrong with it, and it blocks the confirmation as every problem does. The operator may leave out all such records (`leave_out_unreadable` in the recipe) and import the others; the review and the result list those left out, by position. Where nothing else would enter, the problem stays. Reading goes on at the next record that can be told apart: after the end of a record in ISO 2709, after `</record>` in MARCXML, and after the blank line in mnemonic text. A record without its end mark takes the next one with it, and the message says so. The direct import of MARCXML and of mnemonic text by another system still stops at the first damaged record.
3. **Serial commit in file order**: the mapped records enter the writer's bounded queue (`AddRecord`) one at a time, in file order. An import has at most 8 records waiting there (`StoreConfig::bulk_window`), so that a desk never waits behind more than those and the transaction in progress ([measurements](../../performance/t-med-01-writer-queue.md)). When its places or the queue are full, import waits without rejecting records. The writer writes the preceding batch while the threads map the next one.
4. **Source record**: a record received as UTF-8 (leader position 09 = `a` and valid bytes) is stored byte for byte. A record converted from MARC-8 or Latin-1 is stored after conversion, rewritten in ISO 2709. So is one that comes from MARCXML or mnemonic text; a note there too long for a field of ISO 2709 comes in as several ([MARC writing](../marc/writing.md), item 8).
5. **A single record failure does not stop import.** The report includes:
   - bytes that cannot be parsed as a valid ISO 2709 record or exceed a limit (`Unreadable`);
   - a record missing something the model requires (`Mapping`: no title, `952` with no branch or item type);
   - a record rejected by the writer (`Rejected`: unknown branch or item type, duplicate barcode). No part of it is written.
6. **Import stops** only if the input cannot be read (I/O error) or the writer stops. Committed records are kept.
7. **Effects**: each record written leaves a `catalog.reindex_instance` entry in `effect_outbox` (bibliographic model, item 24).
8. **`ELZEVIR_SERIAL` switch**: when this comma-separated, case-insensitive list contains `import`, precomputation runs on a single thread. The binary reads the variable. The application layer receives `Parallelism`.
9. **Digest**: `Store::digest()` summarizes the contents of every table (sorted by name and columns) as a 64-bit FNV-1a digest. Two databases built by the same commands in the same order have the same digest.
10. **Records that were not compared are counted.** With the rule by control number, a record without `001`, or without `003`, which says whose number it is, matches nothing and enters as new. The review and the result say how many there were ([record matching](record-matching.md)).
11. **MARCXML without its namespace is refused with what is missing**: `xmlns="http://www.loc.gov/MARC21/slim"` in the first element. It is not guessed, because an element called `record` is in many formats.
12. **A second confirmation says the batch is in the catalog**, and under which import number, in the staff interface and on the command line. The register of the import keeps the identity of the prepared batch for this (`import_batches.staged`, which already exists). A batch that never was is still not found.
13. **A confirmation that stopped midway says how far it went**: how many records entered, of how many, and under which import number. The batch notes how many it will send before it sends the first. One that began in an earlier version has no such note, and keeps the earlier message.
14. **The way out of it is to undo and confirm again.** The page of the batch leads to the import to undo ([undoing an import](undoing-an-import.md), item 5); once it is undone, or when nothing had entered, the batch goes back to the review (`import reopen` on the command line) and is confirmed as a whole. Until then that is refused, so that nothing enters twice. It does not go on from where it stopped: what the catalog had when the review was made may have changed since.
15. **The direct import on the command line may say its author** (`--operator`), who needs an account that may catalog or none. Without it the import still works, and says that it has no author.
16. **The preview says when the same file came in before**: on what day, in which import, and how many records that one wrote, with a link to it. It is a notice and stops nothing, because a file can be imported again on purpose.
    - The file is known by its content (SHA-256), not by its name. One taken out of an archive is the same as the one in it; of a workbook, the archive, the workbook and the sheet count. A file with any difference, even of one byte, is another.
    - The last import that was not undone is the one told. After an import is undone the file is as new.
    - The register of the import keeps the SHA-256 with what it already keeps of the source, so imports made before this item are not recognized.
    - It holds for the files prepared on the Import page or by `elzevir import stage`, and for the direct import and its `--preview` on the command line. Recipes and mixed imports do not need it: they know each record they brought by the key of its source.

## 2. Origin in Koha

Koha imports through `tools/stage-marc-import.pl` and `tools/manage-marc-import.pl` (`C4::ImportBatch`), in two stages with staging tables. Elzevir does not copy this structure. Staging and matching are part of task 1.10. This task covers only reading, mapping, and writing.

## 3. Parity

`livre`. Evidence (`crates/elzevir-store/tests/import.rs`):

- all 200 records in the test database are imported in full (200 Instances, 253 items, 200 source records identical to the bytes in the file, 200 effects);
- **the same digest** with serial and parallel runs, with 4 and 16 threads and batches of 3, 7, 64, and 1,024 records;
- the digest changes when a value changes;
- a broken record in the middle of a file is reported with its position and offset, and the neighboring records are imported;
- records the writer rejects are reported in order without leaving rows or effects.
- the nine damaged files of the operation audit, the separators and the character sets: `crates/elzevir-app/tests/import_damaged.rs`; the same through the staff interface, with the second and the interrupted confirmation: `crates/elzevir/tests/staff_import/damaged.rs`.

## 4. Measurements

`cargo bench -p elzevir-store --bench import` imports the 200 records repeated 50 times (10,000 records, with `952$p` omitted to avoid duplicate barcodes). On a 4-core machine (2026-11-13):

| Measurement | Result | Criterion from doc 03 |
|---|---|---|
| Full import, serial | ~3,900 records/s | > 2,000 records/s |
| Full import, 4 threads | ~3,750 records/s | |
| Reading and mapping only, one thread | ~78,000 records/s | |
| Allocations when reading | 1 for the entire file | |
| Allocations when reading and mapping | 141 per record (baseline) | < 5 per record (suspended) |

The writer is the bottleneck. Mapping is 20 times faster than writing, so parallelism does not change the total.

**Allocation baseline** (Paulo's decision, 2026-11-13). The 141 allocations per record are recorded as the baseline, and the criterion of fewer than 5 in doc 03 is suspended. Mapping accounts for about 5% of import time, so rewriting it now would be premature optimization. Arena allocation and *interning* (doc 03, §2.2 item 5) will only be added when a memory or CPU profile shows an actual need.

## 5. Edge cases

1. Empty file or file with only separators (item 2a): report with all counts zero.
2. Record over the limit: reported. Reading resumes at the next terminator.
3. File ending in the middle of a record: the last record is reported as truncated, and may be left out in a prepared import (item 2e).
4. Batch smaller than the thread count: surplus threads are not created.

## 6. Out of scope

The advanced module for detection, staging, editing, and preview is planned in
[universal import](universal-import.md) (I0–I10), shared by the staff web
interface and the CLI. The proposal preserves the contract described above.
I0 contains documentation only, with no new formats available.

- Matching against existing records and reimporting without duplicates: task 1.10.
- The number each import gets, and undoing it: [undoing an import](undoing-an-import.md).
- MARCXML is now planned in I3 of the universal spec. UNIMARC is handled by projection to MARC21 ([UNIMARC](unimarc.md)). The CLI is described in [command line](command-line.md).
- Speeding up the writer (for example, avoiding serializing the source record bytes as a JSON list in `audit_log`): when a real use case calls for it.
