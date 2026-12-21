# Automatic barcodes (v0)

> Status: v0, part d of task 9.6 of [doc 03](../../architecture/03-reconstruction-strategy.md) (Phase 9, approved by Paulo on 2026-12-05). Paulo asked on 2026-12-12 for Koha's automatic barcode formats, chosen in a settings screen as Koha's global preferences choose them. Base: [item batches](item-batches.md) (items 34 to 38, the barcodes of several copies), [items](items.md) (the grid), [serial receiving](../serials/receiving.md) (item 22.5), [Koha preferences](../migration/koha-preferences.md). Criterion: **for each format, the next automatic barcode and the barcodes of several copies are the ones Koha gives on the oracle for the same barcodes, or a listed deviation**.

Koha's default is that the cataloguer types each barcode (`autoBarcode` = `OFF`). Its preference `autoBarcode` offers four ways to make one instead: `incremental` (1, 2, 3), `annual` (2026-0001), `hbyymmincr` (the home branch, year, month and a counter: CPL26120001) and `EAN13` (13 digits with a check digit). Elzevir has `off` and `incremental` today, set only in `elzevir.toml`, and uses them only for serial issues. This part brings the other three, uses the format wherever an Item is made without a barcode, and lets the library choose it on a staff screen.

- **9.6d1**: the formats in the domain: the next automatic barcode (items 3 to 7) and the next barcode of a run (items 12 to 15), with `elzevir.toml` and `import-koha-prefs` taking every format (item 19).
- **9.6d2**: the setting on a staff screen, "Catalog settings" (items 16 to 18 and 20).
- **9.6d3**: the branch's barcode prefix, for the branch format (item 6), with its Koha switch.
- **9.6d4**: Items made without a barcode get the automatic one: the grid and serial receiving (items 8 to 11).
- **9.6d5**: several copies counted by the format (items 12 to 15), after part c's proof.
- **9.6d6**: the proof on the oracle (item 22).
- Each part ends with its screen, when it has one, in the real binary on desktop and phone, in light and dark.

## 1. Behavior

### The formats (part d1)

1. **One setting, five formats.** The library numbers barcodes in one of these ways (Koha: `autoBarcode`):

   | Setting | Koha | Example | Counter |
   | --- | --- | --- | --- |
   | `off` (default) | `OFF` | none | none |
   | `incremental` | `incremental` | `1042` | the whole barcode |
   | `annual` | `annual` | `2026-0007` | per year |
   | `branch_year_month` | `hbyymmincr` | `CENTRO26120003` | per year and month, shared by every branch |
   | `ean13` | `EAN13` | `0000000000017` | the first 12 digits |

