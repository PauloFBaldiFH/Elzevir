# Record matching on import (v0)

> Status: v0, task 1.10 (parts 1 and 2). Based on [doc 03](../../architecture/03-reconstruction-strategy.md) §3.2 (Koha default rules), [import](import.md), and the [bibliographic model](bibliographic-model.md). Task criterion: **reimporting the same file creates no duplicates**.

## 1. Behavior

### Matching rules

1. An import can use **one** matching rule or none (the default, as in Koha: "do not look for matching records"). Without a rule, the import does exactly what [import](import.md) already did.
2. Three rules are the Koha defaults (`marc21_default_matching_rules.yml`), each with one match point weighted 1000 and a threshold of 1000, so a single matching key suffices. The fourth is Elzevir's (item 5a).

| Rule | Incoming record keys | Stored record keys |
|---|---|---|
| `Isbn` | each normalized Instance ISBN (020 `$a`) | same keys, stored on write |
| `Issn` | each normalized Instance ISSN (022 `$a`) | same |
| `KohaBiblionumber` | `999 $c` from the source record (the `biblionumber` from a Koha export) | `999 $c` from the stored source record |
| `ControlNumber` | `001` with `003` | the record's own control number, or its number here under the library's code |

3. **ISBN normalization** (Koha: `Koha::Util::Normalize::ISBN`, which calls `C4::Koha::NormalizeISBN` with `ISBN-13` and without hyphens). Digits and `X` are retained. An ISBN-10 with a valid check digit becomes ISBN-13 (`978` + 9 digits + new digit). A valid ISBN-13 (`978` or `979`) stays as it is. An invalid ISBN becomes the uppercase key with no hyphens or spaces.
   - **3a. The ISBN of a set** (audit of rules, BIB-4). Every volume of a set carries the ISBN of the whole besides its own, so that number says two volumes are one record. An ISBN whose qualifier says it is of the whole ("obra completa", "o.c.", "coleção", "conjunto", "set" and the like, before or after the binding) is no key while the record has another ISBN; alone, it is. Koha takes every ISBN as a key, so the second volume joins the first: a difference on purpose.
4. **ISSN**: uppercase without hyphens or spaces.
5. The first numeric `999$c` provides the `biblionumber`. Supply the same stable `origin` in each batch from the installation. Migration 61 stores identifiers by installation, entity, system, and value. Legacy records of unknown provenance require review.
   - **5a. The control number** (audit of rules, BIB-6). A record leaves with a `001` and a `003`, its own or the library's ([authority export](authority-export.md), item 4b). The rule finds the stored record with the same number of the same agency. When the agency is the library's code, it also finds the record whose number here is that one, as long as that record has no other control number and its title has some word in common with the one that arrives: the number of a deleted record may have gone to another. When both find one, the one with the same title is taken, and otherwise the candidates are shown as ambiguous. A `001` without `003` says nothing, because it may be anybody's. Replacing needs no `origin` by this rule: the number already says where the record is from. It is how a thesis, a leaflet or an old book, which has neither ISBN nor ISSN, comes back to its place after being corrected elsewhere. A record without `001`, or without a `003` to say whose number it is, is compared with nothing; the review and the result count them ([import](import.md), item 10).
6. Keys for every saved record (whether imported or cataloged) are stored in `match_keys (instance_id, rule, key)`, indexed by `(rule, key)`, and written in the same transaction as the record. Migration 5 creates the table and computes keys for existing records.

### Decision per record

7. The match is performed **by the writer at write time**, in the same transaction. This lets a record also match an earlier record in the **same file**. In Koha, staging compares only against the catalog, and two copies in the same file become two records. Here they become one (area with discretion; improves the task criterion).
8. Preview distinguishes absence, unique candidate, ambiguity, and conflict. Replacement requires known provenance and one candidate. Preview includes the Work, related Instances, items, holding library, and open loans. The writer rechecks candidates, versions, and ownership when confirming each record.
   - **8a. Which record it is.** The review names the stored record by its title with the number and the name of the part, and its date, with a link to it, as Koha's staging page does. When that title is not the one that arrives, it says so and asks to look at both. The technical account of the decision stays behind "Details".
9. Action **on match** (`on_match`): `Ignore` (keeps the stored record as it is), `CreateNew` (writes a new record anyway), or `Replace` (imported description replaces the stored one, item 16).
10. Action **on no match** (`on_no_match`): `CreateNew` (default) or `Ignore` (does not write).
11. **Items** (`items`), as in `C4::ImportBatch::_get_commit_action`:

| `items` | Record matched | Record did not match |
|---|---|---|
| `AlwaysAdd` (default) | adds to the matched Instance | writes with the new record |
| `AddOnlyForMatches` | adds to the matched Instance | does not write |
| `AddOnlyForNew` | does not write | writes with the new record |
| `Replace` | replaces by barcode and adds the rest to the matched Instance | does not write |
| `Ignore` | does not write | does not write |

   With `on_match = CreateNew`, items follow the "matched" column but go to the new record, as in Koha.
12. When confirming a reviewed unit, an item rejection rolls back all changes to that record, including the Work's changes. Direct import with an add rule retains the per-item failure report.
13. Adding or replacing an item increments the version of the Instance holding it and triggers reindexing, as with `AddItem`.

### Replacement

16. **Replace the description** (`on_match = Replace`, or the cataloging command `ReplaceRecord`), as with `ModBiblio`. The stored Work and Instance receive the fields of the new record (titles, category, classification, summary, edition, publication, extent, series), and languages, contributions, subjects, identifiers, source record, and matching keys are replaced with those from the new record. IDs, items, the Hub, and relationships between Works (absent from MARC) remain. The versions of **all Instances of the Work** increase and they are reindexed because their pages show the Work. `ReplaceRecord` on an unknown Instance is rejected. Items from the record passed to the command are not used.
17. Item replacement requires that the barcode belong to the reviewed Instance. If the source provides `952$9`, the writer also checks the `itemnumber` for that installation. A conflict prevents the write. Replacement preserves local fields absent from the input, including accession number, call number, copy number, and notes.

### The fields that stay

18. **A replacement (item 16) does to each group of fields what the library chose**, and replaces it when nobody chose (evolution roadmap item `W3-06`; Koha: `MARCOverlayRules` and the page of overlay rules, `Koha::MarcOverlayRules::merge_records`). There are four choices, under **Administration > Policy**, group "Cataloging" ([policy choices](../operations/policy-choices.md), item 151), each a list of groups:

    | Choice | What arrives | Koha's answer |
    | --- | --- | --- |
    | `import_protected` | never changes the group, not even an empty one | Protect |
    | `import_fills` | enters only where the stored record has nothing | Add new |
    | `import_joins` | joins what is stored, without repeating it | Add and append |
    | `import_keeps_missing` | takes the place of what is stored, unless nothing arrives | Protect from deletion |

    A group in none of them is replaced, even by nothing (Koha: Overwrite). A group in more than one follows the first in the order of the table, which is the one that keeps more.
19. **The groups are fields of the record, never MARC tags**, since the core has none (golden rule of `ARCHITECTURE_VISION.md`): title, contribution, language, subject, genre and form, classification, summary, audience, edition, publication, extent, series, identifiers, notes, online access, and all the others. A property of the ontology beyond the typed fields belongs to the group that `FIELD_GROUPS` (`elzevir-domain`, `overlay.rs`) says, and to the last one when none names it. The classes of the Work and of the Instance are of the last group.
20. **What counts as there.** Classification number and scheme go together, and so do place, publisher and date: half of each record would state a publication that never was. A record always has a title, so the three first choices keep it. A field of one value has nothing to join, so `import_joins` fills it in.
21. **What counts as the same**, for `import_joins`: a contribution of the same kind, name and role, and a subject of the same kind, name and thesaurus, compared without case, accents and punctuation; an identifier of the same kind without its hyphens and spaces; a note of the same kind and text; a statement equal in all it says. When the Work already has a main entry, the one that joins is not another.
22. **What stays keeps its links.** A stored contribution or subject stays linked to the same authority, a stored note keeps who sees it, and a stored title keeps its order ([title order](title-order.md)). The matching keys are computed again from the result, so a kept ISBN still matches.
23. **What is not chosen here.** The source record is always the one that arrived, with the local fields of item 17. Items, the Hub and the relations between Works never come from a replacement. An edit on screen, a merge, and a change of many records do what the person asked, whatever the four choices say: they speak of a record that comes from outside.
24. The screen of an import says, beside the action, that the fields the library chose to keep stay as they are. [Undoing an import](undoing-an-import.md) brings back the record from before, whatever was kept.
25. **The switch from Koha** reads `marc_overlay_rules` into the four choices when `MARCOverlayRules` is on, and leaves them empty when it is off, since the rules were not in force.
    - It takes the rules Koha applied to a staged import: `source` with `batchimport`, and with `*` where that has none, in Koha's order (the tag itself, then a pattern, then `*`; of two equal ones, the latest).
    - Each group follows the rules of its own tags. When they differ, it takes the one that keeps more, so nothing is lost for lack of a finer answer. A combination of the four marks that is none of Koha's five answers is read as the nearest that keeps more.
    - The rules of one person, of one category or of another way in, and a pattern this does not read, are counted in the report of [what does not come](../migration/koha-left-behind.md). Elzevir has one answer for every import: who may import at all is a permission.