2. **When.** "Today" is the date in the library's time zone (the calendar's), read at the boundary and passed to the domain, never the server's clock inside it.
3. **Incremental** stays as [receiving](../serials/receiving.md), item 22.5, has it: the highest barcode made of digits only, plus one, without leading zeros; `1` when there is none (Koha: `C4::Barcodes::ValueBuilder::incremental`, `max(cast(barcode as unsigned)) + 1`). Koha also reads the leading number of a barcode with letters (`12AB` counts as 12); Elzevir counts only barcodes made of digits, the deviation already listed there.
4. **Annual** is the year, a hyphen and a number of at least four digits: `2026-0001`, then `2026-0002`. The number is the highest one after the last hyphen of the barcodes that start with this year and a hyphen, plus one (Koha: `C4::Barcodes::ValueBuilder::annual`, `barcode LIKE '2026-%'`, `substring_index(barcode, '-', -1)`, `sprintf('%04d')`). Each year starts again at `0001`. Past `9999` the number takes a fifth digit (`2026-10000`), as `%04d` does. The part after the last hyphen counts when it is made of digits only; Koha casts it, so `2026-12AB` counts as 12 there and not here, the same deviation as item 3.
5. **The counter of the branch format** is four digits after the year and month (`YYMM`): the highest last four digits of the barcodes that have this `YYMM` after at least one leading letter, digit or hyphen, plus one, as Koha's `C4::Barcodes::ValueBuilder::hbyymmincr` reads them (`barcode REGEXP '^[-a-zA-Z0-9]{1,}2612'`, `SUBSTRING(barcode, -4)`). The counter is shared by all branches and starts again each month. When the highest is `9999`, the next is `0001`, as in Koha ("only 9999 items per month"); item 9 then passes over the taken ones. Last four characters that are not all digits count as 0 here (Koha casts `12AB` to 12; the deviation of item 3).
6. **Branch format.** The barcode is the home branch's **barcode prefix**, then `YYMM`, then the counter: `CENTRO26120001`. Koha puts the branch code there (the cataloguing plugin's script, and the REST API); Elzevir's branches have no code outside the Koha boundary, so each branch gets an optional prefix (part d3): 1 to 10 ASCII letters or digits, kept as typed, set on the branch's registry form (`/equipe/admin/cadastros`, cataloguing permission, as the rest of that form); empty removes it. No two branches have the same prefix, case ignored, as no two Koha branches share a code: a taken one is refused. The prefix is kept beside the branch (migration 181, `branch_barcode_prefixes`). The Koha switch of branches (the code tables named from Koha and the switch of branches with patrons) sets it to the Koha branch code when that code fits, the branch has none and no other branch has it; a prefix the library typed is never replaced. Migration 181 does the same for branches already switched, the lowest branch id first where two codes differ only in case. An Item whose home branch has no prefix gets no automatic barcode in this format: the save is refused on that row's barcode cell (in the grid; on its block in serial receiving), saying its branch has no barcode prefix and to type a barcode or give the branch a prefix (Koha would give the bare `26120001`, which its own count never reads again, item 5, so every next Item would get the same one).
7. **EAN-13** is 13 digits, the last one the check digit (GS1 modulo 10: weights 1 and 3 from the left over the first 12). The next one is the highest valid EAN-13 barcode's first 12 digits plus one, with its check digit; with none, the first 12 digits are `000000000001`, giving `0000000000017`. Koha's server (`C4::Barcodes::ValueBuilder::EAN13`, used by its REST API) takes the highest 13-character barcode, valid or not, adds one without a check digit when it is not valid, and gives `1` when there is none; its cataloguing screen, which a cataloguer sees, then turns that into `0000000000017` (`incrementEAN13` in `barcode.pl`). Elzevir gives what the screen gives and reads only valid EAN-13 barcodes, so a mistyped barcode never derails the count (deviation). Past `999999999999` the format has no next barcode and the save is refused.

### Where the automatic barcode is given (part d4)

8. **The grid.** When the format is not `off`, a new Item saved from the grid ([items](items.md), item 13) with an empty barcode gets the next automatic barcode. The server gives it when it writes the batch, in the writer's transaction, so two cataloguers saving at once never get the same one. Several new rows of one save get consecutive barcodes in row order. The empty barcode cell of a new row shows "automatic" as its placeholder, and the saved grid shows the barcode given (the answer's `barcodes`, [items](items.md), item 14). The save carries the format in force and the library's date, so the command log keeps what it numbered by. A barcode typed in another row of the same save is never given, case ignored. A row that cannot get one (branch without a prefix, no barcode left) refuses the whole save on its barcode cell. An Item already saved without a barcode keeps it empty; automatic barcodes are given only to new Items. Koha's cataloguing screen fills the field in the browser when it gets focus, for every format, and its server fills it only for `incremental`; Elzevir does it on the server for every format (improvement).
9. **Taken barcodes.** A barcode some Item already has, in any case (item-batches, item 36), is never given: the count goes on to the next free one, at most 10,000 tries (`MAX_BARCODE_TRIES`), and refuses past that. Koha's screen can offer a taken one, which the save then refuses.
10. **Serial receiving.** An issue's Items made with an empty barcode ([receiving](../serials/receiving.md), item 22.5) get the automatic barcode of the format, and the next copies of that issue count on from it by item 12. Koha's `serials-edit.pl` numbers an empty barcode only for `incremental` and leaves it empty for the other formats; Elzevir uses the library's format everywhere (deviation).
11. **Order lines.** The Items made on ordering ([orders](../acquisitions/orders.md), item 18) follow item 8 when that task makes them.

### Several copies by the format (part d5)