### Report

14. The import report now includes the following besides counts of records read and written and items written:
    - **matched**: each record that matched, with its file position and matched Instance (even if nothing was added to it, or a new record was written with `on_match = CreateNew`);
    - **replaced**: records whose description replaced the stored one, and **items replaced**;
    - **skipped**: unmatched records that were not written (`on_no_match = Ignore`);
    - **rejected items**: record position, item position in the record, and reason.
15. A rejected item leaves nothing behind. Each item is written in its own savepoint, rolled back on rejection.

## 2. Origin in Koha

- Rules: `installer/data/mysql/en/marcflavour/marc21/optional/marc21_default_matching_rules.yml`. Score and threshold: `C4::Matcher::get_matches`.
- Keys: `C4::Matcher::_get_match_keys`, `ISBN` normalization (`Koha::Util::Normalize::ISBN`).
- Actions: `C4::ImportBatch::_get_commit_action` and `BatchCommitRecords`. Items: `_batchCommitItems`.
- Koha stages imports in tables (`import_batches`, `import_records`) and matches during staging. Elzevir matches on write, without staging tables.
- `AggressiveMatchOnISBN` (variants with and without hyphens, ISBN-10 and 13 on search) is covered by normalization to ISBN-13 on both sides.
- The `itemnumber` is stored in `item_origins`. Origin participates in the lookup, and the barcode identifies the item in the destination catalog.
- `Business::ISBN` also validates group and publisher ranges. Elzevir checks only the check digit.

## 3. Parity

`livre` (import is outside required parity), with Koha as a reference. Evidence:

- `crates/elzevir-domain`: ISBN normalization (ISBN-10 with `X`, ISBN-13, invalid values, hyphens, and spaces).
- `crates/elzevir-app`: decision per action (item 11 table) and record keys, including `999 $c`.
- `crates/elzevir-store/tests/matching.rs`, with the 200 records from the test database:
  - **reimporting the same file with `KohaBiblionumber` writes no new records or items**. Works, Instances, items, source records, keys, and versions stay the same (only the `audit_log` records the commands). The 253 items are rejected one at a time for duplicate barcodes;
  - with `Isbn`, only records without an ISBN are written again;
  - `AddOnlyForMatches` adds to the matched Instance only items with a new barcode and increments the version of each Instance that received an item;
  - `on_match = CreateNew` writes the new record with its items;
  - without a rule, import continues to write everything;
  - `on_no_match = Ignore` does not write an unmatched record;
  - two copies of the same record in one file become one record;
  - migration 5 computes keys for a database created before it;
  - `on_match = Replace` replaces the description of all 200 records (new titles), keeping IDs and items, increments versions, and the replaced record still matches;
  - `items = Replace` overwrites the 253 items by barcode, with the same IDs and Instances, and increments the version of each Instance with an item. Without a match, no item is written;
  - `ReplaceRecord` keeps IDs and items, recomputes keys, and rejects an unknown Instance;
  - what is protected, filled, joined and never emptied when a record is replaced, with the authority links and the keys of what stays (items 18 to 22).
- `crates/elzevir-app`, `overlay.rs`: each choice over a whole record. `koha_migration/overlay_rules.rs`: the rules of a Koha, their order and their patterns.
- `crates/elzevir/tests/koha_overlay_rules.rs`: the switch, with the preference on and off.

## 4. Outside this part

- Undoing an import, which has its own specification: [undoing an import](undoing-an-import.md).
- A rule by person, category or way in (item 25).
- Rules defined by the library (match points and mandatory checks from `C4::Matcher`).
- Authority matching.