12. **Counting on from a typed barcode.** "+N rows" with a first barcode (item-batches, items 34 to 36) and the copies of a serial issue count on by the format's rule, as Koha's `C4::Barcodes->new->next_value($barcode)` does for "Add multiple copies" and serial copies:
    - `off` and `incremental`: the last run of digits, as item-batches, item 35, has it today;
    - `annual`: the number after the last *four digits and a hyphen* (`(\d{4}-)(\d+)$`): `2026-0009` gives `2026-0010`. The year is the typed one, not today's. A barcode without that shape cannot be continued and is refused (`no-number`), as Koha refuses `ABC0099` in this format. What stands before the four digits is dropped, as Koha drops it (`X2026-0009` gives `2026-0010`);
    - `branch_year_month`: the barcode must end in a run of at least five digits; the first four of that run stay and the rest is the counter (`(\d{4})(\d+)$`, matched from the left). A shorter run cannot be continued and is refused (`no-number`). From the second copy on the new rows' home branch prefix replaces what stood before those four digits, as `additem.pl` adds the home branch code there (`CENTRO26120001` gives `CENTRO26120002`; `X26120001` typed for a branch with prefix `CENTRO` gives `X26120001`, then `CENTRO26120002`);
    - `ean13`: a valid EAN-13 counts on its first 12 digits and gets a new check digit (`9780000000002` gives `9780000000019`). A barcode that is not a valid EAN-13, or the last one, cannot be continued (`no-number`): Koha counts on from it into a barcode that is not an EAN-13 either, as the oracle recorded (deviation 4 of section 4).
    - In every format, `0` is read as no barcode, as Koha reads it, so the copy after it is the format's first: `0000001`, `2026-0001` (the year of the day), the home branch prefix with `26120001` (the year and month of the day). Koha's `EAN13` gives `0000001` there, which is not an EAN-13, so Elzevir refuses it (`no-number`, deviation 4 of section 4).
    - Several copies in the branch format for a home branch without a prefix are refused (`no-prefix`), as an empty automatic barcode is (item 6): one copy keeps the typed barcode. A serial issue's block is refused the same way.
13. The counter keeps its width and widens past all nines in every format (Perl's string increment), and a taken barcode is passed over as item-batches, item 36, says.
14. New rows added without a first barcode keep their barcode empty, so the save gives them automatic ones by item 8.
15. The run route (`GET /equipe/acervo/exemplares/codigos?de=…&quantos=…&biblioteca=…`) uses the library's format on the day, with the prefix of the home branch `biblioteca`, the branch the new rows copy from the last row (none when the grid has no row); its answers and refusals stay those of item-batches, item 36, plus `no-prefix`. The barcodes it checks for taken ones are those that start like the first barcode or like the second, as every format keeps what stands before the digits from the second copy on.

### The setting (part d2)

16. **Where it lives.** Elzevir has no screen for Koha's global preferences: settings are typed fields of `elzevir.toml`, read when the server starts and never written by it ([configuration](../operations/configuration.md), item 5). Library choices that staff change while working live in the database and have their own staff screen, as the [appearance](../interface/appearance.md) does. The barcode format is such a choice, so it moves to one row of a new `catalog_settings` table (migration 178), with its version (`row_version`). `[catalog] auto_barcode` in `elzevir.toml` stays valid: it gives the format while that row has none (a database made before this part, or a library that never saved the screen). Once the screen saves a format, the row wins, and the screen says when the file's value is being used.
17. **The screen.** "Catalog settings", `GET /equipe/admin/catalogo`, in the administration tools of the staff bar, needs the **catalog and appearance** permission ([staff profiles](../operations/staff-profiles.md), item 43c) (Koha: `parameters.manage_sysprefs`), 403 without it. It shows the five formats as a group of choices, each with its name, a line saying how it counts, and the next barcode it would give today, read from the catalog (for the branch format, with the first branch that has a prefix, or a note that no branch has one, with a link to the branches). `POST /equipe/admin/catalogo` saves with the version it read; a version that changed meanwhile is refused and the choice kept on the form. Each save goes to `audit_log` as `catalog_settings.save` with who and the format. The page works on a phone and in both themes, and every text goes through Fluent.
18. **Read when used.** The server reads the setting from the store when it gives a barcode (items 8 to 15), so a change applies to the next save without a restart.

### Koha (parts d1 and d2)

19. **`import-koha-prefs`** maps every format into `[catalog] auto_barcode`: `incremental`, `annual`, `hbyymmincr` as `branch_year_month` and `EAN13` as `ean13`. `OFF`, empty or absent is the default and is omitted. An unknown value stays in `[koha_legacy]` for review.
20. **`switch-from-koha`** sets the `catalog_settings` row from `autoBarcode` the same way, as it sets the appearance's name from `LibraryName`; `migrate-koha` reads no preferences and leaves it as it was.

### Limits

21. A barcode given here is at most 50 characters, as a typed one. Annual and EAN-13 formats never get near it; a branch prefix is at most 10.

### Proof on the oracle (part d6)

22. Recorded with **fictional** Items made in a rolled-back transaction on the oracle, the counters restored after, as the earlier proofs of this task:
    - the next automatic barcode of each `ValueBuilder` (`incremental`, `annual`, `hbyymmincr`, `EAN13`) over sets of fictional barcodes that cover items 3 to 7: none of the format yet, gaps, mixed widths, letters in the counter, last year's and last month's barcodes, a counter at `9999`, a highest 13-digit barcode that is not a valid EAN-13;
    - `C4::Barcodes->new($format)->next_value($barcode)` for each format over a set of typed barcodes: `ABC0099`, `99`, `X-1`, `ABC`, `2026-0009`, `X2026-0009`, `2026-0009-1`, `CENTRO26120001`, `26120001`, `12345`, `9780000000002`, `9780000000000`, `999999999999` with a check digit;
    - "Add multiple copies" of `additem.pl` in the branch format, for the home branch's code put before the second copy.

    Each recorded value is replayed by a store test. The oracle must be on for this part: if it is not, the work stops there and Paulo is asked to turn it on.

## 2. Edge cases

1. `off`: a new Item saved with an empty barcode keeps none, as today.
2. `incremental` with barcodes `0041`, `41A` and `ABC`: the next is `42` (only `0041` counts here).
3. `annual` on 2026-12-12 with `2025-0099` and `2026-0007`: the next is `2026-0008`; with only `2025-0099`, it is `2026-0001`.
4. `annual` with `2026-9999`: the next is `2026-10000`.
5. `branch_year_month` in December 2026 for a branch with prefix `NORTE` and the barcodes `CENTRO26120004` and `NORTE26110009`: the next is `NORTE26120005` (the counter is shared by branches and starts again each month).
6. `branch_year_month` for a branch without a prefix: the save of a new Item with an empty barcode is refused, naming the branch; a typed barcode saves.
7. `ean13` with no EAN-13 barcode: `0000000000017`; with `9780000000002` and `9780000000000` (not valid): `9780000000019`.
8. Two cataloguers save a new Item each, with empty barcodes, at the same moment: they get two different barcodes.
9. Three new rows with empty barcodes in one save, `incremental`, with `41` the highest: the rows get `42`, `43` and `44`, in row order.
10. `branch_year_month` in December 2026, prefix `NORTE`, with `NORTE26129999` the highest counter and `NORTE26120001` taken: the counter starts again (item 5), `NORTE26120001` is passed over (item 9) and the Item gets `NORTE26120002`.
11. "+N rows" with first barcode `ABC0099` in `annual`: refused, "this barcode has no number at its end that the barcode format can continue" (`no-number`).
12. The screen saves `annual` while another admin saved `ean13` first: refused as changed meanwhile, the choice kept.
13. `elzevir.toml` says `incremental`, the row has none: barcodes are incremental and the screen says the value comes from the file. After the screen saves `off`, the file is no longer read for it.
14. Branch prefixes: `CENTRO` on one branch, then `centro` typed for another is refused as taken; ` norte ` is kept as `norte`; `NOR-TE`, `Sé` or eleven characters are refused. The Koha codes `CPL`, `cpl`, `MAIN-1` and `FFL` (with `FFL` typed for another branch before) give the prefix `CPL` to the first branch only.

## 3. Koha sources

- `C4/Barcodes.pm` (`parse`, `next_value`, `new`, `_prefformat`), `C4/Barcodes/incremental.pm`, `annual.pm`, `hbyymmincr.pm`, `EAN13.pm`: the run of several copies (`next_value` with a barcode).
- `C4/Barcodes/ValueBuilder.pm`: the next automatic barcode of each format.
- `cataloguing/value_builder/barcode.pl` (the cataloguing screen's script, `incrementEAN13`, the attempt offset), `cataloguing/additem.pl` (`incremental` on save, "Add multiple copies" with the home branch for `hbyymmincr`), `serials/serials-edit.pl`, `Koha/REST/V1/Biblios.pm` (`add_item`).
- `installer/data/mysql/mandatory/sysprefs.sql` and `updatedatabase.pl`: `autoBarcode` options `incremental|annual|hbyymmincr|EAN13|OFF`, default `OFF`.

## 4. Parity

Parity is required for the next automatic barcode and the next barcode of a run in each format, recorded on the oracle (item 22), as for item-batches, item 35. The screen, the place of the setting and the moment the barcode is given (on save, on the server) are free to improve on Koha's.

The proof (part d6) is `tools/koha-parity/automatic_barcodes.pl`, recorded on 2026-12-14 in `crates/elzevir-store/tests/data/koha-automatic-barcodes-oracle.tsv` (15 sets of barcodes in the four formats, 16 typed barcodes in the four formats, 7 runs of "Add multiple copies"; the copy's counts and next ids were the same before and after) and replayed by `crates/elzevir-store/tests/automatic_barcodes_oracle.rs`. Every recorded value matches, except these deviations, which the replay names with Elzevir's answer. They stay here rather than in [known deviations](../../known-deviations.md), which holds the parity areas of doc 04 only:

1. **Digits-only counters** (items 3 to 5). Koha casts a barcode to its leading number, so `50A` counts as 50 and `2026-0007` as 2026 in `incremental` (the next is `51`, or `2027`), and `2026-12A` counts as 12 in `annual`. Elzevir counts only barcodes, and annual counters, made of digits (`42`, `1`, `2026-0008` on the same sets).
2. **The branch without a prefix** (item 6). Koha's screen puts the home branch code before the branch format's counter; Elzevir puts the branch's prefix, and refuses an empty barcode, or several copies, for a branch that has none.
3. **EAN-13 as the screen gives it** (item 7). Koha's server gives `1` with no EAN-13 barcode, and the highest 13-digit barcode plus one when it is not valid; Elzevir gives what Koha's screen then shows (`0000000000017`, and the check digit recomputed), which the replay checks.
4. **No count from a barcode that is not an EAN-13** (item 12). In `EAN13`, Koha counts on from any barcode into barcodes that are not EAN-13 either (`99` gives `1007`, `9780000000000` gives `97800000000019`, `9999999999994` gives fourteen digits, `0` gives `0000001`); Elzevir refuses these (`no-number`).
5. **The prefix after a taken first barcode** (item 12). When the typed barcode is taken, Koha's next copy still counts as the first, so it gets no home branch code (`FICB26120001` taken gives `26120002`, then `FICB26120003`); Elzevir puts the prefix before every copy it counts on (`FICB26120002`, `FICB26120003`).
6. **Serial issues numbered in every format** (item 10). Koha's `serials-edit.pl` numbers an empty barcode only in `incremental`.

## 5. Choices

- **Database, not only the file.** Paulo asked for the format on a settings screen; Elzevir has no screen over `elzevir.toml`, which it never writes. The appearance already keeps a library choice in one database row with its staff screen, so the format follows it. The file's value is kept as the starting value so that libraries already configured, and `import-koha-prefs`, keep working.
- **A prefix on the branch.** The branch format needs a short code before the year; Elzevir's branches have names, and Koha codes stay at the boundary. A prefix the library types is generic, works for libraries that never used Koha, and the switch fills it from the Koha code.
- **On the server, at save.** Koha's screen fills the barcode in the browser on focus, so two cataloguers can get the same one, and a field left alone is filled even when not wanted. Giving it on save, in the writer's transaction, avoids both.

## 6. Out of this version

- Barcodes with a check digit other than EAN-13's, or a pattern the library writes itself.
- A separate counter per branch in the branch format (Koha shares one).
- Giving barcodes to Items already saved without one.
- Koha's other cataloguing value builders (`barcode_manual.pl`, which fills only when a button is clicked).
